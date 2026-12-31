//! One square of the county as it is drawn from close by: its roads, buildings and all that stands
//! about, made when the camera comes near and let go when it leaves. The same square is always
//! the same, whoever looks and whenever.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::build;
use super::land::{cover, deep, noise, trades, Land, Lot};
use super::lanes::{End, How};
use super::mesh::{dice, hex, mode, pick, plain, surface as sf, Frame, Look, Mesh};
use super::models;
use super::parking::{Grounds, Paving, ACROSS, LONG};
use crate::map::{class, Class, Map};

pub const PICKETS: f32 = 24.0;
pub const CHAIN_LINK: f32 = 25.0;
const RUNGS: f32 = 26.0;

/// How wide the pavement of each kind of road is, m.
pub const WIDTH: [f32; 5] = [20.0, 11.0, 7.0, 7.4, 3.6];

/// How closely a square is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Grain {
    /// Walls, roofs, roads and the larger trees.
    Far,
    /// Everything.
    Near,
}

impl Grain {
    /// m along a square's side.
    pub fn size(self) -> f32 {
        match self {
            Grain::Far => 1024.0,
            Grain::Near => 256.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub i: i32,
    pub j: i32,
    pub grain: Grain,
}

/// Numbers to a plant: a place (3), how high (1), which (1), how light (1), turned over (1), 0.
pub const PLANT: usize = 8;

/// A light that stands somewhere: where, how high up, which building's power it is on.
#[derive(Debug, Clone, Copy)]
pub struct Lamp {
    pub x: f32,
    pub y: f32,
    pub b: i32,
}

#[derive(Default)]
pub struct Chunk {
    /// The southwest corner, m.
    pub x: f32,
    pub y: f32,
    pub ground: Mesh,
    pub solid: Mesh,
    /// The dark at the foot of what stands: only in the refined treatment.
    pub dark: Mesh,
    /// Wires: pairs of ends.
    pub wires: Vec<[f32; 3]>,
    pub plants: Vec<f32>,
    pub lamps: Vec<Lamp>,
    pub fences: Vec<Fence>,
}

/// A length of fence, from post to post in the county, and how high it is, m.
pub type Fence = ((f32, f32), (f32, f32), f32);

/// Every road of the county as a thin quad, for looking from far away: the shader makes each as
/// wide as can be seen. `nrm` is the way across, `bay` half its width and its kind.
pub fn network(map: &Map) -> Mesh {
    let mut m = Mesh::default();
    for (r, kind) in &map.roads {
        let l = (r[2] - r[0]).hypot(r[3] - r[1]).max(0.1);
        let across = [-(r[3] - r[1]) / l, 0.0, -(r[2] - r[0]) / l];
        let at = m.pos.len() as i32;
        for (x, y, s) in [(r[0], r[1], -1.0), (r[2], r[3], -1.0), (r[2], r[3], 1.0), (r[0], r[1], 1.0)] {
            m.pos.push([x, 0.02 + 0.02 * f32::from(4 - (*kind).min(4)), -y]);
            m.nrm.push(across.map(|v| v * s));
            m.col.push([1.0; 4]);
            m.uv.push([0.0; 2]);
            m.bay.push([WIDTH[usize::from((*kind).min(4))] / 2.0, f32::from(*kind)]);
            m.what.push([0.0; 4]);
        }
        m.idx.extend([0, 1, 2, 0, 2, 3].map(|k| at + k));
    }
    m
}

/// Buildings, each with what is paved about it.
type Paved = Rc<Vec<(u32, Rc<Grounds>)>>;

struct Maker<'a> {
    map: &'a Map,
    land: &'a Land,
    floors: &'a [i8],
    k: Key,
    c: Chunk,
    size: f32,
    paving: RefCell<HashMap<u32, Rc<Grounds>>>,
    /// The buildings with paving in each square of 16 m.
    paved_by: RefCell<HashMap<(i32, i32), Paved>>,
}

pub fn make(map: &Map, land: &Land, floors: &[i8], k: Key) -> Chunk {
    let size = k.grain.size();
    let c = Chunk { x: k.i as f32 * size, y: k.j as f32 * size, ..Chunk::default() };
    let mut m = Maker { map, land, floors, k, c, size, paving: RefCell::default(), paved_by: RefCell::default() };
    m.roads();
    m.lanes();
    m.buildings();
    m.towers();
    m.roadside();
    m.plants();
    m.c
}

/// What lies on the ground lies in layers, thin ones: the higher covers the lower.
mod layer {
    pub const YARD: f32 = 0.012;
    pub const WALK: f32 = 0.03;
    pub const LOT: f32 = 0.045;
    pub const ROAD: f32 = 0.06;
    pub const LINE: f32 = 0.075;
}

const ASPHALT: [f32; 3] = [0.40, 0.40, 0.43];
const CONCRETE: [f32; 3] = [0.66, 0.64, 0.60];
const YELLOW: [f32; 3] = [0.78, 0.62, 0.26];
const WHITE: [f32; 3] = [0.80, 0.79, 0.74];

mod farmyard;
mod yards;

impl Maker<'_> {
    fn near(&self) -> bool {
        self.k.grain == Grain::Near
    }

    fn holds(&self, x: f32, y: f32) -> bool {
        x >= self.c.x && x < self.c.x + self.size && y >= self.c.y && y < self.c.y + self.size
    }

    fn frame(&self, x: f32, y: f32, angle: f32) -> Frame {
        Frame { x: x - self.c.x, y: y - self.c.y, angle, id: -1.0 }
    }

    fn dot(&mut self, x: f32, y: f32, r: f32, h: f32, l: Look) {
        let f = self.frame(x, y, 0.0);
        let p = |k: i32| {
            let a = k as f32 * std::f32::consts::FRAC_PI_4 + 0.39;
            (a.cos() * r, a.sin() * r)
        };
        for k in [0, 3, 4, 7] {
            let (a, b, c, d) = match k {
                0 => (p(0), p(1), p(2), p(3)),
                3 => (p(3), p(4), p(7), p(0)),
                4 => (p(4), p(5), p(6), p(7)),
                _ => continue,
            };
            f.slab(&mut self.c.ground, [a, b, c, d].map(|q| [q.0, q.1, h]), None, l);
        }
    }

    fn roads(&mut self) {
        let around = self.size * 0.5;
        let (cx, cy) = (self.c.x + around, self.c.y + around);
        for k in 0..self.map.roads.len() {
            let (r, kind) = self.map.roads[k];
            let (mx, my) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
            let l = (r[2] - r[0]).hypot(r[3] - r[1]);
            if (mx - cx).abs() > around + l || (my - cy).abs() > around + l || l < 0.5 {
                continue;
            }
            // a long road belongs to several squares: each draws the stretches whose middle it holds
            let n = (l / 120.0).ceil().max(1.0);
            let a = (r[3] - r[1]).atan2(r[2] - r[0]);
            for j in 0..n as i32 {
                let t = (j as f32 + 0.5) / n;
                let (x, y) = (r[0] + (r[2] - r[0]) * t, r[1] + (r[3] - r[1]) * t);
                if self.holds(x, y) {
                    let ends = (j == 0, j as f32 == n - 1.0);
                    self.stretch(k as u32, x, y, a, l / n, kind.min(4), ends);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stretch(&mut self, k: u32, x: f32, y: f32, a: f32, l: f32, kind: u8, ends: (bool, bool)) {
        let f = self.frame(x, y, a);
        let (h, w) = (l / 2.0, WIDTH[usize::from(kind)] / 2.0);
        let town = self.land.town(x, y) && kind != 0 && kind != 4;
        let tone = 0.92 + 0.12 * dice(k, 3);
        let look = match kind {
            4 => plain(sf::DIRT, [0.60, 0.50, 0.38]),
            2 if !town => plain(sf::DIRT, [0.66, 0.60, 0.50]),
            _ => plain(sf::ASPHALT, ASPHALT.map(|v| v * tone)),
        };
        // (uv along the road: its cracks and slabs then lie along it)
        f.flat(&mut self.c.ground, (-h, -w), (h, w), layer::ROAD, look);
        let caps = [(ends.0, -h, false), (ends.1, h, true)];
        for (_, at, to) in caps.iter().filter(|e| e.0) {
            if let Some(e) = self.land.lanes.ends.get(&(k, *to)).copied() {
                self.road_end(&e, w, town, look);
                continue;
            }
            let p = f.at(*at, 0.0, 0.0);
            let (px, py) = (p[0] + self.c.x, self.c.y - p[2]);
            self.dot(px, py, w * 1.04, layer::ROAD - 0.001, look);
            if town {
                self.dot(px, py, w + 2.3, layer::WALK - 0.001, plain(sf::SLABS, CONCRETE));
            }
        }
        if town {
            let g = &mut self.c.ground;
            f.flat(g, (-h, -w - 2.1), (h, w + 2.1), layer::WALK, plain(sf::SLABS, CONCRETE));
            // the curb, light
            for s in [-1.0, 1.0] {
                f.flat(g, (-h, s * w), (h, s * (w + 0.28)), layer::WALK + 0.012, plain(sf::PLAIN, [0.74, 0.72, 0.68]));
            }
        } else if self.near() {
            let g = &mut self.c.ground;
            f.flat(g, (-h, -w - 1.6), (h, w + 1.6), layer::WALK, plain(sf::DIRT, [0.60, 0.55, 0.42]));
        }
        if !self.near() {
            return;
        }
        let g = &mut self.c.ground;
        match kind {
            0 => {
                f.flat(g, (-h, -1.6), (h, 1.6), layer::LINE, plain(sf::GRASS, [0.52, 0.56, 0.32]));
                for s in [-1.0, 1.0] {
                    f.flat(g, (-h, s * (w - 0.7)), (h, s * (w - 0.5)), layer::LINE, plain(sf::PLAIN, WHITE));
                    dashes(&f, g, h, s * (w * 0.55), WHITE);
                }
            }
            1 => {
                for s in [-0.16, 0.16] {
                    f.flat(g, (-h, s - 0.07), (h, s + 0.07), layer::LINE, plain(sf::PLAIN, YELLOW));
                }
                for s in [-1.0, 1.0] {
                    f.flat(g, (-h, s * (w - 0.5)), (h, s * (w - 0.35)), layer::LINE, plain(sf::PLAIN, WHITE));
                }
            }
            3 if town && dice(k, 5) < 0.35 => dashes(&f, g, h, 0.0, YELLOW),
            _ => {}
        }
        if town {
            // where a street ends at another there is a crossing
            for (is, s) in [(ends.0, -1.0), (ends.1, 1.0)] {
                let p = f.at(s * h, 0.0, 0.0);
                if !is || l < 26.0 || self.meets(p[0] + self.c.x, self.c.y - p[2]) < 3 {
                    continue;
                }
                let g = &mut self.c.ground;
                let n = (w * 2.0 / 1.2) as i32;
                for j in 0..n {
                    let y = -w + 0.5 + j as f32 * 1.2;
                    f.flat(g, (s * (h - 9.4), y), (s * (h - 6.8), y + 0.6), layer::LINE, plain(sf::PLAIN, WHITE));
                }
            }
        }
        self.street(k, x, y, &f, h, w, town, kind);
    }

    /// A round piece of ground.
    fn disc(&mut self, (x, y): (f32, f32), r: f32, h: f32, l: Look) {
        let f = self.frame(x, y, 0.0);
        let n = 16;
        let p = |k: i32| {
            let a = k as f32 * std::f32::consts::TAU / n as f32;
            (a.cos() * r, a.sin() * r)
        };
        // (in strips from one side to the other)
        for k in 0..n / 2 {
            f.sheet(&mut self.c.ground, [p(k), p(k + 1), p(n - k - 1), p(n - k)], h, l);
        }
    }

    /// What is made of a road where it leads nowhere else.
    fn road_end(&mut self, e: &End, w: f32, town: bool, look: Look) {
        let f = self.frame(e.at.0, e.at.1, e.on.1.atan2(e.on.0));
        match e.how {
            How::Circle(r) => {
                self.disc(e.at, r, layer::ROAD - 0.001, look);
                if town {
                    self.disc(e.at, r + 0.28, layer::WALK + 0.012, plain(sf::PLAIN, [0.74, 0.72, 0.68]));
                    self.disc(e.at, r + 2.1, layer::WALK - 0.001, plain(sf::SLABS, CONCRETE));
                } else {
                    self.disc(e.at, r + 1.4, layer::WALK - 0.001, plain(sf::DIRT, [0.60, 0.55, 0.42]));
                }
            }
            How::Into(l) => f.flat(&mut self.c.ground, (0.0, -w), (l, w), layer::LOT - 0.001, look),
            How::Flat => {}
            How::Barrier if self.near() => {
                let s = &mut self.c.solid;
                for y in [-w * 0.62, 0.0, w * 0.62] {
                    f.block(s, (0.7, y), (0.16, 0.16), 0.0, 1.15, plain(sf::PLAIN, [0.62, 0.62, 0.60]));
                }
                let n = 8;
                for high in [0.42, 0.86] {
                    for j in 0..n {
                        let y = (j as f32 + 0.5 - n as f32 / 2.0) * w * 1.7 / n as f32;
                        let c = if j % 2 == 0 { hex(0xb0402e) } else { [0.88, 0.87, 0.82] };
                        f.block(s, (0.6, y), (0.08, w * 1.7 / n as f32), high, high + 0.24, plain(sf::PLAIN, c));
                    }
                }
            }
            How::Gate => {
                let dirt = plain(sf::DIRT, [0.62, 0.56, 0.45]);
                self.disc(e.at, w + 3.6, layer::LOT - 0.002, dirt);
                if !self.near() {
                    return;
                }
                let s = &mut self.c.solid;
                let x = w + 4.4;
                let wood = plain(sf::BOARDS, [0.50, 0.41, 0.32]);
                let steel = plain(sf::PLAIN, [0.58, 0.60, 0.60]);
                for side in [-1.0, 1.0] {
                    for j in 0..5 {
                        let y = side * (2.2 + j as f32 * 2.6);
                        let big = if j == 0 { 0.24 } else { 0.15 };
                        f.block(s, (x, y), (big, big), 0.0, if j == 0 { 1.6 } else { 1.25 }, wood);
                    }
                    for high in [0.45, 0.8, 1.12] {
                        f.block(s, (x, side * 7.4), (0.05, 10.4), high, high + 0.07, wood);
                    }
                }
                for high in [0.35, 0.62, 0.89, 1.16] {
                    f.block(s, (x, 0.0), (0.06, 4.2), high, high + 0.07, steel);
                }
                for y in [-2.0, 0.0, 2.0] {
                    f.block(s, (x, y), (0.07, 0.07), 0.35, 1.23, steel);
                }
            }
            How::Barrier => {}
        }
    }

    /// The lanes from those who stand far back.
    fn lanes(&mut self) {
        let land = self.land;
        let mid = (self.c.x + self.size / 2.0, self.c.y + self.size / 2.0);
        for k in land.lanes.by(mid, self.size / 2.0 + 64.0) {
            let l = &land.lanes.all[k as usize];
            let gravel = 0.94 + 0.12 * dice(l.b, 22);
            let look = if l.paved {
                plain(sf::ASPHALT, [0.46, 0.45, 0.46])
            } else {
                plain(sf::DIRT, [0.62, 0.55, 0.44].map(|v| v * gravel))
            };
            // across it at each corner, so that one piece ends where the next begins
            let across = |j: usize| {
                let dir = |a: (f32, f32), b: (f32, f32)| {
                    let l = (b.0 - a.0).hypot(b.1 - a.1).max(1e-3);
                    ((b.0 - a.0) / l, (b.1 - a.1) / l)
                };
                let u = if j > 0 { dir(l.pts[j - 1], l.pts[j]) } else { dir(l.pts[0], l.pts[1]) };
                let v = if j + 1 < l.pts.len() { dir(l.pts[j], l.pts[j + 1]) } else { u };
                let (x, y) = (u.0 + v.0, u.1 + v.1);
                let n = x.hypot(y).max(0.3);
                // (longer in a bend)
                let more = (2.0 / n).min(1.6);
                (-y / n * more, x / n * more)
            };
            for j in 0..l.pts.len() - 1 {
                let (p, q, a, b) = (l.pts[j], l.pts[j + 1], across(j), across(j + 1));
                let long = (q.0 - p.0).hypot(q.1 - p.1);
                let n = (long / 40.0).ceil().max(1.0);
                for i in 0..n as i32 {
                    let at = |t: f32, side: f32| {
                        let c = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                        (p.0 + (q.0 - p.0) * t + c.0 * side, p.1 + (q.1 - p.1) * t + c.1 * side)
                    };
                    let (t0, t1) = (i as f32 / n, (i as f32 + 1.0) / n);
                    let m = at((t0 + t1) / 2.0, 0.0);
                    if !self.holds(m.0, m.1) {
                        continue;
                    }
                    let f = self.frame(m.0, m.1, (q.1 - p.1).atan2(q.0 - p.0));
                    let (s, c) = (q.1 - p.1).atan2(q.0 - p.0).sin_cos();
                    let own = |v: (f32, f32)| {
                        let (x, y) = (v.0 - m.0, v.1 - m.1);
                        (x * c + y * s, y * c - x * s)
                    };
                    let mut strip = |side: f32, wide: f32, h: f32, look: Look| {
                        let v = [(t0, side - wide), (t1, side - wide), (t1, side + wide), (t0, side + wide)];
                        f.sheet(&mut self.c.ground, v.map(|v| own(at(v.0, v.1))), h, look);
                    };
                    strip(0.0, l.half, layer::LOT - 0.003, look);
                    // (grass between the wheels, where few drive)
                    if !l.paved && self.k.grain == Grain::Near && long > 9.0 {
                        strip(0.0, 0.28, layer::LOT - 0.001, plain(sf::GRASS, [0.50, 0.50, 0.32]));
                    }
                }
            }
        }
    }

    /// How many roads meet at a place.
    fn meets(&self, x: f32, y: f32) -> usize {
        self.map.ways.meets(x, y)
    }

    /// What stands along a street: lamps, poles and their wires, mailboxes, hydrants.
    #[allow(clippy::too_many_arguments)]
    fn street(&mut self, k: u32, x: f32, y: f32, f: &Frame, h: f32, w: f32, town: bool, kind: u8) {
        if kind == 0 || kind == 4 {
            return;
        }
        let side = if dice(k, 11) < 0.5 { 1.0 } else { -1.0 };
        let l = h * 2.0;
        if town {
            let n = (l / 46.0).round() as i32;
            for j in 0..n {
                let at = -h + (j as f32 + 0.5) * l / n as f32;
                let b = side * (w + 0.7);
                if let Some(at) = [0.0, 3.0, -3.0].map(|d| at + d).into_iter().find(|&a| self.clear(f, a, b, k)) {
                    self.lamp(f, at, b, side);
                }
            }
        }
        // the poles go down the other side, and out along the county roads
        if self.land.dense(x, y) < 1 && dice(k, 12) < 0.5 {
            return;
        }
        let gap = 44.0;
        let n = (l / gap).round();
        let b = -side * (w + if town { 1.7 } else { 3.6 });
        let wood = plain(sf::BOARDS, [0.42, 0.33, 0.26]);
        let mut before = None;
        for j in 0..n as i32 {
            // where one would stand in a drive, a crossing road or a wall it is set a little aside
            let at = -h + (j as f32 + 0.5) * l / n;
            let Some(at) = [0.0, 3.5, -3.5, 7.0, -7.0].map(|d| at + d).into_iter().find(|&a| self.clear(f, a, b, k))
            else {
                before = None;
                continue;
            };
            let g = f.within(at, b, 0.0);
            let s = &mut self.c.solid;
            g.block(s, (0.0, 0.0), (0.26, 0.26), 0.0, 9.0, wood);
            g.block(s, (0.0, 0.0), (0.14, 2.3), 8.1, 8.28, wood);
            if dice(k * 7 + j as u32, 13) < 0.3 {
                g.block(s, (0.0, 0.42), (0.5, 0.5), 6.4, 7.4, plain(sf::PLAIN, [0.56, 0.58, 0.58]));
            }
            // wires from the one before, sagging
            let Some(p) = before.replace(at) else { continue };
            for side in [-1.0, 0.0, 1.0] {
                let mut last = f.at(p, b + side, 8.35);
                for t in 1..=5 {
                    let t = t as f32 / 5.0;
                    let next = f.at(p + (at - p) * t, b + side, 8.35 - 4.0 * 0.9 * t * (1.0 - t));
                    self.c.wires.extend([last, next]);
                    last = next;
                }
            }
        }
        if town && dice(k, 14) < 0.35 && self.clear(f, h * 0.4, side * (w + 1.0), k) {
            let g = f.within(h * 0.4, side * (w + 1.0), 0.0);
            let red = plain(sf::PLAIN, hex(0xb0402e));
            g.block(&mut self.c.solid, (0.0, 0.0), (0.34, 0.34), 0.0, 0.75, red);
            g.block(&mut self.c.solid, (0.0, 0.0), (0.6, 0.18), 0.4, 0.58, red);
        }
    }

    /// Whether something may stand beside a road: not in another road, a wall, a drive or a way in.
    fn clear(&self, f: &Frame, a: f32, b: f32, road: u32) -> bool {
        let p = f.at(a, b, 0.0);
        let (x, y) = (p[0] + self.c.x, self.c.y - p[2]);
        let in_road = |k: &u32| {
            let (r, kind) = &self.map.roads[*k as usize];
            let (dx, dy) = (r[2] - r[0], r[3] - r[1]);
            let t = (((x - r[0]) * dx + (y - r[1]) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
            let far = (r[0] + dx * t - x).hypot(r[1] + dy * t - y);
            *k != road && far < WIDTH[usize::from((*kind).min(4))] / 2.0 + 0.4
        };
        !self.land.roads_by(x, y, 14.0).iter().any(in_road)
            && self.land.house_at(x, y, 0.4).is_none()
            && !self.paved(x, y, 0.8)
    }

    fn lamp(&mut self, f: &Frame, a: f32, b: f32, side: f32) {
        let p = f.at(a, b, 0.0);
        let (x, y) = (p[0] + self.c.x, self.c.y - p[2]);
        // (it goes out with the power of whoever is nearest, however far out in the country)
        let id = [60.0, 250.0, 1000.0, 4000.0].iter().find_map(|far| self.map.house_at(x, y, *far));
        let g = Frame { id: id.map_or(-1.0, |k| k as f32), ..f.within(a, b, 0.0) };
        let s = &mut self.c.solid;
        let iron = plain(sf::PLAIN, [0.24, 0.27, 0.27]);
        g.block(s, (0.0, 0.0), (0.18, 0.18), 0.0, 6.2, iron);
        g.block(s, (0.0, -side * 0.8), (0.12, 1.7), 6.1, 6.24, iron);
        g.block(s, (0.0, -side * 1.6), (0.36, 0.7), 5.95, 6.18, iron);
        g.block(
            s,
            (0.0, -side * 1.6),
            (0.40, 0.74),
            5.78,
            5.97,
            // (opening 1: on the grid, whatever those in the building do)
            Look { mode: mode::GLOW, opening: 1.0, ..plain(sf::PLAIN, [1.0, 0.80, 0.46]) },
        );
        let p = g.at(0.0, -side * 1.6, 0.0);
        self.c.lamps.push(Lamp { x: p[0] + self.c.x, y: self.c.y - p[2], b: id.map_or(-1, |k| k as i32) });
    }

    fn buildings(&mut self) {
        let (map, land) = (self.map, self.land);
        for k in map.houses_in(self.c.x, self.c.y, self.size) {
            let (h, lot) = (&map.houses[k as usize], &land.lots[k as usize]);
            if !self.holds(h.x, h.y) {
                continue;
            }
            let floors = self.floors.get(k as usize).copied().unwrap_or(1);
            let near = self.near();
            let dark = build::build(
                &mut self.c.solid,
                h,
                lot,
                floors,
                k,
                Some(land.looks[k as usize]).filter(|j| *j != k).map(|j| (j, map.houses[j as usize].kind)),
                (self.c.x, self.c.y),
                near,
                land.canopy(map, k),
                land.cuts.get(k as usize).copied(),
            );
            if near {
                self.c.dark.add(&dark, [0.0; 3]);
            }
            self.grounds(k);
        }
    }

    /// Whether another building stands in the way.
    /// The water tower that every town here has.
    fn towers(&mut self) {
        for &(x, y) in &self.land.towers {
            if !self.holds(x, y) {
                continue;
            }
            let f = self.frame(x, y, 0.4);
            let s = &mut self.c.solid;
            let steel = plain(sf::PLAIN, [0.62, 0.64, 0.64]);
            for (a, b) in [(-3.2, -3.2), (3.2, -3.2), (3.2, 3.2), (-3.2, 3.2)] {
                f.block(s, (a, b), (0.4, 0.4), 0.0, 19.0, steel);
            }
            for h in [6.0, 12.5] {
                for (p, q) in [
                    ((0.0, -3.2), (6.4, 0.16)),
                    ((0.0, 3.2), (6.4, 0.16)),
                    ((-3.2, 0.0), (0.16, 6.4)),
                    ((3.2, 0.0), (0.16, 6.4)),
                ] {
                    f.block(s, p, q, h, h + 0.22, steel);
                }
            }
            f.block(s, (0.0, 0.0), (0.9, 0.9), 0.0, 19.0, steel);
            // the tank, round enough
            let n = 14;
            let round = |k: i32, r: f32, h: f32| {
                let t = k as f32 * std::f32::consts::TAU / n as f32;
                [r * t.cos(), r * t.sin(), h]
            };
            let white = |k: f32| plain(sf::PLAIN, [0.86 * k, 0.86 * k, 0.83 * k]);
            for (r0, h0, r1, h1, l) in [
                (1.6, 17.6, 4.6, 19.4, white(0.92)),
                (4.6, 19.4, 4.7, 21.2, white(1.0)),
                (4.7, 21.2, 4.7, 22.6, plain(sf::PLAIN, hex(0x6d8496))),
                (4.7, 22.6, 4.6, 24.4, white(1.0)),
                (4.6, 24.4, 0.3, 27.2, white(0.96)),
            ] {
                for k in 0..n {
                    let t = (k as f32 + 0.5) * std::f32::consts::TAU / n as f32;
                    f.slab(
                        s,
                        [round(k, r0, h0), round(k + 1, r0, h0), round(k + 1, r1, h1), round(k, r1, h1)],
                        Some((t.cos(), t.sin())),
                        l,
                    );
                }
            }
        }
    }

    /// Vehicles that belong to the place and that nobody in the county drives.
    fn standing(&mut self, f: &Frame, which: usize, a: f32, b: f32, turn: f32) {
        let g = f.within(a, b, turn);
        self.c.solid.stand(models::shared(which), &g, [0.8; 3]);
    }

    fn free(&self, x: f32, y: f32, slack: f32, but: u32) -> bool {
        self.land.house_at(x, y, slack).is_none_or(|b| b == but)
    }

    /// What belongs to a building outside of it: a drive, a walk, a place to park, a fence.
    fn grounds(&mut self, k: u32) {
        let (h, lot) = (self.map.houses[k as usize], self.land.lots[k as usize]);
        let f = self.frame(lot.x, lot.y, lot.angle);
        let town = self.land.town(lot.x, lot.y);
        let (a, b) = (lot.w / 2.0, lot.d / 2.0);
        // the road, seen from the front door
        let gap = (-lot.inward(lot.road.0, lot.road.1).1 - b).max(0.0);
        let g = self.grounds_of(k);
        for t in &g.strips {
            let (look, h) = match t.paving {
                Paving::Lot => (plain(sf::ASPHALT, [0.46, 0.45, 0.46]), layer::LOT - 0.004),
                Paving::Mouth | Paving::Field => (plain(sf::ASPHALT, [0.46, 0.45, 0.46]), layer::LOT - 0.002),
                Paving::Yard => (plain(sf::DIRT, [0.58, 0.55, 0.50]), layer::YARD),
                Paving::Drive if town && dice(k, 22) < 0.7 => (plain(sf::SLABS, [0.62, 0.60, 0.56]), layer::LOT),
                Paving::Drive => (plain(sf::DIRT, [0.62, 0.55, 0.44]), layer::LOT),
                Paving::Walk => (plain(sf::SLABS, [0.68, 0.66, 0.61]), layer::LOT - 0.002),
            };
            let c = [(t.x.0, t.end.0), (t.x.1, t.end.1), (t.x.1, t.y0), (t.x.0, t.y0)];
            f.sheet(&mut self.c.ground, c, h, look);
        }
        if self.near() {
            for s in g.stalls.iter().filter(|s| s.marked) {
                let (y0, y1) = (s.at.1 - LONG / 2.0, s.at.1 + LONG / 2.0);
                for x in [s.at.0 - ACROSS / 2.0, s.at.0 + ACROSS / 2.0] {
                    let g = &mut self.c.ground;
                    f.flat(g, (x - 0.06, y0), (x + 0.06, y1), layer::LOT + 0.002, plain(sf::PLAIN, WHITE));
                }
            }
        }
        match class(h.kind) {
            Class::Home | Class::Farm if h.kind != 23 => {
                if self.land.refined {
                    self.shade_trees(k, &f, a, b, town, gap);
                }
                if !self.near() {
                    return;
                }
                if let Some(w) = g.strips.iter().find(|t| t.paving == Paving::Walk).filter(|_| dice(k, 23) < 0.6) {
                    // the mailbox, at the walk's end, behind the sidewalk
                    let g = f.within(w.x.1 + 0.8, w.end.1 + 2.7, 0.0);
                    let s = &mut self.c.solid;
                    g.block(s, (0.0, 0.0), (0.1, 0.1), 0.0, 1.0, plain(sf::BOARDS, [0.5, 0.4, 0.3]));
                    let c = pick(&[[0.32, 0.36, 0.40], [0.76, 0.74, 0.70]], k, 24);
                    g.block(s, (0.0, 0.0), (0.26, 0.5), 1.0, 1.28, plain(sf::PLAIN, c));
                }
                self.fence(k, &f, a, b, town, gap);
                self.yard(k, &f, a, b, town);
                if self.land.refined {
                    self.lived_in(k, &f, a, b, town, gap);
                    if h.kind == 2 && !town {
                        self.farmyard(k, &f, a, b);
                    }
                }
            }
            _ if trades(h.kind) => {
                for t in g.strips.iter().filter(|t| t.paving == Paving::Lot && t.x.0 < a && t.x.1 > -a) {
                    let end = (t.end.0.max(-b - 2.3), t.end.1.max(-b - 2.3));
                    let c = [(t.x.0, end.0), (t.x.1, end.1), (t.x.1, -b), (t.x.0, -b)];
                    f.sheet(&mut self.c.ground, c, layer::LOT, plain(sf::SLABS, CONCRETE));
                }
                if h.kind == 10 {
                    self.playground(k, &f, a, b);
                }
                if self.near() && self.land.refined {
                    self.shopyard(k, &f, h.kind, a, b);
                }
                for &(which, at, turn) in &g.standing {
                    self.standing(&f, which, at.0, at.1, turn);
                }
            }
            _ => {}
        }
    }

    /// What is paved about a building: worked out once for a square.
    fn grounds_of(&self, k: u32) -> Rc<Grounds> {
        let mut all = self.paving.borrow_mut();
        all.entry(k).or_insert_with(|| Rc::new(self.land.grounds(self.map, k))).clone()
    }

    fn playground(&mut self, k: u32, f: &Frame, a: f32, b: f32) {
        let (y0, y1) = (b + 4.0, b + 22.0);
        // (only where the whole of it is off the roads and nobody else's)
        let lot = self.land.lots[k as usize];
        let (x, y) = lot.outward((0.0, b + 13.0));
        let it = Lot { x, y, w: a, d: 18.0, ..lot };
        let roads = self.land.roads_by(x, y, a.hypot(18.0));
        let others = self.land.stands_by(x, y, a.hypot(18.0));
        if roads.iter().any(|&r| self.land.on_road(self.map, &it, r).is_some())
            || others.iter().any(|&j| j != k && deep(&it, &self.land.lots[j as usize]).is_some())
        {
            return;
        }
        f.flat(&mut self.c.ground, (-a * 0.5, y0), (a * 0.5, y1), layer::YARD, plain(sf::ASPHALT, [0.44, 0.44, 0.47]));
        for (p, q) in [
            ((-a * 0.45, y0 + 1.0), (a * 0.45, y0 + 1.12)),
            ((-a * 0.45, y1 - 1.12), (a * 0.45, y1 - 1.0)),
            ((-0.06, y0 + 1.0), (0.06, y1 - 1.0)),
        ] {
            f.flat(&mut self.c.ground, p, q, layer::WALK, plain(sf::PLAIN, WHITE));
        }
    }

    fn fence(&mut self, k: u32, f: &Frame, a: f32, b: f32, town: bool, gap: f32) {
        let how = dice(k, 25);
        if how > if town { 0.62 } else { 0.35 } {
            return;
        }
        let (look, high) = match () {
            _ if how < 0.20 && town => {
                (Look { opening: PICKETS, mode: mode::CUT, ..plain(sf::PLAIN, [0.90, 0.88, 0.82]) }, 1.05)
            }
            _ if town => (Look { opening: CHAIN_LINK, mode: mode::CUT, ..plain(sf::PLAIN, [0.62, 0.64, 0.62]) }, 1.3),
            _ => (Look { opening: RUNGS, mode: mode::CUT, ..plain(sf::BOARDS, [0.52, 0.42, 0.32]) }, 1.2),
        };
        let front = if how < 0.20 { -b - (gap - 5.0).clamp(3.0, 8.0) } else { -b * 0.2 };
        let (l, r, back) = (-a - 4.2, a + 4.2, b + 7.0 + 5.0 * dice(k, 26));
        let mut lines = vec![((r, front), (r, back)), ((r, back), (l, back)), ((l, back), (l, front))];
        if how < 0.20 {
            lines.extend([((l, front), (-1.3, front)), ((1.3, front), (r, front))]);
        }
        // in pieces: a neighbor's ground or walk, a drive or a road leaves a gap
        let lot = &self.land.lots[k as usize];
        let r = lot.w.max(lot.d) + 45.0;
        let mut near = self.map.houses_in(lot.x - r, lot.y - r, r * 2.0);
        near.retain(|&j| j != k);
        let off = |l: &Lot, x: f32, y: f32| {
            let (u, v) = l.inward(x, y);
            (u.abs() - l.w / 2.0).max(0.0).hypot((v.abs() - l.d / 2.0).max(0.0))
        };
        let clear = |x: f32, y: f32| {
            let road = self.land.road(self.map, x, y, 14.0);
            let own = off(lot, x, y);
            road.is_none_or(|r| r.2 > WIDTH[usize::from(self.map.roads[r.0 as usize].1.min(4))] / 2.0 + 2.6)
                && near.iter().all(|&j| {
                    let l = &self.land.lots[j as usize];
                    off(l, x, y) > own.max(1.6)
                })
        };
        let mut all = 0;
        let mut stand = vec![];
        for (p, q) in lines {
            let n = ((q.0 - p.0).hypot(q.1 - p.1) / 3.0).ceil().max(1.0);
            for j in 0..n as i32 {
                let at = |t: f32| (p.0 + (q.0 - p.0) * t / n, p.1 + (q.1 - p.1) * t / n);
                let m = at(j as f32 + 0.5);
                let g = f.at(m.0, m.1, 0.0);
                all += 1;
                let (x, y) = (g[0] + self.c.x, self.c.y - g[2]);
                if clear(x, y) && !self.paved(x, y, 2.6) {
                    stand.push((at(j as f32), at(j as f32 + 1.0)));
                }
            }
        }
        // (a few stray lengths are no fence)
        if stand.len() * 5 < all * 3 {
            return;
        }
        for (u, v) in stand {
            let [p, q] = [u, v].map(|w| f.at(w.0, w.1, 0.0)).map(|g| (g[0] + self.c.x, self.c.y - g[2]));
            self.c.fences.push((p, q, high));
            f.wall(&mut self.c.solid, u, v, 0.0, high, (2.0, 1.0), look);
            f.wall(&mut self.c.solid, v, u, 0.0, high, (2.0, 1.0), look);
        }
    }

    /// What people leave in a yard.
    fn yard(&mut self, k: u32, f: &Frame, a: f32, b: f32, town: bool) {
        let what = dice(k, 27);
        let g = f.within((dice(k, 28) - 0.5) * a, b + 4.0, dice(k, 29) - 0.5);
        let p = g.at(0.0, 0.0, 0.0);
        if !self.free(p[0] + self.c.x, self.c.y - p[2], 1.5, k) {
            return;
        }
        let s = &mut self.c.solid;
        if what < 0.16 && town {
            // washing on a line
            for x in [-2.4, 2.4] {
                g.block(s, (x, 0.0), (0.12, 0.12), 0.0, 2.0, plain(sf::PLAIN, [0.72; 3]));
                g.block(s, (x, 0.0), (0.1, 1.2), 1.9, 2.0, plain(sf::PLAIN, [0.72; 3]));
            }
            for j in 0..4 {
                let x = -1.9 + j as f32 * 1.0;
                let c = pick(
                    &[[0.86, 0.85, 0.80], [0.44, 0.52, 0.64], [0.66, 0.34, 0.30], [0.80, 0.72, 0.52]],
                    k * 5 + j,
                    30,
                );
                for (p, q) in [((x, 0.0), (x + 0.8, 0.0)), ((x + 0.8, 0.02), (x, 0.02))] {
                    g.wall(s, p, q, 0.9 + 0.3 * dice(k + j, 31), 1.9, (1.0, 1.0), plain(sf::CLOTH, c));
                }
            }
        } else if what < 0.30 {
            // a grill and a table
            g.block(s, (0.0, 0.0), (1.8, 0.8), 0.68, 0.76, plain(sf::FLOORBOARDS, [0.62, 0.46, 0.32]));
            g.block(s, (0.0, 0.0), (1.4, 0.2), 0.0, 0.68, plain(sf::BOARDS, [0.5, 0.38, 0.28]));
            for y in [-0.7, 0.7] {
                g.block(s, (0.0, y), (1.8, 0.28), 0.38, 0.45, plain(sf::FLOORBOARDS, [0.60, 0.45, 0.31]));
            }
            g.block(s, (2.4, 0.3), (0.6, 0.5), 0.5, 1.0, plain(sf::PLAIN, [0.20, 0.20, 0.22]));
        } else if what < 0.38 && town {
            // a trampoline would be too round: a sandbox, and a slide
            g.block(s, (0.0, 0.0), (2.2, 2.2), 0.0, 0.22, plain(sf::DIRT, [0.86, 0.76, 0.56]));
            let blue = plain(sf::PLAIN, hex(0x4a7aa0));
            g.slab(s, [[2.0, -0.4, 0.2], [2.0, 0.4, 0.2], [4.0, 0.4, 1.8], [4.0, -0.4, 1.8]], None, blue);
            g.block(s, (4.3, 0.0), (0.5, 0.9), 0.0, 1.8, plain(sf::PLAIN, hex(0xb8483a)));
        }
    }

    // --- what grows ------------------------------------------------------------------------------

    fn plant(&mut self, x: f32, y: f32, which: u32, high: f32, id: u32) {
        let tone = 0.86 + 0.24 * dice(id, 41);
        let turn = f32::from(u8::from(dice(id, 42) < 0.5));
        self.c.plants.extend([x - self.c.x, 0.0, -(y - self.c.y), high, which as f32, tone, turn, 0.0]);
    }

    fn plants(&mut self) {
        let near = self.near();
        let step = if near { 5.5 } else { 11.0 };
        // (the far squares take every other place of the near ones: a tree stays where it was)
        let base = 5.5;
        let n = (self.size / step) as i32;
        let (i0, j0) = ((self.c.x / base).ceil() as i32, (self.c.y / base).ceil() as i32);
        let each = (step / base) as i32;
        for j in 0..=n {
            for i in 0..=n {
                let (gi, gj) = ((i0 + i * each) / each * each, (j0 + j * each) / each * each);
                let id = (gi as u32).wrapping_mul(73_856_093) ^ (gj as u32).wrapping_mul(19_349_663);
                let (x, y) = (gi as f32 * base + dice(id, 1) * 4.6, gj as f32 * base + dice(id, 2) * 4.6);
                if !self.holds(gi as f32 * base, gj as f32 * base) {
                    continue;
                }
                self.grow(x, y, id);
            }
        }
    }

    fn grow(&mut self, x: f32, y: f32, id: u32) {
        let c = self.land.at(x, y);
        let roll = dice(id, 3);
        // (hay lies where a meadow was cut, until somebody comes for it)
        if self.near()
            && self.land.refined
            && matches!(c, cover::PASTURE | cover::DRY)
            && (0.21..0.232).contains(&roll)
            && noise(x, y, 520.0, 33) > 0.66
            && self.land.house_at(x, y, 3.0).is_none()
            && !self.paved(x, y, 4.0)
            && self.land.road(self.map, x, y, 14.0).is_none()
        {
            let f = self.frame(x, y, dice(id, 6) * std::f32::consts::TAU);
            return self.bale(id, &f, (0.0, 0.0), 0.0);
        }
        let even = (id.wrapping_mul(2_654_435_761) >> 30) == 0;
        // (what a place in the grid may hold: big things only on every other, so both grains agree)
        let (which, high, room): (u32, f32, f32) = match c {
            cover::WOODS => match () {
                _ if roll < 0.22 => return,
                _ if roll < 0.60 => (pick(&[0, 1, 2, 3], id, 5), 8.5 + 5.0 * dice(id, 4), 3.0),
                _ if roll < 0.74 => (pick(&[4, 5], id, 5), 7.0 + 4.0 * dice(id, 4), 2.5),
                _ if roll < 0.80 => (7, 7.0 + 3.0 * dice(id, 4), 1.5),
                _ => (pick(&[8, 9, 11, 13], id, 5), 2.6 + 1.4 * dice(id, 4), 1.5),
            },
            cover::LAWN => match () {
                _ if roll < 0.075 => (pick(&[0, 1, 2], id, 5), 8.5 + 5.5 * dice(id, 4), 4.2),
                _ if roll < 0.115 => (pick(&[3, 3, 4, 6], id, 5), 5.5 + 3.0 * dice(id, 4), 2.6),
                _ if roll < 0.19 => (pick(&[8, 9, 10, 11], id, 5), 2.8 + 1.4 * dice(id, 4), 1.2),
                _ if roll < 0.30 => (pick(&[13, 13, 14, 12], id, 5), 2.4 + 0.8 * dice(id, 4), 0.6),
                _ => return,
            },
            cover::PASTURE | cover::DRY => {
                let lone = noise(x, y, 260.0, 21);
                match () {
                    _ if roll < 0.012 + 0.03 * (lone - 0.6).max(0.0) => {
                        (pick(&[0, 1, 2, 5], id, 5), 8.0 + 5.0 * dice(id, 4), 3.0)
                    }
                    _ if roll < 0.04 => (pick(&[8, 9, 13], id, 5), 2.6 + 1.2 * dice(id, 4), 1.2),
                    _ if roll < 0.20 => (
                        if c == cover::DRY { 12 } else { pick(&[13, 13, 12, 14], id, 5) },
                        2.4 + 1.0 * dice(id, 4),
                        0.6,
                    ),
                    _ if roll < 0.203 && c == cover::DRY => (15, 2.2, 0.8),
                    _ => return,
                }
            }
            _ => return,
        };
        let small = which >= 8;
        let which = if self.land.refined { yards::kinds(which, id) } else { which };
        if !self.near() && (small || c == cover::WOODS && even) {
            return;
        }
        if self.land.house_at(x, y, room.min(if small { 1.0 } else { 2.2 })).is_some() {
            return;
        }
        if let Some((k, _, far)) = self.land.road(self.map, x, y, 18.0) {
            let kind = self.map.roads[k as usize].1.min(4);
            if far < WIDTH[usize::from(kind)] / 2.0 + if small { 2.4 } else { 3.4 } {
                return;
            }
        }
        // not in front of a shop, nor on a drive
        if self.paved(x, y, room) {
            return;
        }
        self.plant(x, y, which, high, id);
    }

    /// On or beside what is paved about a building.
    fn paved(&self, x: f32, y: f32, room: f32) -> bool {
        const CELL: f32 = 16.0;
        let c = ((x / CELL).floor() as i32, (y / CELL).floor() as i32);
        let by = self.paved_by.borrow().get(&c).cloned();
        let by = by.unwrap_or_else(|| {
            let mid = ((c.0 as f32 + 0.5) * CELL, (c.1 as f32 + 0.5) * CELL);
            let all = self.land.grounds_by(mid.0, mid.1, 48.0).into_iter().map(|k| (k, self.grounds_of(k)));
            let reach = |(k, g): &(u32, Rc<Grounds>)| {
                g.holds(self.land.lots[*k as usize].inward(mid.0, mid.1), CELL * 0.71 + 3.0)
            };
            let all: Rc<Vec<_>> = Rc::new(all.filter(reach).collect());
            self.paved_by.borrow_mut().insert(c, all.clone());
            all
        });
        by.iter().any(|(k, g)| g.holds(self.land.lots[*k as usize].inward(x, y), room * 0.5))
            || self.land.lanes.holds((x, y), room * 0.5)
    }
}

fn dashes(f: &Frame, g: &mut Mesh, h: f32, b: f32, c: [f32; 3]) {
    let n = (h * 2.0 / 9.0).max(1.0) as i32;
    for j in 0..n {
        let x = -h + (j as f32 + 0.3) * h * 2.0 / n as f32;
        f.flat(g, (x, b - 0.08), (x + 3.0, b + 0.08), layer::LINE, plain(sf::PLAIN, c));
    }
}
