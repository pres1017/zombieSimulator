//! The ways in and out of a building, and what stands in the way outside (Phase 3G).
//!
//! A building has a door in the middle of its front and one at its back, and a large one has one at either end
//! as well. The undead at its walls are at one side of it or another. Whoever leaves takes the door with the
//! fewest of them, if they know the house; a wall has room for so many, and the others go round.

use crate::tick::hash::HashSet;
use std::collections::BTreeMap;

use super::undead::Z_PRESS;
use super::{walls, Run};
use crate::error::Result;
use crate::rng::Generator;

/// A building with more ground than this has doors at its ends too, m2.
const LARGE_M2: f64 = 400.0;
/// So many of the undead find room before one meter of wall, one behind the other.
const DEEP: f64 = 2.5;
/// How often, in a tick, one at a wall feels its way along to the next side.
const FEELS_ALONG: f64 = 0.03;
/// How far to either side of a door somebody steps out, m.
const STEP: f64 = 2.0;
/// This much more counts for a stranger in the house against another door than the one they came in by.
const STRANGE: f64 = 6.0;

/// The sides of a building, numbered as [`walls::side`] does: `e ^ 1` is across from `e`.
pub(super) const SIDES: usize = 4;

/// Round the corner from each side.
const NEXT: [[usize; 2]; SIDES] = [[2, 3], [2, 3], [0, 1], [0, 1]];

/// How long side `e` of building `b` is, m.
fn long(r: &Run, b: usize, e: usize) -> f64 {
    let (hw, hd) = walls::half(r, b);
    2.0 * if e < 2 { hw } else { hd }
}

/// The side of building `b` that looks to the road.
fn front(r: &mut Run, b: usize) -> Result<usize> {
    let wb = &r.snap.sim.world.b;
    let (x, y) = super::walk::road_near(r, f64::from(wb.x.data[b]), f64::from(wb.y.data[b]))?;
    Ok(walls::towards(r, b, x, y))
}

/// How many of the undead press at each side of building `b`.
pub(super) fn pressing(r: &Run, b: usize) -> [usize; SIDES] {
    let mut n = [0; SIDES];
    let z = &r.snap.sim.Z;
    for k in (0..z.n as usize).filter(|&k| z.alive.data[k] && z.state.data[k] == Z_PRESS && z.tb.data[k] == b as i32) {
        n[walls::side(r, b, f64::from(z.x.data[k]), f64::from(z.y.data[k]))] += 1;
    }
    n
}

/// Where the way in lies that gives under them: at the side of `b` where the most press (x, y). Not known in
/// a county without outlines.
pub(super) fn gives(r: &Run, b: usize) -> Option<(f64, f64)> {
    if !r.snap.sim.walls.on {
        return None;
    }
    let at = pressing(r, b);
    let e = (0..SIDES).rev().max_by_key(|&e| at[e]).filter(|&e| at[e] > 0)?;
    Some(walls::before(r, b, e, 0.0, 0.0))
}

/// Which door of `b` somebody leaves by, given how many of the undead are at each side: the one with the
/// fewest, or, for somebody who does not know the house, the front unless it is much worse there.
pub(super) fn way_out(r: &mut Run, b: usize, at: &[usize; SIDES], knows: bool) -> Result<usize> {
    let front = front(r, b)?;
    let (hw, hd) = walls::half(r, b);
    let ends = 4.0 * hw * hd > LARGE_M2;
    let bad = |e: usize| at[e] as f64 + if e != front && !knows { STRANGE } else { 0.0 };
    // (the first of equals: the front, then the back)
    let doors = [front, front ^ 1, (front + 2) % SIDES, ((front + 2) % SIDES) ^ 1];
    let doors = doors.into_iter().take(if ends { 4 } else { 2 });
    Ok(doors.min_by(|&p, &q| bad(p).total_cmp(&bad(q))).unwrap_or(front))
}

/// Just outside door `e` of `b`.
pub(super) fn outside(r: &mut Run, b: usize, e: usize, g: &mut Generator) -> Result<(f64, f64)> {
    let along = g.uniform(-STEP, STEP)?;
    let out = g.uniform(1.0, 1.0 + STEP)?;
    let (x, y) = walls::before(r, b, e, along, out);
    let (x, y, _) = walls::push_out(r, &[x], &[y], Some(&[b as i32]));
    Ok((x[0], y[0]))
}

/// Of those at a wall (`press`), the ones that have just come find room there or go on to a side with some, and
/// now and then one that has been there feels its way along to the next.
pub(super) fn spread(r: &mut Run, press: &[usize], g: &mut Generator) -> Result<()> {
    if !r.snap.sim.walls.on || press.is_empty() {
        return Ok(());
    }
    let mut at: BTreeMap<usize, ([usize; SIDES], Vec<usize>)> = BTreeMap::new();
    let fresh: HashSet<usize> = r.moved.iter().copied().collect();
    let z = &r.snap.sim.Z;
    for &k in press.iter().filter(|&&k| z.tb.data[k] >= 0) {
        let b = z.tb.data[k] as usize;
        let e = at.entry(b).or_default();
        if !fresh.contains(&k) {
            e.0[walls::side(r, b, f64::from(z.x.data[k]), f64::from(z.y.data[k]))] += 1;
        }
        e.1.push(k);
    }
    for (b, (mut n, all)) in at {
        for z in all {
            let (x, y) = (f64::from(r.snap.sim.Z.x.data[z]), f64::from(r.snap.sim.Z.y.data[z]));
            let here = walls::side(r, b, x, y);
            let is_new = fresh.contains(&z);
            let room = |e: usize, n: &[usize; SIDES]| (n[e] as f64) < (DEEP * long(r, b, e)).max(4.0);
            let to = if is_new {
                // (the nearest side with room: here, round one corner or the other, or behind)
                let turn = if z % 2 == 0 { NEXT[here] } else { [NEXT[here][1], NEXT[here][0]] };
                let mut all = [here, turn[0], turn[1], here ^ 1].into_iter();
                all.find(|&e| room(e, &n)).unwrap_or(here)
            } else if g.random() < FEELS_ALONG {
                let e = NEXT[here][z % 2];
                if room(e, &n) {
                    n[here] -= 1;
                    e
                } else {
                    continue;
                }
            } else {
                continue;
            };
            n[to] += 1;
            if to == here {
                continue;
            }
            let half = 0.5 * long(r, b, to);
            let (along, out) = (g.uniform(-half, half)?, g.uniform(0.5, 3.0)?);
            let (x, y) = walls::before(r, b, to, along, out);
            (r.snap.sim.Z.x.data[z], r.snap.sim.Z.y.data[z]) = (x as f32, y as f32);
        }
    }
    Ok(())
}
