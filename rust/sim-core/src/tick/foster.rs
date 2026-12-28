//! Children with no grown-up of theirs left are taken in for good (Phase 4C).
//!
//! Once people are told that it is safe to go about, every morning: a child whose whole household
//! of grown-ups is dead goes to family elsewhere in the county; to a grown-up they have been
//! staying with; or to the nearest who will. Brothers and sisters stay together. From then on it is
//! their household and their home, in the state and in the weekly plans, so that whatever a
//! household does for a child is done for them too: fetched, seen to school, taken to safety.
//!
//! One whose parents got away over the county line is not taken in: they may come back.

use std::collections::BTreeMap;

use super::routine::Plans;
use super::social::f1;
use super::{perceive, recovery, Ev, Run};
use crate::error::Result;
use crate::state::generated::Sim;

const M_ESCAPED: i8 = 3;
const M_INSIDE: i8 = 0;

/// Old enough to live on their own (as `recovery`).
const GROWN: i16 = 16;
/// Old enough to bring up somebody else's.
const KEEPER: i16 = 21;
/// How far word of a child without anybody goes, m.
const NEAR_M: f64 = 4000.0;
/// The most one household takes in.
const MOST: usize = 5;

fn here(s: &Sim, p: usize) -> bool {
    s.H.alive.data[p] && s.H.mode.data[p] != M_ESCAPED
}

/// Could they bring up a child: grown, well enough, over the worst of it, and in a home that is safe?
fn could(r: &Run, p: usize) -> bool {
    let s = &r.snap.sim;
    let h = &s.H;
    here(s, p)
        && h.age.data[p] >= KEEPER
        && !h.dependent.data[p]
        && !h.patient.data[p]
        && !h.infected.data[p]
        && !s.actions.isolated.data[p]
        && (recovery::life(s, p) >= recovery::EASING || !h.aware.data[p])
        && recovery::home_safe(r, h.home.data[p])
}

/// Who takes them in, and what they are to them.
fn keeper(r: &mut Run, kids: &[usize], taken: &BTreeMap<i32, usize>) -> Option<(usize, &'static str)> {
    let hh = r.snap.sim.H.hh.data[kids[0]];
    let room = |r: &Run, p: usize| {
        let q = r.snap.sim.H.hh.data[p];
        q != hh && taken.get(&q).copied().unwrap_or(0) + kids.len() <= MOST
    };
    // family, the most of them any of the children has a tie to
    let mut kin: BTreeMap<usize, usize> = BTreeMap::new();
    for &k in kids {
        for q in perceive::family_of(r, k) {
            *kin.entry(q).or_default() += 1;
        }
    }
    let kin = kin.into_iter().filter(|x| could(r, x.0) && room(r, x.0));
    if let Some((p, _)) = kin.max_by_key(|x| (x.1, std::cmp::Reverse(x.0))) {
        return Some((p, "family"));
    }
    let h = &r.snap.sim.H;
    let kind = |p: usize| f1(&h.compassion, p);
    let best = |all: Vec<usize>| all.into_iter().max_by(|&a, &b| kind(a).total_cmp(&kind(b)).then(b.cmp(&a)));
    // whoever they have been staying with
    let with = |p: usize| {
        kids.iter().any(|&k| {
            h.group.data[k] >= 0 && h.group.data[k] == h.group.data[p]
                || h.mode.data[k] == M_INSIDE && h.b.data[k] >= 0 && h.b.data[k] == h.b.data[p]
        })
    };
    let n = h.n as usize;
    if let Some(p) = best((0..n).filter(|&p| with(p) && could(r, p) && room(r, p)).collect()) {
        return Some((p, "stayed_with"));
    }
    // and else a neighbor who cannot leave it at that
    let wb = &r.snap.sim.world.b;
    let home = h.home.data[kids[0]] as usize;
    let far = |p: usize| {
        let b = h.home.data[p] as usize;
        (f1(&wb.x, b) - f1(&wb.x, home)).hypot(f1(&wb.y, b) - f1(&wb.y, home))
    };
    (0..n)
        .filter(|&p| kind(p) >= 6.0 && far(p) <= NEAR_M && could(r, p) && room(r, p))
        .min_by(|&a, &b| far(a).total_cmp(&far(b)).then(a.cmp(&b)))
        .map(|p| (p, "neighbor"))
}

/// Every morning where people go about again.
pub(super) fn morning(r: &mut Run) -> Result<()> {
    if !r.cfg.b_or("recovery.taken_in_for_good", true)? {
        return Ok(());
    }
    let mut alone: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    let mut taken: BTreeMap<i32, usize> = BTreeMap::new();
    let plans = r.plans.take();
    let Some(mut pl) = plans else { return Ok(()) };
    {
        let s = &r.snap.sim;
        let h = &s.H;
        for k in (0..h.n as usize).filter(|&k| here(s, k) && h.age.data[k] < GROWN) {
            let hh = h.hh.data[k];
            if pl.born_to(k) != hh {
                *taken.entry(hh).or_default() += 1;
            }
            let heard = s.recovery.did.as_ref().is_some_and(|d| d.data[k] & recovery::did::HEARD != 0);
            let own =
                |&q: &i64| h.alive.data[q as usize] && h.age.data[q as usize] >= 18 && !h.dependent.data[q as usize];
            if heard && !h.patient.data[k] && !h.infected.data[k] && !h.hh_members[hh as usize].iter().any(own) {
                alone.entry(hh).or_default().push(k);
            }
        }
    }
    for (_, kids) in alone {
        let Some((p, how)) = keeper(r, &kids, &taken) else { continue };
        let h = &mut r.snap.sim.H;
        let (hh, home) = (h.hh.data[p], h.home.data[p]);
        *taken.entry(hh).or_default() += kids.len();
        for &k in &kids {
            h.hh_members[h.hh.data[k] as usize].retain(|&q| q != k as i64);
            let to = &mut h.hh_members[hh as usize];
            to.push(k as i64);
            to.sort_unstable();
            (h.hh.data[k], h.home.data[k]) = (hh, home);
            h.decide_now.data[k] = true;
        }
        pl.follow(&r.snap.sim);
        let people = super::encounter::jl(kids.iter().map(|k| k.to_string()));
        let ev = Ev::new("for_good").i("a", p as i64).raw("people", people).i("bld", i64::from(home));
        r.log(ev.s("how", how));
    }
    r.plans = Some(pl);
    Ok(())
}

impl Plans {
    /// The household someone was in when it all began.
    fn born_to(&self, p: usize) -> i32 {
        self.first_hh.get(&(p as u32)).copied().unwrap_or(self.pop.people[p].household as i32)
    }

    /// Whoever lives in another household than the plans were made for is planned for there.
    pub(super) fn follow(&mut self, s: &Sim) {
        for p in 0..self.pop.people.len() {
            let (hh, was) = (s.H.hh.data[p], self.pop.people[p].household as i32);
            if hh == was {
                continue;
            }
            self.first_hh.entry(p as u32).or_insert(was);
            self.pop.households[was as usize].members.retain(|&q| q != p as u32);
            let to = &mut self.pop.households[hh as usize];
            to.members.push(p as u32);
            to.members.sort_unstable();
            self.pop.people[p].household = hh as u32;
            self.pop.people[p].home = s.H.home.data[p];
        }
    }
}
