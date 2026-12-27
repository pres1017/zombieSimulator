//! Back to ordinary life (Phase 3 D.1): what comes after the danger, for a community and for each
//! person in it, and how danger undoes it again.
//!
//! **A community** is a town with the country nearest to it. Every morning those in charge there
//! count: hardly any of the dead in the open, nobody bitten since yesterday, shops still supplied.
//! After enough such days running (few once the state has called the all-clear, many more where
//! nobody has and the Guard isn't there, `comeback`), people are told it is safe to go about (`place_opens`). The dead or bites
//! coming back close it again within the hour (`place_set_back`).
//!
//! **A person** takes that word in when it reaches them (a set, a phone, the people they are
//! with, in the end the neighbors) and comes back in three steps, [`life`]: [`EMERGENCY`] (the
//! decisions of `decide`, as ever), [`EASING`] (home, if home is safe; the shops and not the
//! ruins; no more moving on) and [`ORDINARY`] (their own week again, `routine`: work, school,
//! nights at home). How fast is `ease`, 0 to 1, which grows each quiet morning: by about a third
//! for someone whom it all passed by, by far less for someone afraid, hurt, grieving, away from
//! home, with family dead or missing, or thrown back before. Nothing is rolled back: griefs,
//! guilt, trust, wounds and what they know of the undead are where they were.
//!
//! **Danger** near someone, or a bite, puts them back at once to an emergency, with whoever of
//! their household is there, and `ease` to nothing: the days it takes to come back again, longer
//! each time, are what keeps anyone from going back and forth.
//!
//! Someone whose own home isn't safe can take up their days again from the house they are
//! staying at (`base`); once it is safe, they go home. Work and school are only gone to if they
//! are open that day (`open`): nothing of the dead about, and, at a school, staff who are back.
//!
//! The people are gone through once a day, communities and arrivals once an hour; every tick, only
//! whether anyone who has come back is in danger.

use crate::tick::hash::HashMap;
use std::collections::{BTreeMap, BTreeSet};

use super::decide::{self, World, A_STAY, RESIDENTIAL};
use super::routine::{Loc, Plans};
use super::social::{f1, world};
use super::{comeback, perceive, Ev, Run};
use crate::error::Result;
use crate::pop::sched::Doing;
use crate::rng::Generator;
use crate::state::codec::{Dict, Nd, Set};
use crate::state::generated::{RecoveryPlacesVal, Sim};

const M_INSIDE: i8 = 0;
const M_VEHICLE: i8 = 2;
const M_ESCAPED: i8 = 3;
const Z_CONTAINED: i8 = 6;

pub const EMERGENCY: i8 = 0;
pub const EASING: i8 = 1;
pub const ORDINARY: i8 = 2;

/// `ease` at which someone starts to live more easily.
const EASING_AT: f32 = 0.35;
/// The youngest whose life doesn't hang on a grown-up's.
const GROWN: i16 = 16;

/// What of coming back someone has behind them, as bits.
pub mod did {
    /// Knows it is safe to go about.
    pub const HEARD: u8 = 1;
    /// Has been living away from home.
    pub const AWAY: u8 = 2;
    pub const HOME: u8 = 4;
    pub const WORK: u8 = 8;
    pub const SCHOOL: u8 = 16;
    /// Couldn't get somewhere for want of a ride, and it was told.
    pub const NO_RIDE: u8 = 32;
}

/// How `p` lives now.
pub fn life(s: &Sim, p: usize) -> i8 {
    s.recovery.life.as_ref().map_or(EMERGENCY, |l| l.data[p])
}

/// Whether it is worth telling that `p` has no ride: once, for those who came back from the
/// outbreak.
pub(crate) fn first_no_ride(s: &mut Sim, p: usize) -> bool {
    match s.recovery.did.as_mut().filter(|_| s.H.aware.data[p]) {
        Some(d) => {
            let was = d.data[p];
            d.data[p] |= did::NO_RIDE;
            was & did::NO_RIDE == 0
        }
        None => true,
    }
}

/// Their days are ordinary ones: they have not heard of the outbreak, or have put it behind them.
pub fn ordinary(s: &Sim, p: usize) -> bool {
    !s.H.aware.data[p] || life(s, p) == ORDINARY
}

fn c(r: &Run, k: &str, d: f64) -> Result<f64> {
    r.cfg.f_opt(&format!("recovery.{k}"), d)
}

fn here(s: &Sim, p: usize) -> bool {
    s.H.alive.data[p] && s.H.mode.data[p] != M_ESCAPED
}

fn inside(s: &Sim, p: usize) -> bool {
    s.H.mode.data[p] == M_INSIDE && s.H.b.data[p] >= 0
}

/// The town (index) a point belongs to: the nearest.
pub(crate) fn nearest_town(s: &Sim, x: f64, y: f64) -> i32 {
    let d = |t: &crate::state::generated::WorldTownsItem| (t.x - x).hypot(t.y - y);
    let near = s.world.towns.iter().enumerate().min_by(|a, b| d(a.1).total_cmp(&d(b.1)));
    near.map_or(0, |x| x.0 as i32)
}

/// Each building's community (an index over the map, not state).
pub(crate) fn town_ix(r: &mut Run) {
    if r.town_of.is_empty() {
        let s = &r.snap.sim;
        let wb = &s.world.b;
        r.town_of = (0..wb.x.data.len()).map(|b| nearest_town(s, f1(&wb.x, b), f1(&wb.y, b))).collect();
    }
}

/// The community `p` is one of: their home's.
fn town_of(r: &Run, p: usize) -> usize {
    r.town_of[r.snap.sim.H.home.data[p] as usize] as usize
}

fn is_open(s: &Sim, town: usize) -> bool {
    let places = s.recovery.places.as_ref();
    places.is_some_and(|d| d.0.iter().any(|(k, v)| *k == town as i64 && v.opened >= 0))
}

/// A home someone could go back to: whole, and nothing of the dead in it or about it.
pub(crate) fn home_safe(r: &Run, b: i32) -> bool {
    b >= 0 && super::needs::calm(r, b as usize)
}

/// Is it at home that someone who is coming back should be, and are not? Their own home is safe,
/// and they are somewhere else.
pub(crate) fn should_go_home(r: &Run, p: usize) -> bool {
    let h = &r.snap.sim.H;
    life(&r.snap.sim, p) == EASING && h.b.data[p] != h.home.data[p] && home_safe(r, h.home.data[p])
}

// ------------------------------------------------------------------ communities

#[derive(Default, Clone)]
struct Count {
    free: i64,
    bitten: i64,
    living: i64,
    grown: i64,
    ordinary: i64,
}

fn count(r: &Run) -> Vec<Count> {
    let s = &r.snap.sim;
    let mut out = vec![Count::default(); s.world.towns.len().max(1)];
    for k in 0..s.Z.n as usize {
        if s.Z.alive.data[k] && s.Z.b.data[k] < 0 && s.Z.state.data[k] != Z_CONTAINED {
            out[nearest_town(s, f1(&s.Z.x, k), f1(&s.Z.y, k)) as usize].free += 1;
        }
    }
    for p in 0..s.H.n as usize {
        let n = &mut out[town_of(r, p)];
        let at = i64::from(s.H.bitten_tick.data[p]);
        n.bitten += i64::from(at > 0 && at > s.tick - s.ticks_per_day);
        if here(s, p) {
            n.living += 1;
            if s.H.age.data[p] >= GROWN && !s.H.dependent.data[p] {
                n.grown += 1;
                n.ordinary += i64::from(ordinary(s, p));
            }
        }
    }
    out
}

/// Shops with something coming in, and the taps or the grid working.
fn services(r: &Run) -> Result<bool> {
    let s = &r.snap.sim;
    Ok(s.supplies.level >= c(r, "place_supply", 0.25)? && (s.util.water_on || s.util.grid_up))
}

/// How many of the dead in the open still count as quiet.
fn quiet_free(r: &Run, n: &Count) -> Result<f64> {
    Ok(c(r, "place_free_min", 2.0)?.max(c(r, "place_free_frac", 0.0005)? * n.living as f64))
}

/// The morning's count: a quiet day more or none, and is it safe to go about?
fn communities(r: &mut Run) -> Result<()> {
    let counts = count(r);
    let on = services(r)?;
    let (soon, alone) = (c(r, "place_days", 2.0)? as i64, c(r, "place_days_alone", 8.0)? as i64);
    let over = r.snap.sim.recovery.on_tick >= 0;
    let least = c(r, "place_min_living", 25.0)? as i64;
    let tick = r.snap.sim.tick;
    let mut places = r.snap.sim.recovery.places.take().unwrap_or(Dict(vec![]));
    if places.0.is_empty() {
        places.0 =
            (0..counts.len()).map(|k| (k as i64, RecoveryPlacesVal { calm: 0, opened: -1, back: false })).collect();
    }
    let mut evs = vec![];
    let most = c(r, "place_back_share", 0.6)?;
    for (k, v) in &mut places.0 {
        let days = if over || comeback::held(r, *k) { soon } else { alone };
        let n = &counts[*k as usize];
        let quiet = on && n.bitten == 0 && n.free as f64 <= quiet_free(r, n)?;
        v.calm = if quiet { v.calm + 1 } else { 0 };
        if v.opened < 0 && v.calm >= days && n.living >= least {
            v.opened = tick;
            evs.push(said(r, "place_opens", *k).i("living", n.living).i("days", v.calm));
        } else if v.opened >= 0 && !v.back && n.grown > 0 && n.ordinary as f64 >= most * n.grown as f64 {
            v.back = true;
            evs.push(said(r, "place_resumes", *k).i("living", n.living).i("n", n.ordinary));
        }
    }
    r.snap.sim.recovery.places = Some(places);
    for ev in evs {
        r.log(ev);
    }
    Ok(())
}

pub(crate) fn said(r: &Run, kind: &str, town: i64) -> Ev {
    let name = r.snap.sim.world.towns.get(town as usize).map_or("the county", |t| t.name.as_str());
    let ev = Ev::new(kind).s("place", name);
    match r.snap.sim.world.towns.get(town as usize) {
        Some(t) => ev.i("x", t.x.round() as i64).i("y", t.y.round() as i64),
        None => ev,
    }
}

/// Every hour where people go about again: the dead in the street, or bites, and it is over.
fn watch(r: &mut Run) -> Result<()> {
    let counts = count(r);
    let on = services(r)?;
    let worse = c(r, "place_worse", 3.0)?;
    let bites = c(r, "place_bites", 2.0)? as i64;
    let mut shut = vec![];
    for (k, v) in &r.snap.sim.recovery.places.as_ref().unwrap().0 {
        let n = &counts[*k as usize];
        let why = if n.bitten >= bites {
            "people have been bitten"
        } else if n.free as f64 > worse * quiet_free(r, n)? {
            "the undead are back"
        } else if !on {
            "nothing gets through any more"
        } else {
            continue;
        };
        if v.opened >= 0 {
            shut.push((*k, n.free, n.bitten, why));
        }
    }
    for (k, free, n, why) in shut {
        let places = &mut r.snap.sim.recovery.places.as_mut().unwrap().0;
        let v = &mut places.iter_mut().find(|x| x.0 == k).unwrap().1;
        *v = RecoveryPlacesVal { calm: 0, opened: -1, back: false };
        r.log(said(r, "place_set_back", k).i("free", free).i("n", n).s("why", why));
        if let Some(open) = &mut r.snap.sim.recovery.open {
            open.0.retain(|&b| i64::from(r.town_of[b as usize]) != k);
        }
        stay_in(r, k as usize);
    }
    Ok(())
}

/// Word that it isn't over: whoever can be reached stays in from now on, on their guard. (The
/// others go on with their day until they see for themselves, or hear by the next morning.)
fn stay_in(r: &mut Run, town: usize) {
    if r.snap.sim.recovery.life.is_none() {
        return;
    }
    let phones = perceive::phones_ok(r);
    for p in 0..r.snap.sim.H.n as usize {
        if here(&r.snap.sim, p) && town_of(r, p) == town && (phones || perceive::has_set(r, p)) {
            on_guard(r, p);
        }
    }
}

fn on_guard(r: &mut Run, p: usize) {
    let s = &mut r.snap.sim;
    let re = &mut s.recovery;
    re.did.as_mut().unwrap().data[p] &= !did::HEARD;
    let ease = &mut re.ease.as_mut().unwrap().data[p];
    *ease = ease.min(EASING_AT);
    let l = &mut re.life.as_mut().unwrap().data[p];
    if *l == ORDINARY {
        *l = EASING;
        rethink(s, p);
    }
}

/// Theirs to decide again, from where they are.
fn rethink(s: &mut Sim, p: usize) {
    if s.H.action.data[p] == 0 {
        s.H.action.data[p] = A_STAY;
    }
    s.H.decide_now.data[p] = true;
}

// ------------------------------------------------------------------ people

/// 06:00 (`needs::daily`), after the state's own look at whether it is over.
pub(crate) fn daily(r: &mut Run, w: &mut Option<World>) -> Result<()> {
    if r.snap.sim.alert_tick < 0 || !r.cfg.b_or("recovery.ordinary_life", true)? {
        return Ok(());
    }
    town_ix(r);
    communities(r)?;
    let any = r.snap.sim.recovery.places.iter().flat_map(|d| &d.0).any(|x| x.1.opened >= 0);
    if !any && r.snap.sim.recovery.life.is_none() {
        return Ok(());
    }
    let n = r.snap.sim.H.n as usize;
    let re = &mut r.snap.sim.recovery;
    re.life.get_or_insert_with(|| Nd { shape: [n], data: vec![EMERGENCY; n] });
    re.ease.get_or_insert_with(|| Nd { shape: [n], data: vec![0.0; n] });
    re.setbacks.get_or_insert_with(|| Nd { shape: [n], data: vec![0; n] });
    re.did.get_or_insert_with(|| Nd { shape: [n], data: vec![0; n] });
    re.base.get_or_insert_with(|| Nd { shape: [n], data: vec![-1; n] });
    super::foster::morning(r)?;
    let mut g = Generator::from_state(r.snap.sim.recovery.rng.into());
    let res = morning(r, w, &mut g);
    r.snap.sim.recovery.rng = g.state().into();
    res?;
    let plans = r.plans.take();
    let res = plans.as_deref().map_or(Ok(()), |pl| open_doors(r, pl));
    r.plans = plans;
    res
}

fn morning(r: &mut Run, w: &mut Option<World>, g: &mut Generator) -> Result<()> {
    let n = r.snap.sim.H.n as usize;
    let phones = perceive::phones_ok(r);
    let towns = r.snap.sim.world.towns.len().max(1);
    let open: Vec<bool> = (0..towns).map(|k| is_open(&r.snap.sim, k)).collect();
    let rate = c(r, "ease_per_day", 0.34)?;
    // under one roof with someone who knows
    let told: BTreeSet<i32> = {
        let s = &r.snap.sim;
        let d = &s.recovery.did.as_ref().unwrap().data;
        (0..n).filter(|&p| d[p] & did::HEARD != 0 && here(s, p) && inside(s, p)).map(|p| s.H.b.data[p]).collect()
    };
    let known: HashMap<i64, usize> = r.snap.sim.news.knows.0.iter().enumerate().map(|(k, x)| (x.0, k)).collect();
    let on_errand: BTreeSet<i64> = r.snap.sim.intents.of.0.iter().map(|x| x.0).collect();
    let mut next = vec![EMERGENCY; n];
    for p in 0..n {
        if !here(&r.snap.sim, p) || !r.snap.sim.H.aware.data[p] {
            continue;
        }
        let now = life(&r.snap.sim, p);
        next[p] = now;
        let (b, home) = (r.snap.sim.H.b.data[p], r.snap.sim.H.home.data[p]);
        if now < ORDINARY && b != home {
            r.snap.sim.recovery.did.as_mut().unwrap().data[p] |= did::AWAY;
        }
        let safe_to_go_about = open[town_of(r, p)];
        let heard = r.snap.sim.recovery.did.as_ref().unwrap().data[p] & did::HEARD != 0;
        if heard != safe_to_go_about {
            let odds = if phones || perceive::has_set(r, p) {
                0.7
            } else if told.contains(&b) {
                0.9
            } else {
                0.2
            };
            if g.random() < odds {
                if safe_to_go_about {
                    r.snap.sim.recovery.did.as_mut().unwrap().data[p] |= did::HEARD;
                } else {
                    on_guard(r, p);
                    next[p] = life(&r.snap.sim, p);
                }
            }
            continue;
        }
        if !safe_to_go_about {
            continue;
        }
        if !well(&r.snap.sim, p) {
            // looked after first (`decide`: the clinic, water, food); no setback. A wound is no
            // reason to go on living as if the dead were at the door: home is where it heals
            let h = &r.snap.sim.H;
            let fed = h.hunger.data[p] <= 2.0 && h.thirst.data[p] <= 1.0 && !h.knows_bitten.data[p];
            let hurt = fed && can_be_moved(&r.snap.sim, p) && quiet_about(r, p);
            next[p] = if hurt { EASING } else { now.min(EASING) };
            continue;
        }
        if !quiet_about(r, p) {
            continue;
        }
        let up = rate * pace(r, p, &known) * g.uniform(0.7, 1.3)?;
        let s = &mut r.snap.sim;
        let ease = &mut s.recovery.ease.as_mut().unwrap().data[p];
        // (ready since yesterday, and still at someone else's)
        let lingers = *ease >= 1.0;
        *ease = (*ease + up as f32).min(1.0);
        let ease = *ease;
        let raid = s.H.group.data[p] >= 0 && s.H.action.data[p] == decide::A_RAID;
        let free = !s.H.moving.data[p] && !raid && !on_errand.contains(&(p as i64));
        next[p] = if now == ORDINARY || (ease >= 1.0 && free && (settled(r, p).is_some() || lingers && goes_home(r, p)))
        {
            ORDINARY
        } else if ease >= EASING_AT {
            EASING
        } else {
            now
        };
    }
    // the young live as the grown-ups of their household do: never ahead of them, and not long
    // behind (they have to be fetched from where they are)
    for p in 0..n {
        let s = &r.snap.sim;
        let h = &s.H;
        let heard = s.recovery.did.as_ref().unwrap().data[p] & did::HEARD != 0;
        if !heard || !here(s, p) || !(h.dependent.data[p] || h.age.data[p] < GROWN) {
            continue;
        }
        let with = h.hh_members[h.hh.data[p] as usize].iter().map(|&q| q as usize).any(|q| {
            h.age.data[q] >= 18 && !h.dependent.data[q] && here(s, q) && next[q] == ORDINARY && s.H.aware.data[q]
        });
        if !with {
            next[p] = next[p].min(EASING);
        } else if can_be_moved(s, p)
            && !h.moving.data[p]
            && quiet_about(r, p)
            && (settled(r, p).is_some() || goes_home(r, p))
        {
            next[p] = ORDINARY;
        }
    }
    let mut came_home: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    for p in 0..n {
        let now = life(&r.snap.sim, p);
        if next[p] == ORDINARY && now != ORDINARY {
            let base = settled(r, p).unwrap_or(-1);
            take_up(r, w, p, base)?;
        } else if next[p] != now {
            r.snap.sim.recovery.life.as_mut().unwrap().data[p] = next[p];
            if now == ORDINARY {
                rethink(&mut r.snap.sim, p);
            } else {
                r.snap.sim.H.decide_now.data[p] = true;
            }
        }
        // whose home is safe again needs nobody else's
        let home = r.snap.sim.H.home.data[p];
        if r.snap.sim.recovery.base.as_ref().unwrap().data[p] >= 0 && home_safe(r, home) {
            r.snap.sim.recovery.base.as_mut().unwrap().data[p] = -1;
        }
        let s = &r.snap.sim;
        let d = s.recovery.did.as_ref().unwrap().data[p];
        if next[p] > EMERGENCY && d & did::AWAY != 0 && d & did::HOME == 0 && s.H.b.data[p] == home {
            came_home.entry(s.H.hh.data[p]).or_default().push(p);
        }
    }
    for people in came_home.into_values() {
        for &p in &people {
            let d = &mut r.snap.sim.recovery.did.as_mut().unwrap().data[p];
            *d = *d & !did::AWAY | did::HOME;
        }
        let h = &r.snap.sim.H;
        let a = *people.iter().max_by_key(|&&p| h.age.data[p]).unwrap();
        let ev = Ev::new("home_again").i("a", a as i64).i("bld", i64::from(h.home.data[a]));
        r.log(ev.raw("people", ids(&people)));
    }
    Ok(())
}

fn ids(people: &[usize]) -> String {
    super::encounter::jl(people.iter().map(|p| p.to_string()))
}

/// Fit for an ordinary day: no bite they know of, no bad wound, fed, not locked away.
fn well(s: &Sim, p: usize) -> bool {
    let h = &s.H;
    !(h.patient.data[p]
        || s.actions.isolated.data[p]
        || s.actions.concealed.data[p]
        || (h.infected.data[p] && h.knows_bitten.data[p])
        || h.wound_inf.data[p]
        || h.injury.data[p] > 2.5
        || h.hunger.data[p] > 2.0
        || h.thirst.data[p] > 1.0)
}

/// A child nobody keeps in a bed or behind a locked door can be brought home, hurt or not.
fn can_be_moved(s: &Sim, p: usize) -> bool {
    let h = &s.H;
    !(h.patient.data[p] || s.actions.isolated.data[p] || s.actions.concealed.data[p] || h.infected.data[p])
        && h.hunger.data[p] <= 3.0
        && h.thirst.data[p] <= 1.5
}

/// Nothing of the dead near where they are.
fn quiet_about(r: &Run, p: usize) -> bool {
    let s = &r.snap.sim;
    if inside(s, p) {
        super::needs::calm(r, s.H.b.data[p] as usize)
    } else {
        decide::z_far(r, decide::cell(r, f1(&s.H.x, p), f1(&s.H.y, p))) == 0
    }
}

/// Where they would live ordinary days from, if they are there: -1 their own home; the house they
/// are staying at, if their own isn't safe. None: nowhere yet.
fn settled(r: &Run, p: usize) -> Option<i32> {
    let s = &r.snap.sim;
    let (b, home) = (s.H.b.data[p], s.H.home.data[p]);
    if !inside(s, p) {
        None
    } else if b == home {
        Some(-1)
    } else {
        (!home_safe(r, home) && RESIDENTIAL.contains(&s.world.b.r#type.data[b as usize])).then_some(b)
    }
}

/// They are under a roof that isn't theirs, for no reason any more: their own week takes them home.
fn goes_home(r: &Run, p: usize) -> bool {
    let s = &r.snap.sim;
    inside(s, p) && home_safe(r, s.H.home.data[p])
}

/// How fast someone comes back, 1 for a steady person whom it all passed by.
fn pace(r: &Run, p: usize, known: &HashMap<i64, usize>) -> f64 {
    let s = &r.snap.sim;
    let h = &s.H;
    let mut f = 0.7 + 0.06 * f1(&h.nerve, p);
    f *= 1.0 - f1(&h.fear, p) / 12.0;
    f /= 1.0 + f1(&s.mood.shock, p) / 2.0;
    f /= 1.0 + f64::from(s.recovery.setbacks.as_ref().unwrap().data[p]);
    let (mut dead, mut apart) = (false, false);
    for &q in &h.hh_members[h.hh.data[p] as usize] {
        let qu = q as usize;
        if qu == p {
            continue;
        }
        let knows = known.get(&q).is_some_and(|&k| s.news.knows.0[k].1 .0.binary_search(&(p as i64)).is_ok());
        if !h.alive.data[qu] && knows {
            dead = true;
        } else if !here(s, qu) || (h.b.data[qu] != h.b.data[p] && life(s, qu) != ORDINARY) {
            apart = true;
        }
    }
    f *= if dead { 0.5 } else { 1.0 };
    f *= if apart { 0.7 } else { 1.0 };
    f *= if h.b.data[p] != h.home.data[p] { 0.7 } else { 1.0 };
    f *= if h.injury.data[p] > 1.0 { 0.6 } else { 1.0 };
    f.max(0.05)
}

/// Their own week again, from tomorrow's hours on.
fn take_up(r: &mut Run, w: &mut Option<World>, p: usize, base: i32) -> Result<()> {
    let gid = i64::from(r.snap.sim.H.group.data[p]);
    let groups = &r.snap.sim.social.groups.0;
    if gid >= 0 && groups.iter().any(|x| x.0 == gid && x.1.kind != "family") {
        let w = world(r, w)?;
        decide::leave_group(r, w, p, true, "")?;
    }
    let s = &mut r.snap.sim;
    s.recovery.life.as_mut().unwrap().data[p] = ORDINARY;
    s.recovery.base.as_mut().unwrap().data[p] = base;
    s.H.action.data[p] = 0;
    s.H.asleep.data[p] = false;
    s.H.decide_now.data[p] = false;
    Ok(())
}

/// Which of the places people's weeks take them to are open today.
fn open_doors(r: &mut Run, pl: &Plans) -> Result<()> {
    let tpd = r.snap.sim.ticks_per_day as f64;
    let after = (c(r, "school_days", 2.0)? * tpd) as i64;
    let share = c(r, "school_staff", 0.25)?;
    let before = r.snap.sim.recovery.open.take().unwrap_or(Set(vec![]));
    let mut open = vec![];
    let mut schools = vec![];
    for site in pl.sites() {
        let (b, s) = (site.building as usize, &r.snap.sim);
        let since = s.recovery.places.as_ref().unwrap().0.iter().find(|x| x.0 == i64::from(r.town_of[b]));
        let Some(since) = since.map(|x| x.1.opened).filter(|&t| t >= 0) else { continue };
        if !super::needs::calm(r, b) || (site.home && s.b_occ.data[b] == 0) {
            continue;
        }
        if site.school {
            let staff: Vec<usize> = site.staff.iter().map(|&q| q as usize).filter(|&q| here(s, q)).collect();
            let back = staff.iter().filter(|&&q| ordinary(s, q)).count();
            if s.tick - since < after || (back as f64) < (share * staff.len() as f64).max(1.0) {
                continue;
            }
            if before.0.binary_search(&(b as i64)).is_err() {
                schools.push((b as i64, back as i64));
            }
        }
        open.push(b as i64);
    }
    r.snap.sim.recovery.open = Some(Set(open));
    for (b, n) in schools {
        r.log(Ev::new("school_reopens").i("bld", b).i("n", n));
    }
    Ok(())
}

// ------------------------------------------------------------------ through the day

/// Every hour (`needs::step`).
pub(crate) fn hourly(r: &mut Run) -> Result<()> {
    if !r.snap.sim.recovery.places.iter().flat_map(|d| &d.0).any(|x| x.1.opened >= 0) {
        return Ok(());
    }
    town_ix(r);
    watch(r)?;
    let plans = r.plans.take();
    if let (Some(pl), true) = (plans.as_deref(), r.snap.sim.recovery.life.is_some()) {
        first_days(r, pl);
    }
    r.plans = plans;
    Ok(())
}

/// Who is at work or at school for the first time since.
fn first_days(r: &mut Run, pl: &Plans) {
    let s = &r.snap.sim;
    let m = pl.native.week_minute_at(s.tick);
    let mut at: BTreeMap<(i32, bool), Vec<usize>> = BTreeMap::new();
    for p in 0..s.H.n as usize {
        if life(s, p) != ORDINARY || !inside(s, p) || s.H.b.data[p] == s.H.home.data[p] {
            continue;
        }
        let Some(b) = pl.plan_of(p, s.tick).block_at(m) else { continue };
        if pl.want(p, s.tick).0 != Loc::In(s.H.b.data[p]) {
            continue;
        }
        let school = match b.doing {
            Doing::Work => false,
            Doing::School | Doing::ExtendedCare | Doing::Childcare | Doing::College => true,
            _ => continue,
        };
        let bit = if school { did::SCHOOL } else { did::WORK };
        if s.recovery.did.as_ref().unwrap().data[p] & bit == 0 {
            at.entry((s.H.b.data[p], school)).or_default().push(p);
        }
    }
    for ((b, school), people) in at {
        for &p in &people {
            r.snap.sim.recovery.did.as_mut().unwrap().data[p] |= if school { did::SCHOOL } else { did::WORK };
        }
        let ev = if school { Ev::new("back_to_school") } else { Ev::new("back_to_work") };
        r.log(ev.i("bld", i64::from(b)).i("n", people.len() as i64).raw("people", ids(&people)));
    }
}

/// Every tick, before anyone decides: whoever has come back, some of the way or all of it, and is
/// in danger, is in the middle of it again, with those of their household there.
pub(crate) fn interrupted(r: &mut Run) {
    if r.snap.sim.recovery.life.is_none() {
        return;
    }
    let mut hit: BTreeMap<usize, &'static str> = BTreeMap::new();
    let day = !super::emit::is_night(r);
    {
        let s = &r.snap.sim;
        let h = &s.H;
        for p in 0..h.n as usize {
            if life(s, p) == EMERGENCY || !here(s, p) {
                continue;
            }
            // (one of them somewhere down the road is for the Guard; driving past one too)
            let near = match (inside(s, p), h.mode.data[p]) {
                (true, _) => 0.0,
                (_, M_VEHICLE) => 4.0,
                _ => 0.5,
            };
            // seen from a window: in the street outside, by day
            let outside = day && inside(s, p) && !h.asleep.data[p] && {
                let c = decide::cell(r, f1(&h.x, p), f1(&h.y, p));
                s.z_cnt3.data[c] > 0.0
            };
            let why = if s.threat.data[p] > near || outside {
                "the undead"
            } else if h.infected.data[p] && h.knows_bitten.data[p] {
                "bitten"
            } else if h.thirst.data[p] > 1.5 {
                "no water"
            } else if h.hunger.data[p] > 3.0 {
                "no food"
            } else {
                continue;
            };
            hit.insert(p, why);
        }
        let first: Vec<(usize, &str)> = hit.iter().map(|(p, w)| (*p, *w)).collect();
        for (p, why) in first {
            for &q in &h.hh_members[h.hh.data[p] as usize] {
                let q = q as usize;
                let with = h.b.data[p] >= 0 && h.b.data[q] == h.b.data[p]
                    || h.veh.data[p] >= 0 && h.veh.data[q] == h.veh.data[p];
                if with && here(s, q) && life(s, q) != EMERGENCY {
                    hit.entry(q).or_insert(why);
                }
            }
        }
    }
    if hit.is_empty() {
        return;
    }
    // told once for everyone in the same place
    let mut told: BTreeMap<(i32, i32, &str), Vec<usize>> = BTreeMap::new();
    for (p, why) in hit {
        let s = &mut r.snap.sim;
        let re = &mut s.recovery;
        let l = &mut re.life.as_mut().unwrap().data[p];
        let was = std::mem::replace(l, EMERGENCY);
        re.ease.as_mut().unwrap().data[p] = 0.0;
        re.did.as_mut().unwrap().data[p] &= did::HEARD | did::AWAY;
        re.base.as_mut().unwrap().data[p] = -1;
        rethink(s, p);
        if was == ORDINARY {
            let n = &mut s.recovery.setbacks.as_mut().unwrap().data[p];
            *n = (*n + 1).min(9);
            let b = s.H.b.data[p];
            told.entry((b, if b >= 0 { -1 } else { p as i32 }, why)).or_default().push(p);
        }
    }
    for ((b, _, why), people) in told {
        let mut ev = Ev::new("set_back").raw("people", ids(&people)).s("why", why);
        if b >= 0 {
            ev = ev.i("bld", i64::from(b));
        }
        r.log(ev);
    }
}

/// Where the plans of those who live ordinary days again put them, as things are: `routine` asks
/// at every trip.
pub(crate) struct Back {
    life: Vec<i8>,
    base: Vec<i32>,
    open: Vec<bool>,
}

impl Back {
    pub fn of(s: &Sim) -> Option<Back> {
        let re = &s.recovery;
        let life = re.life.as_ref()?;
        let mut open = vec![false; s.world.n_b as usize];
        re.open.iter().flat_map(|o| &o.0).for_each(|&b| open[b as usize] = true);
        Some(Back { life: life.data.clone(), base: re.base.as_ref()?.data.clone(), open })
    }

    /// `at`: what the plan says. At home while the place is shut; and home is where they stay.
    pub fn place(&self, p: usize, home: i32, at: Loc) -> Loc {
        if self.life[p] != ORDINARY {
            return at;
        }
        let base = if self.base[p] >= 0 { self.base[p] } else { home };
        match at {
            Loc::In(b) if b == home || !self.open[b as usize] => Loc::In(base),
            x => x,
        }
    }
}
