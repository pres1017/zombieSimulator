//! What stands in the way of those who fight: the outer walls of every building, and the inner ones of the one
//! that is open.

use super::gait::{clear_of_walls, dist, mix, P};
use super::land::Land;
use super::plan::Plan;

/// How near to a wall somebody steps, m, and how near somebody may go on who already is there.
const OFF: f32 = 0.3;
const AT: f32 = 0.05;
/// So far, m, somebody gets past the corner of a table without going around it.
const STEP: f32 = 1.2;

#[derive(Clone, Copy)]
pub struct Walls<'a> {
    pub land: &'a Land,
    /// The building that is open, and the floor that is seen.
    pub open: Option<(&'a Plan, usize)>,
    /// Where one gets in there, inside and before it, if this floor is the one with the way in.
    pub gap: Option<[P; 2]>,
}

impl<'a> Walls<'a> {
    /// The open building, if a place is within its walls.
    pub fn within(&self, p: P) -> Option<(&'a Plan, usize)> {
        self.open.filter(|o| o.0.lot.holds(p.0, p.1, 0.0))
    }

    /// Whether both are in the open building, or neither.
    pub fn same_side(&self, a: P, b: P) -> bool {
        self.within(a).is_some() == self.within(b).is_some()
    }

    /// Whether one can step from `a` straight to `b` and stand there.
    pub fn free(&self, a: P, b: P) -> bool {
        if !self.same_side(a, b) {
            return false;
        }
        let Some((o, floor)) = self.within(a) else {
            let slack = if self.land.house_at(a.0, a.1, OFF).is_some() { AT } else { OFF };
            return self.apart(a, b, slack);
        };
        let s = &o.storeys[floor];
        let (p, q) = (o.lot.inward(a.0, a.1), o.lot.inward(b.0, b.1));
        s.walkable(&o.lot, q) && Walls::open_between(o, floor, p, q)
    }

    /// Whether no wall is between two places, but for its doors.
    pub fn passes(&self, a: P, b: P) -> bool {
        match self.within(a).filter(|_| self.same_side(a, b)) {
            Some((o, floor)) => o.storeys[floor].sees(&o.lot, o.lot.inward(a.0, a.1), o.lot.inward(b.0, b.1)),
            None => self.free(a, b),
        }
    }

    /// The way on foot, around the walls and through the doors between rooms, and in or out by the way that there is.
    /// If there is none they stay.
    pub fn way(&self, a: P, b: P) -> Vec<P> {
        if !self.same_side(a, b) {
            let sound = |g: &[P; 2]| self.within(g[0]).is_some() && self.within(g[1]).is_none();
            let Some([inside, before]) = self.gap.filter(sound) else { return vec![a] };
            let gets_in = self.within(b).is_some();
            let (here, there) = if gets_in { (before, inside) } else { (inside, before) };
            // (from the threshold itself there is only the step over it)
            let mut way = if dist(a, here) > 0.1 { self.way(a, here) } else { vec![a, here] };
            let on = self.way(there, b);
            if way.len() < 2 || on.len() < 2 && dist(there, b) > 0.1 {
                return vec![a];
            }
            way.extend(on);
            return way;
        }
        if let Some((o, floor)) = self.within(a) {
            let (p, q) = (o.lot.inward(a.0, a.1), o.lot.inward(b.0, b.1));
            if o.storeys[floor].clear(&o.lot, p, q) {
                return vec![a, b];
            }
            let way = o.storeys[floor].reach(&o.lot, p, q);
            return way.map_or(vec![a], |w| w.into_iter().map(|p| o.lot.outward(p)).collect());
        }
        // (from close to a wall, or between two that are close to one another, nearer to them)
        let ways = [OFF + AT, 0.12, 0.03].into_iter().map(|wide| clear_of_walls(self.land, &[a, b], wide));
        let mut clear = ways.filter(|w| w.windows(2).all(|w| self.apart(w[0], w[1], 0.0)));
        clear.next().unwrap_or(vec![a])
    }

    /// Whether two places are in the same room, and in the same part of it: large ones are divided.
    fn open_between(o: &Plan, floor: usize, p: P, q: P) -> bool {
        let s = &o.storeys[floor];
        s.room_at(p) == s.room_at(q) && s.sees(&o.lot, p, q)
    }

    fn apart(&self, a: P, b: P, slack: f32) -> bool {
        let mut hit = vec![];
        self.land.between(a, b, slack, &mut hit);
        hit.is_empty()
    }

    /// The way from `a` to `b`: straight, if there is nothing between, or only the edge of what stands in a room, for a
    /// step or two.
    pub fn route(&self, a: P, b: P) -> Vec<P> {
        let straight = match self.within(a) {
            _ if !self.same_side(a, b) => false,
            Some((o, floor)) => {
                let (s, p, q) = (&o.storeys[floor], o.lot.inward(a.0, a.1), o.lot.inward(b.0, b.1));
                s.clear(&o.lot, p, q) || dist(p, q) < STEP && Walls::open_between(o, floor, p, q)
            }
            None => self.apart(a, b, 0.0),
        };
        if straight {
            vec![a, b]
        } else {
            self.way(a, b)
        }
    }
}

/// Goes a `share` of a way, but no more than `most` m of it: what is left of it, from where that is.
pub fn along(way: &[P], share: f32, most: f32) -> Vec<P> {
    let long: f32 = way.windows(2).map(|w| dist(w[0], w[1])).sum();
    let mut left = (long * share).min(most);
    for (k, w) in way.windows(2).enumerate() {
        let far = dist(w[0], w[1]);
        if left < far {
            let mut rest = vec![mix(w[0], w[1], left / far)];
            rest.extend(&way[k + 1..]);
            return rest;
        }
        left -= far;
    }
    vec![way[way.len() - 1]]
}
