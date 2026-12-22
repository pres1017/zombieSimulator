//! Scouting (`scout.py`): from a holdout, the stealthiest slips out to look.
//!
//! Every six hours each building people are holding out in may send someone out, on foot and alone,
//! not for what has run out (`errands`) but to find something out: what became of family who aren't
//! there (`family`), whether a refuge they heard of still holds (`refuge`), where there is more
//! food before it runs out (`supplies`), or just how many of the dead are about (`look`).
//!
//! Python's scouts set out for wherever the missing person actually was. Here they go where family
//! would expect to find them (`decide::expected_at`: the week's plans, or home), look for those
//! they don't know to be dead, and check refuges by what they have heard of them. What they learn
//! is what can be seen, or what the people there tell them.

use std::collections::BTreeSet;

use super::decide::{self, Errand, World, A_SEEK_SAFE};
use super::encounter::{M_INSIDE, M_WALK};
use super::errands::{can_go, days_left, head_for, holed_up};
use super::raids::street_dead;
use super::social::{f1, world, Tally};
use super::undead::{self, trust_adjust, trust_adjust_x, ZCfg, Z_PURSUE};
use super::walk::owe;
use super::{emit, news, outcome, perceive, refuge, Ev, Run};
use crate::error::Result;
use crate::init::py::py_round;
use crate::rng::Generator;
use crate::state::codec::Set;
use crate::state::generated::{IntentsOfVal, IntentsOfValEnd};

/// times anyone goes looking for the same person
const SEARCHES: i64 = 2;
/// a body, or what got up from it, this close to the place is found there
const ABOUT_M: f64 = 250.0;

fn c(r: &Run, key: &str, dflt: f64) -> Result<f64> {
    r.cfg.f_opt(&format!("scout.{key}"), dflt)
}

fn put(d: &mut Vec<(i64, i64)>, k: i64, v: i64) {
    match d.iter_mut().find(|x| x.0 == k) {
        Some(x) => x.1 = v,
        None => d.push((k, v)),
    }
}

fn get(d: &[(i64, i64)], k: i64) -> Option<i64> {
    d.iter().find(|x| x.0 == k).map(|x| x.1)
}

fn tally(r: &mut Run, k: &str) {
    let d = &mut r.snap.sim.scout.counts.0;
    match d.iter_mut().find(|x| x.0 == k) {
        Some(x) => x.1 += 1,
        None => d.push((k.into(), 1)),
    }
}

/// `Scout.step`
pub(crate) fn step(r: &mut Run, w: &mut Option<World>, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let s = &r.snap.sim;
    if s.tick % 72 != 53 || s.alert_tick < 0 || !s.stealth.on || !r.cfg.b_opt("scout.enabled", false)? {
        return Ok(());
    }
    if ((s.tick - s.alert_tick) as f64) < c(r, "after_days", 1.5)? * s.ticks_per_day as f64 {
        return Ok(());
    }
    let w = world(r, w)?;
    plan(r, w, g, t)
}

/// Who a building could send, and how good they are at it.
struct Party {
    able: Vec<usize>,
    level: Vec<f64>,
    nerve: Vec<f64>,
    fit: Vec<bool>,
}

/// Where a scout goes, and what for.
struct Trip {
    why: &'static str,
    who: usize,
    to: i32,
    about: Option<usize>,
}

fn plan(r: &mut Run, w: &mut World, g: &mut Generator, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    let crowd = r.cfg.f_opt("stealth.wall_crowd", 3.0)?;
    // nobody slips out of a building the dead have surrounded
    let mut from: Vec<(i32, Vec<usize>)> = holed_up(r)
        .into_iter()
        .filter(|x| {
            let (s, b) = (&r.snap.sim, x.0 as usize);
            !s.b_breached.data[b] && s.z_in_b.data[b] == 0 && f64::from(s.b_pressure.data[b]) < crowd
        })
        .collect();
    g.shuffle(&mut from);
    let gap = (c(r, "gap_days", 2.0)? * r.snap.sim.ticks_per_day as f64) as i64;
    let rate = c(r, "rate", 1.0)? * if emit::is_night(r) { 1.0 } else { c(r, "day_factor", 0.5)? };
    let zc = ZCfg::read(&r.cfg)?;
    let (min_stealth, min_nerve) = (c(r, "min_stealth", 5.0)?, c(r, "min_nerve", 4.0)?);
    perceive::kin_ready(r);
    let mut sent = 0;
    for (b, here) in from.into_iter().take(c(r, "max_checked", 400.0)? as usize) {
        let it = &r.snap.sim.intents;
        let out = it.of.0.iter().any(|x| x.1.what == "scout" && x.1.base == i64::from(b));
        if out || get(&r.snap.sim.scout.last.0, i64::from(b)).is_some_and(|t0| tick - t0 < gap) {
            continue;
        }
        // (alone, so nobody whose children would have to come along)
        let able: Vec<usize> = here
            .iter()
            .copied()
            .filter(|&p| can_go(r, w, &here, p) && super::mood::left_unminded(r, &here, p).is_empty())
            .collect();
        if able.is_empty() {
            continue;
        }
        let level: Vec<f64> = able.iter().map(|&p| undead::st_level(r, &zc, p)).collect();
        let nerve: Vec<f64> = able.iter().map(|&p| decide::nerve_eff(r, p)).collect();
        let fit = level.iter().zip(&nerve).map(|(l, n)| *l >= min_stealth && *n >= min_nerve).collect();
        let party = Party { able, level, nerve, fit };
        let food = days_left(r, b as usize, &here).1;
        let Some(trip) = purpose(r, w, g, b, &here, &party, food, rate)? else { continue };
        put(&mut r.snap.sim.scout.last.0, i64::from(b), tick);
        if let Some(q) = trip.about {
            let n = get(&r.snap.sim.scout.sought.0, q as i64).unwrap_or(0);
            put(&mut r.snap.sim.scout.sought.0, q as i64, n + 1);
        }
        r.snap.sim.stealth.scouting.data[trip.who] = true;
        r.snap.sim.H.asleep.data[trip.who] = false;
        tally(r, "trips");
        t.scouts += 1;
        let e = Errand {
            what: "scout",
            base: b,
            src: trip.to,
            people: &here,
            left: food,
            why: Some(trip.why),
            about: trip.about,
            ..Default::default()
        };
        decide::open_errand(r, w, g, trip.who, e, &mut decide::Tally::default())?;
        sent += 1;
        if sent >= c(r, "max_per_check", 60.0)? as usize {
            break;
        }
    }
    Ok(())
}

/// `Scout._purpose`: what is worth going out for, on what the people here know.
#[allow(clippy::too_many_arguments)]
fn purpose(
    r: &mut Run,
    w: &mut World,
    g: &mut Generator,
    b: i32,
    here: &[usize],
    x: &Party,
    food: f64,
    rate: f64,
) -> Result<Option<Trip>> {
    let reach = c(r, "range_m", 3000.0)?;
    let (bi, n) = (i64::from(b), x.able.len());
    let far = |r: &Run, to: i64| {
        let wb = &r.snap.sim.world.b;
        let (i, j) = (b as usize, to as usize);
        (f1(&wb.x, i) - f1(&wb.x, j)).hypot(f1(&wb.y, i) - f1(&wb.y, j))
    };
    if g.random() < c(r, "p_family", 0.35)? * rate {
        let missing: Vec<(usize, i32)> = missing_from(r, b, here)
            .into_iter()
            .filter(|&(_, to)| i64::from(to) != bi && far(r, i64::from(to)) <= reach)
            .collect();
        if !missing.is_empty() {
            let (q, to) = missing[g.integers(0, missing.len() as i64)? as usize];
            // family goes after family, even the ones who aren't much good at it
            let low = c(r, "min_stealth", 5.0)? - 2.0;
            let mut best: Option<(usize, f64)> = None;
            for k in 0..n {
                let kin = perceive::is_kin(r, x.able[k], q);
                let v = x.level[k] + if kin { 2.5 } else { 0.0 } + g.random();
                if (x.fit[k] || (kin && x.level[k] >= low && x.nerve[k] >= 2.0)) && best.is_none_or(|y| v > y.1) {
                    best = Some((x.able[k], v));
                }
            }
            if let Some((who, _)) = best {
                return Ok(Some(Trip { why: "family", who, to, about: Some(q) }));
            }
        }
    }
    if !x.fit.iter().any(|&f| f) {
        return Ok(None);
    }
    let pick = |g: &mut Generator| {
        let v: Vec<(usize, f64)> =
            (0..n).filter(|&k| x.fit[k]).map(|k| (x.able[k], x.level[k] + 0.3 * x.nerve[k] + g.random())).collect();
        decide::first_max(&v)
    };
    // the refuge on the radio: does it still hold?
    if g.random() < c(r, "p_refuge", 0.15)? * rate {
        let (tick, tpd) = (r.snap.sim.tick, r.snap.sim.ticks_per_day);
        let checked = r.snap.sim.scout.learned.0.iter().find(|x| x.0 == bi).map(|x| x.1.clone());
        let cand: Vec<i64> = refuge::thought_open(r, here)
            .into_iter()
            // (on the air an hour ago, there is nothing to go and see)
            .filter(|&(to, as_of)| {
                to != bi
                    && tick - as_of >= tpd
                    && far(r, to) <= reach
                    && !checked.as_ref().is_some_and(|x| x.0.contains(&to))
            })
            .map(|x| x.0)
            .collect();
        if !cand.is_empty() {
            let to = cand[g.integers(0, cand.len() as i64)? as usize] as i32;
            return Ok(Some(Trip { why: "refuge", who: pick(g), to, about: None }));
        }
    }
    // supplies before they run out
    if food < c(r, "supplies_days", 10.0)? && g.random() < c(r, "p_supplies", 0.3)? * rate {
        let who = pick(g);
        let to = decide::find_supplies(r, w, who, false, false);
        if to >= 0 && to != b && far(r, i64::from(to)) <= reach {
            return Ok(Some(Trip { why: "supplies", who, to, about: None }));
        }
    }
    // just to see
    if g.random() < c(r, "p_look", 0.03)? * rate {
        let wb = &r.snap.sim.world.b;
        let at = [f1(&wb.x, b as usize), f1(&wb.y, b as usize)];
        let mut near = r.b_tree.as_ref().expect("b_tree").query_ball_point(at, c(r, "look_m", 1500.0)?);
        near.sort_unstable();
        near.retain(|&k| far(r, k as i64) >= 400.0);
        if !near.is_empty() {
            let to = near[g.integers(0, near.len() as i64)? as usize] as i32;
            return Ok(Some(Trip { why: "look", who: pick(g), to, about: None }));
        }
    }
    Ok(None)
}

/// Family of those here who aren't, and where they would be: not those known here to be dead, or
/// out from here on an errand or a raid, or looked for often enough.
fn missing_from(r: &Run, b: i32, here: &[usize]) -> Vec<(usize, i32)> {
    let s = &r.snap.sim;
    let h = &s.H;
    let mut out: Vec<(usize, i32)> = vec![];
    let mut seen: BTreeSet<usize> = here.iter().copied().collect();
    for &i in here.iter().filter(|&&i| h.hh.data[i] >= 0) {
        for &q in &h.hh_members[h.hh.data[i] as usize] {
            let q = q as usize;
            if seen.contains(&q) || !perceive::is_kin(r, i, q) {
                continue;
            }
            seen.insert(q);
            let sent = s.intents.of.0.iter().any(|x| x.0 == q as i64 && x.1.base == i64::from(b));
            let gid = i64::from(h.group.data[q]);
            let raiding = gid >= 0
                && s.social.groups.0.iter().any(|x| x.0 == gid && x.1.kind == "raid" && x.1.base_b == i64::from(b));
            let often = get(&s.scout.sought.0, q as i64).unwrap_or(0) >= SEARCHES;
            if sent || raiding || often || here.iter().any(|&k| news::knows(r, k, q)) {
                continue;
            }
            let to = decide::expected_at(r, i, q);
            if to >= 0 {
                out.push((q, to));
            }
        }
    }
    out
}

// ------------------------------------------------------------------ there

/// Is `p` a scout come to `b` for something that can be seen, or asked, at the door? (For food
/// they have to get inside.)
pub(crate) fn from_the_door(r: &Run, p: usize, b: i64) -> bool {
    let e = r.snap.sim.intents.of.0.iter().find(|x| x.0 == p as i64).map(|x| &x.1);
    e.is_some_and(|e| {
        e.what == "scout" && e.stage == "out" && e.src == b && e.why.as_deref() != Some("supplies")
    })
}

/// `Scout.arrived`: at the place they set out for: look, and turn for home.
pub(crate) fn arrived(r: &mut Run, w: &mut World, g: &mut Generator, p: usize) -> Result<()> {
    let k = r.snap.sim.intents.of.0.iter().position(|x| x.0 == p as i64).unwrap();
    let (why, b, base, id, about) = {
        let e = &r.snap.sim.intents.of.0[k].1;
        (e.why.clone().unwrap_or_default(), e.src, e.base, e.id, e.about.flatten())
    };
    let mut end = IntentsOfValEnd { to: b, about: None, found: None, n: None };
    let (bu, pi) = (b as usize, p as i64);
    match why.as_str() {
        "family" => {
            let q = about.unwrap() as usize;
            end.about = Some(q as i64);
            let (found, n) = look_for(r, w, p, q, b)?;
            end.found = Some(found.into());
            end.n = n;
        }
        "refuge" => {
            let (found, n) = refuge::looks_at(r, p, b);
            end.found = Some(found.into());
            end.n = Some(n);
        }
        "supplies" => {
            // (0 if they never got in)
            let inside = i64::from(r.snap.sim.H.b.data[p]) == b;
            let room = super::walk::arrival::food_room(r, p, b as i32)?;
            let s = &mut r.snap.sim;
            let got = if inside { f1(&s.world.b.food, bu).min(c(r, "pack_days", 5.0)?).min(room).max(0.0) } else { 0.0 };
            let s = &mut r.snap.sim;
            s.world.b.food.data[bu] = (f1(&s.world.b.food, bu) - got) as f32;
            s.H.food.data[p] = (f1(&s.H.food, p) + got) as f32;
            s.intents.of.0[k].1.got = got;
            end.found = Some(if got > 0.0 { "food" } else { "nothing" }.into());
            if got > 0.0 {
                r.log(Ev::new("scavenged").i("a", pi).i("bld", b).f("food", py_round(got, 1)).i("errand", id));
            } else {
                super::walk::arrival::mark_dry(r, w, p, bu);
            }
        }
        _ => {
            let (x, y) = (f1(&r.snap.sim.world.b.x, bu), f1(&r.snap.sim.world.b.y, bu));
            let near = c(r, "count_m", 200.0)?;
            end.n = Some(street_dead(r).filter(|z| (z.1 - x).hypot(z.2 - y) < near).count() as i64);
        }
    }
    let e = &mut r.snap.sim.intents.of.0[k].1;
    e.end = Some(end);
    e.stage = "back".into();
    e.detours = 0;
    head_for(r, w, g, p, base as i32, true)
}

/// `p` has come to `b` looking for `q`: what they find ("alive": they come back together; "safe":
/// there, and staying; "turned", "dead", or "gone"), and how many come back with them.
fn look_for(
    r: &mut Run,
    w: &mut World,
    p: usize,
    q: usize,
    b: i64,
) -> Result<(&'static str, Option<i64>)> {
    let (pi, qi) = (p as i64, q as i64);
    let here: Vec<usize> = emit::people_in(r, b).into_iter().map(|x| x as usize).collect();
    let s = &r.snap.sim;
    let h = &s.H;
    let (bx, by) = (f1(&s.world.b.x, b as usize), f1(&s.world.b.y, b as usize));
    let about = |x: f64, y: f64| (x - bx).hypot(y - by) < ABOUT_M;
    if h.alive.data[q] {
        if !here.contains(&q) {
            return Ok(("gone", None));
        }
        tally(r, "found");
        trust_adjust(r, qi, pi, 2.0, "came looking for me")?;
        owe(r, q, p, "came looking for me");
        emit::make_aware_src(r, q, emit::Src { from: pi, ..emit::Src::local(perceive::HOW_TOLD) }, None)?;
        // (it may have put them in a group)
        w.reindex_groups(r);
        let party = who_comes(r, w, q, &here);
        // found once is enough: nobody needs to go again
        put(&mut r.snap.sim.scout.sought.0, qi, SEARCHES);
        if party.is_empty() {
            return Ok(("safe", None));
        }
        for &f in &party {
            decide::leave_group(r, w, f, true, "")?;
            let s = &mut r.snap.sim;
            if s.H.mode.data[f] == M_INSIDE {
                s.b_occ.data[b as usize] -= 1;
            }
            s.actions.tow.data[f] = p as i32;
            let h = &mut s.H;
            h.mode.data[f] = M_WALK;
            h.b.data[f] = -1;
            h.floor.data[f] = 0;
            h.asleep.data[f] = false;
            h.moving.data[f] = true;
            h.rode.data[f] = -1;
            h.action.data[f] = A_SEEK_SAFE;
            w.towed.entry(p).or_default().push(f);
            if let Some(v) = w.in_b.get_mut(&(b as i32)) {
                v.retain(|&x| x != f);
            }
        }
        return Ok(("alive", Some(party.len() as i64)));
    }
    // the dead they became, about the place
    let z = &s.Z;
    let risen = (0..z.n as usize).find(|&k| z.alive.data[k] && i64::from(z.person.data[k]) == qi);
    let found = match risen {
        Some(k) if about(f1(&z.x, k), f1(&z.y, k)) => "turned",
        // the body (put down again, or one that never got up)
        None if about(f1(&h.x, q), f1(&h.y, q)) => "dead",
        _ => {
            // whoever is there may know
            let by = here.iter().copied().find(|&k| !h.asleep.data[k] && news::knows(r, k, q));
            let Some(by) = by else { return Ok(("gone", None)) };
            let turned = s.news.r#where.0.iter().any(|x| x.0 == qi && x.1 .2);
            news::told(r, p, q, by as i64)?;
            return Ok((if turned { "turned" } else { "dead" }, None));
        }
    };
    news::told(r, p, q, -1)?;
    Ok((found, None))
}

/// Who leaves with a scout who has found `q`: them and those of their household there with them;
/// nobody if one of them can't travel, or if others there depend on `q`, or if they have an
/// enclave's walls around them already.
fn who_comes(r: &Run, w: &World, q: usize, here: &[usize]) -> Vec<usize> {
    let s = &r.snap.sim;
    let h = &s.H;
    let (own, others): (Vec<usize>, Vec<usize>) = here.iter().partition(|&&k| h.hh.data[k] == h.hh.data[q]);
    let stuck = |k: usize| {
        !h.mobile.data[k]
            || s.actions.isolated.data[k]
            || (h.infected.data[k] && h.knows_bitten.data[k])
            || s.intents.of.0.iter().any(|x| x.0 == k as i64)
    };
    let led = decide::group_of(r, w, q)
        .is_some_and(|gr| gr.kind == "enclave" || (gr.leader == q as i64 && others.iter().any(|&k| gr.members.contains(&(k as i64)))));
    let and_q: Vec<usize> = others.iter().copied().chain([q]).collect();
    if led || own.iter().any(|&k| stuck(k)) || !super::mood::left_unminded(r, &and_q, q).is_empty() {
        return vec![];
    }
    own
}

// ------------------------------------------------------------------ home again

/// `Scout.chasers`: the dead on `p`'s heels.
pub(crate) fn chasers(r: &Run, p: usize) -> i64 {
    let z = &r.snap.sim.Z;
    (0..z.n as usize).filter(|&k| z.alive.data[k] && z.state.data[k] == Z_PURSUE && z.th.data[k] == p as i32).count()
        as i64
}

/// `Scout.closed`: the trip is over, one way or another.
pub(crate) fn closed(r: &mut Run, p: usize, e: &IntentsOfVal, outcome: &str) -> Result<()> {
    r.snap.sim.stealth.scouting.data[p] = false;
    if !["back", "chased"].contains(&outcome) {
        tally(r, "lost");
        return Ok(());
    }
    // a trip out they came back from teaches them something
    let trips = &mut r.snap.sim.stealth.trips.data[p];
    *trips = (*trips + 1).min(100);
    tally(r, outcome);
    report(r, p, e)
}

/// `Scout.report`: what they found changes things at home.
fn report(r: &mut Run, p: usize, e: &IntentsOfVal) -> Result<()> {
    let home: Vec<usize> = emit::people_in(r, e.base).into_iter().map(|q| q as usize).filter(|&q| q != p).collect();
    for &q in home.iter().take(30) {
        trust_adjust_x(r, q as i64, p as i64, 0.5, "went out to look", true)?;
    }
    let Some(end) = &e.end else { return Ok(()) };
    let everyone = || std::iter::once(p).chain(home.iter().copied());
    let found = end.found.as_deref().unwrap_or("");
    match e.why.as_deref().unwrap_or("") {
        "family" if found == "dead" || found == "turned" => {
            let lost = end.about.unwrap() as usize;
            for q in everyone().filter(|&q| r.snap.sim.H.hh.data[q] == r.snap.sim.H.hh.data[lost]).collect::<Vec<_>>() {
                if q != p {
                    news::told(r, q, lost, p as i64)?;
                }
                outcome::add_fear(r, q, 1.5);
            }
        }
        "refuge" => {
            refuge::tell(r, p, &home, end.to);
            let l = &mut r.snap.sim.scout.learned.0;
            match l.iter_mut().find(|x| x.0 == e.base) {
                Some(x) => {
                    if let Err(at) = x.1 .0.binary_search(&end.to) {
                        x.1 .0.insert(at, end.to);
                    }
                }
                None => l.push((e.base, Set(vec![end.to]))),
            }
            if found != "held" {
                for q in everyone() {
                    outcome::add_fear(r, q, 0.5);
                }
            }
        }
        "look" => {
            let n = end.n.unwrap_or(0);
            let d = if n >= 20 {
                0.7
            } else if n <= 2 {
                -0.7
            } else {
                0.0
            };
            for q in everyone() {
                let f = &mut r.snap.sim.H.fear.data[q];
                *f = (f64::from(*f) + d).clamp(0.0, 10.0) as f32;
            }
        }
        _ => {}
    }
    Ok(())
}
