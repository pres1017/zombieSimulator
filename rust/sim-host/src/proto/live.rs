//! Who and what moves in view between two ticks, and what shines: buffers for the graphics card.
//!
//! A tick is five minutes, so where someone is at a moment between two ticks is made up here:
//! along the road for those who go somewhere, a few steps to and fro for those who stay. It is
//! never told as a fact and never goes back to the engine.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::Arc;

use sim_core::history::record::{house, state};

use super::chunk::{Key, Lamp, WIDTH};
use super::folk::Folk;
use super::land::{trades, Land};
use super::mesh::{dice, pick};
use crate::map::{class, Class, Map};
use crate::scene::Kind;
use crate::snap::{crawls, shown, Snap, BOARDED};

/// Floats to a figure or a car: a transform (12), a color (4), four numbers.
pub const FLOATS: usize = 20;
/// Floats to a light: a flat transform (8) and a color (4).
pub const LIGHT: usize = 12;
/// From this close (pixels to the meter) people are people, and not dots.
pub const FIGURES_FROM: f32 = 2.2;
/// Up to this close it is the county that is looked at: the undead wherever they are, and homes.
pub const COUNTY_TO: f32 = 0.10;
const WALK: f32 = 700.0;
/// Pixels to the meter from which cars at rest are drawn, and how many cars at once at most.
const PARKED_FROM: f32 = 0.5;
const MOST_CARS: usize = 2500;
/// Street lamps drawn at once at most: beyond that they are a glow, and fewer and brighter make the same.
const MOST_LAMPS: usize = 2000;
const MOST: usize = 6000;
/// Ways worked out in a frame at most.
const WAYS: usize = 16;

/// Rows of the figures' picture.
mod pose {
    pub const STAND: f32 = 0.0;
    pub const WALK: f32 = 1.0;
    pub const CROUCH: f32 = 8.0;
    pub const SHAMBLE: f32 = 11.0;
    pub const REACH: f32 = 17.0;
    pub const CRAWL: f32 = 19.0;
    pub const CORPSE: f32 = 21.0;
    pub const ALL: f32 = 22.0;
}

/// What is looked at: the ground in view, m, and from where.
#[derive(Debug, Clone, Copy)]
pub struct Eye {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub ppm: f32,
    /// Radians the camera is turned from north, counterclockwise.
    pub yaw: f32,
    /// Seconds of play, for steps and shuffling; it stands while the run stands.
    pub time: f32,
    /// 0 by day to 1 by night.
    pub night: f32,
    pub hour: f32,
}

impl Eye {
    fn sees(&self, x: f32, y: f32, slack: f32) -> bool {
        x >= self.x0 - slack && x <= self.x1 + slack && y >= self.y0 - slack && y <= self.y1 + slack
    }
}

type P = (f32, f32);

struct Track {
    at: Vec<P>,
    far: Vec<f32>,
}

impl Track {
    fn new(at: Vec<P>) -> Track {
        let mut far = vec![0.0; at.len()];
        for k in 1..at.len() {
            far[k] = far[k - 1] + dist(at[k], at[k - 1]);
        }
        Track { at, far }
    }
    fn long(&self) -> f32 {
        self.far.last().copied().unwrap_or(0.0)
    }
    /// The place at a share of the way, the heading, and how far it is to the nearer end.
    fn along(&self, share: f32) -> (P, f32, f32) {
        let n = self.at.len();
        if n < 2 {
            return (self.at.first().copied().unwrap_or_default(), 0.0, 0.0);
        }
        let d = share.clamp(0.0, 1.0) * self.far[n - 1];
        let k = self.far.partition_point(|&f| f < d).clamp(1, n - 1);
        let (a, b, l) = (self.at[k - 1], self.at[k], self.far[k] - self.far[k - 1]);
        let t = if l > 0.0 { (d - self.far[k - 1]) / l } else { 1.0 };
        (mix(a, b, t), (b.1 - a.1).atan2(b.0 - a.0), d.min(self.far[n - 1] - d))
    }
}

fn dist(a: P, b: P) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn mix(a: P, b: P, t: f32) -> P {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

#[derive(Clone, Copy)]
struct Hit {
    kind: Kind,
    id: u32,
    at: P,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Shown {
    pub people: usize,
    pub undead: usize,
    pub bodies: usize,
    pub cars: usize,
    pub lights: usize,
    pub left_out: usize,
}

/// A car's place: where, which way it points (radians from east), and whether it is on a road.
#[derive(Clone, Copy, PartialEq, Default)]
struct Berth {
    at: P,
    angle: f32,
    road: bool,
}

pub struct Live {
    map: Arc<Map>,
    land: Arc<Land>,
    prev: Option<Arc<Snap>>,
    now: Option<Arc<Snap>>,
    walks: HashMap<(bool, u32), Track>,
    drives: HashMap<u32, Track>,
    berths: [Vec<Berth>; 2],
    hits: Vec<Hit>,
    /// The lamps of the squares that are there.
    pub lamps: HashMap<Key, Vec<Lamp>>,
    pub chosen: Option<(Kind, i64)>,
    pub dev: bool,
    pub figures: Vec<f32>,
    pub cars: [Vec<f32>; 8],
    pub lights: Vec<f32>,
    pub shown: Shown,
}

impl Live {
    pub fn new(map: Arc<Map>, land: Arc<Land>) -> Live {
        Live {
            map,
            land,
            prev: None,
            now: None,
            walks: HashMap::new(),
            drives: HashMap::new(),
            berths: [vec![], vec![]],
            hits: vec![],
            lamps: HashMap::new(),
            chosen: None,
            dev: false,
            figures: vec![],
            cars: Default::default(),
            lights: vec![],
            shown: Shown::default(),
        }
    }

    pub fn take(&mut self, s: Arc<Snap>) {
        self.walks.clear();
        self.drives.clear();
        let near = self.now.as_ref().is_some_and(|n| (0..=3).contains(&(s.tick - n.tick)));
        self.berths.swap(0, 1);
        self.berths[1] = self.park(&s);
        if !near {
            self.berths[0] = self.berths[1].clone();
        }
        let last = self.now.replace(s);
        self.prev = if near { last } else { None };
    }

    /// Where every car stands. One keeps its place for as long as it stays.
    fn park(&self, s: &Snap) -> Vec<Berth> {
        let c = &s.cars;
        let mut taken: HashMap<(i32, u32), ()> = HashMap::new();
        (0..c.x.len())
            .map(|k| {
                let id = k as u32;
                let home = usize::try_from(c.b[k]).ok().filter(|_| c.s[k] == 0).filter(|b| *b < self.map.houses.len());
                let Some(b) = home else {
                    // on or beside a road, along it
                    let at = (c.x[k], c.y[k]);
                    let Some((r, p, far)) = self.land.road(&self.map, at.0, at.1, 40.0) else {
                        return Berth { at, angle: dice(id, 9) * TAU, road: false };
                    };
                    let (r, kind) = self.map.roads[r as usize];
                    let mut a = (r[3] - r[1]).atan2(r[2] - r[0]);
                    if dice(id, 10) < 0.5 {
                        a += std::f32::consts::PI;
                    }
                    let lane = WIDTH[usize::from(kind.min(4))] * 0.24;
                    let (sn, cs) = a.sin_cos();
                    let (skew, wide) = if c.s[k] == 4 {
                        (0.5 * (dice(id, 11) - 0.5), lane * (0.4 + 1.2 * dice(id, 12)))
                    } else {
                        (0.0, lane)
                    };
                    let on = if far < 12.0 { p } else { at };
                    // (many share a node of the map: they stand one behind the other)
                    let back = (dice(id, 13) - 0.5) * 34.0;
                    let at = (on.0 + sn * wide + cs * back, on.1 - cs * wide + sn * back);
                    return Berth { at, angle: a + skew, road: true };
                };
                let (h, lot) = (&self.map.houses[b], &self.land.lots[b]);
                let (a, d) = (lot.w / 2.0, lot.d / 2.0);
                let (u, v, turn) = if trades(h.kind) || class(h.kind) == Class::Work {
                    let wide = a + if matches!(h.kind, 4..=7 | 18) { 3.0 } else { 7.0 };
                    let n = ((wide * 2.0 / 2.9) as u32).max(1);
                    let mut j = (dice(id, 14) * n as f32) as u32;
                    let mut tries = 0;
                    while taken.contains_key(&(b as i32, j)) && tries < n * 3 {
                        j = (j + 1) % (n * 3);
                        tries += 1;
                    }
                    taken.insert((b as i32, j), ());
                    let (row, col) = (j / n, j % n);
                    (-wide + 1.85 + col as f32 * 2.9, -d - 5.2 - row as f32 * 7.5, std::f32::consts::FRAC_PI_2)
                } else {
                    let mut j = 0;
                    while taken.contains_key(&(b as i32, j)) {
                        j += 1;
                    }
                    taken.insert((b as i32, j), ());
                    let side = if dice(b as u32, 21) < 0.5 { -1.0 } else { 1.0 };
                    let row = (j % 3) as f32;
                    let over = (j / 3) as f32 * 2.6;
                    (side * (a + 2.2 + over), -d + 1.2 - row * 5.6, std::f32::consts::FRAC_PI_2)
                };
                let (sn, cs) = lot.angle.sin_cos();
                let nose = if dice(id, 15) < 0.8 { 0.0 } else { std::f32::consts::PI };
                Berth {
                    at: (lot.x + u * cs - v * sn, lot.y + u * sn + v * cs),
                    angle: lot.angle + turn + nose + 0.10 * (dice(id, 16) - 0.5),
                    road: false,
                }
            })
            .collect()
    }

    /// From one place to another on foot or by car: out to the road, along it, and in again.
    fn way(&self, a: P, b: P) -> Vec<P> {
        let l = dist(a, b);
        if l < 30.0 {
            return vec![a, b];
        }
        let curb = |p: P| self.land.road(&self.map, p.0, p.1, 90.0).filter(|r| r.2 > 1.0).map(|r| r.1);
        let (ca, cb) = (curb(a), curb(b));
        let mid = self.map.ways.between(ca.unwrap_or(a), cb.unwrap_or(b));
        let mut out = Vec::with_capacity(mid.len() + 2);
        if ca.is_some() {
            out.push(a);
        }
        out.extend(mid);
        if cb.is_some() {
            out.push(b);
        }
        out
    }

    /// Somewhere of their own about a place: outside of the walls, if it is a building's.
    fn stand(&self, x: f32, y: f32, id: u32, salt: u32, loose: f32) -> (P, Option<P>) {
        let (u, v) = (dice(id, salt) - 0.5, dice(id, salt + 1) - 0.5);
        if let Some(b) = self.map.house_at(x, y, 1.0) {
            let lot = &self.land.lots[b as usize];
            // most at the front, where the door is
            let r = dice(id, salt + 2);
            let deep = 0.8 + 3.2 * dice(id, salt + 3) * dice(id, salt + 4);
            let (a, d) = (lot.w / 2.0, lot.d / 2.0);
            let (p, q) = match r {
                r if r < 0.62 => (u * 2.0 * a, -d - deep),
                r if r < 0.75 => (-a - deep, v * 2.0 * d),
                r if r < 0.88 => (a + deep, v * 2.0 * d),
                _ => (u * 2.0 * a, d + deep),
            };
            let (s, c) = lot.angle.sin_cos();
            return ((lot.x + p * c - q * s, lot.y + p * s + q * c), Some((lot.x, lot.y)));
        }
        ((x + u * loose, y + v * loose), None)
    }

    pub fn frame(&mut self, e: Eye, share: f32) {
        self.hits.clear();
        self.figures.clear();
        self.lights.clear();
        self.cars.iter_mut().for_each(Vec::clear);
        self.shown = Shown::default();
        let Some(now) = self.now.clone() else { return };
        let prev = self.prev.clone().unwrap_or_else(|| now.clone());
        self.draw_cars(&now, e, share);
        if e.ppm < COUNTY_TO {
            self.county(&now, e);
        } else {
            self.draw_figures(Kind::Undead, &now, &prev, e, share);
            self.draw_figures(Kind::Person, &now, &prev, e, share);
        }
        if e.night > 0.02 && e.ppm > 0.12 {
            self.shine(&now, e);
        }
        self.shown.lights = self.lights.len() / LIGHT;
    }

    fn put(to: &mut Vec<f32>, at: P, angle: f32, size: f32, c: [f32; 4], n: [f32; 4]) {
        // (y up: a turn about it; north is -z)
        let (s, k) = angle.sin_cos();
        let z = size;
        to.extend_from_slice(&[k * z, 0.0, s * z, at.0, 0.0, z, 0.0, 0.0, -s * z, 0.0, k * z, -at.1]);
        to.extend_from_slice(&c);
        to.extend_from_slice(&n);
    }

    /// A dot for each of the undead, also indoors, and for a share of the places with people in them.
    fn county(&mut self, now: &Snap, e: Eye) {
        let z = &now.undead;
        let dots = (0..z.x.len()).filter(|&k| z.s[k] & state::DEAD == 0 && e.sees(z.x[k], z.y[k], 0.0));
        let dots: Vec<usize> = dots.collect();
        let keep = MOST as f32 / dots.len().max(1) as f32;
        let homes = now
            .houses
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, h)| h[1] > 0 && h[0] & (house::POWER | house::GENERATOR) != 0);
        let n = now.houses.len() / 4;
        for (b, _) in homes {
            let h = &self.map.houses[b];
            if dice(b as u32, 62) * (n as f32) < 3000.0 && e.sees(h.x, h.y, 0.0) {
                Live::put(&mut self.figures, (h.x, h.y), 0.0, 1.0, [0.0; 4], [-1.0, 3.0, 0.0, 0.0]);
            }
        }
        for k in dots {
            if dice(k as u32, 31) <= keep {
                Live::put(&mut self.figures, (z.x[k], z.y[k]), 0.0, 1.0, [0.0; 4], [-1.0, 1.0, 0.0, 0.0]);
                self.shown.undead += 1;
            }
        }
    }

    fn draw_cars(&mut self, now: &Snap, e: Eye, share: f32) {
        if e.ppm < 0.12 {
            return;
        }
        let mut worked = 0;
        // (from far away a car is less than a pixel: those on the road alone, and not too many)
        let roads_only = e.ppm < PARKED_FROM;
        let count = |b: &&Berth| (b.road || !roads_only) && e.sees(b.at.0, b.at.1, 12.0);
        let keep = MOST_CARS as f32 / self.berths[1].iter().filter(count).count().max(1) as f32;
        for k in 0..now.cars.x.len() {
            let id = k as u32;
            let b = self.berths[1][k];
            let a = self.berths[0].get(k).copied().unwrap_or(b);
            if roads_only && !a.road && !b.road
                || keep < 1.0 && dice(id, 32) > keep && self.chosen != Some((Kind::Car, id.into()))
            {
                continue;
            }
            let moved = dist(a.at, b.at) > 14.0;
            let slack = if moved { 60.0 + dist(a.at, b.at) * 0.25 } else { 12.0 };
            let near = |p: P| e.sees(p.0, p.1, slack);
            if !near(a.at)
                && !near(b.at)
                && !(moved && e.sees((a.at.0 + b.at.0) / 2.0, (a.at.1 + b.at.1) / 2.0, slack + dist(a.at, b.at) / 2.0))
            {
                continue;
            }
            let (mut at, mut angle) = (b.at, b.angle);
            let mut going = false;
            if moved && share < 1.0 {
                if !self.drives.contains_key(&id) && worked < WAYS {
                    worked += 1;
                    let way = self.way(a.at, b.at);
                    self.drives.insert(id, Track::new(way));
                }
                if let Some(t) = self.drives.get(&id) {
                    let (p, h, end) = t.along(share);
                    // to the right of the middle, but not at the curb it starts from
                    let off = 1.9 * (end / 14.0).min(1.0);
                    (at, angle, going) = ((p.0 + h.sin() * off, p.1 - h.cos() * off), h, true);
                } else {
                    (at, angle) = (a.at, a.angle);
                }
            }
            if !e.sees(at.0, at.1, 12.0) {
                continue;
            }
            let job = self.map.drivers.get(k).copied().unwrap_or(-1);
            let model = match (now.cars.kind[k], job) {
                (2, _) => 3,
                (_, 5) => 4,
                (1, _) => 2,
                _ if dice(id, 17) < 0.45 => 1,
                _ => 0,
            };
            let mut c = if model == 4 {
                [0.16, 0.19, 0.26]
            } else {
                pick(
                    &[
                        [0.80, 0.79, 0.75],
                        [0.66, 0.67, 0.68],
                        [0.34, 0.36, 0.40],
                        [0.20, 0.21, 0.24],
                        [0.60, 0.22, 0.18],
                        [0.26, 0.36, 0.52],
                        [0.62, 0.54, 0.40],
                        [0.28, 0.38, 0.32],
                        [0.72, 0.70, 0.64],
                        [0.48, 0.26, 0.22],
                    ],
                    id,
                    18,
                )
            };
            let left = now.cars.s[k] == 4;
            if left {
                c = c.map(|v| v * 0.72 + 0.04);
            }
            let lit = if going && e.night > 0.15 || going && model == 4 { 1.0 } else { 0.0 };
            Live::put(
                &mut self.cars[model],
                at,
                angle,
                1.0,
                [1.0; 4],
                [c[0], c[1], c[2], lit + 2.0 * f32::from(u8::from(left))],
            );
            if lit > 0.0 && e.night > 0.15 && e.ppm > 0.6 {
                let (s, cs) = angle.sin_cos();
                self.light((at.0 + cs * 8.5, at.1 + s * 8.5), 9.0, [1.0, 0.90, 0.66], 0.62 * e.night);
                self.light((at.0 - cs * 3.4, at.1 - s * 3.4), 3.6, [1.0, 0.14, 0.10], 0.42 * e.night);
            }
            self.hits.push(Hit { kind: Kind::Car, id, at });
            self.shown.cars += 1;
        }
    }

    fn draw_figures(&mut self, kind: Kind, now: &Arc<Snap>, prev: &Arc<Snap>, e: Eye, share: f32) {
        let undead = kind == Kind::Undead;
        let (f, was, salt) = if undead { (&now.undead, &prev.undead, 21) } else { (&now.people, &prev.people, 11) };
        let close = e.ppm >= FIGURES_FROM;
        let gone = if undead { 0 } else { state::GONE };
        let away = state::DEAD | gone;
        // (someone got up again: what lies there is not them)
        let mut walks_on: Vec<bool> = vec![];
        if !undead && close {
            walks_on = vec![false; f.x.len()];
            now.was.iter().filter(|w| **w >= 0).for_each(|&w| {
                if let Some(x) = walks_on.get_mut(w as usize) {
                    *x = true;
                }
            });
        }
        let mut found: Vec<(u32, P, f32, f32, bool)> = vec![]; // who, where, heading, pose, moving
        let mut worked = 0;
        for k in 0..f.x.len() {
            let id = k as u32;
            let (x, y) = (f.x[k], f.y[k]);
            if !e.sees(x, y, WALK) {
                continue;
            }
            if f.s[k] & away != 0 {
                // a body, where they fell in the open
                if close
                    && f.s[k] & state::DEAD != 0
                    && f.s[k] & gone == 0
                    && f.at[k] == -1
                    && !walks_on.get(k).copied().unwrap_or(false)
                    && (x, y) != (0.0, 0.0)
                {
                    let (at, _) = self.stand(x, y, id, salt + 40, 5.0);
                    if e.sees(at.0, at.1, 3.0) {
                        self.shown.bodies += 1;
                        self.figure(kind, now, id, at, dice(id, 44) * TAU, pose::CORPSE, e);
                    }
                }
                continue;
            }
            if f.at[k] < -1 {
                continue; // in a car
            }
            let there = k < was.x.len() && was.s[k] & away == 0 && was.at[k] >= -1;
            let (inside, came) = (f.at[k] >= 0, there && was.at[k] != f.at[k]);
            let moved = there && (came || (x, y) != (was.x[k], was.y[k]));
            if inside && (!moved || share >= 1.0) {
                continue;
            }
            let door = |b: i32| -> Option<P> {
                let lot = self.land.lots.get(usize::try_from(b).ok()?)?;
                let (s, c) = lot.angle.sin_cos();
                let v = -lot.d / 2.0 - 0.6;
                Some((lot.x - v * s, lot.y + v * c))
            };
            let (spot, facing) = match door(f.at[k]) {
                Some(d) => (d, None),
                None => self.stand(x, y, id, salt, 6.0),
            };
            let mut at = spot;
            let mut heading = facing.map_or(dice(id, 45) * TAU, |b| (b.1 - spot.1).atan2(b.0 - spot.0));
            let mut going = false;
            if moved && share < 1.0 {
                let from = door(was.at[k]).unwrap_or_else(|| self.stand(was.x[k], was.y[k], id, salt, 6.0).0);
                let l = dist(from, spot);
                if l > WALK {
                    if self.chosen == Some((kind, id.into())) && !self.walks.contains_key(&(undead, id)) {
                        let way = self.way(from, spot); // (for `place`: whoever watches them goes along)
                        self.walks.insert((undead, id), Track::new(way));
                    }
                    if share < 0.95 {
                        continue; // still in the car that brought them
                    }
                } else if l > 0.5 {
                    let key = (undead, id);
                    if !self.walks.contains_key(&key) {
                        // (what is not worked out yet goes straight for now)
                        if close && l > 30.0 && worked < WAYS {
                            worked += 1;
                            let way = self.way(from, spot);
                            self.walks.insert(key, Track::new(way));
                        } else if !close || l <= 30.0 {
                            self.walks.insert(key, Track::new(vec![from, spot]));
                        }
                    }
                    if let Some(t) = self.walks.get(&key) {
                        let (p, h, end) = t.along(share);
                        let wide = if t.at.len() > 2 { 5.2 + 1.6 * (dice(id, 46) - 0.5) } else { 0.0 };
                        let side = if undead {
                            (dice(id, 47) - 0.5) * 9.0
                        } else if dice(id, 47) < 0.5 {
                            wide
                        } else {
                            -wide
                        };
                        let side = side * (end / 10.0).min(1.0);
                        at = (p.0 + h.sin() * side, p.1 - h.cos() * side);
                        heading = h;
                        going = t.long() > 1.0;
                    } else {
                        at = mix(from, spot, share);
                        heading = (spot.1 - from.1).atan2(spot.0 - from.0);
                        going = true;
                    }
                }
            }
            if inside && !going {
                continue;
            }
            let lies = undead && crawls(f.s[k]);
            let mut p = if undead { pose::SHAMBLE } else { pose::STAND };
            if !going && close {
                // a few steps, a while of standing: each at their own time
                let every = if undead { 9.0 } else { 14.0 };
                let t = e.time / every + dice(id, 48) * 97.0;
                let (n, t) = (t.floor(), t.fract());
                let reach = if facing.is_some() {
                    0.5
                } else if undead {
                    3.4
                } else {
                    1.8
                };
                let spot = |n: f32| {
                    let s = n as i64 as u32;
                    (
                        (dice(id ^ s.wrapping_mul(7919), 49) - 0.5) * 2.0 * reach,
                        (dice(id ^ s.wrapping_mul(7919), 50) - 0.5) * 2.0 * reach,
                    )
                };
                let (a, b) = (spot(n), spot(n + 1.0));
                let l = dist(a, b);
                let pace = if undead { 0.45 } else { 0.9 };
                let done = t * every * pace / l.max(0.1);
                let off = mix(a, b, done.min(1.0));
                at = (at.0 + off.0, at.1 + off.1);
                if done < 1.0 {
                    going = true;
                    heading = (b.1 - a.1).atan2(b.0 - a.0);
                } else if facing.is_none() {
                    heading = (b.1 - a.1).atan2(b.0 - a.0) + (dice(id, n as u32) - 0.5) * 2.0;
                }
            }
            if !e.sees(at.0, at.1, 2.5) {
                continue;
            }
            let step = |rate: f32| ((e.time * rate + dice(id, 51) * 6.0) as i64 % 6) as f32;
            if lies {
                p = pose::CRAWL + ((e.time * 1.6 + dice(id, 51) * 2.0) as i64 % 2) as f32;
            } else if undead && facing.is_some() && !going {
                p = pose::REACH + ((e.time * 1.4 + dice(id, 51) * 2.0) as i64 % 2) as f32;
            } else if going {
                p = if undead {
                    pose::SHAMBLE + step(5.0)
                } else {
                    pose::WALK + step(if f.act[k] == 5 { 14.0 } else { 9.0 })
                };
            } else if undead {
                p = pose::SHAMBLE;
            } else if f.act[k] == 7 {
                p = pose::CROUCH;
            }
            found.push((id, at, heading, p, going));
        }
        let keep = if found.len() > MOST { MOST as f32 / found.len() as f32 } else { 1.0 };
        for (id, at, heading, p, _) in found {
            if keep < 1.0 && self.chosen != Some((kind, id.into())) && dice(id, 31) > keep {
                self.shown.left_out += 1;
                continue;
            }
            self.figure(kind, now, id, at, heading, p, e);
            self.hits.push(Hit { kind, id, at });
            if undead {
                self.shown.undead += 1;
            } else {
                self.shown.people += 1;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn figure(&mut self, kind: Kind, now: &Snap, id: u32, at: P, heading: f32, p: f32, e: Eye) {
        let undead = kind == Kind::Undead;
        let s = if undead { now.undead.s[id as usize] } else { shown(now.people.s[id as usize], self.dev) };
        let mark = if self.chosen == Some((kind, id.into())) { 1.0 } else { 0.0 };
        if e.ppm < FIGURES_FROM {
            // a dot, the same on the screen however far
            let how = match () {
                _ if undead => 1.0,
                _ if s & state::INFECTED != 0 => 2.0,
                _ => 0.0,
            };
            Live::put(&mut self.figures, at, 0.0, 1.0, [0.0; 4], [-1.0, how, mark, 0.0]);
            return;
        }
        let folk = if undead {
            let who = now.was.get(id as usize).copied().unwrap_or(-1);
            usize::try_from(who).ok().and_then(|w| self.map.folk.get(w)).copied().unwrap_or_else(|| Folk::stranger(id))
        } else {
            self.map.folk.get(id as usize).copied().unwrap_or_else(|| Folk::stranger(id))
        };
        // the side they show to the camera: 0 is towards it, and on round by eighths
        let toward = heading - e.yaw + std::f32::consts::FRAC_PI_2;
        let side = (-toward / std::f32::consts::FRAC_PI_4).round().rem_euclid(8.0);
        let row = f32::from(folk.body) * pose::ALL + p;
        let blood = match () {
            _ if undead => 0.45 + 0.55 * dice(id, 52),
            _ if p == pose::CORPSE => 0.9,
            _ if s & state::INFECTED != 0 => 0.35,
            _ => 0.0,
        };
        let c = [folk.skin, folk.hair, folk.top, folk.bottom].map(f32::from);
        let dead = if undead { 1.0 } else { 0.0 };
        Live::put(&mut self.figures, at, 0.0, folk.size, c, [row * 8.0 + side, blood, mark, dead]);
    }

    fn light(&mut self, at: P, r: f32, c: [f32; 3], how: f32) {
        // (a flat picture of the ground, south down)
        self.lights.extend_from_slice(&[
            r * 2.0,
            0.0,
            0.0,
            at.0,
            0.0,
            r * 2.0,
            0.0,
            -at.1,
            c[0] * how,
            c[1] * how,
            c[2] * how,
            1.0,
        ]);
    }

    fn shine(&mut self, now: &Snap, e: Eye) {
        let on = |b: i32| match usize::try_from(b) {
            Ok(b) => now.houses.get(b * 4).is_some_and(|h| h & (house::POWER) != 0),
            Err(_) => true,
        };
        let mut lit = vec![];
        let mut seen: std::collections::HashSet<(i32, i32)> = Default::default();
        for l in self.lamps.values().flatten() {
            // (a far square and a near one both know the same lamp)
            if e.sees(l.x, l.y, 14.0) && on(l.b) && seen.insert(((l.x * 2.0) as i32, (l.y * 2.0) as i32)) {
                lit.push((l.x, l.y));
            }
        }
        let keep = (MOST_LAMPS as f32 / lit.len().max(1) as f32).min(1.0);
        for at in lit {
            if keep == 1.0 || dice((at.0 * 8.0) as u32 ^ ((at.1 * 8.0) as u32).rotate_left(16), 33) < keep {
                self.light(at, 12.5 / keep.sqrt(), [1.0, 0.74, 0.40], 0.80 * e.night);
            }
        }
        let size = (e.x1 - e.x0).max(e.y1 - e.y0);
        let near = self.map.houses_in(e.x0, e.y0, size);
        let keep = (3.0 * MOST_LAMPS as f32 / near.len().max(1) as f32).min(1.0);
        for b in near {
            if dice(b, 34) > keep {
                continue;
            }
            let how = glow(now, b as usize, self.map.houses[b as usize].kind, e.hour);
            if how == 0.0 {
                continue;
            }
            let lot = self.land.lots[b as usize];
            if !e.sees(lot.x, lot.y, 25.0) {
                continue;
            }
            let (s, c) = lot.angle.sin_cos();
            let v = -lot.d / 2.0 - 2.0;
            let r = lot.w.max(lot.d) * 0.62 + 3.5;
            self.light((lot.x - v * s, lot.y + v * c), r.min(17.0), [1.0, 0.68, 0.34], (0.30 + 0.4 * how) * e.night);
        }
    }

    /// Four bytes a building for the shader: how it is, how much of it is lit, how badly it was
    /// hurt, and 0 for now.
    pub fn states(&self, hour: f32) -> Vec<u8> {
        let Some(now) = &self.now else { return vec![] };
        let mut out = Vec::with_capacity(now.houses.len());
        for (b, h) in now.houses.as_chunks::<4>().0.iter().enumerate() {
            let how = glow(now, b, self.map.houses[b].kind, hour);
            let hurt = if h[0] & house::BREACHED != 0 { 200 } else { 0 };
            let bits =
                h[0] & (house::POWER | house::BREACHED | house::GENERATOR) | if h[0] & BOARDED != 0 { 8 } else { 0 };
            out.extend([bits, (how * 255.0) as u8, hurt, 0]);
        }
        out
    }

    pub fn now(&self) -> Option<&Arc<Snap>> {
        self.now.as_ref()
    }

    /// The person, undead or car drawn nearest to a place, within `reach` m.
    pub fn touch(&self, at: P, reach: f32) -> Option<(Kind, i64)> {
        let rank = |h: &Hit| dist(h.at, at) * if h.kind == Kind::Person { 0.6 } else { 1.0 };
        let mut near: Vec<&Hit> = self
            .hits
            .iter()
            .filter(|h| dist(h.at, at) <= if h.kind == Kind::Car { reach.max(2.0) } else { reach })
            .collect();
        near.sort_by(|a, b| rank(a).total_cmp(&rank(b)));
        for h in near {
            if h.kind == Kind::Car {
                let of = |s: &Snap| s.people.at.iter().position(|&a| a == -2 - h.id as i32);
                let who = self.now.as_deref().and_then(of).or_else(|| self.prev.as_deref().and_then(of));
                if let Some(p) = who {
                    return Some((Kind::Person, p as i64));
                }
                continue;
            }
            return Some((h.kind, h.id.into()));
        }
        None
    }

    /// Where someone or something is now, and the building or car they are in: -1 outdoors.
    pub fn place(&self, kind: Kind, id: i64, share: f32) -> Option<(P, i32)> {
        let k = usize::try_from(id).ok()?;
        let now = self.now.as_ref()?;
        let hit = |kind: Kind, id: u32| self.hits.iter().find(|h| h.kind == kind && h.id == id).map(|h| h.at);
        match kind {
            Kind::Building => self.map.houses.get(k).map(|h| ((h.x, h.y), id as i32)),
            Kind::Town => self.map.towns.get(k).map(|t| ((t.x, t.y), -1)),
            Kind::Car => hit(kind, k as u32).or_else(|| self.berths[1].get(k).map(|b| b.at)).map(|p| (p, -1)),
            Kind::Person | Kind::Undead => {
                let f = if kind == Kind::Person { &now.people } else { &now.undead };
                // (gone from the county, or never there)
                if k >= f.x.len() || f.s[k] & state::GONE != 0 || (f.x[k] == 0.0 && f.y[k] == 0.0) {
                    return None;
                }
                if kind == Kind::Person && f.s[k] & state::DEAD != 0 {
                    if let Some(z) = now.was.iter().rposition(|&w| i64::from(w) == id) {
                        return self.place(Kind::Undead, z as i64, share);
                    }
                }
                if let Some(p) = hit(kind, k as u32) {
                    return Some((p, -1));
                }
                let at = f.at[k];
                if at <= -2 {
                    let car = (-2 - at) as u32;
                    return hit(Kind::Car, car)
                        .or_else(|| self.berths[1].get(car as usize).map(|b| b.at))
                        .map(|p| (p, at));
                }
                if let Some(h) = usize::try_from(at).ok().and_then(|b| self.map.houses.get(b)) {
                    return Some(((h.x, h.y), at));
                }
                if share < 0.95 && self.chosen == Some((kind, id)) {
                    if let Some(t) = self.walks.get(&(kind == Kind::Undead, k as u32)) {
                        return Some((t.along(share).0, -2)); // on the road, in something
                    }
                }
                Some((self.stand(f.x[k], f.y[k], k as u32, if kind == Kind::Person { 11 } else { 21 }, 6.0).0, at))
            }
        }
    }
}

/// How much of a building is lit, 0 to 1: with power (or a generator) and somebody in it, by the
/// hour; shops leave a light on.
fn glow(now: &Snap, b: usize, kind: i8, hour: f32) -> f32 {
    let Some(h) = now.houses.get(b * 4..b * 4 + 2) else { return 0.0 };
    if h[0] & (house::POWER | house::GENERATOR) == 0 || kind == 23 {
        return 0.0;
    }
    let home = matches!(class(kind), Class::Home | Class::Farm);
    let late = !(5.5..22.5).contains(&hour);
    let own = dice(b as u32, 61);
    match (home, h[1] > 0) {
        (true, true) if late => {
            if own < 0.34 {
                0.30
            } else {
                0.0
            }
        }
        (true, true) => 0.45 + 0.5 * own,
        (true, false) => 0.0,
        (false, true) => 0.9,
        (false, false) if own < 0.55 => 0.45,
        _ => 0.0,
    }
}
