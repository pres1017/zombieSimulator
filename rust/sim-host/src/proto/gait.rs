//! How people, the undead and cars get to where the last tick has them.
//!
//! A tick is five minutes, and in it someone may have walked four hundred meters. Shown in the
//! second or the twenty that a tick lasts on the screen, that is no walk any more. So whoever is in
//! view is a [`Mover`] with a pace of their own: they set out when it suits them and go no faster
//! than legs do. What is too far for that they walk at both ends, and fade in between.

use super::land::{Land, Lot};
use super::mesh::dice;

pub type P = (f32, f32);

pub fn dist(a: P, b: P) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

pub fn mix(a: P, b: P, t: f32) -> P {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// An angle on the way from one to another, the shorter way round.
pub fn veer(a: f32, b: f32, t: f32) -> f32 {
    a + turn(a, b) * t
}

/// From one angle to another, the shorter way round: -pi to pi.
pub fn turn(a: f32, b: f32) -> f32 {
    (b - a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

pub struct Track {
    pub at: Vec<P>,
    far: Vec<f32>,
}

impl Track {
    pub fn new(at: Vec<P>) -> Track {
        let mut far = vec![0.0; at.len()];
        for k in 1..at.len() {
            far[k] = far[k - 1] + dist(at[k], at[k - 1]);
        }
        Track { at, far }
    }

    pub fn long(&self) -> f32 {
        self.far.last().copied().unwrap_or(0.0)
    }

    /// The place so many meters along, and the heading there.
    pub fn along(&self, d: f32) -> (P, f32) {
        let n = self.at.len();
        if n < 2 {
            return (self.at.first().copied().unwrap_or_default(), 0.0);
        }
        let d = d.clamp(0.0, self.far[n - 1]);
        let k = self.far.partition_point(|&f| f < d).clamp(1, n - 1);
        let (a, b, l) = (self.at[k - 1], self.at[k], self.far[k] - self.far[k - 1]);
        let t = if l > 0.0 { (d - self.far[k - 1]) / l } else { 1.0 };
        (mix(a, b, t), (b.1 - a.1).atan2(b.0 - a.0))
    }
}

/// s that it takes to fade.
const FADE: f32 = 0.45;

pub struct Trip {
    pub track: Track,
    pub t0: f32,
    pub t1: f32,
    /// m walked at each end; between, they are not seen.
    pub cut: Option<f32>,
    /// In something, or too far to be shown at all.
    pub hidden: bool,
    /// Comes out of somewhere at its start, and goes in at its end.
    pub appears: bool,
    pub vanishes: bool,
    /// Shown from end to end, however fast: for whoever is followed.
    pub whole: bool,
    /// A few steps to and fro.
    pub stroll: bool,
}

/// A moment of a trip.
pub struct Step {
    pub at: P,
    pub heading: f32,
    /// How much there is not of them: 0 there, 1 gone.
    pub gone: f32,
    /// m walked so far.
    pub walked: f32,
    /// m to the nearer end.
    pub end: f32,
}

impl Trip {
    pub fn at(&self, t: f32) -> Step {
        let (long, all) = (self.track.long(), (self.t1 - self.t0).max(1e-3));
        let s = (t - self.t0).clamp(0.0, all);
        let mut gone: f32 = 0.0;
        let edge = FADE.min(all * 0.3);
        let (d, walked) = match self.cut {
            // (they are where they were until they are gone from there, and so at the end)
            _ if self.hidden => {
                let d = long * ((s - edge) / (all - 2.0 * edge)).clamp(0.0, 1.0);
                (d, d)
            }
            Some(a) => {
                let v = 2.0 * a / all;
                gone = 1.0 - (s - all / 2.0).abs() / FADE.min(all * 0.3);
                (if s < all / 2.0 { v * s } else { long - v * (all - s) }, v * s)
            }
            None => (long * s / all, long * s / all),
        };
        if self.hidden {
            gone = s.min(all - s) / edge;
        }
        if self.appears {
            gone = gone.max(1.0 - s / edge);
        }
        if self.vanishes {
            gone = gone.max(1.0 - (all - s) / edge);
        }
        let (at, heading) = self.track.along(d);
        Step { at, heading, gone: gone.clamp(0.0, 1.0), walked, end: d.min(long - d) }
    }

    /// m a second.
    pub fn speed(&self) -> f32 {
        self.cut.map_or(self.track.long(), |a| 2.0 * a) / (self.t1 - self.t0).max(1e-3)
    }

    /// The ground it covers, m: southwest and northeast corner.
    pub fn covers(&self) -> (P, P) {
        let first = self.track.at.first().copied().unwrap_or_default();
        self.track
            .at
            .iter()
            .fold((first, first), |(a, b), p| ((a.0.min(p.0), a.1.min(p.1)), (b.0.max(p.0), b.1.max(p.1))))
    }
}

/// When a tick has come and how long it is on the screen.
#[derive(Debug, Clone, Copy, Default)]
pub struct Beat {
    pub time: f32,
    /// When the last tick came.
    pub came: f32,
    /// s from one to the next.
    pub lasts: f32,
}

/// How someone goes.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// m/s that are natural, and the most that may be shown.
    pub usual: f32,
    pub most: f32,
    /// How late after a tick they set out, as a share of what is customary.
    pub late: f32,
    /// s that any trip takes at least: when ticks come faster than that, some are passed over.
    pub least: f32,
}

impl Pace {
    fn late(&self, b: Beat) -> f32 {
        self.late * (0.45 * b.lasts).min(5.0)
    }
}

/// From when to when a trip of `long` m goes, and what is cut from it. `fresh`: it was not seen
/// before, and may be half over or done.
pub fn plan(long: f32, p: Pace, b: Beat, fresh: bool, whole: bool) -> (f32, f32, Option<f32>) {
    let late = p.late(b);
    let start = if fresh { b.came + late } else { (b.came + late).max(b.time) };
    // on time for the next tick, that is as late as they set out
    let mut all = (b.came + b.lasts + late - start).max(p.least);
    if whole {
        return (start, start + all.max(0.3), None);
    }
    all = all.min((long / p.usual).max(0.3));
    let cut = (long / all > p.most).then_some(p.most * all / 2.0);
    (start, start + all, cut)
}

/// Around the buildings between two places: the corners to pass, without the ends. Whether that
/// leads clear of them.
pub fn skirt(land: &Land, a: P, b: P, deep: u32, seen: &mut Vec<u32>, out: &mut Vec<P>) -> bool {
    let mut hit = vec![];
    land.between(a, b, 0.35, &mut hit);
    let lot = |k: &u32| &land.lots[*k as usize];
    hit.retain(|k| !seen.contains(k));
    let first =
        hit.iter().copied().min_by(|p, q| dist((lot(p).x, lot(p).y), a).total_cmp(&dist((lot(q).x, lot(q).y), a)));
    let Some(k) = first else { return true };
    if deep == 0 {
        return false;
    }
    let l: Lot = *lot(&k);
    let c = l.corners(0.9);
    let mut best: Option<(f32, [P; 2], usize)> = None;
    for i in 0..4 {
        for (j, n) in [(i, 1), ((i + 1) % 4, 2), ((i + 3) % 4, 2)] {
            let (p, q) = (c[i], c[j]);
            if l.crossed(a, p, 0.5) || l.crossed(q, b, 0.5) {
                continue;
            }
            let far = dist(a, p) + dist(p, q) + dist(q, b);
            if best.is_none_or(|b| far < b.0) {
                best = Some((far, [p, q], n));
            }
        }
    }
    let Some((_, via, n)) = best else { return false };
    seen.push(k);
    let mut clear = skirt(land, a, via[0], deep - 1, seen, out);
    out.push(via[0]);
    if n == 2 {
        clear &= skirt(land, via[0], via[1], deep - 1, seen, out);
        out.push(via[1]);
    }
    clear & skirt(land, via[1], b, deep - 1, seen, out)
}

/// A way with all its walls gone around.
pub fn clear_of_walls(land: &Land, way: &[P]) -> (Vec<P>, bool) {
    let mut out = Vec::with_capacity(way.len() + 4);
    let mut clear = true;
    for w in way.windows(2) {
        out.push(w[0]);
        clear &= skirt(land, w[0], w[1], 4, &mut vec![], &mut out);
    }
    out.extend(way.last());
    (out, clear)
}

/// Beside the middle of the road: every corner but the ends moved `side` m to the right. With
/// `sway`, nobody walks a straight line.
pub fn beside(way: &[P], side: f32, sway: f32, id: u32) -> Vec<P> {
    let n = way.len();
    if n < 3 {
        return way.to_vec();
    }
    let dir = |a: P, b: P| {
        let l = dist(a, b).max(1e-3);
        ((b.0 - a.0) / l, (b.1 - a.1) / l)
    };
    let mut out: Vec<P> = vec![way[0]];
    let mut last = way[0];
    for k in 1..n - 1 {
        // (from one road point to the next: at the ends one comes in from the yard)
        let u = if k > 1 { dir(way[k - 1], way[k]) } else { dir(way[k], way[k + 1]) };
        let v = if k < n - 2 { dir(way[k], way[k + 1]) } else { u };
        let (mx, my) = (u.0 + v.0, u.1 + v.1);
        let l = mx.hypot(my);
        let (nx, ny) = if l > 0.4 { (my / l, -mx / l) } else { (u.1, -u.0) };
        let miter = (2.0 / l.max(1.3)).min(1.5);
        let p = (way[k].0 + nx * side * miter, way[k].1 + ny * side * miter);
        if sway > 0.0 && k > 1 {
            let (l, d) = (dist(last, p), dir(last, p));
            let m = (l / 7.0) as u32;
            for j in 1..m {
                let off = (dice(id ^ (k as u32 * 977 + j), 95) - 0.5) * 2.0 * sway;
                let q = mix(last, p, j as f32 / m as f32);
                out.push((q.0 + d.1 * off, q.1 - d.0 * off));
            }
        }
        out.push(p);
        last = p;
    }
    out.push(way[n - 1]);
    out
}

/// What the engine said of someone: where, and in which building (-1: none).
pub type Aim = (f32, f32, i32);

pub struct Mover {
    pub id: u32,
    pub at: P,
    pub heading: f32,
    pub gone: f32,
    pub walked: f32,
    pub moving: bool,
    pub trip: Option<Trip>,
    /// What the trip was made for, or what they stand for.
    pub aim: Option<Aim>,
    /// Where they belong, and stroll about; which way a wall is that they are at.
    pub home: P,
    pub wall: Option<f32>,
    /// Until when they stay where they are, s.
    pub rest: f32,
    pub strolls: u32,
    /// Since when they are in view, s: whoever comes into it while the run plays fades in.
    pub born: f32,
    /// Since when they are no longer there, s.
    pub left: Option<f32>,
}

impl Mover {
    pub fn new(id: u32, at: P, heading: f32) -> Mover {
        Mover {
            id,
            at,
            heading,
            gone: 0.0,
            walked: 0.0,
            moving: false,
            trip: None,
            aim: None,
            home: at,
            wall: None,
            rest: 0.0,
            strolls: 0,
            born: f32::MIN,
            left: None,
        }
    }

    /// Goes on to `time`. Whether there is still something to be seen.
    pub fn go(&mut self, time: f32, dt: f32) -> bool {
        self.moving = false;
        self.gone = 0.0;
        let mut face = self.wall;
        if let Some(t) = &self.trip {
            let s = t.at(time);
            (self.at, self.gone, self.walked) = (s.at, s.gone, s.walked);
            self.moving = time > t.t0 && time < t.t1;
            if self.moving {
                face = Some(s.heading);
            }
            if time >= t.t1 {
                let over = t.vanishes;
                self.trip = None;
                if over {
                    return false;
                }
            }
        }
        if let Some(h) = face {
            self.heading += turn(self.heading, h).clamp(-7.0 * dt, 7.0 * dt);
        }
        self.gone = self.gone.max(1.0 - (time - self.born) / FADE);
        if let Some(t) = self.left {
            self.gone = self.gone.max((time - t) / FADE);
        }
        self.left.is_none() || self.gone < 1.0
    }
}

/// Everyone of a kind who is in view, found by number.
#[derive(Default)]
pub struct Crowd {
    slot: Vec<u32>,
    pub all: Vec<Mover>,
}

impl Crowd {
    pub fn find(&self, id: u32) -> Option<usize> {
        self.slot.get(id as usize).filter(|&&k| k > 0).map(|&k| k as usize - 1)
    }

    pub fn get(&self, id: u32) -> Option<&Mover> {
        self.find(id).map(|k| &self.all[k])
    }

    pub fn add(&mut self, m: Mover) -> usize {
        let id = m.id as usize;
        if id >= self.slot.len() {
            self.slot.resize(id + 256, 0);
        }
        self.all.push(m);
        self.slot[id] = self.all.len() as u32;
        self.all.len() - 1
    }

    /// Keeps those for whom it holds.
    pub fn retain(&mut self, mut keep: impl FnMut(&mut Mover) -> bool) {
        let mut k = 0;
        while k < self.all.len() {
            if keep(&mut self.all[k]) {
                k += 1;
                continue;
            }
            self.slot[self.all[k].id as usize] = 0;
            self.all.swap_remove(k);
            if let Some(m) = self.all.get(k) {
                self.slot[m.id as usize] = k as u32 + 1;
            }
        }
    }

    pub fn clear(&mut self) {
        self.retain(|_| false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLOW: Beat = Beat { time: 100.0, came: 100.0, lasts: 25.0 };
    const LEGS: Pace = Pace { usual: 1.0, most: 2.0, late: 0.0, least: 2.0 };

    fn trip(long: f32, p: Pace, b: Beat) -> Trip {
        let (t0, t1, cut) = plan(long, p, b, false, false);
        let track = Track::new(vec![(0.0, 0.0), (long, 0.0)]);
        Trip { track, t0, t1, cut, hidden: false, appears: false, vanishes: false, whole: false, stroll: false }
    }

    #[test]
    fn a_short_way_is_walked_at_ones_own_pace_and_a_longer_one_until_the_next_tick() {
        assert_eq!(plan(10.0, LEGS, SLOW, false, false), (100.0, 110.0, None));
        assert_eq!(plan(40.0, LEGS, SLOW, false, false), (100.0, 125.0, None));
    }

    #[test]
    fn nobody_is_seen_to_go_faster_than_they_may() {
        for (long, lasts) in [(400.0, 25.0), (400.0, 1.0), (90.0, 0.03)] {
            let t = trip(long, LEGS, Beat { lasts, ..SLOW });
            let n = 500;
            let step = (t.t1 - t.t0) / n as f32;
            let mut last = t.at(t.t0);
            for k in 1..=n {
                let s = t.at(t.t0 + step * k as f32);
                let seen = s.gone < 0.98 && last.gone < 0.98;
                assert!(!seen || dist(s.at, last.at) <= LEGS.most * step * 1.02 + 1e-3, "{long} m in {lasts} s");
                last = s;
            }
            assert_eq!(last.at, (long, 0.0));
        }
    }

    #[test]
    fn whoever_goes_on_does_not_stop_between_two_ticks() {
        let p = Pace { late: 0.7, ..LEGS };
        let (t0, t1, _) = plan(40.0, p, SLOW, false, false);
        assert!(t0 > 100.0 && t1 > 125.0);
        // the next tick came at 125 s, and at the end of the first way the second begins
        let next = Beat { time: t1, came: 125.0, lasts: 25.0 };
        assert!((plan(40.0, p, next, false, false).0 - t1).abs() < 1e-3);
    }
}
