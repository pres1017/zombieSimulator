//! Strain, the small social life of people shut in together, and what happens when someone
//! breaks (`mood.py`).
//!
//! Everyone old enough who knows of the outbreak carries a strain, 0-10. It drifts toward what
//! hunger, thirst, wounds, fear and a bite they know of make it, steadied by nerve and by company,
//! and pushed up by shocks (a death, a breach) that fade over days. Every few hours people under
//! one roof talk: small talk, a long talk, kind words, a slight, courting. Past a breaking point
//! someone can snap. Only the notable moments are logged.
//!
//! Two things differ from Python on purpose. Nobody who breaks leaves children with no one grown
//! to mind them. And a couple split between groups comes back together only when the two can reach
//! each other (the same place, within sight, a phone or a radio): neither knows by magic where the
//! other has gone.

use crate::tick::hash::HashMap;
use std::collections::BTreeMap;

use super::decide::{self, ftf, World, A_GO_RURAL, A_STAY};
use super::encounter::{self, Ctx, M_INSIDE};
use super::rule::grp;
use super::social::{f1, trust_now, world, Tally};
use super::undead::trust_adjust_x;
use super::{emit, gunfight, outcome, perceive, recovery, Ev, Run};
use crate::error::Result;
use crate::init::py::py_round;
use crate::rng::Generator;
use crate::state::codec::Dict;

const M_ESCAPED: i8 = 3;
/// how likely a blow in a brawl lands on each part (`body.PARTS`)
const BLOWS: [f64; 6] = [0.35, 0.25, 0.1, 0.1, 0.1, 0.1];

fn c(r: &Run, key: &str, dflt: f64) -> Result<f64> {
    r.cfg.f_opt(&format!("mood.{key}"), dflt)
}

pub(crate) fn on(r: &Run) -> Result<bool> {
    r.cfg.b_opt("mood.enabled", true)
}

/// `Mood._able`: old enough and aware enough to be strained, and still in the county.
fn able(r: &Run, i: usize) -> bool {
    let h = &r.snap.sim.H;
    h.alive.data[i] && h.aware.data[i] && !h.dependent.data[i] && h.age.data[i] >= 12 && h.mode.data[i] != M_ESCAPED
}

fn indoors(r: &Run, i: usize) -> bool {
    r.snap.sim.H.mode.data[i] == M_INSIDE && r.snap.sim.H.b.data[i] >= 0
}

fn ease(r: &mut Run, i: usize, by: f64) {
    let s = &mut r.snap.sim.mood.strain.data[i];
    *s = (ftf(*s) - by).clamp(0.0, 10.0) as f32;
}

/// Where strain breaks someone: higher the more nerve they have.
fn breaking_point(r: &Run, i: usize) -> Result<f64> {
    Ok(c(r, "break_at", 7.5)? + 0.2 * f1(&r.snap.sim.H.nerve, i))
}

/// Children (and others who can't look after themselves) of `p`'s household or group at `b`, if
/// nobody else grown of theirs is there to mind them; and the children `p` is looking after for
/// others, if nobody else there would.
pub(crate) fn left_unminded(r: &Run, people: &[usize], p: usize) -> Vec<usize> {
    let s = &r.snap.sim;
    let h = &s.H;
    let ours = |q: usize| h.hh.data[q] == h.hh.data[p] || (h.group.data[p] >= 0 && h.group.data[q] == h.group.data[p]);
    let minder = |q: usize| {
        !h.dependent.data[q] && h.age.data[q] >= 18 && h.mobile.data[q] && !s.actions.isolated.data[q] && ours(q)
    };
    let mut left = super::routine::in_care_of(r, people, p);
    if !people.iter().any(|&q| q != p && minder(q)) {
        let young = |q: usize| h.dependent.data[q] || h.age.data[q] < 13;
        left.extend(people.iter().filter(|&&q| q != p && ours(q) && young(q) && !s.actions.isolated.data[q]));
        left.sort_unstable();
        left.dedup();
    }
    left
}

// ------------------------------------------------------------------ every hour: strain

/// `Mood.hourly`
pub(crate) fn hourly(r: &mut Run, w: &mut Option<World>, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let ids: Vec<usize> = (0..r.snap.sim.H.n as usize).filter(|&i| able(r, i)).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let mut kin: HashMap<(i32, i32), u32> = HashMap::default();
    for &i in ids.iter().filter(|&&i| indoors(r, i)) {
        *kin.entry((r.snap.sim.H.hh.data[i], r.snap.sim.H.b.data[i])).or_default() += 1;
    }
    let (family, partner) = (c(r, "family_calm", 0.8)?, c(r, "partner_calm", 1.0)?);
    let rate = c(r, "drift_per_hour", 0.12)?;
    let fade = 0.5f64.powf(1.0 / (24.0 * c(r, "shock_halflife_days", 3.0)?));
    let gap = (c(r, "break_gap_days", 3.0)? * r.snap.sim.ticks_per_day as f64) as i64;
    let (break_at, tick) = (c(r, "break_at", 7.5)?, r.snap.sim.tick);
    let mut near = vec![];
    for &i in &ids {
        let s = &r.snap.sim;
        let h = &s.H;
        let bitten = h.infected.data[i] && h.knows_bitten.data[i];
        let mut v = 1.0
            + (f1(&h.hunger, i) * 0.8).min(3.0)
            + (f1(&h.thirst, i) * 1.5).min(3.0)
            + f1(&h.injury, i) * 0.3
            + f1(&h.fear, i) * 0.25
            + if bitten { 3.0 } else { 0.0 };
        if indoors(r, i) && kin[&(h.hh.data[i], h.b.data[i])] >= 2 {
            v -= family;
        }
        let q = s.mood.partner.data[i];
        if q >= 0 && h.b.data[i] >= 0 && h.b.data[i] == h.b.data[q as usize] && h.alive.data[q as usize] {
            v -= partner;
        }
        let nerve = f1(&h.nerve, i);
        let target = (v * (1.25 - nerve / 20.0) + f1(&s.mood.shock, i)).clamp(0.0, 10.0);
        let m = &mut r.snap.sim.mood;
        let strain = ftf(m.strain.data[i]) + (target - ftf(m.strain.data[i])) * rate;
        m.strain.data[i] = strain as f32;
        m.shock.data[i] = (ftf(m.shock.data[i]) * fade) as f32;
        let over = strain - (break_at + 0.2 * nerve);
        if over >= 0.0 && tick - i64::from(m.broke.data[i]) > gap && !r.snap.sim.H.asleep.data[i] {
            near.push((i, over));
        }
    }
    let p = c(r, "break_prob_per_hour", 0.03)?;
    // (someone with their back to a door has no time for it)
    let holding: Vec<i64> = r.snap.sim.door_holders.0.iter().map(|x| x.1 .0).collect();
    let snapped: Vec<usize> = near.into_iter().filter(|x| g.random() < p * (1.0 + x.1)).map(|x| x.0).collect();
    for i in snapped {
        if able(r, i) && !holding.contains(&(i as i64)) {
            break_down(r, w, g, i, t)?;
        }
    }
    Ok(())
}

/// `Mood._break`: one of five ways.
fn break_down(r: &mut Run, w: &mut Option<World>, g: &mut Generator, i: usize, t: &mut Tally) -> Result<()> {
    let ii = i as i64;
    let b = if indoors(r, i) { i64::from(r.snap.sim.H.b.data[i]) } else { -1 };
    let here: Vec<usize> =
        if b >= 0 { emit::people_in(r, b).into_iter().map(|q| q as usize).collect() } else { vec![] };
    let s = &r.snap.sim;
    let h = &s.H;
    let locked_in = s.actions.isolated.data[i];
    // the grown people in the room (nobody's breakdown is taken out on a child here)
    let others: Vec<usize> = here
        .iter()
        .copied()
        .filter(|&q| q != i && h.age.data[q] >= 14 && !h.dependent.data[q] && !s.actions.isolated.data[q])
        .collect();
    let free = b >= 0 && !locked_in && !s.intents.of.0.iter().any(|x| x.0 == ii);
    let food = if b >= 0 { f1(&s.world.b.food, b as usize) } else { 0.0 };
    let ways = [
        ("scream", 1.0 + (5.0 - f1(&h.nerve, i)) * 0.3),
        (
            "walk_off",
            if free && h.mobile.data[i] && left_unminded(r, &here, i).is_empty() {
                0.6 + f1(&h.independence, i) / 10.0
            } else {
                0.0
            },
        ),
        ("shut_down", 1.0),
        ("binge", if food >= 3.0 && !locked_in && f1(&h.hunger, i) > 0.5 { 0.7 } else { 0.0 }),
        (
            "lash_out",
            if !others.is_empty() && !locked_in && h.age.data[i] >= 14 {
                (f1(&h.violence, i) - 4.0).max(0.0) * 0.5
            } else {
                0.0
            },
        ),
    ];
    let sum: f64 = ways.iter().map(|x| x.1.max(0.0)).sum();
    let how = ways[g.choice_p(&ways.map(|x| x.1.max(0.0) / sum))?].0;
    let tick = r.snap.sim.tick;
    let (x, y) = (f1(&h.x, i), f1(&h.y, i));
    let after = c(r, "after_break", 5.0)?;
    let m = &mut r.snap.sim.mood;
    m.broke.data[i] = tick as i32;
    m.strain.data[i] = m.strain.data[i].min(after as f32);
    m.shock.data[i] *= 0.5;
    t.breakdowns += 1;
    let mut ev = Ev::new("breakdown").i("a", ii).s("how", how);
    if b >= 0 {
        ev = ev.i("bld", b);
    }
    ev = ev.i("x", x.round() as i64).i("y", y.round() as i64);
    match how {
        "scream" => {
            encounter::scream(r, x, y, b, ii)?;
            for &o in others.iter().take(12) {
                trust_adjust_x(r, o as i64, ii, -0.3, "screamed with the undead outside", true)?;
            }
        }
        "walk_off" => {
            let w = world(r, w)?;
            decide::leave_group(r, w, i, true, "")?;
            let shut = tick + r.snap.sim.ticks_per_day;
            w.shut(r, ii, b, shut);
            let to = decide::rural_target(r, w, g, i)?;
            r.snap.sim.H.asleep.data[i] = false;
            if to >= 0 && i64::from(to) != b {
                decide::start(r, w, g, i, A_GO_RURAL, to, &mut decide::Tally::default())?;
                ev = ev.i("to", i64::from(to));
            }
            r.snap.sim.H.decide_now.data[i] = to < 0;
        }
        "shut_down" => {
            let hours = g.uniform(12.0, 24.0)?;
            let until = (tick + (hours * 60.0 / r.snap.sim.dt_min) as i64) as i32;
            r.snap.sim.mood.shut_until.data[i] = until;
            let h = &mut r.snap.sim.H;
            // (out on the road they sit down where they are)
            if !locked_in && h.mode.data[i] == M_INSIDE {
                h.action.data[i] = A_STAY;
            }
            h.decide_now.data[i] = false;
            h.next_decide.data[i] = until;
            ev = ev.i("hours", hours.round() as i64);
        }
        "binge" => {
            let ate = food.min(c(r, "binge_days", 3.0)?);
            let s = &mut r.snap.sim;
            s.world.b.food.data[b as usize] = (food - ate) as f32;
            s.H.hunger.data[i] = 0.0;
            ev = ev.f("food", py_round(ate, 1));
            for &o in others.iter().take(20) {
                if r.snap.sim.H.hh.data[o] != r.snap.sim.H.hh.data[i] {
                    trust_adjust_x(r, o as i64, ii, -0.4, "ate the stores", true)?;
                }
            }
        }
        _ => {
            // whoever they trust least
            let mut least: Option<(usize, f64)> = None;
            for &o in &others {
                let v = trust_now(r, i, o)? + 0.1 * g.random();
                if least.is_none_or(|x| v < x.1) {
                    least = Some((o, v));
                }
            }
            let j = least.unwrap().0;
            r.log(ev.i("b", j as i64));
            return brawl(r, w, g, i, j, b, &others, "lashed out", t);
        }
    }
    r.log(ev);
    Ok(())
}

// ------------------------------------------------------------------ every few hours: talk

/// `Mood.talk`: people under one roof talk, help, needle each other, fight, fall for each other.
pub(crate) fn talk(r: &mut Run, w: &mut Option<World>, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    let mut by_b: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    for i in 0..r.snap.sim.H.n as usize {
        let s = &r.snap.sim;
        if able(r, i) && indoors(r, i) && !s.H.asleep.data[i] && i64::from(s.mood.shut_until.data[i]) <= tick {
            by_b.entry(s.H.b.data[i]).or_default().push(i);
        }
    }
    let p = c(r, "talk_prob", 0.15)?;
    let mut pairs = vec![];
    for ppl in by_b.values().filter(|x| x.len() > 1) {
        for (k, &i) in ppl.iter().enumerate() {
            if g.random() < p * f1(&r.snap.sim.H.sociability, i) / 5.0 {
                let j = g.integers(0, ppl.len() as i64 - 1)? as usize;
                pairs.push((i, ppl[j + usize::from(j >= k)]));
            }
        }
    }
    // (over the cap, whoever is dropped is no particular part of the county)
    let cap = c(r, "max_talks", 4000.0)? as usize;
    if pairs.len() > cap {
        g.shuffle(&mut pairs);
        pairs.truncate(cap);
    }
    for (i, j) in pairs {
        let h = &r.snap.sim.H;
        // (an earlier talk may have ended in blows)
        if h.alive.data[i] && h.alive.data[j] && indoors(r, i) && h.b.data[i] == h.b.data[j] {
            let b = i64::from(h.b.data[i]);
            conversation(r, w, g, i, j, b, t)?;
        }
    }
    Ok(())
}

/// `Mood.affinity`: how well two people get on, -1..1: fixed for the pair, the same both ways.
pub(crate) fn affinity(seed: i64, i: usize, j: usize) -> f64 {
    let (a, b) = (i.min(j) as u64, i.max(j) as u64);
    let h =
        a.wrapping_mul(2_654_435_761).wrapping_add(b.wrapping_mul(40_503)).wrapping_add((seed as u64).wrapping_mul(97))
            & 0xFFFF_FFFF;
    let h = ((h ^ (h >> 15)) * 2_246_822_519) & 0xFFFF_FFFF;
    (h % 2001) as f64 / 1000.0 - 1.0
}

fn conversation(
    r: &mut Run,
    w: &mut Option<World>,
    g: &mut Generator,
    i: usize,
    j: usize,
    b: i64,
    t: &mut Tally,
) -> Result<()> {
    let (ii, ji) = (i as i64, j as i64);
    let tij = trust_now(r, i, j)?;
    let s = &r.snap.sim;
    let (si, sj) = (f1(&s.mood.strain, i), f1(&s.mood.strain, j));
    let (kind, violent) = (f1(&s.H.compassion, i), f1(&s.H.violence, i));
    let aff = affinity(s.seed, i, j);
    let calm = (1.0 - si / 10.0).max(0.2);
    let deep = 0.2 * tij / 5.0 * calm * (1.0 + aff);
    let kindness = 0.5 * kind / 5.0 * (sj - 5.0).max(0.0) / 5.0 * calm;
    let slight = c(r, "slight", 0.06)?
        * (si / 5.0).powi(2)
        * (0.5 + violent / 10.0)
        * (1.6 - kind / 10.0)
        * (1.0 + (5.0 - tij).max(0.0) / 2.0)
        * (1.0 - 0.7 * aff);
    let love =
        if could_love(r, i, j) && tij >= c(r, "love_trust", 6.5)? { c(r, "love", 0.06)? * (tij - 5.5) } else { 0.0 };
    let ws = [1.0, deep, kindness, slight, love];
    let sum: f64 = ws.iter().sum();
    t.talks += 1;
    match g.choice_p(&ws.map(|x| x / sum))? {
        0 => {
            if tij < 6.0 || aff > 0.0 {
                let d = c(r, "chat_trust", 0.15)? * (0.5 + aff);
                trust_adjust_x(r, ii, ji, d, "talked", true)?;
                trust_adjust_x(r, ji, ii, d, "talked", true)?;
            }
        }
        1 => {
            let d = c(r, "deep_trust", 0.5)? * (1.0 + 0.5 * aff);
            trust_adjust_x(r, ii, ji, d, "long talks", true)?;
            trust_adjust_x(r, ji, ii, d, "long talks", true)?;
            ease(r, i, 0.4);
            ease(r, j, 0.4);
        }
        2 => {
            ease(r, j, c(r, "kind_relief", 1.2)?);
            trust_adjust_x(r, ji, ii, 0.6, "kind words", true)?;
            if sj >= breaking_point(r, j)? - 0.5 {
                t.talked_down += 1;
                r.log(Ev::new("talked_down").i("a", ii).i("b", ji).i("bld", b));
            }
        }
        3 => {
            trust_adjust_x(r, ji, ii, -0.8, "an insult", true)?;
            ease(r, j, -0.5);
            let tji = trust_now(r, j, i)?;
            let s = &r.snap.sim;
            let p = c(r, "brawl_prob", 0.12)? * f1(&s.H.violence, j) / 5.0 * f1(&s.mood.strain, j) / 5.0
                * (1.0 + (5.0 - tji).max(0.0) / 5.0);
            // (through a locked door there is only shouting)
            let apart = s.actions.isolated.data[i] || s.actions.isolated.data[j];
            if g.random() < p.min(0.6) && !apart && s.H.age.data[i] >= 14 && s.H.age.data[j] >= 14 {
                let others: Vec<usize> = emit::people_in(r, b)
                    .into_iter()
                    .map(|q| q as usize)
                    .filter(|&q| q != i && q != j && !r.snap.sim.H.dependent.data[q])
                    .collect();
                brawl(r, w, g, j, i, b, &others, "an insult", t)?;
            }
        }
        _ => court(r, g, i, j, b, t)?,
    }
    Ok(())
}

/// `Mood._brawl`: `i` goes for `j`: fists, once in a while a gun. Loud enough to carry outside.
#[allow(clippy::too_many_arguments)]
fn brawl(
    r: &mut Run,
    w: &mut Option<World>,
    g: &mut Generator,
    i: usize,
    j: usize,
    b: i64,
    others: &[usize],
    why: &str,
    t: &mut Tally,
) -> Result<()> {
    let (ii, ji) = (i as i64, j as i64);
    r.snap.sim.mood.fights += 1;
    t.brawls += 1;
    for p in [i, j] {
        let (hurt, part) = (g.uniform(0.3, 1.5)?, g.choice_p(&BLOWS)?);
        outcome::hurt(r, g, p, hurt, Some(part), 0.0)?;
        r.snap.sim.H.asleep.data[p] = false;
        outcome::add_fear(r, p, 2.0);
    }
    trust_adjust_x(r, ii, ji, -1.5, "fought", true)?;
    trust_adjust_x(r, ji, ii, -1.5, "fought", true)?;
    let h = &r.snap.sim.H;
    let (x, y) = (f1(&h.x, i), f1(&h.y, i));
    let armed = h.gun.data[i] > 0 && h.ammo.data[i] > 0 && f1(&h.violence, i) >= c(r, "shoot_violence", 8.0)?;
    let past_it = f1(&r.snap.sim.mood.strain, i) >= c(r, "shoot_strain", 8.0)?;
    encounter::noise(r, "shout", x, y, b, ii)?;
    let mut shot = "";
    if armed && past_it && g.random() < c(r, "shoot_prob", 0.2)? {
        // across the room: it may not kill
        let mut cx = Ctx::new(r)?;
        cx.w = w.take();
        let res = gunfight::exchange(r, g, &mut cx, i, j, 2, 3.0, true);
        *w = cx.w.take();
        shot = match res? {
            "" => "missed",
            st => st,
        };
        encounter::gunshot(r, x, y, b, ii)?;
        t.brawl_shots += 1;
    }
    let saw: Vec<usize> = others.iter().copied().take(12).filter(|&q| r.snap.sim.H.alive.data[q]).collect();
    let (d, said) = match shot {
        "" => (-0.4, "started a fight"),
        "dead" => (-2.5, "killed someone in front of them"),
        _ => (-1.5, "shot at someone in front of them"),
    };
    for &q in &saw {
        if r.snap.sim.H.hh.data[q] != r.snap.sim.H.hh.data[i] {
            trust_adjust_x(r, q as i64, ii, d, said, shot.is_empty())?;
        }
    }
    let mut ev = Ev::new("brawl").i("a", ii).i("b", ji);
    if b >= 0 {
        ev = ev.i("bld", b);
    }
    ev = ev.s("why", why);
    if !shot.is_empty() {
        ev = ev.raw("gun", "true".into()).s("shot", shot);
    }
    if !saw.is_empty() {
        ev = ev.i("seen", saw.len() as i64);
    }
    r.log(ev.i("x", x.round() as i64).i("y", y.round() as i64));
    r.seen(i, &[ji]);
    Ok(())
}

// ------------------------------------------------------------------ couples

fn could_love(r: &Run, i: usize, j: usize) -> bool {
    let h = &r.snap.sim.H;
    let m = &r.snap.sim.mood;
    if m.partner.data[i] >= 0
        || m.partner.data[j] >= 0
        || h.hh.data[i] == h.hh.data[j]
        || h.age.data[i] < 18
        || h.age.data[j] < 18
        || (h.age.data[i] - h.age.data[j]).abs() > 12
        || waits_for_partner(r, i)
        || waits_for_partner(r, j)
    {
        return false;
    }
    let same = h.male.data[i] == h.male.data[j];
    let drawn = |a: usize| m.drawn_to.data[a] == 2 || (m.drawn_to.data[a] == 1) == same;
    drawn(i) && drawn(j)
}

/// Does `i` have a partner who has died, and not know it yet? Then nobody is free to love again.
fn waits_for_partner(r: &Run, i: usize) -> bool {
    let of = r.snap.sim.news.pending.0.iter().find(|x| x.0 == i as i64);
    of.is_some_and(|x| x.1 .0.iter().any(|(_, kinds)| outcome::kinds_of(&kinds.0) & outcome::G_PARTNER != 0))
}

fn court(r: &mut Run, g: &mut Generator, i: usize, j: usize, b: i64, t: &mut Tally) -> Result<()> {
    let (ii, ji) = (i as i64, j as i64);
    let need = c(r, "love_trust", 6.5)?;
    let tji = trust_now(r, j, i)?;
    if tji >= need && g.random() < 0.3 + 0.1 * (tji - need) {
        r.snap.sim.mood.partner.data[i] = j as i32;
        r.snap.sim.mood.partner.data[j] = i as i32;
        trust_adjust_x(r, ii, ji, 1.0, "together", true)?;
        trust_adjust_x(r, ji, ii, 1.0, "together", true)?;
        ease(r, i, 1.0);
        ease(r, j, 1.0);
        t.couples += 1;
        r.log(Ev::new("together").i("a", ii).i("b", ji).i("bld", b));
    } else {
        trust_adjust_x(r, ii, ji, -0.2, "turned them down", true)?;
    }
    Ok(())
}

/// The couples, lower id first, both alive.
fn couples(r: &Run) -> Vec<(usize, usize)> {
    let (h, m) = (&r.snap.sim.H, &r.snap.sim.mood);
    (0..h.n as usize)
        .filter(|&i| m.partner.data[i] > i as i32)
        .map(|i| (i, m.partner.data[i] as usize))
        .filter(|&(i, j)| h.alive.data[i] && h.alive.data[j])
        .collect()
}

/// Can `i` and `j` settle where to meet: the same place, within sight outdoors, on the phone, or
/// two-way radios at both ends.
fn in_touch(r: &Run, i: usize, j: usize) -> bool {
    let h = &r.snap.sim.H;
    if h.asleep.data[i] || h.asleep.data[j] {
        return false;
    }
    let same = h.b.data[i] == h.b.data[j] && h.veh.data[i] == h.veh.data[j];
    let near = (f1(&h.x, i) - f1(&h.x, j)).hypot(f1(&h.y, i) - f1(&h.y, j)) < 300.0;
    (same && (h.b.data[i] >= 0 || h.veh.data[i] >= 0 || near))
        || perceive::phones_ok(r)
        || (super::social::two_way(r, i) && super::social::two_way(r, j))
}

/// `Mood.together`: a couple who have ended up in different groups: one goes to the other. The one
/// who leads stays; otherwise whoever moved last goes back; someone barred from the other's place
/// takes their partner with them.
pub(crate) fn together(r: &mut Run, w: &mut Option<World>, t: &mut Tally) -> Result<()> {
    if !r.cfg.b_opt("mood.together", false)? {
        return Ok(());
    }
    let (tick, tpd) = (r.snap.sim.tick, r.snap.sim.ticks_per_day);
    for (i, j) in couples(r) {
        let h = &r.snap.sim.H;
        let (gi, gj) = (i64::from(h.group.data[i]), i64::from(h.group.data[j]));
        let gone = h.mode.data[i] == M_ESCAPED || h.mode.data[j] == M_ESCAPED;
        let busy =
            |p: usize| r.snap.sim.intents.of.0.iter().any(|x| x.0 == p as i64) || r.snap.sim.actions.isolated.data[p];
        let last = r.snap.sim.mood.rejoined.as_ref();
        let last = last.and_then(|d| d.0.iter().find(|x| x.0 == i as i64)).map_or(i64::MIN / 2, |x| x.1);
        // (couples who live ordinary days again see each other at home)
        let back = [i, j].iter().any(|&p| recovery::life(&r.snap.sim, p) == recovery::ORDINARY);
        if gi == gj || gone || back || busy(i) || busy(j) || tick - last < tpd || !in_touch(r, i, j) {
            continue;
        }
        let w = world(r, w)?;
        let of = |gid: i64| grp(r, w, gid);
        if [gi, gj].iter().any(|&x| of(x).is_some_and(|x| x.kind == "raid")) {
            continue; // out on a raid or a clearing: back soon
        }
        let leads = |gid: i64, p: usize| of(gid).is_some_and(|x| x.leader == p as i64);
        let shut_to =
            |p: usize, gid: i64| of(gid).is_some_and(|x| x.base_b >= 0 && super::scarcity::barred_from(r, p, x.base_b));
        let joined = |p: usize| {
            let d = r.snap.sim.social.joined.as_ref();
            d.and_then(|d| d.0.iter().find(|x| x.0 == p as i64)).map_or(-1, |x| x.1)
        };
        let i_goes = if shut_to(i, gj) {
            false // i can't go back there: j goes with i
        } else if shut_to(j, gi) {
            true
        } else if leads(gi, i) != leads(gj, j) {
            leads(gj, j)
        } else if gi < 0 || gj < 0 {
            gi < 0
        } else {
            joined(i) >= joined(j)
        };
        let (mover, to) = if i_goes { (i, j) } else { (j, i) };
        // their own children there come too, when nobody else would mind them
        let at = r.snap.sim.H.b.data[mover];
        let here = if at >= 0 { w.people_in_now(r, at) } else { vec![] };
        let kids = left_unminded(r, &here, mover);
        let kids: Vec<usize> =
            kids.into_iter().filter(|&q| r.snap.sim.H.hh.data[q] == r.snap.sim.H.hh.data[mover]).collect();
        let mut gt = i64::from(r.snap.sim.H.group.data[to]);
        if gt < 0 {
            gt = decide::form_group_x(r, w, "band", to, &[mover], -1, "", "together")?;
        } else {
            decide::join_quiet(r, w, gt, mover)?;
        }
        for q in kids {
            decide::join_quiet(r, w, gt, q)?;
        }
        r.snap.sim.H.decide_now.data[mover] = true;
        let d = r.snap.sim.mood.rejoined.get_or_insert_with(|| Dict(vec![]));
        match d.0.iter_mut().find(|x| x.0 == i as i64) {
            Some(x) => x.1 = tick,
            None => d.0.push((i as i64, tick)),
        }
        t.rejoined += 1;
        let h = &r.snap.sim.H;
        let (b, from) = (h.b.data[to], h.b.data[mover]);
        if b >= 0 && b == from {
            continue; // under the same roof already: no journey to tell
        }
        let mut ev = Ev::new("with_partner").i("a", mover as i64).i("b", to as i64).i("g", gt);
        if b >= 0 {
            ev = ev.i("bld", i64::from(b));
        }
        if from >= 0 {
            ev = ev.i("left", i64::from(from));
        }
        r.log(ev);
    }
    Ok(())
}

/// `Mood.daily`: couples whose trust has gone part.
pub(crate) fn daily(r: &mut Run) -> Result<()> {
    if !on(r)? {
        return Ok(());
    }
    let least = c(r, "breakup_trust", 4.0)?;
    for (i, j) in couples(r) {
        let (tij, tji) = (trust_now(r, i, j)?, trust_now(r, j, i)?);
        let lo = tij.min(tji);
        if lo < least {
            r.snap.sim.mood.partner.data[i] = -1;
            r.snap.sim.mood.partner.data[j] = -1;
            let (a, b) = if tij <= tji { (i, j) } else { (j, i) };
            r.log(Ev::new("breakup").i("a", a as i64).i("b", b as i64).f("trust", py_round(lo, 1)));
        }
    }
    Ok(())
}
