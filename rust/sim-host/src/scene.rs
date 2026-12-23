//! What of the county is in view, between one tick and the next, as one buffer for the graphics
//! card: a [`FLOATS`]-float instance for each thing drawn.
//!
//! There is no object for a person anywhere on the screen's side. Each frame goes once over
//! plain columns and writes what is in view. How much is drawn of whom goes by how close one looks:
//!
//! | m seen by a pixel | |
//! |---|---|
//! | [`Level::County`] | where people are many, where the undead are, traffic |
//! | [`Level::Town`] | everyone outdoors, cars on the move or left on the road |
//! | [`Level::Block`] | parked cars too |
//! | [`Level::Street`] | and who is indoors |

use std::collections::HashMap;
use std::sync::Arc;

use sim_core::history::record::state;

use crate::map::Map;
use crate::snap::{crawls, shown, Figures, Snap};

/// Transform (8, as Godot's 2D MultiMesh has it), color (4), and kind, seed, state, chosen.
pub const FLOATS: usize = 16;
/// Nobody walks further in a tick, m: who did, rode.
const WALK: f32 = 700.0;
/// More figures than this in view: only some of a crowd are drawn.
const MOST: usize = 8000;
/// Drives worked out in a frame at most. The others wait at the curb for the next one.
const DRIVES: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Person,
    Undead,
    Car,
    Building,
    Town,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Level {
    #[default]
    County,
    Town,
    Block,
    Street,
}

impl Level {
    /// By pixels to the meter.
    pub fn of(ppm: f32) -> Level {
        match ppm {
            p if p < 0.05 => Level::County,
            p if p < 0.35 => Level::Town,
            p if p < 1.6 => Level::Block,
            _ => Level::Street,
        }
    }
}

/// What the screen shows of the map: m, north up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Window {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    /// Pixels to the meter.
    pub ppm: f32,
}

impl Window {
    fn sees(&self, x: f32, y: f32, slack: f32) -> bool {
        x >= self.x0 - slack && x <= self.x1 + slack && y >= self.y0 - slack && y <= self.y1 + slack
    }
    fn crosses(&self, a: (f32, f32), b: (f32, f32), slack: f32) -> bool {
        a.0.min(b.0) <= self.x1 + slack
            && a.0.max(b.0) >= self.x0 - slack
            && a.1.min(b.1) <= self.y1 + slack
            && a.1.max(b.1) >= self.y0 - slack
    }
}

/// What a frame has in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Drawn {
    pub people: usize,
    pub undead: usize,
    pub cars: usize,
    pub blobs: usize,
    /// In view, but left out of a crowd too large to draw.
    pub left_out: usize,
    pub level: Level,
}

impl Drawn {
    pub fn total(&self) -> usize {
        self.people + self.undead + self.cars + self.blobs
    }
}

/// A way, and how far along it each corner is.
struct Track {
    at: Vec<(f32, f32)>,
    far: Vec<f32>,
}

impl Track {
    fn new(at: Vec<(f32, f32)>) -> Track {
        let mut far = vec![0.0; at.len()];
        for k in 1..at.len() {
            far[k] = far[k - 1] + (at[k].0 - at[k - 1].0).hypot(at[k].1 - at[k - 1].1);
        }
        Track { at, far }
    }

    /// The place at a share of the way, and the heading there.
    fn along(&self, share: f32) -> ((f32, f32), f32) {
        let n = self.at.len();
        if n < 2 {
            return (self.at.first().copied().unwrap_or_default(), 0.0);
        }
        let d = share.clamp(0.0, 1.0) * self.far[n - 1];
        let k = self.far.partition_point(|&f| f < d).clamp(1, n - 1);
        let (a, b, l) = (self.at[k - 1], self.at[k], self.far[k] - self.far[k - 1]);
        let t = if l > 0.0 { (d - self.far[k - 1]) / l } else { 1.0 };
        ((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), (b.1 - a.1).atan2(b.0 - a.0))
    }
}

/// Something drawn, for finding out what was touched.
#[derive(Clone, Copy)]
struct Hit {
    kind: Kind,
    id: u32,
    x: f32,
    y: f32,
}

pub struct Scene {
    map: Arc<Map>,
    prev: Option<Arc<Snap>>,
    now: Option<Arc<Snap>>,
    drives: HashMap<u32, Track>,
    /// Where each car is, at the tick before and now.
    berths: [Vec<(f32, f32)>; 2],
    hits: Vec<Hit>,
    /// The county from above, for one tick and size of square.
    blobs: Option<(i64, i32, Vec<f32>)>,
    pub chosen: Option<(Kind, i64)>,
    /// Show who carries it, also those who do not know.
    pub dev: bool,
}

/// Always the same number from 0 to 1 for someone, and another for each `salt`.
fn dice(id: u32, salt: u32) -> f32 {
    let mut h = id.wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65535.0
}

fn mix(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn far(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

type Rgba = [f32; 4];
const CALM: Rgba = [0.93, 0.90, 0.80, 1.0];
const BACK: Rgba = [0.72, 0.87, 0.72, 1.0];
const WARY: Rgba = [0.98, 0.76, 0.33, 1.0];
const BITTEN: Rgba = [0.95, 0.42, 0.72, 1.0];
const RISEN: Rgba = [0.78, 0.23, 0.17, 1.0];

/// How a person looks on the map.
fn tint(s: u8) -> Rgba {
    match () {
        _ if s & state::INFECTED != 0 => BITTEN,
        _ if s & state::RECOVERED != 0 => BACK,
        _ if s & state::AWARE != 0 => WARY,
        _ => CALM,
    }
}

/// What the shader draws in an instance's square.
mod shape {
    pub const PERSON: f32 = 0.0;
    pub const UNDEAD: f32 = 1.0;
    pub const CAR: f32 = 2.0;
    pub const CROWD: f32 = 3.0;
}

struct Pen<'a> {
    to: &'a mut Vec<f32>,
}

impl Pen<'_> {
    /// South is down on a screen: y turns over here, and nowhere else.
    fn put(&mut self, at: (f32, f32), size: (f32, f32), angle: f32, c: Rgba, custom: [f32; 4]) {
        let (s, k) = (-angle).sin_cos();
        let (w, h) = size;
        self.to.extend_from_slice(&[w * k, -h * s, 0.0, at.0, w * s, h * k, 0.0, -at.1]);
        self.to.extend_from_slice(&c);
        self.to.extend_from_slice(&custom);
    }
}

/// Where a car is: parked ones beside their building.
fn berth(map: &Map, s: &Snap, k: usize) -> (f32, f32) {
    let c = &s.cars;
    let home = usize::try_from(c.b[k]).ok().filter(|_| c.s[k] == 0).and_then(|b| map.houses.get(b));
    match home {
        Some(h) => {
            let (row, u) = ((dice(k as u32, 7) * 2.0).floor(), dice(k as u32, 8) - 0.5);
            h.at(u * 0.9, -0.5 - (3.0 + row * 5.0) / h.d)
        }
        None => (c.x[k], c.y[k]),
    }
}

impl Scene {
    pub fn new(map: Arc<Map>) -> Scene {
        Scene {
            map,
            prev: None,
            now: None,
            drives: HashMap::new(),
            berths: [vec![], vec![]],
            hits: vec![],
            blobs: None,
            chosen: None,
            dev: false,
        }
    }

    pub fn map(&self) -> &Arc<Map> {
        &self.map
    }

    pub fn now(&self) -> Option<&Arc<Snap>> {
        self.now.as_ref()
    }

    /// The next tick is here: what was the latest becomes what is moved on from. Gives back one
    /// that is no longer needed.
    pub fn take(&mut self, s: Arc<Snap>) -> Option<Arc<Snap>> {
        self.drives.clear();
        // (a jump, back or far ahead: nobody walks through what was left out)
        let near = self.now.as_ref().is_some_and(|n| (0..=3).contains(&(s.tick - n.tick)));
        let [was, is] = &mut self.berths;
        std::mem::swap(was, is);
        is.clear();
        is.extend((0..s.cars.x.len()).map(|k| berth(&self.map, &s, k)));
        if !near {
            was.clone_from(is);
        }
        let last = self.now.replace(s);
        std::mem::replace(&mut self.prev, if near { last } else { None })
    }

    /// Where someone is standing: in their building, each in a spot of their own.
    fn spot(&self, f: &Figures, k: usize, salt: u32) -> (f32, f32) {
        let id = k as u32;
        let (u, v) = (dice(id, salt) - 0.5, dice(id, salt + 1) - 0.5);
        match usize::try_from(f.at[k]).ok().and_then(|b| self.map.houses.get(b)) {
            Some(h) => h.at(u * 0.8, v * 0.8),
            None => (f.x[k] + u * 4.0, f.y[k] + v * 4.0),
        }
    }

    /// What is in view at `share` of the way from the last tick to this one. `to` is written over.
    pub fn frame(&mut self, w: Window, share: f32, to: &mut Vec<f32>) -> Drawn {
        to.clear();
        self.hits.clear();
        let mut d = Drawn { level: Level::of(w.ppm), ..Drawn::default() };
        let Some(now) = self.now.clone() else { return d };
        let prev = self.prev.clone().unwrap_or_else(|| now.clone());
        if d.level == Level::County {
            d.blobs = self.county(&now, w.ppm, to);
        }
        let mut pen = Pen { to };
        d.cars = self.cars(&now, w, share, &mut pen);
        if d.level > Level::County {
            let (n, out) = self.walkers(Kind::Undead, (&now, &prev), w, share, &mut pen);
            (d.undead, d.left_out) = (n, out);
            let (n, out) = self.walkers(Kind::Person, (&now, &prev), w, share, &mut pen);
            (d.people, d.left_out) = (n, d.left_out + out);
        }
        d
    }

    fn cars(&mut self, now: &Snap, w: Window, share: f32, pen: &mut Pen) -> usize {
        let level = Level::of(w.ppm);
        let size = |kind: i8| {
            let (l, b) = [(4.8, 2.1), (5.6, 2.3), (14.0, 2.8)][kind.clamp(0, 2) as usize];
            let k = (if level == Level::County { 4.0 } else { 7.0 } / w.ppm / l).max(1.0);
            (l * k, b * k)
        };
        let (mut n, mut worked) = (0, 0);
        for k in 0..now.cars.x.len() {
            let st = now.cars.s[k];
            let b = self.berths[1][k];
            let a = self.berths[0].get(k).copied().unwrap_or(b);
            let moved = far(a, b) > 12.0;
            if !moved && (st == 0 && level < Level::Block || level == Level::County) {
                continue;
            }
            // (a drive can swing wide of both its ends)
            let slack = if moved { 40.0 + far(a, b) * 0.25 } else { 10.0 };
            if !w.crosses(a, b, slack) {
                continue;
            }
            let (at, angle) = if moved && share < 1.0 {
                if !self.drives.contains_key(&(k as u32)) && worked < DRIVES {
                    worked += 1;
                    let way = if far(a, b) < 40.0 || st == 3 { vec![a, b] } else { self.map.ways.between(a, b) };
                    self.drives.insert(k as u32, Track::new(way));
                }
                self.drives.get(&(k as u32)).map_or((a, 0.0), |t| t.along(share))
            } else if let Some(t) = self.drives.get(&(k as u32)) {
                t.along(1.0)
            } else {
                (b, dice(k as u32, 9) * std::f32::consts::TAU)
            };
            if !w.sees(at.0, at.1, 20.0) {
                continue;
            }
            let g = 0.45 + 0.4 * dice(k as u32, 3);
            let c = match st {
                4 => [0.32, 0.29, 0.27, 1.0],
                _ if moved => [0.97, 0.95, 0.86, 1.0],
                _ => [g, g * (0.9 + 0.1 * dice(k as u32, 4)), g * (0.8 + 0.3 * dice(k as u32, 5)), 1.0],
            };
            let lit = f32::from(u8::from(moved));
            pen.put(at, size(now.cars.kind[k]), angle, c, [shape::CAR, dice(k as u32, 6), lit, 0.0]);
            self.hits.push(Hit { kind: Kind::Car, id: k as u32, x: at.0, y: at.1 });
            n += 1;
        }
        n
    }

    /// Everyone of a kind on foot, and at [`Level::Street`] indoors.
    fn walkers(
        &mut self,
        kind: Kind,
        (now, prev): (&Snap, &Snap),
        w: Window,
        share: f32,
        pen: &mut Pen,
    ) -> (usize, usize) {
        let (f, was, salt) = match kind {
            Kind::Undead => (&now.undead, &prev.undead, 21),
            _ => (&now.people, &prev.people, 11),
        };
        let level = Level::of(w.ppm);
        let least = if level == Level::Town { 4.0 } else { 7.0 } / w.ppm;
        let size = least.max(2.4);
        let away = state::DEAD | if kind == Kind::Person { state::GONE } else { 0 };
        let first = self.hits.len();
        let mut found: Vec<(u32, (f32, f32), bool)> = vec![];
        for k in 0..f.x.len() {
            if f.s[k] & away != 0 || f.at[k] < -1 {
                continue;
            }
            let there = k < was.x.len() && was.s[k] & away == 0 && was.at[k] >= -1;
            let (inside, came) = (f.at[k] >= 0, there && was.at[k] != f.at[k]);
            if inside && !came && level < Level::Street {
                continue;
            }
            if !w.sees(f.x[k], f.y[k], WALK) {
                continue;
            }
            let b = self.spot(f, k, salt);
            let mut at = b;
            let mut walks = false;
            if there && (came || (f.x[k], f.y[k]) != (was.x[k], was.y[k])) {
                let a = self.spot(was, k, salt);
                walks = far(a, b) <= WALK;
                if walks {
                    at = mix(a, b, share.clamp(0.0, 1.0));
                } else if share < 0.95 {
                    continue; // still in the car that brought them
                }
            }
            if inside && level < Level::Street && (!walks || share >= 1.0) || !w.sees(at.0, at.1, size) {
                continue;
            }
            found.push((k as u32, at, inside && !walks));
        }
        let keep = if found.len() > MOST { MOST as f32 / found.len() as f32 } else { 1.0 };
        for &(id, at, inside) in &found {
            let chosen = self.chosen == Some((kind, id.into()));
            if keep < 1.0 && !chosen && dice(id, 31) > keep {
                continue;
            }
            let s = f.s[id as usize];
            let (shape, mut c) = match kind {
                Kind::Undead => (shape::UNDEAD, RISEN),
                _ => (shape::PERSON, tint(shown(s, self.dev))),
            };
            if inside {
                c[3] = 0.75;
            }
            let angle = dice(id, 41) * std::f32::consts::TAU;
            let big = if chosen { size * 1.5 } else { size };
            let low = f32::from(u8::from(kind == Kind::Undead && crawls(s)));
            pen.put(at, (big, big), angle, c, [shape, dice(id, 42), low, f32::from(u8::from(chosen))]);
            self.hits.push(Hit { kind, id, x: at.0, y: at.1 });
        }
        (self.hits.len() - first, found.len() - (self.hits.len() - first))
    }

    /// The living and the undead by the square, indoors and out.
    fn county(&mut self, now: &Snap, ppm: f32, to: &mut Vec<f32>) -> usize {
        // squares of some 20 pixels, in steps, so that they do not swim while one zooms
        let step = (20.0 / ppm / 100.0).log2().round() as i32;
        if self.blobs.as_ref().is_none_or(|b| (b.0, b.1) != (now.tick, step)) {
            let cell = 100.0 * 2f32.powi(step);
            let mut n: HashMap<(i32, i32), [u32; 2]> = HashMap::new();
            for (which, f, away) in [(0, &now.people, state::DEAD | state::GONE), (1, &now.undead, state::DEAD)] {
                for k in (0..f.x.len()).filter(|&k| f.s[k] & away == 0) {
                    let at = ((f.x[k] / cell).floor() as i32, (f.y[k] / cell).floor() as i32);
                    n.entry(at).or_default()[which] += 1;
                }
            }
            let mut all: Vec<_> = n.into_iter().collect();
            all.sort_unstable();
            let mut out = vec![];
            let mut pen = Pen { to: &mut out };
            for (which, c) in [(0, [0.95, 0.80, 0.47]), (1, [0.86, 0.16, 0.10])] {
                for &((i, j), n) in all.iter().filter(|x| x.1[which] > 0) {
                    let n = n[which] as f32;
                    let at = ((i as f32 + 0.5) * cell, (j as f32 + 0.5) * cell);
                    // as many again: a little larger, a little brighter. The undead count for more
                    let (many, least) = if which == 1 { (40.0, 0.35) } else { (400.0, 0.02) };
                    let much = (n / many).powf(0.45).min(1.0);
                    let size = cell * (0.8 + 1.4 * much);
                    let c = [c[0], c[1], c[2], least + 0.6 * much];
                    pen.put(at, (size, size), 0.0, c, [shape::CROWD, 0.0, 0.0, 0.0]);
                }
            }
            self.blobs = Some((now.tick, step, out));
        }
        let b = &self.blobs.as_ref().expect("just made").2;
        to.extend_from_slice(b);
        b.len() / FLOATS
    }

    /// What was touched: the nearest thing drawn within `reach` m, a car by who is in it, else the
    /// building there, else the town whose name it was.
    pub fn at(&self, x: f32, y: f32, reach: f32) -> Option<(Kind, i64)> {
        let d = |h: &Hit| (h.x - x).hypot(h.y - y);
        // (of a crowd the living first: there are fewer of them, and they are who one looks for)
        let rank = |h: &Hit| d(h) * if h.kind == Kind::Person { 0.6 } else { 1.0 };
        let near = self.hits.iter().filter(|h| d(h) <= reach);
        let mut all: Vec<&Hit> = near.collect();
        all.sort_by(|a, b| rank(a).total_cmp(&rank(b)));
        for h in all {
            match h.kind {
                Kind::Car => {
                    let now = self.now.as_ref()?;
                    let of = |s: &Snap| s.people.at.iter().position(|&a| a == -2 - h.id as i32);
                    // (or who was in it when it set off)
                    let who = of(now).or_else(|| self.prev.as_ref().and_then(|p| of(p)));
                    if let Some(p) = who {
                        return Some((Kind::Person, p as i64));
                    }
                }
                k => return Some((k, h.id.into())),
            }
        }
        let b = self.map.house_at(x, y, reach.min(25.0))?;
        Some((Kind::Building, b.into()))
    }

    /// Where someone or something is at this moment, to go along with it. Whoever got up again is
    /// followed as what they are now.
    pub fn place_of(&self, kind: Kind, id: i64, share: f32) -> Option<(f32, f32)> {
        let k = usize::try_from(id).ok()?;
        let now = self.now.as_ref()?;
        if let Some(h) = self.hits.iter().find(|h| h.kind == kind && i64::from(h.id) == id) {
            return Some((h.x, h.y));
        }
        let between = |kind: Kind, k: usize, salt: u32| {
            let f = |s: &Snap| {
                if kind == Kind::Undead {
                    (k < s.undead.x.len()).then(|| self.spot(&s.undead, k, salt))
                } else {
                    Some(self.spot(&s.people, k, salt))
                }
            };
            let b = f(now)?;
            let a = self.prev.as_ref().and_then(|p| f(p)).unwrap_or(b);
            Some(mix(a, b, share.clamp(0.0, 1.0)))
        };
        match kind {
            Kind::Building => self.map.houses.get(k).map(|h| (h.x, h.y)),
            Kind::Town => self.map.towns.get(k).map(|t| (t.x, t.y)),
            Kind::Undead => between(kind, (k < now.undead.x.len()).then_some(k)?, 21),
            Kind::Car => self.berths[1].get(k).copied(),
            Kind::Person => {
                if k >= now.people.x.len() {
                    return None;
                }
                if now.people.s[k] & state::DEAD != 0 {
                    let z = now.was.iter().rposition(|&w| i64::from(w) == id);
                    if let Some(z) = z {
                        return self.place_of(Kind::Undead, z as i64, share);
                    }
                }
                let car = -2 - now.people.at[k];
                if car >= 0 {
                    if let Some(h) = self.hits.iter().find(|h| h.kind == Kind::Car && h.id == car as u32) {
                        return Some((h.x, h.y));
                    }
                }
                between(kind, k, 11)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_is_walked_at_an_even_pace() {
        let t = Track::new(vec![(0.0, 0.0), (30.0, 0.0), (30.0, 10.0)]);
        assert_eq!(t.along(0.0).0, (0.0, 0.0));
        assert_eq!(t.along(0.5), ((20.0, 0.0), 0.0));
        assert_eq!(t.along(1.0).0, (30.0, 10.0));
        assert!((t.along(0.9).1 - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }
}
