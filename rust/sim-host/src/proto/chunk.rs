//! One square of the county as it is drawn from close by: its roads, buildings and all that stands
//! about, made when the camera comes near and let go when it leaves. The same square is always
//! the same, whoever looks and whenever.

use super::build;
use super::land::{cover, noise, trades, Land, Lot};
use super::mesh::{dice, hex, mode, pick, plain, surface as sf, Frame, Look, Mesh};
use super::models;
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
    /// Wires: pairs of ends.
    pub wires: Vec<[f32; 3]>,
    pub plants: Vec<f32>,
    pub lamps: Vec<Lamp>,
}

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

struct Maker<'a> {
    map: &'a Map,
    land: &'a Land,
    floors: &'a [i8],
    k: Key,
    c: Chunk,
    size: f32,
}

pub fn make(map: &Map, land: &Land, floors: &[i8], k: Key) -> Chunk {
    let size = k.grain.size();
    let c = Chunk { x: k.i as f32 * size, y: k.j as f32 * size, ..Chunk::default() };
    let mut m = Maker { map, land, floors, k, c, size };
    m.roads();
    m.buildings();
    m.towers();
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
        let caps = [(ends.0, -h), (ends.1, h)];
        for (_, at) in caps.iter().filter(|e| e.0) {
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
                self.lamp(f, at, side * (w + 0.7), side);
            }
        }
        // the poles go down the other side, and out along the county roads
        if self.land.dense(x, y) < 1 && dice(k, 12) < 0.5 {
            return;
        }
        let gap = 44.0;
        let n = (l / gap).round().max(1.0);
        let b = -side * (w + if town { 1.7 } else { 3.6 });
        let wood = plain(sf::BOARDS, [0.42, 0.33, 0.26]);
        for j in 0..n as i32 {
            let at = -h + (j as f32 + 0.5) * l / n;
            let g = f.within(at, b, 0.0);
            let s = &mut self.c.solid;
            g.block(s, (0.0, 0.0), (0.26, 0.26), 0.0, 9.0, wood);
            g.block(s, (0.0, 0.0), (0.14, 2.3), 8.1, 8.28, wood);
            if dice(k * 7 + j as u32, 13) < 0.3 {
                g.block(s, (0.0, 0.42), (0.5, 0.5), 6.4, 7.4, plain(sf::PLAIN, [0.56, 0.58, 0.58]));
            }
            // wires to the next, sagging
            let (p, q) = (at, at + l / n);
            for side in [-1.0, 0.0, 1.0] {
                let mut last = f.at(p, b + side, 8.35);
                for t in 1..=5 {
                    let t = t as f32 / 5.0;
                    let next = f.at((p + (q - p) * t).min(h + l / n / 2.0), b + side, 8.35 - 4.0 * 0.9 * t * (1.0 - t));
                    self.c.wires.extend([last, next]);
                    last = next;
                }
            }
        }
        if town && dice(k, 14) < 0.35 {
            let g = f.within(h * 0.4, side * (w + 1.0), 0.0);
            let red = plain(sf::PLAIN, hex(0xb0402e));
            g.block(&mut self.c.solid, (0.0, 0.0), (0.34, 0.34), 0.0, 0.75, red);
            g.block(&mut self.c.solid, (0.0, 0.0), (0.6, 0.18), 0.4, 0.58, red);
        }
    }

    fn lamp(&mut self, f: &Frame, a: f32, b: f32, side: f32) {
        let p = f.at(a, b, 0.0);
        let (x, y) = (p[0] + self.c.x, self.c.y - p[2]);
        let id = self.map.house_at(x, y, 60.0);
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
            Look { mode: mode::GLOW, ..plain(sf::PLAIN, [1.0, 0.80, 0.46]) },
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
            build::build(&mut self.c.solid, h, lot, floors, k, (self.c.x, self.c.y), near, land.canopy(map, k));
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

    /// Where the walk to a house's door runs, in its own frame, if it has one: in town, when the road
    /// is not far.
    fn walk(&self, k: u32) -> Option<f32> {
        let (kind, lot) = (self.map.houses[k as usize].kind, &self.land.lots[k as usize]);
        let home = matches!(class(kind), Class::Home | Class::Farm) && kind != 23;
        (home && lot.far < 32.0 && self.land.town(lot.x, lot.y)).then(|| (dice(k, 9) - 0.5) * lot.w * 0.4)
    }

    /// What belongs to a building outside of it: a drive, a walk, a place to park, a fence.
    fn grounds(&mut self, k: u32) {
        let (h, lot) = (self.map.houses[k as usize], self.land.lots[k as usize]);
        let f = self.frame(lot.x, lot.y, lot.angle);
        let town = self.land.town(lot.x, lot.y);
        let (a, b) = (lot.w / 2.0, lot.d / 2.0);
        let edge = WIDTH[usize::from(lot.road_kind.min(4))] / 2.0;
        // the road, seen from the front door
        let (s, c) = lot.angle.sin_cos();
        let (dx, dy) = (lot.road.0 - lot.x, lot.road.1 - lot.y);
        let rb = dy * c - dx * s;
        let gap = (-rb - b).max(0.0);
        match class(h.kind) {
            Class::Home | Class::Farm if h.kind != 23 => {
                if lot.far < 70.0 && gap > 1.0 {
                    let side = if dice(k, 21) < 0.5 { -1.0 } else { 1.0 };
                    let x = side * (a + 2.2);
                    let look = if town && dice(k, 22) < 0.7 {
                        plain(sf::SLABS, [0.62, 0.60, 0.56])
                    } else {
                        plain(sf::DIRT, [0.62, 0.55, 0.44])
                    };
                    let end = rb + edge * 0.6;
                    let mid = f.at(x, (end - b) / 2.0, 0.0);
                    if self.free(mid[0] + self.c.x, self.c.y - mid[2], 0.5, k) {
                        f.flat(&mut self.c.ground, (x - 1.5, end), (x + 1.5, b * 0.2), layer::LOT, look);
                    }
                    if let Some(x) = self.walk(k) {
                        f.flat(
                            &mut self.c.ground,
                            (x - 0.6, end),
                            (x + 0.6, -b),
                            layer::LOT - 0.002,
                            plain(sf::SLABS, [0.68, 0.66, 0.61]),
                        );
                        if self.near() && dice(k, 23) < 0.6 {
                            let y = rb + edge + 1.2;
                            let g = f.within(x + 1.4, y, 0.0);
                            g.block(
                                &mut self.c.solid,
                                (0.0, 0.0),
                                (0.1, 0.1),
                                0.0,
                                1.0,
                                plain(sf::BOARDS, [0.5, 0.4, 0.3]),
                            );
                            g.block(
                                &mut self.c.solid,
                                (0.0, 0.0),
                                (0.26, 0.5),
                                1.0,
                                1.28,
                                plain(sf::PLAIN, pick(&[[0.32, 0.36, 0.40], [0.76, 0.74, 0.70]], k, 24)),
                            );
                        }
                    }
                }
                if self.near() {
                    self.fence(k, &f, a, b, town, gap);
                    self.yard(k, &f, a, b, town);
                }
            }
            _ if trades(h.kind) => {
                // paved from the building to the road, and marked for cars
                let deep = gap.clamp(7.0, 26.0);
                let wide = a + if matches!(h.kind, 4 | 5 | 6 | 7 | 18) { 3.0 } else { 7.0 };
                f.flat(
                    &mut self.c.ground,
                    (-wide, -b - deep),
                    (wide, -b - 2.2),
                    layer::LOT - 0.004,
                    plain(sf::ASPHALT, [0.46, 0.45, 0.46]),
                );
                f.flat(&mut self.c.ground, (-a - 0.4, -b - 2.3), (a + 0.4, -b), layer::LOT, plain(sf::SLABS, CONCRETE));
                if self.near() && deep > 8.0 && h.kind != 17 {
                    let n = (wide * 2.0 / 2.9) as i32;
                    for j in 0..=n {
                        let x = -wide + 0.4 + j as f32 * 2.9;
                        f.flat(
                            &mut self.c.ground,
                            (x - 0.06, -b - 7.6),
                            (x + 0.06, -b - 2.8),
                            layer::LOT + 0.002,
                            plain(sf::PLAIN, WHITE),
                        );
                    }
                }
                if h.kind == 10 {
                    self.playground(&f, a, b);
                    let n = ((a / 7.0) as i32).clamp(1, 5);
                    for j in 0..n {
                        self.standing(&f, 6, a * 0.5 + 3.0 + j as f32 * 4.2, b + 12.0, 1.57);
                    }
                }
                let (kerb, side) = (-b - 12.0, std::f32::consts::FRAC_PI_2);
                match h.kind {
                    8 => {
                        self.standing(&f, 5, a * 0.3, kerb, 0.0);
                        self.standing(&f, 5, a * 0.3 - 8.0, kerb, 0.0);
                    }
                    16 => self.standing(&f, 7, 0.0, -b - 8.0, side),
                    _ => {}
                }
            }
            _ if class(h.kind) == Class::Work => {
                f.flat(
                    &mut self.c.ground,
                    (-a - 5.0, -b - 14.0),
                    (a + 5.0, b + 4.0),
                    layer::YARD,
                    plain(sf::DIRT, [0.58, 0.55, 0.50]),
                );
            }
            _ => {}
        }
    }

    fn playground(&mut self, f: &Frame, a: f32, b: f32) {
        let (y0, y1) = (b + 4.0, b + 22.0);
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
                    let (u, v) = l.inward(x, y);
                    let crosses = |w: f32| v < 0.0 && v > -l.d / 2.0 - l.far - 4.0 && (u - w).abs() < 2.2;
                    off(l, x, y) > own.max(1.6) && !self.walk(j).is_some_and(crosses)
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
                if clear(g[0] + self.c.x, self.c.y - g[2]) {
                    stand.push((at(j as f32), at(j as f32 + 1.0)));
                }
            }
        }
        // (a few stray lengths are no fence)
        if stand.len() * 5 < all * 3 {
            return;
        }
        for (u, v) in stand {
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

    fn paved(&self, x: f32, y: f32, room: f32) -> bool {
        let near = self.map.houses_in(x - 40.0, y - 40.0, 80.0);
        near.into_iter().any(|k| {
            let (h, lot) = (&self.map.houses[k as usize], &self.land.lots[k as usize]);
            let (s, c) = lot.angle.sin_cos();
            let (dx, dy) = (x - lot.x, y - lot.y);
            let (u, v) = (dx * c + dy * s, dy * c - dx * s);
            let (a, b) = (lot.w / 2.0, lot.d / 2.0);
            if trades(h.kind) {
                u.abs() < a + 7.0 + room * 0.5 && v < 0.0 && v > -b - 26.0
            } else {
                // the drive and the walk
                v < b * 0.3 && v > -b - 25.0 && (u.abs() < 1.6 || (u.abs() - a - 2.2).abs() < 2.0)
            }
        })
    }
}

fn dashes(f: &Frame, g: &mut Mesh, h: f32, b: f32, c: [f32; 3]) {
    let n = (h * 2.0 / 9.0).max(1.0) as i32;
    for j in 0..n {
        let x = -h + (j as f32 + 0.3) * h * 2.0 / n as f32;
        f.flat(g, (x, b - 0.08), (x + 3.0, b + 0.08), layer::LINE, plain(sf::PLAIN, c));
    }
}
