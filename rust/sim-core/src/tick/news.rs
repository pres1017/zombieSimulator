//! News of a death (`news.py`): grief waits until word reaches them.
//!
//! Those there when someone dies know at once (`outcome::news_died`). Everyone else close to them
//! hears later, or never: from anyone who knows, under the same roof (word passes on), by coming to
//! the building where it happened, from a scout sent to look for them (`scout`), or, while the
//! phones work, by a call from a relative who knows. Someone who didn't know that anything was
//! wrong until they heard who the dead had killed knows it now.

use crate::tick::hash::HashMap;

use super::emit::{make_aware_src, Src};
use super::encounter::M_INSIDE;
use super::outcome::{grieve, kinds_of, knows_now, D_KILLED, D_TURNED, M_ESCAPED};
use super::perceive::{call_goes_through, family_of, phones_ok, HOW_PHONE, HOW_SAW, HOW_TOLD};
use super::social::Tally;
use super::Run;
use crate::error::Result;
use crate::rng::Generator;

/// `News.step`: word gets around indoors, over a table, not on the run; and by phone.
pub(crate) fn step(r: &mut Run, g: &mut Generator, t: &mut Tally) -> Result<()> {
    if r.snap.sim.news.pending.0.is_empty() {
        return Ok(());
    }
    let h = &r.snap.sim.H;
    r.snap.sim.news.pending.0.retain(|x| h.alive.data[x.0 as usize]);
    // where each is in the table (who knows of whose death changes as word passes, their places don't)
    let mut at: HashMap<i64, usize> = r.snap.sim.news.knows.0.iter().enumerate().map(|(k, x)| (x.0, k)).collect();
    let place: HashMap<i64, i64> = r.snap.sim.news.r#where.0.iter().map(|x| (x.0, x.1 .1)).collect();
    let calls = if phones_ok(r) { Some(call_goes_through(r)?) } else { None };
    let mut k = 0;
    while k < r.snap.sim.news.pending.0.len() {
        let (q, dead) = {
            let x = &r.snap.sim.news.pending.0[k];
            (x.0, x.1 .0.iter().map(|d| d.0).collect::<Vec<i64>>())
        };
        let qi = q as usize;
        let b = r.snap.sim.H.b.data[qi];
        let family = if calls.is_some() { may_call(r, qi) } else { vec![] };
        for p in dead {
            let s = &r.snap.sim;
            // (someone asleep hears it later, unless the phone wakes them)
            let indoors = b >= 0 && !s.H.asleep.data[qi];
            let teller = if !indoors {
                None
            } else if place.get(&p) == Some(&i64::from(b)) {
                Some(-1) // they come to where it happened and find out
            } else {
                at.get(&p).and_then(|&k| {
                    s.news.knows.0[k].1 .0.iter().copied().find(|&x| {
                        let u = x as usize;
                        x != q
                            && s.H.b.data[u] == b
                            && s.H.mode.data[u] == M_INSIDE
                            && s.H.alive.data[u]
                            && !s.H.asleep.data[u]
                    })
                })
            };
            let caller = |r: &Run| {
                let kn = &r.snap.sim.news.knows.0[*at.get(&p)?].1 .0;
                family.iter().copied().find(|x| kn.binary_search(x).is_ok())
            };
            let (by, phone) = match (teller, calls) {
                (Some(by), _) => (by, false),
                (None, Some(ok)) => match caller(r) {
                    Some(by) if g.random() < ok => (by, true),
                    _ => continue,
                },
                _ => continue,
            };
            if phone {
                r.snap.sim.H.asleep.data[qi] = false;
            }
            if !r.snap.sim.H.aware.data[qi] && [D_TURNED, D_KILLED].contains(&r.snap.sim.H.death.data[p as usize]) {
                let how = if phone {
                    HOW_PHONE
                } else if by >= 0 {
                    HOW_TOLD
                } else {
                    HOW_SAW
                };
                make_aware_src(r, qi, Src { how, from: by, evac: false, cordon: false }, Some(g))?;
            }
            hears(r, k, p as usize, by, phone)?;
            t.word_by_phone += u64::from(phone);
            t.heard_of_death += 1;
            at.entry(p).or_insert(r.snap.sim.news.knows.0.len() - 1);
        }
        if r.snap.sim.news.pending.0[k].1 .0.is_empty() {
            r.snap.sim.news.pending.0.remove(k);
        } else {
            k += 1;
        }
    }
    Ok(())
}

/// Who might ring `q` with bad news: grown family, wherever in the county they are and awake.
fn may_call(r: &mut Run, q: usize) -> Vec<i64> {
    let able = |r: &Run, x: usize| {
        let h = &r.snap.sim.H;
        h.alive.data[x] && h.mode.data[x] != M_ESCAPED && !h.dependent.data[x]
    };
    if !able(r, q) {
        return vec![];
    }
    let mut v = family_of(r, q);
    let h = &r.snap.sim.H;
    v.extend(h.hh_members[h.hh.data[q] as usize].iter().map(|&m| m as usize).filter(|&m| m != q));
    v.retain(|&x| able(r, x) && !r.snap.sim.H.asleep.data[x]);
    v.sort_unstable();
    v.dedup();
    v.into_iter().map(|x| x as i64).collect()
}

/// The one waiting at `k` in the table hears of `p`'s death.
fn hears(r: &mut Run, k: usize, p: usize, by: i64, phone: bool) -> Result<()> {
    let (q, inner) = &mut r.snap.sim.news.pending.0[k];
    let q = *q as usize;
    let Some(j) = inner.0.iter().position(|x| x.0 == p as i64) else { return Ok(()) };
    let kinds = kinds_of(&inner.0.remove(j).1 .0);
    grieve(r, q, p, kinds, Some(by), phone)
}

/// `News.told` (`by` >= 0) and `News.learn` (`by` = -1, they saw for themselves): `q` learns of
/// `p`'s death outside the usual rounds, and grieves if they were waiting to.
pub(crate) fn told(r: &mut Run, q: usize, p: usize, by: i64) -> Result<()> {
    knows_now(r, q, p, by);
    let Some(k) = r.snap.sim.news.pending.0.iter().position(|x| x.0 == q as i64) else { return Ok(()) };
    hears(r, k, p, by, false)?;
    if r.snap.sim.news.pending.0[k].1 .0.is_empty() {
        r.snap.sim.news.pending.0.remove(k);
    }
    Ok(())
}

/// Does `q` know that `p` is dead?
pub(crate) fn knows(r: &Run, q: usize, p: usize) -> bool {
    let d = &r.snap.sim.news.knows.0;
    d.iter().find(|x| x.0 == p as i64).is_some_and(|x| x.1 .0.binary_search(&(q as i64)).is_ok())
}
