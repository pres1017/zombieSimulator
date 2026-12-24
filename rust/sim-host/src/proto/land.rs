//! What the county's ground is like and how its buildings sit on their lots: worked out once from
//! the map alone, the same for every run, and the same from far away as from close by.

use std::collections::HashMap;

use super::mesh::dice;
use crate::map::{class, Class, Map};

pub mod cover {
    pub const PASTURE: u8 = 0;
    pub const LAWN: u8 = 1;
    pub const WOODS: u8 = 2;
    pub const CROP: u8 = 3;
    pub const PLOWED: u8 = 4;
    pub const DRY: u8 = 5;
    pub const WATER: u8 = 6;
    pub const DEEP: u8 = 7;
}

/// m to a square of the ground's picture.
pub const CELL: f32 = 32.0;
const ROADS: f32 = 64.0;

/// A building as it stands on its lot, its front to the road.
#[derive(Debug, Clone, Copy)]
pub struct Lot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub d: f32,
    pub angle: f32,
    /// Quarter turns from the engine's front to this one.
    pub turn: u8,
    /// The nearest place on a road, how far it is, and what kind of road.
    pub road: (f32, f32),
    pub far: f32,
    pub road_kind: u8,
}

pub struct Land {
    pub nx: usize,
    pub ny: usize,
    pub cover: Vec<u8>,
    pub lots: Vec<Lot>,
    /// Where the towns' water towers stand.
    pub towers: Vec<(f32, f32)>,
    /// Buildings around, by the square of 64 m, from the southwest.
    dense: Vec<u8>,
    dense_nx: usize,
    roads: HashMap<(i32, i32), Vec<u32>>,
}

fn lattice(i: i32, j: i32, salt: u32) -> f32 {
    dice((i as u32).wrapping_mul(73_856_093) ^ (j as u32).wrapping_mul(19_349_663), salt)
}

/// Rolling from 0 to 1, with hills `size` m across.
pub fn noise(x: f32, y: f32, size: f32, salt: u32) -> f32 {
    let (x, y) = (x / size, y / size);
    let (i, j) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (ease(x - i), ease(y - j));
    let g = |a: i32, b: i32| lattice(i as i32 + a, j as i32 + b, salt);
    (g(0, 0) * (1.0 - u) + g(1, 0) * u) * (1.0 - v) + (g(0, 1) * (1.0 - u) + g(1, 1) * u) * v
}

fn on_segment(p: (f32, f32), r: &[f32; 4]) -> (f32, f32) {
    let (dx, dy) = (r[2] - r[0], r[3] - r[1]);
    let t = ((p.0 - r[0]) * dx + (p.1 - r[1]) * dy) / (dx * dx + dy * dy).max(1e-6);
    let t = t.clamp(0.0, 1.0);
    (r[0] + dx * t, r[1] + dy * t)
}

impl Land {
    pub fn new(map: &Map) -> Land {
        let mut roads: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (k, (r, _)) in map.roads.iter().enumerate() {
            let l = (r[2] - r[0]).hypot(r[3] - r[1]);
            let n = (l / (ROADS * 0.5)).ceil().max(1.0) as i32;
            for j in 0..=n {
                let t = j as f32 / n as f32;
                let at = ((r[0] + (r[2] - r[0]) * t) / ROADS, (r[1] + (r[3] - r[1]) * t) / ROADS);
                let v = roads.entry((at.0.floor() as i32, at.1.floor() as i32)).or_default();
                if v.last() != Some(&(k as u32)) {
                    v.push(k as u32);
                }
            }
        }
        let (dense_nx, dense_ny) = ((map.width / 64.0) as usize + 1, (map.height / 64.0) as usize + 1);
        let mut count = vec![0u16; dense_nx * dense_ny];
        for h in &map.houses {
            let (i, j) = ((h.x / 64.0).max(0.0) as usize, (h.y / 64.0).max(0.0) as usize);
            for b in j.saturating_sub(1)..(j + 2).min(dense_ny) {
                for a in i.saturating_sub(1)..(i + 2).min(dense_nx) {
                    count[b * dense_nx + a] += 1;
                }
            }
        }
        let dense = count.iter().map(|&c| c.min(255) as u8).collect();
        let (nx, ny) = ((map.width / CELL).ceil() as usize, (map.height / CELL).ceil() as usize);
        let mut l = Land { nx, ny, cover: vec![], lots: vec![], towers: vec![], dense, dense_nx, roads };
        l.cover = (0..nx * ny)
            .map(|k| l.grows(map, ((k % nx) as f32 + 0.5) * CELL, ((k / nx) as f32 + 0.5) * CELL))
            .collect();
        l.lots = map.houses.iter().map(|h| l.lot(map, h)).collect();
        l.towers = map.towns.iter().filter(|t| t.rank > 0).filter_map(|t| l.tower(map, t.x, t.y)).collect();
        l
    }

    /// Room for a water tower, as near as there is to the middle of a town, off the main street.
    fn tower(&self, map: &Map, x: f32, y: f32) -> Option<(f32, f32)> {
        (6..60).flat_map(|r| (0..24).map(move |k| (r as f32 * 12.0, k as f32 * std::f32::consts::TAU / 24.0))).find_map(
            |(r, a)| {
                let p = (x + r * a.cos(), y + r * a.sin());
                let free =
                    map.house_at(p.0, p.1, 11.0).is_none() && self.road(map, p.0, p.1, 40.0).is_none_or(|q| q.2 > 14.0);
                (free && self.dense(p.0, p.1) >= 7).then_some(p)
            },
        )
    }

    fn lot(&self, map: &Map, h: &crate::map::House) -> Lot {
        let mut lot = Lot {
            x: h.x,
            y: h.y,
            w: h.w,
            d: h.d,
            angle: h.angle,
            turn: 0,
            road: (h.x, h.y - 30.0),
            far: 999.0,
            road_kind: 9,
        };
        if let Some((k, at, far)) = self.road(map, h.x, h.y, 200.0) {
            (lot.road, lot.far, lot.road_kind) = (at, far, map.roads[k as usize].1);
            // the side that looks to the road is its front
            let (dx, dy) = (at.0 - h.x, at.1 - h.y);
            let (s, c) = h.angle.sin_cos();
            let (a, b) = (dx * c + dy * s, dy * c - dx * s);
            lot.turn = match () {
                _ if a.abs() > b.abs() && a > 0.0 => 1,
                _ if a.abs() > b.abs() => 3,
                _ if b > 0.0 => 2,
                _ => 0,
            };
            lot.angle += f32::from(lot.turn) * std::f32::consts::FRAC_PI_2;
            if lot.turn % 2 == 1 {
                (lot.w, lot.d) = (h.d, h.w);
            }
        }
        lot
    }

    /// The nearest road within `reach` m: which, where on it, and how far.
    pub fn road(&self, map: &Map, x: f32, y: f32, reach: f32) -> Option<(u32, (f32, f32), f32)> {
        let n = (reach / ROADS).ceil() as i32;
        let (i, j) = ((x / ROADS).floor() as i32, (y / ROADS).floor() as i32);
        let mut best: Option<(u32, (f32, f32), f32)> = None;
        for r in 0..=n {
            // (ring by ring: once one is found, one ring more and it is the nearest)
            if best.is_some_and(|b| b.2 < (r - 1) as f32 * ROADS) {
                break;
            }
            for a in -r..=r {
                for b in -r..=r {
                    if a.abs().max(b.abs()) != r {
                        continue;
                    }
                    for &k in self.roads.get(&(i + a, j + b)).into_iter().flatten() {
                        let p = on_segment((x, y), &map.roads[k as usize].0);
                        let d = (p.0 - x).hypot(p.1 - y);
                        if d <= reach && best.is_none_or(|b| d < b.2) {
                            best = Some((k, p, d));
                        }
                    }
                }
            }
        }
        best
    }

    /// How many buildings stand within some 100 m.
    pub fn dense(&self, x: f32, y: f32) -> u8 {
        if x < 0.0 || y < 0.0 {
            return 0;
        }
        let (i, j) = ((x / 64.0) as usize, (y / 64.0) as usize);
        if i >= self.dense_nx {
            return 0;
        }
        self.dense.get(j * self.dense_nx + i).copied().unwrap_or(0)
    }

    pub fn at(&self, x: f32, y: f32) -> u8 {
        if x < 0.0 || y < 0.0 {
            return cover::PASTURE;
        }
        let (i, j) = ((x / CELL) as usize, (y / CELL) as usize);
        if i >= self.nx || j >= self.ny {
            return cover::PASTURE;
        }
        self.cover[j * self.nx + i]
    }

    fn grows(&self, map: &Map, x: f32, y: f32) -> u8 {
        let wet = |x: f32, y: f32| -> u8 {
            if x < 0.0 || y < 0.0 {
                return 0;
            }
            let (i, j) = ((x / map.water_cell) as usize, (y / map.water_cell) as usize);
            if i >= map.water_nx || j >= map.water_ny {
                return 0;
            }
            map.water[j * map.water_nx + i]
        };
        match wet(x, y) {
            1 => return cover::WATER,
            2 => return cover::DEEP,
            _ => {}
        }
        if self.dense(x, y) >= 5 {
            return cover::LAWN;
        }
        // timber keeps to the wet ground and to where nobody ever plowed
        let shore =
            [(110.0, 0.0), (-110.0, 0.0), (0.0, 110.0), (0.0, -110.0)].iter().any(|d| wet(x + d.0, y + d.1) > 0);
        let creek = noise(x, y, 2600.0, 5) + 0.35 * noise(x, y, 700.0, 6) - 0.675;
        let timber = noise(x, y, 1500.0, 7) * 0.6 + noise(x, y, 420.0, 8) * 0.4;
        if (creek > -0.022 && creek < 0.085) || timber > 0.69 || (shore && timber > 0.36) {
            return cover::WOODS;
        }
        // fields lie along the old survey lines, which here run a little off north
        let (s, c) = (0.52f32).sin_cos();
        let (u, v) = (x * c + y * s, y * c - x * s);
        let row = (v / 520.0).floor();
        let u = u + lattice(row as i32, 3, 9) * 500.0;
        let wide = 420.0 + 300.0 * lattice(row as i32, 4, 9);
        let col = (u / wide).floor();
        let split = lattice(col as i32, row as i32, 10) < 0.4 && (v / 520.0).fract() < 0.5;
        // (a hedgerow here and there between them)
        let edge = (u / wide).fract() * wide;
        if edge < CELL && lattice(col as i32, row as i32, 11) < 0.35 {
            return cover::WOODS;
        }
        match lattice(col as i32 * 2 + i32::from(split), row as i32, 12) {
            k if k < 0.20 => cover::CROP,
            k if k < 0.36 => cover::PLOWED,
            k if k < 0.58 => cover::DRY,
            _ => cover::PASTURE,
        }
    }

    /// In a town: streets here have sidewalks and lamps.
    pub fn town(&self, x: f32, y: f32) -> bool {
        self.dense(x, y) >= 7
    }
}

/// Whether customers come and park here.
pub fn trades(kind: i8) -> bool {
    matches!(class(kind), Class::Shop | Class::Medical | Class::Emergency | Class::Church | Class::School)
        || matches!(kind, 12 | 20)
}
