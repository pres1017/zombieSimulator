//! News of a death (`news.py`): grief waits until word reaches them.
//!
//! Those there when someone dies know at once (`outcome::news_died`). Everyone else close to them
//! hears later, or never: from anyone who knows, under the same roof (word passes on), by coming to
//! the building where it happened, or from a scout sent to look for them (`scout`).

use std::collections::HashMap;

use super::encounter::M_INSIDE;
use super::outcome::{grieve, kinds_of, knows_now};
use super::social::Tally;
use super::Run;
use crate::error::Result;

/// `News.step`: word gets around indoors, over a table, not on the run.
pub(crate) fn step(r: &mut Run, t: &mut Tally) -> Result<()> {
    if r.snap.sim.news.pending.0.is_empty() {
        return Ok(());
    }
    let h = &r.snap.sim.H;
    r.snap.sim.news.pending.0.retain(|x| h.alive.data[x.0 as usize]);
    // where each is in the table (who knows of whose death changes as word passes, their places don't)
    let mut at: HashMap<i64, usize> = r.snap.sim.news.knows.0.iter().enumerate().map(|(k, x)| (x.0, k)).collect();
    let place: HashMap<i64, i64> = r.snap.sim.news.r#where.0.iter().map(|x| (x.0, x.1 .1)).collect();
    let mut k = 0;
    while k < r.snap.sim.news.pending.0.len() {
        let (q, dead) = {
            let x = &r.snap.sim.news.pending.0[k];
            (x.0, x.1 .0.iter().map(|d| d.0).collect::<Vec<i64>>())
        };
        let b = r.snap.sim.H.b.data[q as usize];
        for p in dead {
            let s = &r.snap.sim;
            // (someone asleep, or who doesn't yet know what is going on out there, hears it later)
            if b < 0 || s.H.asleep.data[q as usize] {
                break;
            }
            let teller = if place.get(&p) == Some(&i64::from(b)) {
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
            let Some(by) = teller else { continue };
            hears(r, k, p as usize, by)?;
            t.heard_of_death += 1;
            if !at.contains_key(&p) {
                at.insert(p, r.snap.sim.news.knows.0.len() - 1);
            }
        }
        if r.snap.sim.news.pending.0[k].1 .0.is_empty() {
            r.snap.sim.news.pending.0.remove(k);
        } else {
            k += 1;
        }
    }
    Ok(())
}

/// The one waiting at `k` in the table hears of `p`'s death.
fn hears(r: &mut Run, k: usize, p: usize, by: i64) -> Result<()> {
    let (q, inner) = &mut r.snap.sim.news.pending.0[k];
    let q = *q as usize;
    let Some(j) = inner.0.iter().position(|x| x.0 == p as i64) else { return Ok(()) };
    let kinds = kinds_of(&inner.0.remove(j).1 .0);
    grieve(r, q, p, kinds, Some(by))
}

/// `News.told` (`by` >= 0) and `News.learn` (`by` = -1, they saw for themselves): `q` learns of
/// `p`'s death outside the usual rounds, and grieves if they were waiting to.
pub(crate) fn told(r: &mut Run, q: usize, p: usize, by: i64) -> Result<()> {
    knows_now(r, q, p);
    let Some(k) = r.snap.sim.news.pending.0.iter().position(|x| x.0 == q as i64) else { return Ok(()) };
    hears(r, k, p, by)?;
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
