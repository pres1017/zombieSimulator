//! The start week: one-off exceptions next to the ordinary recurring week.
//!
//! B3b.3 writes the hospital stays into the weekly plans (`care::hospitalize_all`) and repairs
//! the households around them: a patient's overlapping work goes, a child may get another carer,
//! a backup or a relief worker steps in. Those plans are right for the start week only. The
//! native start therefore keeps both: the *ordinary* schedule (B3b.2's, before any admission)
//! recurs every week, and the *start-week* schedule (the cast's) holds for a person only until
//! the stays that changed their week are over ([`Native::until`]). [`Native::now`] answers, for
//! any person and tick, where the plans put them and which of the three gave the answer:
//! the stay itself, the start week's exception, or the ordinary week.

use std::collections::{BTreeMap, BTreeSet};

use super::{Native, Stay};
use crate::pop::sched::{Block, CareLink, Doing, Place, Schedule, WEEK};
use crate::pop::Population;

/// What answered a lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// a one-off hospital stay, admitted and not yet discharged
    Stay,
    /// the start week's plan (an exception still in force)
    StartWeek,
    /// the ordinary recurring week
    Ordinary,
}

/// Where the plans put someone at a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    pub place: Place,
    /// None: at home, no block
    pub doing: Option<Doing>,
    pub source: Source,
}

/// Care links by child (each schedule keeps them sorted by child, then start).
fn links_by_child(s: &Schedule) -> BTreeMap<u32, Vec<CareLink>> {
    let mut m: BTreeMap<u32, Vec<CareLink>> = BTreeMap::new();
    for l in &s.care {
        m.entry(l.child).or_default().push(*l);
    }
    m
}

/// The people whose start week differs from the ordinary week (plan, job, care links or
/// backup), and until which tick each one's exception holds: the latest discharge among the
/// stays that touch them (their own; their household's; a carer or backup of theirs or of a
/// child they care for; the patients whose children they took over). Someone touched by no
/// stay in particular (a relief worker, a child moved from a center over ratio) keeps the
/// start week until the last stay ends.
pub fn until(pop: &Population, ordinary: &Schedule, week: &Schedule, stays: &[Stay]) -> Vec<(u32, i64)> {
    let n = pop.n();
    let hh = |p: u32| pop.people[p as usize].household;
    let last = stays.iter().map(|s| s.discharged).max().unwrap_or(0);
    // each patient's latest discharge
    let mut out_at: BTreeMap<u32, i64> = BTreeMap::new();
    for s in stays {
        let e = out_at.entry(s.person).or_insert(s.discharged);
        *e = (*e).max(s.discharged);
    }
    let backups = |s: &Schedule| -> BTreeMap<u32, Vec<u32>> {
        let mut m: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for &(c, a) in &s.backups {
            m.entry(c).or_default().push(a);
        }
        m
    };
    let (bo, bw) = (backups(ordinary), backups(week));
    let (lo, lw) = (links_by_child(ordinary), links_by_child(week));
    // per household: the patients living there; per child: their carers and backups (both weeks)
    let mut patients_in: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &p in out_at.keys() {
        patients_in.entry(hh(p)).or_default().push(p);
    }
    let mut carers_of: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    let mut cared_by: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for l in ordinary.care.iter().chain(&week.care) {
        carers_of.entry(l.child).or_default().insert(l.carer);
        cared_by.entry(l.carer).or_default().insert(l.child);
    }
    for (c, a) in bo.iter().chain(&bw) {
        for &x in a {
            carers_of.entry(*c).or_default().insert(x);
            cared_by.entry(x).or_default().insert(*c);
        }
    }
    let mut res = vec![];
    for p in 0..n as u32 {
        let differs = ordinary.plans[p as usize] != week.plans[p as usize]
            || lo.get(&p) != lw.get(&p)
            || bo.get(&p) != bw.get(&p);
        if !differs {
            continue;
        }
        // households this person's week is tied to: their own, and those of the children they
        // care for (either week)
        let mut households: BTreeSet<u32> = BTreeSet::from([hh(p)]);
        for &c in cared_by.get(&p).into_iter().flatten() {
            households.insert(hh(c));
        }
        let mut linked: Vec<i64> = vec![];
        for h in &households {
            for &q in patients_in.get(h).into_iter().flatten() {
                linked.push(out_at[&q]);
            }
        }
        // patients who care for this person, or for a child this person cares for
        let mut kids: BTreeSet<u32> = cared_by.get(&p).cloned().unwrap_or_default();
        kids.insert(p);
        for k in kids {
            for c in carers_of.get(&k).into_iter().flatten() {
                if let Some(&t) = out_at.get(c) {
                    linked.push(t);
                }
            }
        }
        res.push((p, linked.into_iter().max().unwrap_or(last)));
    }
    res
}

impl Native {
    /// The minute of the week at a tick (the start minute plus whole elapsed minutes).
    pub fn week_minute_at(&self, tick: i64) -> u32 {
        let m = (f64::from(self.minute) + tick as f64 * self.dt_min).floor() as i64;
        m.rem_euclid(i64::from(WEEK)) as u32
    }

    /// Until which tick a person's start-week exception holds (None: they have none).
    pub fn exception_until(&self, person: u32) -> Option<i64> {
        self.until.binary_search_by_key(&person, |x| x.0).ok().map(|k| self.until[k].1)
    }

    /// The stay a person is in at a tick, if any.
    /// The stays are sorted by person, then admission ([`super::stays`]; checked on decode).
    pub fn stay_at(&self, person: u32, tick: i64) -> Option<&Stay> {
        let lo = self.stays.partition_point(|s| s.person < person);
        self.stays[lo..].iter().take_while(|s| s.person == person).find(|s| s.admitted <= tick && tick < s.discharged)
    }

    /// Where the plans put a person at a tick (`week`: the start-week schedule, the cast's).
    pub fn now(&self, week: &Schedule, person: u32, tick: i64) -> Now {
        if let Some(s) = self.stay_at(person, tick) {
            return Now { place: Place::Building(s.building), doing: Some(Doing::Hospital), source: Source::Stay };
        }
        let m = self.week_minute_at(tick);
        let from = |b: Option<&Block>, source| Now {
            place: b.map_or(Place::Home, |b| b.place),
            doing: b.map(|b| b.doing),
            source,
        };
        if self.exception_until(person).is_some_and(|u| tick < u) {
            // a hospital block outside the stay is the stay's weekly shadow: not an exception
            match week.plans[person as usize].block_at(m) {
                Some(b) if b.doing == Doing::Hospital => {}
                b => return from(b, Source::StartWeek),
            }
        }
        from(self.ordinary.plans[person as usize].block_at(m), Source::Ordinary)
    }

    /// A child's carers at a tick: the care links covering that minute of the week that is in
    /// force for the child (start week while their exception holds, else the ordinary week).
    pub fn carers_at(&self, week: &Schedule, child: u32, tick: i64) -> (Vec<CareLink>, Source) {
        let m = self.week_minute_at(tick);
        let (s, src) = if self.exception_until(child).is_some_and(|u| tick < u) {
            (week, Source::StartWeek)
        } else {
            (&self.ordinary, Source::Ordinary)
        };
        let covers =
            |l: &CareLink| Block { start: l.start, len: l.len, place: Place::Home, doing: Doing::Handoff }.covers(m);
        (s.care.iter().filter(|l| l.child == child && covers(l)).copied().collect(), src)
    }
}
