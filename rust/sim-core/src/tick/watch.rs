//! Phase 3 C5.2: keeping watch with a rifle (`zombiesim/watch.py`), and the living shooting at
//! the living that it can lead to (`gunfight.exchange`).
//!
//! Every `watch.every_ticks` after the alert, the people keeping watch look out: anyone on guard,
//! the rifle-owners of an enclave at its base, and a steady hand with a rifle in a house the dead
//! have been around; a few to a building, the best shots, up on the roof where it is flat. They
//! shoot at the dead coming for their building, the ones near, and a brute or a howler anywhere
//! in range, when there is a line on them (`sight.p_clear`). A hard enclave's sentry warns off,
//! or shoots, a stranger walking up to the gate; and in bad light, at range, a jumpy guard can
//! take a limping, bloodied figure for one of the dead.

use std::collections::HashMap;

use super::arms::{self, Target, Weapon};
use super::decide::{self, RESIDENTIAL};
use super::emit;
use super::encounter::{self, Ctx, M_INSIDE, M_VEHICLE, M_WALK};
use super::field;
use super::outcome;
use super::sight::{self, EYE_M};
use super::undead::{self, counter_add, trust_adjust_x};
use super::{Ev, Run};
use crate::error::Result;
use crate::geo::kdtree::KdTree;
use crate::init::py::py_round;
use crate::rng::Generator;

const M_ESCAPED: i8 = 3;
const A_STAY: i8 = 1;
const A_FORTIFY: i8 = 2;
const A_FIGHT: i8 = 6;
const A_GUARD: i8 = 29;
const Z_PRESS: i8 = 4;
const Z_CONTAINED: i8 = 6;
const BRUTE: i8 = 1;
const HOWLER: i8 = 2;
const D_HUMAN: i8 = 8;
const RIFLES: [i8; 2] = [2, 4];

fn rd(v: f64) -> i64 {
    py_round(v, 0) as i64
}

fn opt_b(ev: Ev, b: i64) -> Ev {
    if b >= 0 {
        ev.i("bld", b)
    } else {
        ev
    }
}

fn dict_get(d: &[(i64, i64)], k: i64) -> Option<i64> {
    d.iter().find(|e| e.0 == k).map(|e| e.1)
}

fn dict_set(d: &mut Vec<(i64, i64)>, k: i64, v: i64) {
    match d.iter_mut().find(|e| e.0 == k) {
        Some(e) => e.1 = v,
        None => d.push((k, v)),
    }
}

/// `Social.get`: what `i` thinks of `j`.
pub(crate) fn trust_get(r: &Run, i: usize, j: usize) -> Result<f64> {
    let rows = &r.snap.sim.social.trust.rows.0;
    if let Some((_, (js, vs))) = rows.iter().find(|(k, _)| *k == i as i64) {
        if let Ok(k) = js.0.binary_search(&(j as i32)) {
            return Ok(vs.0[k]);
        }
    }
    undead::base_trust(r, i as i64, j as i64)
}

/// `Social.set`
fn trust_set(r: &mut Run, i: usize, j: usize, value: f64, why: &str) -> Result<()> {
    let rate = f64::from(r.snap.sim.H.trust_rate.data[i]).max(0.05);
    let d = (value - trust_get(r, i, j)?) / rate;
    trust_adjust_x(r, i as i64, j as i64, d, why, false)
}

/// `Sim._shun`: person `j` keeps away from building `b` until `until`.
fn shun(r: &mut Run, j: usize, b: i64, until: i64) {
    let s = &mut r.snap.sim._shun.0;
    match s.iter_mut().find(|e| e.0 == j as i64) {
        Some(e) => dict_set(&mut e.1 .0, b, until),
        None => s.push((j as i64, crate::state::codec::Dict(vec![(b, until)]))),
    }
}

fn group_idx(r: &Run, gid: i32) -> Option<usize> {
    (gid >= 0).then(|| r.snap.sim.social.groups.0.iter().position(|(k, _)| *k == i64::from(gid))).flatten()
}

// ------------------------------------------------------------------ the living at the living

/// `gunfight._Fighter`: what's in their hands.
struct Fighter {
    i: usize,
    w: Weapon,
    skill: f64,
}

impl Fighter {
    fn new(r: &Run, c: &Ctx, i: usize) -> Fighter {
        let h = &r.snap.sim.H;
        match (h.ammo.data[i] > 0).then(|| c.a.gun(h.gun.data[i])).flatten() {
            Some(w) => Fighter { i, w: w.clone(), skill: f64::from(h.firearm.data[i]) },
            None => Fighter { i, w: c.a.melee(h.melee_w.data[i]).clone(), skill: f64::from(h.melee.data[i]) },
        }
    }
}

/// `gunfight.exchange`: `a` gets `n` attacks at `v` (a fight already decided, played out on the
/// body). Returns `v`'s worst state: "", "hit", "maimed", "down" or "dead".
pub(crate) fn exchange(
    r: &mut Run,
    g: &mut Generator,
    c: &mut Ctx,
    a: usize,
    v: usize,
    n: usize,
    d: f64,
) -> Result<&'static str> {
    let mut f = Fighter::new(r, c, a);
    let mut worst = "";
    for _ in 0..n {
        if !r.snap.sim.H.alive.data[v] {
            break;
        }
        if f.w.gun {
            if r.snap.sim.H.ammo.data[a] <= 0 {
                f = Fighter::new(r, c, a);
            } else {
                r.snap.sim.H.ammo.data[a] -= 1;
                encounter::fired(r, "people", 1);
            }
        }
        let st = attack(r, g, c, &f, v, d)?;
        if st == "dead" {
            return Ok("dead");
        }
        if !st.is_empty() && worst.is_empty() {
            worst = st;
        }
    }
    Ok(worst)
}

/// `gunfight._attack`: one shot or blow from `f` at `v` (out in the open, full cover off).
fn attack(r: &mut Run, g: &mut Generator, c: &mut Ctx, f: &Fighter, v: usize, d: f64) -> Result<&'static str> {
    let w = &f.w;
    if !w.gun && d > 3.0 {
        return Ok("");
    }
    let mut p = c.a.to_hit(w, f.skill, d, false);
    if emit::is_night(r) && d > 20.0 {
        p *= 0.5;
    }
    let mut steady_aim = 1.0;
    if w.gun && c.a.nerves {
        let (hm, am) = c.a.steady(r, f.i);
        p *= hm;
        steady_aim = am;
    } else if r.snap.sim.H.fear.data[f.i] > 6.0 {
        p *= 0.8;
    }
    if g.random() >= p {
        return Ok("");
    }
    // people shoot center mass; only the very good aim higher
    let aim = if w.gun { ((f.skill - 7.0) * 0.04).max(0.0) * steady_aim } else { 0.05 };
    let part = c.a.locate(g, aim);
    if !arms::Arms::through(g, c.a.pen_at(w, d), c.a.h_armor_of(r, v, part))? {
        return Ok("hit"); // the vest stopped it: a cracked rib and a bruise
    }
    let dmg = arms::Arms::damage(g, w)?;
    let st = outcome::strike_person(r, &c.a, v, part, dmg);
    if st == "dead" {
        outcome::kill(r, g, &mut c.w, v, D_HUMAN, -1)?;
    }
    Ok(if st.is_empty() { "hit" } else { st })
}

// ------------------------------------------------------------------ the watch

/// `Watch.step`
pub(crate) fn step(r: &mut Run, g: &mut Generator, c: &mut Ctx) -> Result<()> {
    if !r.cfg.b_opt("watch.enabled", true)? {
        return Ok(());
    }
    let every = r.cfg.f_opt("watch.every_ticks", 3.0)? as i64;
    if every > 0 && r.snap.sim.tick % every != 0 {
        return Ok(());
    }
    if r.snap.sim.alert_tick < 0 {
        return Ok(());
    }
    let watchers = watchers(r)?;
    if watchers.is_empty() {
        return Ok(());
    }
    c.t.watchers += watchers.len() as u64;
    let zid: Vec<usize> = {
        let z = &r.snap.sim.Z;
        (0..z.n as usize).filter(|&k| z.alive.data[k] && z.b.data[k] < 0 && z.state.data[k] != Z_CONTAINED).collect()
    };
    let tree = (!zid.is_empty()).then(|| {
        let z = &r.snap.sim.Z;
        KdTree::new(zid.iter().map(|&k| [f64::from(z.x.data[k]), f64::from(z.y.data[k])]).collect())
    });
    let vis = undead::visible_humans(r);
    let ptree = (!vis.is_empty()).then(|| {
        let h = &r.snap.sim.H;
        KdTree::new(vis.iter().map(|&k| [f64::from(h.x.data[k]), f64::from(h.y.data[k])]).collect())
    });
    for (i, b, eye) in watchers {
        if let Some(t) = &tree {
            at_the_dead(r, g, c, i, b, eye, t, &zid)?;
        }
        if let Some(t) = &ptree {
            if r.snap.sim.H.alive.data[i] {
                at_people(r, g, c, i, b, eye, t, &vis)?;
            }
        }
    }
    Ok(())
}

/// `Watch._watchers`: (person, building or -1, eye height), the best shots first.
fn watchers(r: &Run) -> Result<Vec<(usize, i64, f64)>> {
    let reserve = r.cfg.f_opt("watch.ammo_reserve", 10.0)? as i32;
    let per = r.cfg.f_opt("watch.per_building", 2.0)? as usize;
    let s = &r.snap.sim;
    let h = &s.H;
    let tick = s.tick;
    let benched = &s.watch._benched.0;
    let mut cand: Vec<usize> = (0..h.n as usize)
        .filter(|&p| {
            h.alive.data[p]
                && h.aware.data[p]
                && !h.asleep.data[p]
                && h.gun.data[p] > 0
                && h.ammo.data[p] > reserve
                && h.mode.data[p] != M_VEHICLE
                && h.mode.data[p] != M_ESCAPED
                && !h.dependent.data[p]
                && dict_get(benched, p as i64).unwrap_or(-1) < tick
        })
        .filter(|&p| {
            let act = h.action.data[p];
            let inside = h.mode.data[p] == M_INSIDE;
            let rifle = RIFLES.contains(&h.gun.data[p]);
            let guard = act == A_GUARD;
            let b = if inside { i64::from(h.b.data[p]) } else { -1 };
            let enclave =
                b >= 0 && s.social.safe_places.0.iter().any(|(k, v)| *k == b && v.gid == i64::from(h.group.data[p]));
            let steady = decide::nerve_eff(r, p) >= 6.0 && h.fear.data[p] < 7.0;
            let cell = field::cell_of_f32(&s.sound, h.x.data[p], h.y.data[p]);
            let dead_about = s.z_cnt3.data[cell] > 0.0;
            let home_watch =
                inside && rifle && steady && dead_about && matches!(act, A_STAY | A_FORTIFY | A_FIGHT | A_GUARD);
            guard || (inside && enclave && rifle && steady) || home_watch
        })
        .collect();
    // a few to a building: the best shots
    cand.sort_by(|&a, &b| h.firearm.data[b].partial_cmp(&h.firearm.data[a]).unwrap());
    let mut count: HashMap<i64, usize> = HashMap::new();
    let mut out = vec![];
    for p in cand {
        let b = if h.mode.data[p] == M_INSIDE { i64::from(h.b.data[p]) } else { -1 };
        let key = if b >= 0 { b } else { -1 - p as i64 };
        let n = count.entry(key).or_default();
        if *n >= per {
            continue;
        }
        *n += 1;
        // flat roofs: up top
        let roof = b >= 0 && !RESIDENTIAL.contains(&s.world.b.r#type.data[b as usize]);
        let eye = if roof {
            f64::from(s.world.b.floors.data[b as usize]) * sight::FLOOR_M + EYE_M
        } else {
            sight::eye_height(r, p)
        };
        out.push((p, b, eye));
    }
    Ok(out)
}

/// `Watch._at_the_dead`
#[allow(clippy::too_many_arguments)]
fn at_the_dead(
    r: &mut Run,
    g: &mut Generator,
    c: &mut Ctx,
    i: usize,
    b: i64,
    eye: f64,
    tree: &KdTree,
    zid: &[usize],
) -> Result<()> {
    let Some(w) = c.a.gun(r.snap.sim.H.gun.data[i]).cloned() else { return Ok(()) };
    let night = emit::is_night(r);
    let (x, y) = (f64::from(r.snap.sim.H.x.data[i]), f64::from(r.snap.sim.H.y.data[i]));
    let far = w.max_m.min(if night { r.cfg.f_opt("watch.night_m", 40.0)? } else { w.max_m });
    let mut idx = tree.query_ball_point([x, y], far);
    if idx.is_empty() {
        return Ok(());
    }
    idx.sort_unstable();
    let zs: Vec<usize> = idx.into_iter().map(|k| zid[k]).filter(|&z| r.snap.sim.Z.alive.data[z]).collect();
    if zs.is_empty() {
        return Ok(());
    }
    let tick = r.snap.sim.tick;
    dict_set(&mut r.snap.sim.watch._last_dead.0, i as i64, tick);
    let engage = r.cfg.f_opt("watch.engage_m", 150.0)?;
    // (z, d, kind, coming), the marked only
    let mut marked: Vec<(usize, f64, i8, bool)> = {
        let zz = &r.snap.sim.Z;
        zs.iter()
            .map(|&z| {
                let d = f64::from((zz.x.data[z] - x as f32).hypot(zz.y.data[z] - y as f32));
                let tb = i64::from(zz.tb.data[z]);
                let coming = (tb == b && b >= 0) || (zz.state.data[z] == Z_PRESS && tb == b);
                (z, d, zz.kind.data[z], coming)
            })
            .filter(|&(_, d, k, coming)| coming || d <= engage || matches!(k, BRUTE | HOWLER))
            .collect()
    };
    if marked.is_empty() {
        return Ok(());
    }
    // the specials, then the ones coming, then the nearest
    marked.sort_by(|a, b| {
        let key = |e: &(usize, f64, i8, bool)| (!matches!(e.2, BRUTE | HOWLER), !e.3);
        key(a).cmp(&key(b)).then(a.1.partial_cmp(&b.1).unwrap())
    });
    let reserve = r.cfg.f_opt("watch.ammo_reserve", 10.0)? as i64;
    let mut budget = (r.cfg.f_opt("watch.shots", 4.0)? as i64).min(i64::from(r.snap.sim.H.ammo.data[i]) - reserve);
    if budget <= 0 {
        return Ok(());
    }
    let fa = f64::from(r.snap.sim.H.firearm.data[i]);
    let tough = r.cfg.f_opt("encounter.zombie_toughness", 1.0)?;
    let light = if night { 0.7 } else { 1.0 };
    let (hm, am) = if c.a.nerves { c.a.steady(r, i) } else { (1.0, 1.0) };
    let limbs = 1.0 - 0.3 * f64::from(arms::limbs_out(r, i).0);
    let log_m = r.cfg.f_opt("watch.log_m", 120.0)?;
    let mut down: Vec<usize> = vec![];
    let mut by: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut fired = 0i64;
    for (z, dz, kind, _) in marked {
        if budget <= 0 {
            break;
        }
        let (zx, zy, crawl) = {
            let zz = &r.snap.sim.Z;
            (f64::from(zz.x.data[z]), f64::from(zz.y.data[z]), zz.crawl.data[z])
        };
        let h1 = if crawl { 0.5 } else { EYE_M };
        if g.random() >= sight::p_clear(r, x, y, eye, zx, zy, h1) {
            continue; // no line on it: a roof, a tree line in the way
        }
        let mut t = Target::new(r, &c.a, z, tough);
        let p_hit = c.a.to_hit(&w, fa, dz, false) * light * limbs * hm;
        let aim = c.a.aim(&w, fa, 1.0, dz, night) * am;
        for _ in 0..2 {
            if budget <= 0 {
                break;
            }
            budget -= 1;
            fired += 1;
            r.snap.sim.H.ammo.data[i] -= 1;
            encounter::fired(r, "watch", 1);
            if g.random() >= p_hit {
                continue;
            }
            let s = arms::strike(r, g, &c.a, &mut t, &w, aim, c.a.pen_at(&w, dz), 1.0)?;
            if s.through {
                by.entry(z).or_default().push(i);
            }
            if s.crip && !r.snap.sim.Z.crawl.data[z] {
                r.snap.sim.Z.crawl.data[z] = true;
            }
            if s.down {
                down.push(z);
                if dz >= log_m {
                    let mut ev = Ev::new("sniped").i("a", i as i64).i("z", z as i64).i("d", rd(dz));
                    if let Some(k) = encounter::kind_name(kind) {
                        ev = ev.s("kind", k);
                    }
                    ev = opt_b(ev, b).s("gun", &w.name).i("x", rd(x)).i("y", rd(y)).f("h", py_round(eye, 1));
                    r.log(ev.i("tx", rd(zx)).i("ty", rd(zy)));
                }
                break;
            }
        }
    }
    if fired == 0 {
        return Ok(());
    }
    encounter::gunshot(r, x, y, b, i as i64)?;
    counter_add(r, "watch_shots", fired);
    c.t.watch_shots += fired as u64;
    if !down.is_empty() {
        arms::put_down(r, &down, &by, 1, b as i32);
        counter_add(r, "sniped", down.len() as i64);
        c.t.sniped += down.len() as u64;
        c.t.put_down += down.len() as u64;
        encounter::credit_kills(r, i, down.len());
        let h = &mut r.snap.sim.H;
        h.firearm.data[i] = (f64::from(h.firearm.data[i]) + 0.002 * down.len() as f64).min(10.0) as f32;
    }
    Ok(())
}

/// `Watch._at_people`
#[allow(clippy::too_many_arguments)]
fn at_people(
    r: &mut Run,
    g: &mut Generator,
    c: &mut Ctx,
    i: usize,
    b: i64,
    eye: f64,
    ptree: &KdTree,
    vis: &[usize],
) -> Result<()> {
    let night = emit::is_night(r);
    let (x, y) = (f64::from(r.snap.sim.H.x.data[i]), f64::from(r.snap.sim.H.y.data[i]));
    let far = if night { r.cfg.f_opt("watch.night_m", 40.0)? } else { r.cfg.f_opt("watch.people_m", 300.0)? };
    let mut idx = ptree.query_ball_point([x, y], far);
    if idx.is_empty() {
        return Ok(());
    }
    idx.sort_unstable();
    let gk = group_idx(r, r.snap.sim.H.group.data[i]);
    let (gid, hard) = match gk {
        Some(k) => {
            let gr = &r.snap.sim.social.groups.0[k].1;
            let l = gr.leader as usize;
            let hard = gr.kind == "enclave"
                && b == gr.base_b
                && r.snap.sim.H.alive.data[l]
                && (f64::from(r.snap.sim.H.violence.data[l]) >= r.cfg.f_opt("watch.hard_violence", 6.5)?
                    || gr.style == "fear");
            (gr.gid, hard)
        }
        None => (-1, false),
    };
    let gate_m = r.cfg.f_opt("watch.gate_m", 250.0)?;
    let tpd = r.snap.sim.ticks_per_day;
    for j in idx.into_iter().map(|k| vis[k]) {
        {
            let h = &r.snap.sim.H;
            if j == i || !h.alive.data[j] || h.mode.data[j] != M_WALK {
                continue;
            }
            if let Some(k) = gk {
                let gr = &r.snap.sim.social.groups.0[k].1;
                if gr.members.contains(&(j as i64)) || i64::from(h.group.data[j]) == gr.gid {
                    continue;
                }
            }
            if h.hh.data[j] == h.hh.data[i] {
                continue;
            }
        }
        if trust_get(r, i, j)? >= 4.0 {
            continue; // someone they know: they'd know them anywhere
        }
        let key = (if gk.is_some() { gid } else { -1 - i as i64 }, j as i64);
        let tick = r.snap.sim.tick;
        let seen = r.snap.sim.watch._seen.0.iter().find(|e| e.0 == key).map_or(-1_000_000_000, |e| e.1);
        if tick - seen < tpd {
            continue;
        }
        let d = {
            let h = &r.snap.sim.H;
            f64::from((h.x.data[j] - x as f32).hypot(h.y.data[j] - y as f32))
        };
        if hard && i64::from(r.snap.sim.H.target_b.data[j]) == b && d <= gate_m {
            seen_set(r, key);
            stranger(r, g, c, i, j, b, eye, d, gk.unwrap())?;
            continue;
        }
        maybe_mistake(r, g, c, i, j, b, eye, d, key)?;
        if !r.snap.sim.H.alive.data[i] {
            break;
        }
    }
    Ok(())
}

fn seen_set(r: &mut Run, key: (i64, i64)) {
    let tick = r.snap.sim.tick;
    let s = &mut r.snap.sim.watch._seen.0;
    match s.iter_mut().find(|e| e.0 == key) {
        Some(e) => e.1 = tick,
        None => s.push((key, tick)),
    }
}

/// Stop person `j` where they stand, to think again.
fn halt(r: &mut Run, j: usize) {
    let h = &mut r.snap.sim.H;
    h.moving.data[j] = false;
    h.target_b.data[j] = -1;
    h.decide_now.data[j] = true;
}

/// `Watch._stranger`: a hard enclave's sentry and someone walking up to the gate: a shot over
/// their head, or not over it.
#[allow(clippy::too_many_arguments)]
fn stranger(
    r: &mut Run,
    g: &mut Generator,
    c: &mut Ctx,
    i: usize,
    j: usize,
    b: i64,
    eye: f64,
    d: f64,
    gk: usize,
) -> Result<()> {
    if r.snap.sim.H.ammo.data[i] <= 0 {
        return Ok(()); // the gun is empty: no warning shot, and no other (review of #24)
    }
    let warn = g.random() < r.cfg.f_opt("watch.warn", 0.65)? + f64::from(r.snap.sim.H.compassion.data[i]) / 30.0;
    let (xi, yi) = (f64::from(r.snap.sim.H.x.data[i]), f64::from(r.snap.sim.H.y.data[i]));
    let (xj, yj) = (f64::from(r.snap.sim.H.x.data[j]), f64::from(r.snap.sim.H.y.data[j]));
    if g.random() >= sight::p_clear(r, xi, yi, eye, xj, yj, EYE_M) {
        return Ok(());
    }
    r.snap.sim.H.ammo.data[i] -= 1;
    encounter::fired(r, "people", 1);
    encounter::gunshot(r, xi, yi, b, i as i64)?;
    let tick = r.snap.sim.tick;
    let tpd = r.snap.sim.ticks_per_day;
    let gid = r.snap.sim.social.groups.0[gk].1.gid;
    if warn {
        shun(r, j, b, tick + 3 * tpd);
        r.snap.sim.H.path.0.retain(|e| e.0 != j as i64);
        halt(r, j);
        let h = &mut r.snap.sim.H;
        h.fear.data[j] = (h.fear.data[j] + 3.0).min(10.0);
        trust_adjust_x(r, j as i64, i as i64, -2.0, "shot at me", true)?;
        counter_add(r, "warned_off", 1);
        c.t.warned_off += 1;
        r.log(Ev::new("warned_off").i("a", i as i64).i("b", j as i64).i("g", gid).i("bld", b).i("d", rd(d)));
        return Ok(());
    }
    let st = exchange(r, g, c, i, j, 3, d)?;
    counter_add(r, "strangers_shot", 1);
    c.t.strangers_shot += 1;
    r.log(
        Ev::new("shot_stranger")
            .i("a", i as i64)
            .i("b", j as i64)
            .i("g", gid)
            .i("bld", b)
            .i("d", rd(d))
            .s("outcome", if st.is_empty() { "missed" } else { st })
            .f("h", py_round(eye, 1))
            .i("x", rd(xi))
            .i("y", rd(yi))
            .i("tx", rd(xj))
            .i("ty", rd(yj)),
    );
    if r.snap.sim.H.alive.data[j] {
        trust_set(r, j, i, 0.0, "shot me")?;
        halt(r, j);
        shun(r, j, b, tick + 30 * tpd);
    }
    let members = r.snap.sim.social.groups.0[gk].1.members.clone();
    for m in members {
        let m = m as usize;
        if m != i && r.snap.sim.H.alive.data[m] && r.snap.sim.H.compassion.data[m] >= 7.0 {
            trust_adjust_x(r, m as i64, i as i64, -1.5, "shot a stranger at the gate", false)?;
        }
    }
    Ok(())
}

/// `Watch._maybe_mistake`: at a distance, in bad light, a limping, bloodied figure walking alone
/// looks like one of them.
#[allow(clippy::too_many_arguments)]
fn maybe_mistake(
    r: &mut Run,
    g: &mut Generator,
    c: &mut Ctx,
    i: usize,
    j: usize,
    b: i64,
    eye: f64,
    d: f64,
    key: (i64, i64),
) -> Result<()> {
    let mut p = r.cfg.f_opt("watch.mistake", 0.004)?;
    // a gun gone dry takes nobody for one of the dead (review of #24)
    if p <= 0.0 || r.snap.sim.H.ammo.data[i] <= 0 {
        return Ok(());
    }
    let night = emit::is_night(r);
    let hour = r.hour();
    let dusk = (19.0..21.0).contains(&hour) || (5.0..7.0).contains(&hour);
    p *= if night {
        3.0
    } else if dusk {
        2.0
    } else {
        (d / 150.0).clamp(0.3, 3.0)
    };
    let legs = arms::limbs_out(r, j).1;
    let h = &r.snap.sim.H;
    p *= if legs > 0 || h.injury.data[j] >= 4.0 { 3.0 } else { 1.0 };
    p *= (f64::from(h.fear.data[i]) / 5.0).max(0.3) * (1.5 - decide::nerve_eff(r, i) / 10.0).max(0.2);
    let s = &r.snap.sim;
    let cell = field::cell_of_f32(&s.sound, h.x.data[i], h.y.data[i]);
    if s.z_cnt3.data[cell] <= 0.0 {
        // nothing about tonight to make them jumpy, and less every day since they last saw one
        let last = dict_get(&s.watch._last_dead.0, i as i64).unwrap_or(s.alert_tick);
        let since = (s.tick - last) as f64 / s.ticks_per_day as f64;
        p *= 0.3 * (-since.max(0.0) / 2.0).exp().max(0.02);
    }
    let mistakes = dict_get(&s.watch._mistakes.0, i as i64).unwrap_or(0);
    p *= 0.25f64.powi(mistakes as i32); // after the first one, they look twice
    if g.random() >= p {
        return Ok(());
    }
    let (xi, yi) = (f64::from(h.x.data[i]), f64::from(h.y.data[i]));
    let (xj, yj) = (f64::from(h.x.data[j]), f64::from(h.y.data[j]));
    if g.random() >= sight::p_clear(r, xi, yi, eye, xj, yj, EYE_M) {
        return Ok(());
    }
    seen_set(r, key);
    let before = r.snap.sim.H.ammo.data[i];
    let st = exchange(r, g, c, i, j, 2, d)?;
    if r.snap.sim.H.ammo.data[i] < before {
        encounter::gunshot(r, xi, yi, b, i as i64)?;
    }
    counter_add(r, "mistaken", 1);
    c.t.mistaken += 1;
    let mut ev = Ev::new("mistaken")
        .i("a", i as i64)
        .i("b", j as i64)
        .i("d", rd(d))
        .s("outcome", if st.is_empty() { "missed" } else { st });
    ev = opt_b(ev, b);
    if night {
        ev = ev.raw("night", "true".into());
    }
    r.log(ev.f("h", py_round(eye, 1)).i("x", rd(xi)).i("y", rd(yi)).i("tx", rd(xj)).i("ty", rd(yj)));
    dict_set(&mut r.snap.sim.watch._mistakes.0, i as i64, mistakes + 1);
    let j_alive = r.snap.sim.H.alive.data[j];
    if j_alive {
        trust_adjust_x(r, j as i64, i as i64, -3.0, "shot me for one of them", false)?;
        let h = &mut r.snap.sim.H;
        h.fear.data[j] = (h.fear.data[j] + 3.0).min(10.0);
        h.decide_now.data[j] = true;
    } else {
        let sh = &mut r.snap.sim.mood.shock.data[i];
        *sh = (*sh + 5.0).min(10.0);
    }
    // their own people hear of it; a death, and whoever leads them takes them off the watch
    if let Some(k) = group_idx(r, r.snap.sim.H.group.data[i]) {
        let (kind, members, leader, gid) = {
            let gr = &r.snap.sim.social.groups.0[k].1;
            (gr.kind.clone(), gr.members.clone(), gr.leader, gr.gid)
        };
        if kind != "raid" {
            let hurt = if j_alive { 0.8 } else { 2.0 };
            for m in members {
                let mu = m as usize;
                if mu != i && r.snap.sim.H.alive.data[mu] && (r.snap.sim.H.compassion.data[mu] >= 6.0 || !j_alive) {
                    trust_adjust_x(r, m, i as i64, -hurt, "shot one of the living", true)?;
                }
            }
            let l = leader as usize;
            if !j_alive && l != i && r.snap.sim.H.alive.data[l] {
                let until = r.snap.sim.tick + 10 * r.snap.sim.ticks_per_day;
                dict_set(&mut r.snap.sim.watch._benched.0, i as i64, until);
                let ev = Ev::new("off_watch").i("a", leader).i("b", i as i64).i("g", gid);
                r.log(opt_b(ev, b).i("victim", j as i64));
            }
        }
    }
    Ok(())
}
