//! How people, the undead and cars get to where the last tick has them.
//!
//! A tick is five minutes, and in it someone may have walked four hundred meters. Whoever is in view
//! is a [`Mover`] who goes all of that way, along streets and around walls, in the time that the tick
//! is on the screen: at a high pace that is a film run fast, and never a jump. They set out when it
//! suits them, and who has little to go goes slower. Where ticks come faster than anyone could follow
//! some are passed over, and they go straight on to where the latest has them.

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

#[derive(Clone)]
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
const FADE: f32 = 0.35;

#[derive(Clone)]
pub struct Trip {
    pub track: Track,
    pub t0: f32,
    pub t1: f32,
    /// In something, or too far to be shown at all.
    pub hidden: bool,
    /// Comes out of somewhere at its start, and goes in at its end.
    pub appears: bool,
    pub vanishes: bool,
    /// A few steps to and fro.
    pub stroll: bool,
    /// On wheels: gathers speed, brakes, and takes corners in a curve.
    pub wheels: bool,
    /// On foot, from a stand: gathers speed in its first moments.
    pub starts: bool,
}

/// A moment of a trip.
pub struct Step {
    pub at: P,
    pub heading: f32,
    /// How much there is not of them: 0 there, 1 gone.
    pub gone: f32,
    /// m gone so far.
    pub walked: f32,
    /// m to the nearer end.
    pub end: f32,
}

/// Share of a drive in which a car gathers speed, and in which it brakes.
const EASE: f32 = 0.12;
/// s in which somebody on foot gathers speed, or this share of the way's time if that is less.
const GATHERS: (f32, f32) = (0.7, 0.2);
/// Half a car's wheelbase, m.
const AXLE: f32 = 1.4;

impl Trip {
    pub fn at(&self, t: f32) -> Step {
        let (long, all) = (self.track.long(), (self.t1 - self.t0).max(1e-3));
        let s = (t - self.t0).clamp(0.0, all);
        let edge = FADE.min(all * 0.3);
        let share = match s / all {
            // (they are where they were until they are gone from there, and so at the end)
            _ if self.hidden => ((s - edge) / (all - 2.0 * edge)).clamp(0.0, 1.0),
            u if self.wheels => {
                let top = 1.0 / (1.0 - EASE);
                let slow = |u: f32| top * u * u / (2.0 * EASE);
                match u {
                    u if u < EASE => slow(u),
                    u if u > 1.0 - EASE => 1.0 - slow(1.0 - u),
                    u => top * (u - EASE / 2.0),
                }
            }
            u if self.starts => {
                let a = (GATHERS.0 / all).min(GATHERS.1);
                if u < a {
                    u * u / (2.0 * a - a * a)
                } else {
                    (2.0 * u - a) / (2.0 - a)
                }
            }
            u => u,
        };
        let d = long * share;
        let mut gone: f32 = 0.0;
        if self.hidden {
            gone = s.min(all - s) / edge;
        }
        if self.appears {
            gone = gone.max(1.0 - s / edge);
        }
        if self.vanishes {
            gone = gone.max(1.0 - (all - s) / edge);
        }
        let (at, heading) = if self.wheels && long > 4.0 * AXLE {
            // its axles are on the way, and it is between them
            let m = d.clamp(AXLE, long - AXLE);
            let (a, b) = (self.track.along(m - AXLE).0, self.track.along(m + AXLE).0);
            let h = (b.1 - a.1).atan2(b.0 - a.0);
            let c = mix(a, b, 0.5);
            ((c.0 + h.cos() * (d - m), c.1 + h.sin() * (d - m)), h)
        } else {
            self.track.along(d)
        };
        Step { at, heading, gone: gone.clamp(0.0, 1.0), walked: d, end: d.min(long - d) }
    }

    /// m a second.
    pub fn speed(&self) -> f32 {
        self.track.long() / (self.t1 - self.t0).max(1e-3)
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

/// Seconds of the run to a tick.
const TICK: f32 = 300.0;

impl Beat {
    /// How much faster than life those move who have time enough: by the square root of the pace, so
    /// that a faster pace is plainly faster, and a street at the slowest still a street.
    pub fn quick(self) -> f32 {
        (TICK / self.lasts.max(TICK / 3600.0)).sqrt()
    }

    /// s that any trip takes at least. When ticks come faster than that, some are passed over.
    pub fn least(self) -> f32 {
        0.55 + 0.7 * self.lasts.min(1.0).sqrt()
    }
}

/// How someone goes.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// m/s that they go at least, at the pace of life.
    pub usual: f32,
    /// How late after a tick they set out, as a share of what is customary.
    pub late: f32,
    /// s that any trip takes at least.
    pub least: f32,
}

impl Pace {
    fn late(&self, b: Beat) -> f32 {
        self.late * (0.45 * b.lasts).min(12.0)
    }
}

/// From when to when a trip of `long` m goes. `fresh`: it was not seen before, and may be half over
/// or done. Whoever has far to go is on the way until the tick after sends them on, without a stop.
pub fn plan(long: f32, p: Pace, b: Beat, fresh: bool) -> (f32, f32) {
    let late = p.late(b);
    let start = if fresh { b.came + late } else { (b.came + late).max(b.time) };
    let all = (b.came + b.lasts + late - start).max(p.least);
    (start, start + all.min((long / (p.usual * b.quick())).max(0.3)))
}

/// Around the buildings between two places for someone (or something) `wide` m to each side: the
/// corners to pass, without the ends. Whether that leads clear of them.
pub fn skirt(land: &Land, a: P, b: P, wide: f32, deep: u32, seen: &mut Vec<u32>, out: &mut Vec<P>) -> bool {
    let mut hit = vec![];
    land.between(a, b, wide, &mut hit);
    let lot = |k: &u32| &land.lots[*k as usize];
    hit.retain(|k| !seen.contains(k));
    let first =
        hit.iter().copied().min_by(|p, q| dist((lot(p).x, lot(p).y), a).total_cmp(&dist((lot(q).x, lot(q).y), a)));
    let Some(k) = first else { return true };
    if deep == 0 {
        return false;
    }
    let l: Lot = *lot(&k);
    let c = l.corners(wide + 0.55);
    let mut best: Option<(f32, [P; 2], usize)> = None;
    for i in 0..4 {
        for (j, n) in [(i, 1), ((i + 1) % 4, 2), ((i + 3) % 4, 2)] {
            let (p, q) = (c[i], c[j]);
            if l.crossed(a, p, wide + 0.15) || l.crossed(q, b, wide + 0.15) {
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
    let mut clear = skirt(land, a, via[0], wide, deep - 1, seen, out);
    out.push(via[0]);
    if n == 2 {
        clear &= skirt(land, via[0], via[1], wide, deep - 1, seen, out);
        out.push(via[1]);
    }
    clear & skirt(land, via[1], b, wide, deep - 1, seen, out)
}

/// Between two places through yards and alleys, square by square: for where going around one building
/// after the other leads nowhere. The corners to pass, without the ends.
fn thread(land: &Land, a: P, b: P, wide: f32) -> Option<Vec<P>> {
    const CELL: f32 = 1.5;
    const ROOM: f32 = 45.0;
    let (x0, y0) = (a.0.min(b.0) - ROOM, a.1.min(b.1) - ROOM);
    let side = |d: f32| ((d.abs() + 2.0 * ROOM) / CELL).ceil() as usize;
    let (nx, ny) = (side(a.0 - b.0), side(a.1 - b.1));
    if nx * ny > 40_000 {
        return None;
    }
    let place = |k: usize| (x0 + ((k % nx) as f32 + 0.5) * CELL, y0 + ((k / nx) as f32 + 0.5) * CELL);
    let cell = |p: P| ((p.1 - y0) / CELL) as usize * nx + ((p.0 - x0) / CELL) as usize;
    let clear = |p: P, q: P| {
        let mut hit = vec![];
        land.between(p, q, wide, &mut hit);
        hit.is_empty()
    };
    let near = |p: P| {
        let c = cell(p) as isize;
        let around = (-2..=2).flat_map(|j| (-2..=2).map(move |i| c + j * nx as isize + i));
        let free = around.filter(|&k| clear(p, place(k as usize)));
        free.min_by(|&k, &l| dist(p, place(k as usize)).total_cmp(&dist(p, place(l as usize)))).map(|k| k as usize)
    };
    let (from, goal) = (near(a)?, near(b)?);
    let mut back = vec![usize::MAX; nx * ny];
    let mut far = vec![f32::MAX; nx * ny];
    let mut open = std::collections::BinaryHeap::from([(std::cmp::Reverse(0u32), from)]);
    (back[from], far[from]) = (from, 0.0);
    while let Some((_, k)) = open.pop() {
        if k == goal {
            break;
        }
        let (i, j) = ((k % nx) as isize, (k / nx) as isize);
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let (u, v) = (i + di, j + dj);
            if u < 0 || v < 0 || u >= nx as isize || v >= ny as isize {
                continue;
            }
            let n = v as usize * nx + u as usize;
            let d = far[k] + CELL * ((di * di + dj * dj) as f32).sqrt();
            if d < far[n] && clear(place(k), place(n)) {
                (far[n], back[n]) = (d, k);
                open.push((std::cmp::Reverse(((d + dist(place(n), place(goal))) * 16.0) as u32), n));
            }
        }
    }
    if back[goal] == usize::MAX {
        return None;
    }
    let mut all = vec![b, place(goal)];
    let mut k = goal;
    while k != from {
        k = back[k];
        all.push(place(k));
    }
    all.push(a);
    all.reverse();
    // straight wherever one can see from one corner to a later one
    let mut out = vec![];
    let mut at = 0;
    while at + 1 < all.len() {
        let next = (at + 1..all.len()).rev().find(|&n| clear(all[at], all[n])).unwrap_or(at + 1);
        out.push(all[next]);
        at = next;
    }
    out.pop();
    Some(out)
}

/// A way with all its walls gone around.
pub fn clear_of_walls(land: &Land, way: &[P], wide: f32) -> Vec<P> {
    // (a corner of it that lies in a building is no corner to pass)
    let ends = [0, way.len().saturating_sub(1)];
    let free = |k: usize, p: P| ends.contains(&k) || land.house_at(p.0, p.1, wide).is_none();
    let way: Vec<P> = way.iter().enumerate().filter(|(k, p)| free(*k, **p)).map(|x| *x.1).collect();
    let mut out = Vec::with_capacity(way.len() + 4);
    for w in way.windows(2) {
        out.push(w[0]);
        let mut around = vec![];
        // (going around one building may lead back through one that was already gone around, which
        // `skirt` takes for passed: so what it found is looked at once more)
        let mut hit = vec![];
        let mut clear = |way: &[P]| {
            let ends = [&w[..1], way, &w[1..]].concat();
            ends.windows(2).all(|l| {
                land.between(l[0], l[1], wide, &mut hit);
                hit.is_empty()
            })
        };
        if !skirt(land, w[0], w[1], wide, 4, &mut vec![], &mut around) || !clear(&around) {
            around = thread(land, w[0], w[1], wide).unwrap_or(around);
        }
        out.extend(around);
    }
    out.extend(way.last());
    out
}

/// Beside the middle of the road: every corner but the ends moved `side` m to the right.
pub fn beside(way: &[P], side: f32) -> Vec<P> {
    let n = way.len();
    if n < 3 {
        return way.to_vec();
    }
    let dir = |a: P, b: P| {
        let l = dist(a, b).max(1e-3);
        ((b.0 - a.0) / l, (b.1 - a.1) / l)
    };
    let mut out: Vec<P> = vec![way[0]];
    for k in 1..n - 1 {
        // (from one road point to the next: at the ends one comes in from the yard)
        let u = if k > 1 { dir(way[k - 1], way[k]) } else { dir(way[k], way[k + 1]) };
        let v = if k < n - 2 { dir(way[k], way[k + 1]) } else { u };
        let (mx, my) = (u.0 + v.0, u.1 + v.1);
        let l = mx.hypot(my);
        let (nx, ny) = if l > 0.4 { (my / l, -mx / l) } else { (u.1, -u.0) };
        let miter = (2.0 / l.max(1.3)).min(1.5);
        let p = (way[k].0 + nx * side * miter, way[k].1 + ny * side * miter);
        out.push(p);
    }
    out.push(way[n - 1]);
    out
}

/// How the undead go: straight for it, more or less. Each bends a little to one side and staggers, so
/// that many who go the same way are a crowd and not a line.
pub fn straying(a: P, b: P, id: u32) -> Vec<P> {
    let l = dist(a, b);
    let n = (l / 14.0) as u32;
    if n < 2 {
        return vec![a, b];
    }
    let (ux, uy) = ((b.0 - a.0) / l, (b.1 - a.1) / l);
    let bend = (dice(id, 47) - 0.5) * (0.12 * l).min(16.0);
    let on = |k: u32| {
        let t = k as f32 / n as f32;
        let off = bend * (t * std::f32::consts::PI).sin() + (dice(id ^ (k * 977), 95) - 0.5) * 2.2;
        let p = mix(a, b, t);
        (p.0 + uy * off, p.1 - ux * off)
    };
    std::iter::once(a).chain((1..n).map(on)).chain([b]).collect()
}

/// What the engine said of someone: where, and in which building (-1: none).
pub type Aim = (f32, f32, i32);

#[derive(Clone)]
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
    /// Looks to where it heard something, whatever it stands before.
    pub heeds: bool,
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
            heeds: false,
        }
    }

    /// The pace has changed, and what was to take a second takes `by`: from where they are now.
    pub fn retime(&mut self, now: f32, by: f32) {
        let then = |t: f32| now + (t - now) * by;
        if let Some(t) = &mut self.trip {
            let share = t.at(now).walked / t.track.long().max(1e-3);
            (t.t0, t.t1) = (then(t.t0), then(t.t1));
            // (who has set out has: how long one takes to gather speed is no share of the way, and would put
            // them back or ahead)
            if t.starts && share > 0.0 && share < 0.999 {
                (t.starts, t.t0) = (false, now - (t.t1 - now) * share / (1.0 - share));
            }
        }
        self.rest = then(self.rest);
    }

    /// The way they still have to go, from where they are.
    pub fn rest_of_way(&self) -> Vec<P> {
        let Some(t) = &self.trip else { return vec![self.at] };
        let ahead = t.track.at.iter().zip(&t.track.far).filter(|x| *x.1 > self.walked + 1e-3).map(|x| *x.0);
        std::iter::once(self.at).chain(ahead).collect()
    }

    /// Goes that way from here on, by when they would have been there.
    pub fn go_by(&mut self, way: Vec<P>, time: f32) {
        if let Some(t) = &mut self.trip {
            (t.track, t.appears, t.starts) = (Track::new(way), false, t.starts && self.walked <= 0.0);
            t.t0 = t.t0.max(time);
            t.t1 = t.t1.max(t.t0 + 0.2);
        }
    }

    /// The same moment on another land, where other walls stand: they are where they were, and go around
    /// what is in their way there. False: they stood where there is a house now.
    pub fn on_other_land(&mut self, land: &Land, time: f32) -> bool {
        match &self.trip {
            Some(t) if t.hidden || t.wheels => true,
            Some(t) => {
                let (stroll, old) = (t.stroll, self.rest_of_way());
                let new = clear_of_walls(land, &old, 0.35);
                if new != old && stroll {
                    self.trip = None;
                } else if new != old {
                    self.go_by(new, time);
                }
                true
            }
            None => self.aim.is_none_or(|a| a.2 != -1) || land.house_at(self.at.0, self.at.1, 0.2).is_none(),
        }
    }

    /// Goes on to `time`. Whether there is still something to be seen.
    pub fn go(&mut self, time: f32, dt: f32) -> bool {
        self.moving = false;
        self.gone = 0.0;
        let heeds = std::mem::take(&mut self.heeds);
        let mut face = self.wall.filter(|_| !heeds);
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
            // (the faster they go, the faster they turn)
            let v = self.trip.as_ref().filter(|_| self.moving).map_or(0.0, |t| if t.wheels { 1e4 } else { t.speed() });
            let most = 7.0f32.max(v * 1.6) * dt;
            self.heading += turn(self.heading, h).clamp(-most, most);
        }
        self.gone = self.gone.max(1.0 - (time - self.born) / FADE);
        if let Some(t) = self.left {
            self.gone = self.gone.max((time - t) / FADE);
        }
        self.left.is_none() || self.gone < 1.0
    }
}

/// Everyone of a kind who is in view, found by number.
#[derive(Clone, Default)]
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
    const LEGS: Pace = Pace { usual: 1.0, late: 0.0, least: 1.0 };

    fn trip(long: f32, p: Pace, b: Beat, wheels: bool) -> Trip {
        let (t0, t1) = plan(long, p, b, false);
        let track = Track::new(vec![(0.0, 0.0), (long, 0.0)]);
        Trip { track, t0, t1, hidden: false, appears: false, vanishes: false, stroll: false, wheels, starts: false }
    }

    #[test]
    fn a_short_way_is_done_before_the_next_tick_and_a_long_one_with_it() {
        let quick = SLOW.quick();
        assert_eq!(plan(10.0 * quick, LEGS, SLOW, false), (100.0, 110.0));
        assert_eq!(plan(40.0 * quick, LEGS, SLOW, false), (100.0, 125.0));
    }

    #[test]
    fn everyone_goes_all_the_way_evenly_and_in_sight() {
        for (long, lasts) in [(400.0, 25.0), (400.0, 1.0), (90.0, 0.03)] {
            for wheels in [false, true] {
                let t = trip(long, LEGS, Beat { lasts, ..SLOW }, wheels);
                let n = 500;
                let mut last = t.at(t.t0);
                for k in 1..=n {
                    let s = t.at(t.t0 + (t.t1 - t.t0) * k as f32 / n as f32);
                    let far = dist(s.at, last.at);
                    assert!(s.gone == 0.0 && far <= long / n as f32 * 1.2, "{long} m in {lasts} s: {far}");
                    last = s;
                }
                assert!(dist(last.at, (long, 0.0)) < 1e-2);
            }
        }
    }

    #[test]
    fn whoever_goes_on_does_not_stop_between_two_ticks() {
        let p = Pace { late: 0.7, ..LEGS };
        let (t0, t1) = plan(400.0, p, SLOW, false);
        assert!(t0 > 100.0 && t1 > 125.0);
        // the next tick came at 125 s, and at the end of the first way the second begins
        let next = Beat { time: t1, came: 125.0, lasts: 25.0 };
        assert!((plan(400.0, p, next, false).0 - t1).abs() < 1e-3);
    }

    #[test]
    fn another_pace_takes_nobody_from_where_they_are() {
        let mut m = Mover::new(1, (0.0, 0.0), 0.0);
        m.trip = Some(trip(400.0, LEGS, SLOW, false));
        m.go(110.0, 0.1);
        let (was, v) = (m.at, m.trip.as_ref().unwrap().speed());
        m.retime(110.0, 0.2);
        m.go(110.0, 0.0);
        assert!(dist(was, m.at) < 1e-2 && (m.trip.as_ref().unwrap().speed() / v - 5.0).abs() < 1e-2);
    }

    #[test]
    fn the_undead_go_straight_for_it_and_not_in_a_line() {
        let (a, b) = ((0.0, 0.0), (300.0, 120.0));
        let long = |w: &[P]| w.windows(2).map(|p| dist(p[0], p[1])).sum::<f32>();
        let ways: Vec<Vec<P>> = (0..200).map(|id| straying(a, b, id)).collect();
        for w in &ways {
            assert_eq!((w[0], w[w.len() - 1]), (a, b));
            assert!(long(w) < 1.06 * dist(a, b), "{} for {}", long(w), dist(a, b));
        }
        let mid: Vec<P> = ways.iter().map(|w| w[w.len() / 2]).collect();
        assert!(mid.iter().any(|p| dist(*p, mid[0]) > 8.0));
    }
}
