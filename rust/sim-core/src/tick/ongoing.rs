//! The end of stage 4 of `Sim.step`: `Actions.tick_ongoing` (zombiesim/actions.py) and
//! `Sim._rescuers` (zombiesim/sim.py). What people keep doing from tick to tick once a decision
//! started it: shooting from the windows at the dead on the walls and out in the street (and
//! taking a gun or rounds from the house when they run out), fortifying (hit points, hammering),
//! foraging, harvesting; deputies standing at a roadblock keep it closed; a rescuer near a big
//! horde leans on the horn and leads it toward the far side of the county, at walking pace.

use crate::tick::hash::HashMap;

use super::arms::{self, Arms, Target};
use super::blows::{act, Arm, Came, Deed, How};
use super::decide::{A_FIGHT, A_FORAGE, A_FORTIFY, A_GUARD, A_HARVEST, A_RESCUE, A_STAY};
use super::sight::{self, EYE_M};
use super::undead::{counter_add, Z_CONTAINED, Z_INSIDE, Z_PRESS};
use super::{emit, field, Ev, Run};
use crate::error::Result;
use crate::rng::Generator;
use crate::state::generated::SimPostsItemEdgesItemUnion;

const M_INSIDE: i8 = 0;
const M_WALK: i8 = 1;
const M_VEHICLE: i8 = 2;
const B_HOUSE: i8 = 0;
const V_MOVING: i8 = 1;

/// What the stage did, for its report.
#[derive(Default)]
pub(crate) struct Tally {
    volleys: u64,
    rounds: u64,
    put_down: u64,
    crippled: u64,
    no_clear_shot: u64,
    rearmed: u64,
    out_of_ammo: u64,
    fortified: u64,
    fortify_done: u64,
    foraged: u64,
    forage_done: u64,
    harvested: u64,
    harvest_done: u64,
    roadblocks_staffed: u64,
    decoys: u64,
    decoy_no_route: u64,
    decoys_ended: u64,
}

impl Tally {
    pub fn changes(&self) -> Vec<String> {
        let mut out = vec![];
        let mut put = |k: &str, v: u64| {
            if v > 0 {
                out.push(format!("ongoing.{k}: {v}"));
            }
        };
        put("volleys", self.volleys);
        put("rounds", self.rounds);
        put("put_down", self.put_down);
        put("crippled", self.crippled);
        put("no_clear_shot", self.no_clear_shot);
        put("rearmed", self.rearmed);
        put("out_of_ammo", self.out_of_ammo);
        put("fortified", self.fortified);
        put("fortify_done", self.fortify_done);
        put("foraged", self.foraged);
        put("forage_done", self.forage_done);
        put("harvested", self.harvested);
        put("harvest_done", self.harvest_done);
        put("roadblocks_staffed", self.roadblocks_staffed);
        put("decoys", self.decoys);
        put("decoy_no_route", self.decoy_no_route);
        put("decoys_ended", self.decoys_ended);
        out
    }
}

/// Stage scratch: the weapon table and the street index (built on first use).
struct Ix {
    arms: Option<Arms>,
    zi: Option<Vec<(usize, usize)>>,
}

pub(super) fn ongoing_stage(r: &mut Run, g: &mut Generator) -> Result<Tally> {
    let mut t = Tally::default();
    let mut ix = Ix { arms: None, zi: None };
    tick_ongoing(r, g, &mut ix, &mut t)?;
    rescuers(r, &mut t)?;
    Ok(t)
}

// ------------------------------------------------------------------ Actions.tick_ongoing

fn tick_ongoing(r: &mut Run, g: &mut Generator, ix: &mut Ix, t: &mut Tally) -> Result<()> {
    let busy: Vec<usize> = {
        let h = &r.snap.sim.H;
        (0..h.n as usize)
            .filter(|&i| {
                h.alive.data[i]
                    && h.mode.data[i] == M_INSIDE
                    && [A_FIGHT, A_FORTIFY, A_FORAGE, A_HARVEST, A_GUARD].contains(&h.action.data[i])
            })
            .collect()
    };
    let night = emit::is_night(r);
    for i in busy {
        let a = r.snap.sim.H.action.data[i];
        let b = r.snap.sim.H.b.data[i] as usize;
        let tick = r.snap.sim.tick;
        let until = i64::from(r.snap.sim.actions.until.data[i]);
        match a {
            A_FIGHT => shoot_from_building(r, g, ix, i, b, t)?,
            A_FORTIFY => {
                let hp_max = r.snap.sim.world.b.hp.data[b] * 2.5;
                if r.snap.sim.b_hp.data[b] < hp_max && tick < until {
                    let h = &r.snap.sim.H;
                    let add = 1.2 + 0.25 * f64::from(h.mechanic.data[i]) + 0.1 * f64::from(h.fitness.data[i]);
                    let hp = &mut r.snap.sim.b_hp.data[b];
                    *hp = hp_max.min((f64::from(*hp) + add) as f32);
                    let (rr, loud) = r.cfg.pair("sound.hammering")?;
                    let kind = emit::snd(r, "hammering");
                    let (x, y) = (f64::from(r.snap.sim.world.b.x.data[b]), f64::from(r.snap.sim.world.b.y.data[b]));
                    field::emit(&mut r.snap.sim.sound, x, y, rr, loud, kind, b as i64);
                    if tick % 6 == 0 {
                        r.snap.sim.noises.push((tick, x, y, kind, i as i64, b as i64));
                    }
                    r.snap.sim.b_noise_tick.data[b] = tick as i32;
                    t.fortified += 1;
                } else {
                    r.snap.sim.H.action.data[i] = A_STAY;
                    t.fortify_done += 1;
                }
            }
            A_FORAGE => {
                if tick < until && !night {
                    let h = &r.snap.sim.H;
                    let mut y = 0.010 * (f64::from(h.survival.data[i]) + f64::from(h.farming.data[i])) / 2.0;
                    let wb = &r.snap.sim.world.b;
                    if wb.r#type.data[b] == B_HOUSE && !(wb.lakeside.data[b] || wb.island.data[b]) {
                        // a garden, hens, a deer stand: less than a farm
                        y *= r.cfg.f_opt("humans.forage_house", 0.0)?;
                    }
                    let food = &mut r.snap.sim.world.b.food.data[b];
                    *food = (f64::from(*food) + y) as f32;
                    r.snap.sim.forage_total += y;
                    t.foraged += 1;
                } else if tick >= until {
                    let h = &mut r.snap.sim.H;
                    h.action.data[i] = A_STAY;
                    h.farming.data[i] = (f64::from(h.farming.data[i]) + 0.03).min(10.0) as f32;
                    t.forage_done += 1;
                }
            }
            A_HARVEST => {
                let crop = f64::from(r.snap.sim.world.b.crop.data[b]);
                if tick < until && crop > 0.0 {
                    let take = crop.min(crop / (until - tick).max(1) as f64 + 1.0);
                    let wb = &mut r.snap.sim.world.b;
                    wb.crop.data[b] = (crop - take) as f32;
                    wb.food.data[b] = (f64::from(wb.food.data[b]) + take) as f32;
                    let (rr, loud) = r.cfg.pair("sound.combine")?;
                    let kind = emit::snd(r, "combine");
                    let wb = &r.snap.sim.world.b;
                    let (x, y) = (wb.x.data[b] + 150.0, wb.y.data[b] + 100.0);
                    field::emit(&mut r.snap.sim.sound, f64::from(x), f64::from(y), rr, loud, kind, b as i64);
                    r.snap.sim.b_noise_tick.data[b] = tick as i32;
                    t.harvested += 1;
                } else {
                    r.snap.sim.H.action.data[i] = A_STAY;
                    let food = crate::init::py::py_round(f64::from(r.snap.sim.world.b.food.data[b]), 0) as i64;
                    r.log(Ev::new("harvest_end").i("a", i as i64).i("bld", b as i64).i("food", food));
                    t.harvest_done += 1;
                }
            }
            _ => {} // a guard indoors: nothing to keep doing
        }
    }
    update_roadblocks(r, t);
    Ok(())
}

/// `Sim.update_roadblocks`: a post is closed while deputies stand within 80 m of it (outdoors,
/// on foot, not going anywhere), unless the posts were overrun.
fn update_roadblocks(r: &mut Run, t: &mut Tally) {
    let s = &mut r.snap.sim;
    if s.posts.is_empty() {
        return;
    }
    let h = &s.H;
    let guards: Vec<usize> = (0..h.n as usize)
        .filter(|&i| h.alive.data[i] && h.action.data[i] == A_GUARD && h.mode.data[i] == M_WALK && !h.moving.data[i])
        .collect();
    for p in s.posts.iter_mut() {
        let (px, py) = (p.x as f32, p.y as f32);
        p.staff = guards.iter().filter(|&&g| (h.x.data[g] - px).hypot(h.y.data[g] - py) < 80.0).count() as i64;
    }
    for p in &s.posts {
        let on = p.staff > 0 && !s.posts_overrun;
        if on {
            t.roadblocks_staffed += 1;
        }
        for e in &p.edges {
            let (SimPostsItemEdgesItemUnion::V0(e) | SimPostsItemEdgesItemUnion::V1(e)) = *e;
            s.traffic.roadblock.data[e as usize] = on;
        }
    }
}

/// `Sim.b_ammo_take`: a gun from the house if they have none, and its rounds (up to 300).
/// True when they now have a gun and rounds for it.
fn b_ammo_take(r: &mut Run, g: &mut Generator, b: usize, i: usize) -> bool {
    let s = &mut r.snap.sim;
    if s.H.gun.data[i] == 0 && s.world.b.guns.data[b] > 0 {
        s.world.b.guns.data[b] -= 1;
        s.H.gun.data[i] = super::decide::pick_gun(s.world.b.r#type.data[b], g);
    }
    if s.world.b.ammo.data[b] > 0.0 && s.H.gun.data[i] > 0 {
        let take = f64::from(s.world.b.ammo.data[b]).min(300.0);
        s.world.b.ammo.data[b] = (f64::from(s.world.b.ammo.data[b]) - take) as f32;
        s.H.ammo.data[i] += take as i32;
    }
    s.H.gun.data[i] > 0 && s.H.ammo.data[i] > 0
}

/// `Actions._street_dead`: the dead out in the open within `reach` of building `b` (the 3x3
/// sound cells around it), not at its walls: (z, metres), nearest first.
fn street_dead(r: &Run, ix: &mut Ix, b: usize, reach: f64) -> Vec<(usize, f64)> {
    let f = &r.snap.sim.sound;
    let z = &r.snap.sim.Z;
    // `combat.ZombieIndex`: the outdoor dead by sound cell, once a stage
    let zi = ix.zi.get_or_insert_with(|| {
        let mut v: Vec<(usize, usize)> = (0..z.n as usize)
            .filter(|&k| z.alive.data[k] && z.b.data[k] < 0 && z.state.data[k] != Z_CONTAINED)
            .map(|k| (field::cell_of_f32(f, z.x.data[k], z.y.data[k]), k))
            .collect();
        v.sort(); // by cell, then id (a stable sort of ids in order)
        v
    });
    let (bx, by) = (r.snap.sim.world.b.x.data[b], r.snap.sim.world.b.y.data[b]);
    let cell = f.cell as f64;
    let (cx, cy) = ((f64::from(bx) / cell) as i64, (f64::from(by) / cell) as i64);
    let mut near = vec![];
    for dy in -1..=1 {
        let yy = cy + dy;
        if yy < 0 || yy >= f.ny {
            continue;
        }
        let lo_c = (yy * f.nx + (cx - 1).max(0)) as usize;
        let hi_c = (yy * f.nx + (cx + 1).min(f.nx - 1)) as usize;
        let lo = zi.partition_point(|x| x.0 < lo_c);
        let hi = zi.partition_point(|x| x.0 <= hi_c);
        near.extend(zi[lo..hi.max(lo)].iter().map(|x| x.1));
    }
    let mut out: Vec<(usize, f32)> = near
        .into_iter()
        .filter(|&k| z.alive.data[k] && !(z.state.data[k] == Z_PRESS && z.tb.data[k] == b as i32))
        .map(|k| (k, (z.x.data[k] - bx).hypot(z.y.data[k] - by)))
        .filter(|&(_, d)| f64::from(d) <= reach)
        .collect();
    out.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
    out.into_iter().map(|(k, d)| (k, f64::from(d))).collect()
}

/// `Actions._shoot_from_building`: from a window, braced: rounds of fire at the dead on the
/// walls (as good as point blank), then at those out in the street (`window.street_m`), where
/// the range, the light and a clear line all count.
fn shoot_from_building(r: &mut Run, g: &mut Generator, ix: &mut Ix, i: usize, b: usize, t: &mut Tally) -> Result<()> {
    // with one of the undead on their floor nobody is at the window: that fight comes first, with or without a gun
    let (z, floor) = (&r.snap.sim.Z, r.snap.sim.H.floor.data[i]);
    let in_here = |k: usize| z.b.data[k] == b as i32 && z.floor.data[k] == floor && z.state.data[k] == Z_INSIDE;
    if (0..z.n as usize).any(|k| z.alive.data[k] && in_here(k)) {
        return Ok(());
    }
    if r.snap.sim.H.ammo.data[i] <= 0 || r.snap.sim.H.gun.data[i] == 0 {
        if b_ammo_take(r, g, b, i) {
            t.rearmed += 1;
            return Ok(());
        }
        let h = &mut r.snap.sim.H;
        h.action.data[i] = A_STAY;
        h.decide_now.data[i] = true;
        t.out_of_ammo += 1;
        return Ok(());
    }
    if r.snap.sim.b_pressure.data[b] <= 0 {
        return Ok(());
    }
    let tick = r.snap.sim.tick;
    let every = r.cfg.f_opt("window.every_ticks", 1.0)? as i64;
    if every > 1 && tick - i64::from(r.snap.sim.actions.window_tick.data[i]) < every {
        return Ok(()); // still reloading, or waiting for a clear shot
    }
    // `Sim.pressing_at`
    let mut order: Vec<usize> = {
        let z = &r.snap.sim.Z;
        (0..z.n as usize)
            .filter(|&k| z.alive.data[k] && z.state.data[k] == Z_PRESS && z.tb.data[k] == b as i32)
            .collect()
    };
    if order.is_empty() {
        return Ok(());
    }
    let per_floor = r.cfg.f_opt("window.per_floor", 0.0)? as i64;
    if per_floor > 0 {
        // only so many windows to shoot from
        let wc = &mut r.snap.sim.actions._win_count.0;
        let k = wc.iter().position(|(x, _)| *x == b as i64);
        let (t0, nb) = k.map_or((-1, 0), |k| wc[k].1);
        let nb = if t0 == tick { nb } else { 0 };
        if nb >= per_floor * i64::from(r.snap.sim.world.b.floors.data[b]).max(1) {
            return Ok(());
        }
        match k {
            Some(k) => wc[k].1 = (tick, nb + 1),
            None => wc.push((b as i64, (tick, nb + 1))),
        }
    }
    if ix.arms.is_none() {
        ix.arms = Some(Arms::new(&r.cfg)?);
    }
    let a = ix.arms.take().unwrap();
    let res = volley(r, g, ix, &a, i, b, &mut order, t);
    ix.arms = Some(a);
    res
}

#[allow(clippy::too_many_arguments)]
fn volley(
    r: &mut Run,
    g: &mut Generator,
    ix: &mut Ix,
    a: &Arms,
    i: usize,
    b: usize,
    order: &mut Vec<usize>,
    t: &mut Tally,
) -> Result<()> {
    let Some(w) = a.gun(r.snap.sim.H.gun.data[i]).cloned() else { return Ok(()) };
    let tick = r.snap.sim.tick;
    r.snap.sim.actions.window_tick.data[i] = tick as i32;
    let fa = f64::from(r.snap.sim.H.firearm.data[i]);
    let tough = r.cfg.f_opt("encounter.zombie_toughness", 1.0)?;
    let rounds = r.cfg.f_opt("window.rounds", 2.0)? as i64;
    let per = if w.per_skill > 0.0 { (fa / w.per_skill).floor() as i64 } else { 0 };
    let shots =
        i64::from(r.snap.sim.H.ammo.data[i]).min((w.shots + per) * rounds).min(if w.mag > 0 { w.mag } else { 999 });
    let is_night = emit::is_night(r);
    let night = if is_night { 0.6 } else { 1.0 };
    let limbs = 1.0 - 0.3 * f64::from(arms::limbs_out(r, i).0);
    let (hm, am) = if a.nerves { a.steady(r, i) } else { (1.0, 1.0) };
    let p_wall = a.to_hit(&w, fa, 10.0, false) * night * limbs * hm;
    let aim_wall = a.aim(&w, fa, 1.0, 10.0, is_night) * am;
    g.shuffle(order);
    let mut dist: HashMap<usize, f64> = HashMap::default();
    let street_m = r.cfg.f_opt("window.street_m", 0.0)?;
    if street_m > 0.0 {
        let reach = street_m.min(if is_night { r.cfg.f_opt("window.night_m", 40.0)? } else { street_m }).min(w.max_m);
        for (z, d) in street_dead(r, ix, b, reach) {
            dist.insert(z, d);
            order.push(z);
        }
    }
    let (x, y) = (f64::from(r.snap.sim.H.x.data[i]), f64::from(r.snap.sim.H.y.data[i]));
    let mut eye: Option<f64> = None;
    let mut tg: HashMap<usize, Target> = HashMap::default();
    let mut by: HashMap<usize, Vec<usize>> = HashMap::default();
    let mut dead: Vec<usize> = vec![];
    let (page, arm) = (r.clash(How::Window, b as i32, &[i], order), Arm::of(&w.name));
    let (mut k, mut left) = (0usize, shots);
    while left > 0 {
        while k < order.len() && dead.contains(&order[k]) {
            k += 1;
        }
        if k >= order.len() {
            break;
        }
        let z = order[k];
        let d = dist.get(&z).copied();
        if let Some(_d) = d {
            if !tg.contains_key(&z) {
                // out on the street: is there a line on it from this window?
                let e = *eye.get_or_insert_with(|| sight::eye_height(r, i));
                let zz = &r.snap.sim.Z;
                let h1 = if zz.crawl.data[z] { 0.5 } else { EYE_M };
                let (zx, zy) = (f64::from(zz.x.data[z]), f64::from(zz.y.data[z]));
                let p = sight::p_clear(r, x, y, e, zx, zy, h1);
                if g.random() >= p {
                    t.no_clear_shot += 1;
                    k += 1;
                    continue;
                }
            }
        }
        left -= 1;
        r.snap.sim.H.ammo.data[i] -= 1;
        counter_add(r, "rounds_fired", 1);
        counter_add(r, "rounds_window", 1);
        t.rounds += 1;
        let (p_hit, aim, pen) = match d {
            None => (p_wall, aim_wall, w.pen),
            Some(d) => {
                (a.to_hit(&w, fa, d, false) * night * limbs * hm, a.aim(&w, fa, 1.0, d, is_night) * am, a.pen_at(&w, d))
            }
        };
        if g.random() >= p_hit {
            r.blow(page, act(0, Deed::Shot, Came::Nothing, arm, i, z));
            continue;
        }
        let mut target = match tg.remove(&z) {
            Some(x) => x,
            None => Target::new(r, a, z, tough),
        };
        let s = arms::strike(r, g, a, &mut target, &w, aim, pen, 1.0)?;
        r.blow(page, act(0, Deed::Shot, s.came(), arm, i, z));
        tg.insert(z, target);
        if s.through {
            by.entry(z).or_default().push(i);
        }
        if s.crip && !r.snap.sim.Z.crawl.data[z] {
            r.snap.sim.Z.crawl.data[z] = true;
            t.crippled += 1;
        }
        if s.down {
            dead.push(z);
        }
    }
    gunshot(r, x, y, b, i)?;
    t.volleys += 1;
    let kills = dead.len();
    if kills > 0 {
        arms::put_down(r, &dead, &by, 1, b as i32);
        let h = &mut r.snap.sim.H;
        h.kills.data[i] += kills as i32;
        h.recent_kills.data[i] += kills as f32;
        let bld = h.b.data[i];
        let mut ev = Ev::new("kill").i("a", i as i64).i("n", kills as i64);
        if bld >= 0 {
            ev = ev.i("bld", i64::from(bld));
        }
        r.log(ev);
        let h = &mut r.snap.sim.H;
        h.firearm.data[i] = (f64::from(h.firearm.data[i]) + 0.002 * kills as f64).min(10.0) as f32;
        t.put_down += kills as u64;
    }
    Ok(())
}

/// `Sim.gunshot`
fn gunshot(r: &mut Run, x: f64, y: f64, b: usize, who: usize) -> Result<()> {
    let (rr, loud) = r.cfg.pair("sound.gunshot")?;
    let kind = emit::snd(r, "gunshot");
    field::emit(&mut r.snap.sim.sound, x, y, rr, loud, kind, b as i64);
    counter_add(r, "shots", 1);
    let tick = r.snap.sim.tick;
    r.snap.sim.noises.push((tick, x, y, kind, who as i64, b as i64));
    r.snap.sim.b_noise_tick.data[b] = tick as i32;
    Ok(())
}

// ------------------------------------------------------------------ Sim._rescuers

/// `Sim._rescuers`: someone who answered a call drives at a horde with the horn down and leads
/// it away, toward the major crossing farthest from the place they came to help; a decoy crawls
/// at walking pace so the dead keep up, until it stops or runs dry. (A car leaning on the horn
/// is a decoy: `V.horn` is the set Python keeps as `sim.decoys`.)
fn rescuers(r: &mut Run, t: &mut Tally) -> Result<()> {
    let res: Vec<usize> = {
        let h = &r.snap.sim.H;
        (0..h.n as usize)
            .filter(|&i| h.alive.data[i] && h.action.data[i] == A_RESCUE && h.mode.data[i] == M_VEHICLE)
            .collect()
    };
    for i in res {
        let (v, tb) = (r.snap.sim.H.veh.data[i], r.snap.sim.H.target_b.data[i]);
        if v < 0 || tb < 0 || r.snap.sim.V.horn.data[v as usize] {
            continue;
        }
        let (v, tb) = (v as usize, tb as usize);
        let s = &r.snap.sim;
        let (bx, by) = (s.world.b.x.data[tb], s.world.b.y.data[tb]);
        let d = (bx - s.V.x.data[v]).hypot(by - s.V.y.data[v]);
        let c = field::cell_of_f32(&s.sound, s.V.x.data[v], s.V.y.data[v]);
        if !(d < 3500.0 && super::z_far(s).data[c] > 30.0) {
            continue;
        }
        // the far end of the county from the target (the first of the farthest)
        let w = &s.world;
        let mut best: Option<(usize, f32)> = None;
        for (k, e) in w.exits.iter().enumerate() {
            if e.minor == Some(true) {
                continue;
            }
            let n = e.node as usize;
            let dd = (w.node_x.data[n] - bx).hypot(w.node_y.data[n] - by);
            if best.is_none_or(|(_, bd)| dd > bd) {
                best = Some((k, dd));
            }
        }
        let Some((ex, _)) = best else { continue };
        // with a road to lead them down (Python leaned on the horn with no way there too, the
        // car kept on toward the horde)
        if !super::traffic::reroute(r, v, -1, ex as i32)? {
            t.decoy_no_route += 1;
            continue;
        }
        r.snap.sim.V.horn.data[v] = true;
        let name = r.snap.sim.world.exits[ex].name.clone();
        r.log(
            Ev::new("decoy")
                .i("a", i as i64)
                .i("v", v as i64)
                .i("bld", tb as i64)
                .s("exit", &name)
                .s("note", "leans on the horn and leads them away"),
        );
        t.decoys += 1;
    }
    // decoys crawl at walking pace so the dead keep up
    let vv = &mut r.snap.sim.V;
    for v in 0..vv.n as usize {
        if !vv.horn.data[v] {
            continue;
        }
        if vv.state.data[v] != V_MOVING || vv.fuel.data[v] <= 0.0 {
            vv.horn.data[v] = false;
            t.decoys_ended += 1;
            continue;
        }
        vv.speed.data[v] = vv.speed.data[v].min(1.5);
    }
    Ok(())
}
