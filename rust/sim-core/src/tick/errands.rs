//! Errands sent out by the hour (`Intents._plan`, `Intents._watch`): when the water, the food or
//! someone's medicine under a roof is about to run out, the most able person there goes for it.
//! While out they keep going unless the dead are right there; stopped (a fight, the night, a door
//! shut in their face) they are put back on course, so an errand ends one way or another.
//!
//! What a building's people know: how much is left under their own roof. Where to go for more is
//! the runner's own guess (`decide::find_supplies`: places they know, by what such places usually
//! hold). Nobody goes who would leave children with no one of theirs to mind them.

use std::collections::BTreeMap;

use super::decide::{self, Errand, World, A_ERRAND};
use super::encounter::{M_INSIDE, M_VEHICLE, M_WALK};
use super::social::{f1, world, Tally};
use super::undead::{trust_adjust, trust_adjust_x};
use super::walk::arrival::close_errand;
use super::Run;
use super::{recovery, scout};
use crate::error::Result;
use crate::rng::Generator;
use crate::state::generated::IntentsOfValKeyUnion as Key;

const M_ESCAPED: i8 = 3;
/// days of it left a head that send someone out
const WATER_LOW: f64 = 1.5;
const FOOD_LOW: f64 = 2.0;
const MEDS_LOW: f64 = 3.0;
/// buildings running short, and people running out of medicine, looked at each time
const MOST_BUILDINGS: usize = 400;
const MOST_SICK: usize = 200;
/// put back on course this often, a runner gives it up
const DETOURS: i64 = 10;
const V_ABANDONED: i8 = 4;
/// this close, a scout is at the door
const DOOR_M: f64 = 60.0;

/// `Intents.counts`
pub(crate) fn count(r: &mut Run, k: &str, n: i64) {
    let c = &mut r.snap.sim.intents.counts.0;
    match c.iter_mut().find(|x| x.0 == k) {
        Some(x) => x.1 += n,
        None => c.push((k.into(), n)),
    }
}

pub(crate) fn step(r: &mut Run, w: &mut Option<World>, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    if tick % 6 == 2 && !(r.snap.sim.intents.of.0.is_empty() && r.snap.sim.intents.overdue.0.is_empty()) {
        let w = world(r, w)?;
        watch(r, w, g, t)?;
    }
    if tick % 72 == 41 {
        plan(r, w, g, t)?;
    }
    Ok(())
}

/// Everyone who knows what is going on, has a roof over them and isn't on the way back to ordinary
/// life (who shops, and sends nobody out), by building, in id order.
pub(crate) fn holed_up(r: &Run) -> BTreeMap<i32, Vec<usize>> {
    let h = &r.snap.sim.H;
    let mut out: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    for p in 0..h.n as usize {
        let waits = h.aware.data[p] && recovery::life(&r.snap.sim, p) == recovery::EMERGENCY;
        if h.alive.data[p] && waits && h.mode.data[p] == M_INSIDE && h.b.data[p] >= 0 {
            out.entry(h.b.data[p]).or_default().push(p);
        }
    }
    out
}

/// Days of (water, food) a head: the stores and what everyone carries.
pub(crate) fn days_left(r: &Run, b: usize, people: &[usize]) -> (f64, f64) {
    let (h, wb) = (&r.snap.sim.H, &r.snap.sim.world.b);
    let n = people.len().max(1) as f64;
    let sum = |a: &crate::state::codec::Nd<f32, 1>| people.iter().map(|&p| f1(a, p)).sum::<f64>();
    ((f1(&wb.water, b) + sum(&h.water)) / n, (f1(&wb.food, b) + sum(&h.food)) / n)
}

/// Fit to go out from `here`, not holding a door, and leaving no child behind unminded.
pub(crate) fn can_go(r: &Run, w: &World, here: &[usize], p: usize) -> bool {
    super::enclave::able(r, p)
        && !r.snap.sim.door_holders.0.iter().any(|x| x.1 .0 == p as i64)
        && decide::can_leave(r, w, here, p)
}

fn busy(r: &Run, b: i32, key: &Key) -> bool {
    r.snap.sim.intents.busy.0.iter().any(|x| x.0 .0 == i64::from(b) && x.0 .1 == *key)
}

/// `Intents._plan`: who runs short, and who goes.
fn plan(r: &mut Run, w: &mut Option<World>, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let at = holed_up(r);
    let mut short: Vec<(i32, f64, f64)> = at
        .iter()
        .filter(|x| x.1.len() >= 2)
        .map(|(&b, ppl)| {
            let (wd, fd) = days_left(r, b as usize, ppl);
            (b, wd, fd)
        })
        .filter(|&(b, wd, fd)| (wd < WATER_LOW && !decide::has_water(r, b as usize)) || fd < FOOD_LOW)
        .collect();
    g.shuffle(&mut short);
    let mut dt = decide::Tally::default();
    for (b, wd, fd) in short.into_iter().take(MOST_BUILDINGS) {
        for (what, left, low) in [("water", wd, WATER_LOW), ("food", fd, FOOD_LOW)] {
            if left >= low || (what == "water" && decide::has_water(r, b as usize)) || busy(r, b, &Key::V0(what.into()))
            {
                continue;
            }
            let w = world(r, w)?;
            // (whoever went for the water isn't there any more)
            let here: Vec<usize> = at[&b].iter().copied().filter(|&p| r.snap.sim.H.b.data[p] == b).collect();
            let h = &r.snap.sim.H;
            let fit: Vec<(usize, f64)> = here
                .iter()
                .copied()
                .filter(|&p| !h.asleep.data[p] && can_go(r, w, &here, p))
                .map(|p| (p, f1(&h.fitness, p) + 0.6 * f1(&h.nerve, p) + 0.3 * f1(&h.compassion, p) + g.random()))
                .collect();
            if fit.is_empty() {
                continue;
            }
            let p = decide::first_max(&fit);
            let src = decide::find_supplies(r, w, p, what == "water", false);
            if src >= 0 && src != b {
                let e = Errand { what, base: b, src, people: &here, left, ..Default::default() };
                decide::open_errand(r, w, g, p, e, &mut dt)?;
                t.sent_out += 1;
            }
        }
    }
    medicine_runs(r, w, g, &at, &mut dt, t)
}

/// Family or group-mates of `q`, there with them (`at`), who could go for their medicine: nobody if
/// someone already has, or there is some in the house.
fn could_go_for(r: &Run, w: &World, at: &BTreeMap<i32, Vec<usize>>, q: usize) -> Vec<usize> {
    let h = &r.snap.sim.H;
    let b = h.b.data[q];
    let Some(there) = at.get(&b) else { return vec![] };
    if busy(r, b, &Key::V1(("meds".into(), q as i64))) || f1(&r.snap.sim.world.b.chronic, b as usize) > 1.0 {
        return vec![];
    }
    let here: Vec<usize> = there.iter().copied().filter(|&p| h.b.data[p] == b).collect();
    let close = |p: usize| h.hh.data[p] == h.hh.data[q] || (h.group.data[p] >= 0 && h.group.data[p] == h.group.data[q]);
    here.iter().copied().filter(|&p| p != q && close(p) && !h.asleep.data[p] && can_go(r, w, &here, p)).collect()
}

/// Someone's medicine runs out: family or a group-mate goes for it, whoever has the fewest whole
/// days left first. A pass looks for a pharmacy for [`MOST_SICK`] patients at most, counting only
/// those someone could go for; among equals the draw is by lot, so that patients nobody can find
/// anything for don't take every other one's turn, pass after pass.
fn medicine_runs(
    r: &mut Run,
    w: &mut Option<World>,
    g: &mut Generator,
    at: &BTreeMap<i32, Vec<usize>>,
    dt: &mut decide::Tally,
    t: &mut Tally,
) -> Result<()> {
    let h = &r.snap.sim.H;
    let mut sick: Vec<usize> = (0..h.n as usize)
        .filter(|&p| {
            h.alive.data[p]
                && h.aware.data[p]
                && h.chronic.data[p]
                && f1(&h.chronic_days, p) < MEDS_LOW
                && h.mode.data[p] == M_INSIDE
                && h.b.data[p] >= 0
        })
        .collect();
    if sick.is_empty() {
        return Ok(());
    }
    let w = world(r, w)?;
    sick.retain(|&q| !could_go_for(r, w, at, q).is_empty());
    g.shuffle(&mut sick);
    sick.sort_by_key(|&q| f1(&r.snap.sim.H.chronic_days, q).max(0.0) as i64);
    for q in sick.into_iter().take(MOST_SICK) {
        // (someone may have gone since, for another patient)
        let h = &r.snap.sim.H;
        let fit: Vec<(usize, f64)> = could_go_for(r, w, at, q)
            .into_iter()
            .map(|p| {
                let own = if h.hh.data[p] == h.hh.data[q] { 2.0 } else { 0.0 };
                (p, own + f1(&h.fitness, p) + 0.5 * f1(&h.nerve, p) + g.random())
            })
            .collect();
        if fit.is_empty() {
            continue;
        }
        let (b, left) = (h.b.data[q], f1(&h.chronic_days, q));
        let p = decide::first_max(&fit);
        let src = decide::find_supplies(r, w, p, false, true);
        if src >= 0 && src != b {
            let e = Errand { what: "meds", base: b, src, people: &[q], left, patient: Some(q), ..Default::default() };
            decide::open_errand(r, w, g, p, e, dt)?;
            t.sent_out += 1;
        }
    }
    Ok(())
}

/// `Intents._watch`: runners who stopped get back on course; those who take too long give it up,
/// and head home; those who still aren't back a day later walked away.
fn watch(r: &mut Run, w: &mut World, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let (tick, tpd) = (r.snap.sim.tick, r.snap.sim.ticks_per_day);
    for (p, (base, t0, waiting)) in r.snap.sim.intents.overdue.0.clone() {
        let h = &r.snap.sim.H;
        let back = !h.alive.data[p as usize] || i64::from(h.b.data[p as usize]) == base;
        if !back && tick - t0 <= tpd {
            continue;
        }
        r.snap.sim.intents.overdue.0.retain(|x| x.0 != p);
        for q in waiting {
            let h = &r.snap.sim.H;
            if !back && h.alive.data[q as usize] && h.mode.data[q as usize] != M_ESCAPED {
                trust_adjust(r, q, p, -1.0, "never came back")?;
            }
        }
    }
    let out: Vec<usize> = r.snap.sim.intents.of.0.iter().map(|x| x.0 as usize).collect();
    for p in out {
        let Some(k) = r.snap.sim.intents.of.0.iter().position(|x| x.0 == p as i64) else { continue };
        let s = &r.snap.sim;
        let h = &s.H;
        let e = &s.intents.of.0[k].1;
        let (out, scouting) = (e.stage == "out", e.what == "scout");
        let end = if h.mode.data[p] == M_ESCAPED {
            "left"
        } else if !h.alive.data[p] {
            "died"
        } else if s.actions.isolated.data[p] || (out && h.infected.data[p] && h.knows_bitten.data[p]) {
            "bitten"
        } else {
            ""
        };
        if !end.is_empty() {
            close_errand(r, p, end)?;
            continue;
        }
        if tick > e.until {
            // (goods to trade come home with whoever brings them, not when they are given up on)
            if out && e.offer.as_ref().is_some_and(|x| x.1 > 0.0) {
                let e = &mut r.snap.sim.intents.of.0[k].1;
                e.stage = "back".into();
                e.until = tick + tpd;
                e.detours = 0;
            } else {
                give_up(r, w, g, p, t)?;
                continue;
            }
        }
        let s = &r.snap.sim;
        let h = &s.H;
        let e = &s.intents.of.0[k].1;
        let out = e.stage == "out";
        let to = if out { e.src } else { e.base };
        let by_door = {
            let wb = &s.world.b;
            let u = to as usize;
            (f1(&h.x, p) - f1(&wb.x, u)).hypot(f1(&h.y, p) - f1(&wb.y, u)) < DOOR_M
        };
        if scouting && out && h.mode.data[p] == M_WALK && by_door && scout::from_the_door(r, p, to) {
            scout::arrived(r, w, g, p)?;
            continue;
        }
        if h.moving.data[p] || s.threat.data[p] >= 1.0 {
            continue;
        }
        if h.mode.data[p] == M_VEHICLE {
            // a night locked in a car somebody left: in the morning they get out and go on
            let v = h.veh.data[p] as usize;
            if s.V.state.data[v] != V_ABANDONED || super::emit::is_night(r) {
                continue;
            }
            get_out(r, w, g, p, v)?;
        }
        // driven off by the dead on the way: they wait for them to move off before setting out again
        if decide::lying_low(r, p)? {
            continue;
        }
        if w.refused(r, p).contains(&to) {
            if !out {
                continue; // (their own door, shut to them: they wait, until they give it up)
            }
            // no way in there: somewhere else, or home with what they have
            if scouting {
                scout::arrived(r, w, g, p)?;
            } else {
                on_or_home(r, w, g, p)?;
            }
            continue;
        }
        let e = &mut r.snap.sim.intents.of.0[k].1;
        e.detours += 1;
        if e.detours > DETOURS {
            give_up(r, w, g, p, t)?;
            continue;
        }
        let walk = e.walk;
        head_for(r, w, g, p, to as i32, walk)?;
        t.back_on_course += 1;
    }
    Ok(())
}

/// `p` and whoever is in there with them get out of car `v`, and stay together.
fn get_out(r: &mut Run, w: &mut World, g: &mut Generator, p: usize, v: usize) -> Result<()> {
    let riders = r.snap.sim.V.occ.0.iter().find(|x| x.0 == v as i64).map_or(vec![], |x| x.1.clone());
    decide::leave_vehicle(r, g, p, v)?;
    for q in riders.into_iter().map(|q| q as usize).filter(|&q| q != p) {
        decide::leave_vehicle(r, g, q, v)?;
        decide::lead(r, p, q);
        w.towed.entry(p).or_default().push(q);
    }
    Ok(())
}

/// The next stop of a water, food or medicine run that found a door shut, or home.
fn on_or_home(r: &mut Run, w: &mut World, g: &mut Generator, p: usize) -> Result<()> {
    let k = r.snap.sim.intents.of.0.iter().position(|x| x.0 == p as i64).unwrap();
    let (what, tries, base) = {
        let e = &r.snap.sim.intents.of.0[k].1;
        (e.what.clone(), e.tries, e.base)
    };
    let mut to = -1;
    if what != "trade" && tries < 2 {
        to = decide::find_supplies(r, w, p, what == "water", what == "meds");
    }
    let e = &mut r.snap.sim.intents.of.0[k].1;
    e.tries += 1;
    if to >= 0 && i64::from(to) != base {
        e.src = i64::from(to);
    } else {
        e.stage = "back".into();
        to = base as i32;
    }
    head_for(r, w, g, p, to, false)
}

/// On course for `b` again: a scout (`walk`) on foot, anyone else as they can.
pub(crate) fn head_for(r: &mut Run, w: &mut World, g: &mut Generator, p: usize, b: i32, walk: bool) -> Result<()> {
    let h = &mut r.snap.sim.H;
    h.action.data[p] = A_ERRAND;
    h.target_b.data[p] = b;
    let e = r.snap.sim.intents.of.0.iter().find(|x| x.0 == p as i64).map(|x| x.1.base);
    // still where they set out from: alone, as they would have gone. Out there, whoever is with
    // them by now (children taken along, someone they found) stays with them.
    let home = i64::from(r.snap.sim.H.b.data[p]);
    let alone = home >= 0 && e == Some(home) && {
        let here = w.people_in_now(r, home as i32);
        walk || super::mood::left_unminded(r, &here, p).is_empty()
    };
    decide::travel_x(r, w, g, p, decide::Dest::B(b), !walk, false, alone, &mut decide::Tally::default())
}

/// `Intents.close` for a runner who has been gone too long: they head home empty-handed.
fn give_up(r: &mut Run, w: &mut World, g: &mut Generator, p: usize, t: &mut Tally) -> Result<()> {
    let e = r.snap.sim.intents.of.0.iter().find(|x| x.0 == p as i64).unwrap().1.clone();
    close_errand(r, p, "gave_up")?;
    t.gave_up += 1;
    let h = &r.snap.sim.H;
    let waiting: Vec<i64> = e
        .r#for
        .iter()
        .copied()
        .filter(|&q| h.alive.data[q as usize] && i64::from(h.b.data[q as usize]) == e.base)
        .take(30)
        .collect();
    if i64::from(h.b.data[p]) == e.base {
        return Ok(());
    }
    if e.what != "scout" {
        for &q in &waiting {
            trust_adjust_x(r, q, p as i64, -0.3, &format!("gave up on the {}", e.what), false)?;
        }
    }
    if !r.snap.sim.b_breached.data[e.base as usize] {
        r.snap.sim.intents.overdue.0.push((p as i64, (e.base, r.snap.sim.tick, waiting)));
        head_for(r, w, g, p, e.base as i32, e.walk)?;
    }
    Ok(())
}
