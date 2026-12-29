//! A crowd is not led: more people than [`MOST`] do not walk behind one leader. When whoever they look to sets out,
//! they go as **survivor groups**, each a household or two with the people closest to them, and each with somebody
//! of its own who decides.
//!
//! - Off on an errand, to a doctor or for somebody of theirs, a leader takes along their own; the others wait where
//!   they are.
//! - Off for good with no danger near, a leader leaves with their own, and those who stay have a new leader.
//! - With the dead at the door, or out in the street, all of them part, and every group finds its own way at once.
//!
//! A raid goes as it was put together, and so does a band somebody leads out of danger (`decide::help`).

use super::Result;

use super::decide::{self, Tally, World};
use super::perceive;
use super::{Ev, Run};
use crate::rng::Generator;

/// As many as go behind one leader, who is one of them.
const MOST: usize = 12;
/// A band is led out of a building fourteen at a time.
const BAND: usize = 15;
/// People of different families stay together who trust each other this much, both ways, ..
const CLOSE: f64 = 6.5;
/// .. as long as they are no more than this together.
const TOGETHER: usize = 8;
/// As many as stay together who have nobody of their own there.
const STRANGERS: usize = 6;

/// How a crowd sets out.
pub(super) enum Way {
    /// The leader goes with these; the others wait for them.
    Errand(Vec<usize>),
    /// The leader leaves with these; the others stay.
    Leaves(Vec<usize>),
    /// Everybody goes: the leader's own, and the other groups.
    Parts(Vec<usize>, Vec<Vec<usize>>),
}

/// Whether `i` and `party` are too many to go as one, and if so who goes with whom. `None`: they go together.
pub(super) fn way(r: &mut Run, w: &World, i: usize, party: &[usize]) -> Result<Option<Way>> {
    let (band, raid) = decide::group_of(r, w, i).map_or((false, false), |g| (g.kind == "band", g.kind == "raid"));
    let most = if band { BAND } else { MOST };
    if party.len() < most || raid {
        return Ok(None);
    }
    let mut groups = groups(r, w, i, party)?;
    if groups.len() < 2 {
        return Ok(None);
    }
    let own: Vec<usize> = groups.remove(0).into_iter().filter(|&q| q != i).collect();
    let s = &r.snap.sim;
    let (b, a) = (s.H.b.data[i], s.H.action.data[i]);
    let danger = b < 0 || {
        let b = b as usize;
        s.b_breached.data[b] || s.z_in_b.data[b] > 0 || s.b_pressure.data[b] > 0
    };
    Ok(Some(match a {
        _ if danger || band || matches!(a, decide::A_FLEE | decide::A_EVACUATE) => Way::Parts(own, groups),
        decide::A_SEEK_SAFE | decide::A_GO_RURAL | decide::A_JOIN => Way::Leaves(own),
        _ => Way::Errand(own),
    }))
}

/// `i` and `party` by who belongs together, the group of `i` first.
fn groups(r: &mut Run, w: &World, i: usize, party: &[usize]) -> Result<Vec<Vec<usize>>> {
    perceive::kin_ready(r);
    let mut all: Vec<usize> = party.iter().copied().chain([i]).collect();
    all.sort_unstable();
    all.dedup();
    let n = all.len();
    let mut of: Vec<usize> = (0..n).collect(); // which group each is in, by its first
    let join = |of: &mut Vec<usize>, a: usize, b: usize| {
        let (x, y) = (of[a].min(of[b]), of[a].max(of[b]));
        of.iter_mut().filter(|o| **o == y).for_each(|o| *o = x);
    };
    let s = &r.snap.sim;
    let h = &s.H;
    // families, wherever they live
    for a in 0..n {
        for b in a + 1..n {
            let (p, q) = (all[a], all[b]);
            if h.hh.data[p] == h.hh.data[q] || s.ties.is_some() && perceive::is_kin(r, p, q) {
                join(&mut of, a, b);
            }
        }
    }
    // friends, the closest first
    let mut close = vec![];
    for a in 0..n {
        for b in a + 1..n {
            let (p, q) = (all[a], all[b]);
            if of[a] != of[b] && grown(h, p) && grown(h, q) {
                let both = decide::trust(r, w, p, q)?.min(decide::trust(r, w, q, p)?);
                if both >= CLOSE {
                    close.push((both, a, b));
                }
            }
        }
    }
    close.sort_by(|x, y| y.0.total_cmp(&x.0).then((x.1, x.2).cmp(&(y.1, y.2))));
    let size = |of: &[usize], g: usize| of.iter().filter(|o| **o == g).count();
    for (_, a, b) in close {
        if of[a] != of[b] && size(&of, of[a]) + size(&of, of[b]) <= TOGETHER {
            join(&mut of, a, b);
        }
    }
    let me = all.binary_search(&i).expect("the leader is one of them");
    // children with no grown-up of theirs stay with whoever has led them so far
    for g in 0..n {
        let lone = (0..n).filter(|&k| of[k] == g).all(|k| !able(h, all[k]));
        if of[g] == g && lone && of[me] != g {
            join(&mut of, me, g);
        }
    }
    // whoever has nobody goes with others like them, the leader's own first where the leader is one of those
    let mut alone: Vec<usize> = (0..n).filter(|&k| size(&of, of[k]) == 1).collect();
    alone.sort_by_key(|&k| (k != me, k));
    for few in alone.chunks(alone.len().div_ceil(alone.len().div_ceil(STRANGERS).max(1)).max(1)) {
        few[1..].iter().for_each(|&k| join(&mut of, few[0], k));
    }
    let mut out: Vec<Vec<usize>> = vec![vec![]; n];
    (0..n).for_each(|k| out[of[k]].push(all[k]));
    let first = out.remove(of[me]);
    out.retain(|g| !g.is_empty());
    out.insert(0, first);
    Ok(out)
}

fn grown(h: &crate::state::generated::Humans, q: usize) -> bool {
    h.age.data[q] >= 16
}

/// Whether they can decide for themselves and others.
fn able(h: &crate::state::generated::Humans, q: usize) -> bool {
    grown(h, q) && h.mobile.data[q] && !h.dependent.data[q]
}

/// `i` leaves with `own` those who stay in the building: they have a leader of their own from now on.
pub(super) fn leaves(r: &mut Run, w: &mut World, i: usize, own: &[usize]) -> Result<()> {
    let old = i64::from(r.snap.sim.H.group.data[i]);
    let Some(&k) = w.gix.get(&old) else { return Ok(()) };
    let b = r.snap.sim.H.b.data[i];
    let members = r.snap.sim.social.groups.0[k].1.members.clone();
    let stay = members.iter().map(|&m| m as usize).filter(|m| *m != i && !own.contains(m));
    let stay = stay.filter(|&m| r.snap.sim.H.alive.data[m] && r.snap.sim.H.b.data[m] == b).count();
    form(r, w, i, own)?;
    let ev = Ev::new("parted").i("g", old).i("a", i as i64).i("bld", i64::from(b)).i("n", 1 + own.len() as i64);
    r.log(ev.i("left", stay as i64).raw("people", ids(own)));
    Ok(())
}

/// Every one of `groups`, who followed `i` until now, goes its own way: each with a leader of its own, who decides
/// here and now, and sees where those before them run to.
pub(super) fn part(
    r: &mut Run,
    w: &mut World,
    g: &mut Generator,
    i: usize,
    own: &[usize],
    groups: Vec<Vec<usize>>,
    t: &mut Tally,
) -> Result<()> {
    let old = i64::from(r.snap.sim.H.group.data[i]);
    let b = r.snap.sim.H.b.data[i];
    let mut led = vec![];
    for of in groups {
        // (somebody may have died at the door before it came to this)
        let of: Vec<usize> = of.into_iter().filter(|&q| r.snap.sim.H.alive.data[q]).collect();
        if of.is_empty() {
            continue;
        }
        let l = leader(r, &of);
        let rest: Vec<usize> = of.iter().copied().filter(|&q| q != l).collect();
        led.push((l, rest));
    }
    if led.is_empty() {
        return Ok(());
    }
    let n = 1 + own.len() + led.iter().map(|x| 1 + x.1.len()).sum::<usize>();
    let firsts: Vec<usize> = led.iter().map(|x| x.0).collect();
    let mut ev = Ev::new("parted").i("g", old).i("a", i as i64);
    if b >= 0 {
        ev = ev.i("bld", i64::from(b));
    }
    r.log(ev.i("n", n as i64).raw("people", ids(own)).raw("also", ids(&firsts)));
    for (l, rest) in &led {
        form(r, w, *l, rest)?;
        r.snap.sim.actions.tow.data[*l] = -1;
        if r.snap.sim.H.b.data[*l] < 0 {
            for &q in rest {
                decide::lead(r, w, *l, q);
            }
        }
    }
    for (l, rest) in led {
        if !r.snap.sim.H.alive.data[l] {
            continue; // (at the door)
        }
        decide::think(r, w, g, l, t)?;
        let s = &mut r.snap.sim;
        let to = s.H.target_b.data[l];
        if s.H.moving.data[l] && to >= 0 {
            // (counted afresh when everybody has decided)
            s.b_occ.data[to as usize] += 1 + rest.len() as i32;
        }
    }
    Ok(())
}

/// Of `of`, who comes first, and leads best of those.
fn leader(r: &Run, of: &[usize]) -> usize {
    let h = &r.snap.sim.H;
    let mut all: Vec<(usize, f64)> = of
        .iter()
        .map(|&q| {
            let deputy = if h.job.data[q] == decide::J_DEPUTY { 1.5 } else { 0.0 };
            let lead = f64::from(h.leadership.data[q]) + 0.5 * f64::from(h.nerve.data[q]);
            (q, lead + deputy - decide::youth(h.age.data[q]))
        })
        .collect();
    decide::first_in_line(h, &mut all);
    decide::first_max(&all)
}

/// `l` and `rest` are a group of their own from now on; whoever is left of the old one has a leader who stays.
fn form(r: &mut Run, w: &mut World, l: usize, rest: &[usize]) -> Result<()> {
    r.leaving = std::iter::once(l).chain(rest.iter().copied()).collect();
    let formed = decide::form_group_x(r, w, "family", l, rest, -1, "", "parted");
    r.leaving.clear();
    formed.map(|_| ())
}

fn ids(v: &[usize]) -> String {
    format!("{v:?}")
}
