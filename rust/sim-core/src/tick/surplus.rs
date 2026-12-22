//! Word of enclaves with food to spare: who has heard of it, as of when, from whom.
//!
//! An enclave trades away food only beyond what it keeps back for its own people ([`KEEP_DAYS`] a
//! head). Nobody elsewhere can know who has that much, so the word travels: an enclave that
//! broadcasts says so on the air (`social::radio_hour`), people in the same building pass on what
//! they last heard (`social::gossip`), a runner comes home with what they were told at the gate, and
//! someone who leaves an enclave knows how it stood. Every report keeps the tick it is about: the
//! latest wins, and an old one is only an old one.

use super::decide::{ftf, World};
use super::rule::{alive_members, at, grp};
use super::Run;
use crate::state::codec::Dict;

/// what an enclave keeps back before it trades any food away, days a head
pub(crate) const KEEP_DAYS: f64 = 45.0;
/// word older than this is not passed on, and nobody sets out on it
pub(crate) const STALE_DAYS: i64 = 14;

/// (as of tick, person-days to spare, from whom: -1 = saw it themselves, or was told at the gate)
pub(crate) type Report = (i64, i64, i64);

/// What enclave `gid` could trade away now, person-days (below 0: short of what it keeps back).
pub(crate) fn spare(r: &Run, w: &World, gid: i64) -> f64 {
    let Some(gr) = grp(r, w, gid).filter(|x| x.base_b >= 0) else { return 0.0 };
    ftf(r.snap.sim.world.b.food.data[gr.base_b as usize]) - KEEP_DAYS * alive_members(r, gr).len().max(1) as f64
}

/// What `p` last heard of the enclave at `b`.
pub(crate) fn heard(r: &Run, p: usize, b: i64) -> Option<Report> {
    let d = &r.snap.sim.social.stocked.as_ref()?.0;
    let k = d.binary_search_by_key(&(p as i64), |x| x.0).ok()?;
    d[k].1 .0.iter().find(|x| x.0 == b).map(|x| x.1)
}

/// `p` hears `rep` of the enclave at `b`: kept if it is newer than what they had. That a place has
/// nothing to spare is news only to someone who thought it had. Whether it was news.
pub(crate) fn hear(r: &mut Run, p: usize, b: i64, rep: Report) -> bool {
    match heard(r, p, b) {
        Some(old) if old.0 >= rep.0 => return false,
        None if rep.1 <= 0 => return false,
        _ => {}
    }
    let d = &mut r.snap.sim.social.stocked.get_or_insert_with(|| Dict(vec![])).0;
    let k = match d.binary_search_by_key(&(p as i64), |x| x.0) {
        Ok(k) => k,
        Err(k) => {
            d.insert(k, (p as i64, Dict(vec![])));
            k
        }
    };
    let of = &mut d[k].1 .0;
    match of.binary_search_by_key(&b, |x| x.0) {
        Ok(j) => of[j].1 = rep,
        Err(j) => of.insert(j, (b, rep)),
    }
    true
}

/// What `p` knows for themselves: how things stand in the enclave they are at home in.
fn own(r: &Run, w: &World, p: usize) -> Option<(i64, Report)> {
    let gid = i64::from(r.snap.sim.H.group.data[p]);
    let gr = grp(r, w, gid).filter(|x| x.kind == "enclave" && at(r, p, x.base_b))?;
    Some((gr.base_b, (r.snap.sim.tick, spare(r, w, gid).max(0.0) as i64, p as i64)))
}

/// `i` tells `j` what they know of who has food to spare; how many things were news.
pub(crate) fn pass_on(r: &mut Run, w: &mut World, i: usize, j: usize) -> u64 {
    let since = r.snap.sim.tick - STALE_DAYS * r.snap.sim.ticks_per_day;
    let mut say: Vec<(i64, Report)> = own(r, w, i).into_iter().collect();
    if let Some(d) = &r.snap.sim.social.stocked {
        if let Ok(k) = d.0.binary_search_by_key(&(i as i64), |x| x.0) {
            say.extend(d.0[k].1 .0.iter().filter(|x| x.1 .0 >= since).map(|x| (x.0, (x.1 .0, x.1 .1, i as i64))));
        }
    }
    let theirs = own(r, w, j).map_or(-1, |x| x.0);
    let mut n = 0;
    for (b, rep) in say {
        if b != theirs && hear(r, j, b, rep) {
            super::decide::learn_quiet(r, w, j, b);
            n += 1;
        }
    }
    n
}

/// The latest word any of `people` has of the enclave at `b`, if it isn't stale.
pub(crate) fn latest(r: &Run, people: &[usize], b: i64) -> Option<Report> {
    let since = r.snap.sim.tick - STALE_DAYS * r.snap.sim.ticks_per_day;
    people.iter().filter_map(|&p| heard(r, p, b)).filter(|x| x.0 >= since).max_by_key(|x| x.0)
}

/// `p` is leaving enclave `gid`: they know how it stood.
pub(crate) fn leaving(r: &mut Run, w: &World, p: usize, gid: i64) {
    let h = &r.snap.sim.H;
    let base = grp(r, w, gid).filter(|x| x.kind == "enclave").map(|x| x.base_b);
    if let Some(b) = base.filter(|&b| h.alive.data[p] && at(r, p, b)) {
        let rep = (r.snap.sim.tick, spare(r, w, gid).max(0.0) as i64, -1);
        hear(r, p, b, rep);
    }
}
