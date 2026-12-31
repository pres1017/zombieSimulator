//! What the county's ground is like and how its buildings sit on their lots: worked out once from
//! the map alone, the same for every run, and the same from far away as from close by.

use std::collections::HashMap;

use super::chunk::WIDTH;
use super::lanes::Lanes;
use super::mesh::dice;
use crate::map::{class, Class, House, Map};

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
/// How far from the pavement a building keeps: a sidewalk in town, the shoulder out of it, m.
const SIDEWALK: f32 = 2.4;
const SHOULDER: f32 = 1.4;
/// Between two buildings, m.
const APART: f32 = 0.12;
/// No building is cut to less than this, m.
const LEAST: f32 = 5.0;
/// A front has at least this much ground before it, m.
const OPEN: f32 = 3.0;
/// Within this many m a building is found from the squares it stands in.
const ABOUT: f32 = 4.0;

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
    /// The refined treatment of the close-range experiment: buildings by their true outlines, and more
    /// about them. Without it everything is as it was.
    pub refined: bool,
    /// What is missing from each building's rectangle at its corners, as `Outline::cut` but seen from its
    /// front. Empty unless refined.
    pub cuts: Vec<[P; 4]>,
    /// Where the towns' water towers stand.
    pub towers: Vec<(f32, f32)>,
    /// How everything comes to a road. Empty unless refined.
    pub lanes: Lanes,
    /// Whose look each building has: a shed that of the house it belongs to, everybody else their own.
    pub looks: Vec<u32>,
    /// Buildings around, by the square of 64 m, from the southwest.
    dense: Vec<u8>,
    dense_nx: usize,
    roads: HashMap<(i32, i32), Vec<u32>>,
    /// The buildings as they stand, in each square of [`ROADS`] m that one reaches into or comes near to.
    stand: HashMap<(i32, i32), Vec<u32>>,
}

type P = (f32, f32);

impl Lot {
    /// A place on the map as seen from the building: along its front, and away from it.
    pub fn inward(&self, x: f32, y: f32) -> P {
        let (s, c) = self.angle.sin_cos();
        let (dx, dy) = (x - self.x, y - self.y);
        (dx * c + dy * s, dy * c - dx * s)
    }

    pub fn outward(&self, (a, b): P) -> P {
        let (s, c) = self.angle.sin_cos();
        (self.x + a * c - b * s, self.y + a * s + b * c)
    }

    pub fn holds(&self, x: f32, y: f32, slack: f32) -> bool {
        let (a, b) = self.inward(x, y);
        a.abs() <= self.w / 2.0 + slack && b.abs() <= self.d / 2.0 + slack
    }

    pub fn corners(&self, slack: f32) -> [P; 4] {
        let (a, b) = (self.w / 2.0 + slack, self.d / 2.0 + slack);
        [(-a, -b), (a, -b), (a, b), (-a, b)].map(|p| self.outward(p))
    }

    /// How far it reaches from its middle in a direction.
    fn reach(&self, n: P) -> f32 {
        let (s, c) = self.angle.sin_cos();
        (n.0 * c + n.1 * s).abs() * self.w / 2.0 + (n.1 * c - n.0 * s).abs() * self.d / 2.0
    }

    /// Whether the walls could give way by `by` m against `n` (which points from what is in the way to
    /// the building), and for what share of its size: the side that looks there moves in.
    fn gives(&self, n: P, by: f32) -> (bool, f32) {
        let (s, c) = self.angle.sin_cos();
        let (a, b) = ((n.0 * c + n.1 * s).abs(), (n.1 * c - n.0 * s).abs());
        let (size, cut) = if a > b { (self.w, by / a) } else { (self.d, by / b) };
        (size - cut >= LEAST, cut / size)
    }

    /// Whether a straight walk goes through it, or nearer to it than `slack` m.
    pub fn crossed(&self, a: P, b: P, slack: f32) -> bool {
        let (p, q) = (self.inward(a.0, a.1), self.inward(b.0, b.1));
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        for (u, v, half) in [(p.0, q.0, self.w / 2.0 + slack), (p.1, q.1, self.d / 2.0 + slack)] {
            let d = v - u;
            if d.abs() < 1e-6 {
                if u.abs() >= half {
                    return false;
                }
                continue;
            }
            let (s, e) = ((-half - u) / d, (half - u) / d);
            (t0, t1) = (t0.max(s.min(e)), t1.min(s.max(e)));
        }
        t0 < t1
    }

    fn give(&mut self, n: P, by: f32) {
        let (s, c) = self.angle.sin_cos();
        let (a, b) = (n.0 * c + n.1 * s, n.1 * c - n.0 * s);
        if a.abs() > b.abs() {
            let cut = by / a.abs();
            self.w -= cut;
            (self.x, self.y) = self.outward((cut / 2.0 * a.signum(), 0.0));
        } else {
            let cut = by / b.abs();
            self.d -= cut;
            (self.x, self.y) = self.outward((0.0, cut / 2.0 * b.signum()));
        }
    }
}

/// How deep two buildings stand in each other, and the way out for the first.
pub fn deep(p: &Lot, q: &Lot) -> Option<(f32, P)> {
    let away = (p.x - q.x, p.y - q.y);
    let mut best: Option<(f32, P)> = None;
    for a in [p.angle, q.angle] {
        let (s, c) = a.sin_cos();
        for n in [(c, s), (-s, c)] {
            let along = away.0 * n.0 + away.1 * n.1;
            let d = p.reach(n) + q.reach(n) - along.abs();
            if d <= 0.0 {
                return None;
            }
            if best.is_none_or(|b| d < b.0) {
                let k = if along < 0.0 { -1.0 } else { 1.0 };
                best = Some((d, (n.0 * k, n.1 * k)));
            }
        }
    }
    best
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

pub(super) fn on_segment(p: (f32, f32), r: &[f32; 4]) -> (f32, f32) {
    let (dx, dy) = (r[2] - r[0], r[3] - r[1]);
    let t = ((p.0 - r[0]) * dx + (p.1 - r[1]) * dy) / (dx * dx + dy * dy).max(1e-6);
    let t = t.clamp(0.0, 1.0);
    (r[0] + dx * t, r[1] + dy * t)
}

impl Land {
    pub fn new(map: &Map) -> Land {
        Land::of(map, false)
    }

    pub fn of(map: &Map, refined: bool) -> Land {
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
        let mut l = Land {
            nx,
            ny,
            cover: vec![],
            lots: vec![],
            refined,
            cuts: vec![],
            towers: vec![],
            lanes: Lanes::default(),
            looks: (0..map.houses.len() as u32).collect(),
            dense,
            dense_nx,
            roads,
            stand: HashMap::new(),
        };
        l.cover = (0..nx * ny)
            .map(|k| l.grows(map, ((k % nx) as f32 + 0.5) * CELL, ((k / nx) as f32 + 0.5) * CELL))
            .collect();
        let it = |k: usize| match map.outlines[k] {
            Some(o) if refined => {
                // (a few outlines are of sheds and porches too narrow for a door)
                let (w, d) = (o.w.max(3.5), o.d.max(3.5));
                House { x: o.x, y: o.y, w, d, angle: o.angle, ..map.houses[k] }
            }
            _ => map.houses[k],
        };
        l.lots = (0..map.houses.len()).map(|k| l.lot(map, &it(k))).collect();
        l.settle(map);
        for (k, lot) in l.lots.iter().enumerate() {
            let (rx, ry) = (lot.reach((1.0, 0.0)) + ABOUT, lot.reach((0.0, 1.0)) + ABOUT);
            for i in ((lot.x - rx) / ROADS).floor() as i32..=((lot.x + rx) / ROADS).floor() as i32 {
                for j in ((lot.y - ry) / ROADS).floor() as i32..=((lot.y + ry) / ROADS).floor() as i32 {
                    l.stand.entry((i, j)).or_default().push(k as u32);
                }
            }
        }
        if refined {
            l.open_up(map);
            let cut = |(k, lot): (usize, &Lot)| {
                let Some(o) = map.outlines[k] else { return [(0.0, 0.0); 4] };
                // (whoever was turned to the road has other corners at the front)
                [0, 1, 2, 3].map(|j| {
                    let (u, v) = o.cut[(j + usize::from(lot.turn)) % 4];
                    let (u, v) = if lot.turn % 2 == 1 { (v, u) } else { (u, v) };
                    (u.min(lot.w * 0.75), v.min(lot.d * 0.75))
                })
            };
            l.cuts = l.lots.iter().enumerate().map(cut).collect();
        }
        l.towers = map.towns.iter().filter(|t| t.rank > 0).filter_map(|t| l.tower(map, t.x, t.y)).collect();
        if refined {
            l.looks = (0..map.houses.len() as u32).map(|k| l.looks_like(map, k)).collect();
            l.join_up(map);
        }
        l
    }

    /// The house a small shed belongs to: the nearest larger one, if that is close by.
    fn looks_like(&self, map: &Map, k: u32) -> u32 {
        let l = &self.lots[k as usize];
        let area = |l: &Lot| l.w * l.d;
        if map.houses[k as usize].kind != 23 || area(l) > 90.0 {
            return k;
        }
        let apart = |o: &Lot| {
            let off = |l: &Lot, p: P| {
                let (u, v) = l.inward(p.0, p.1);
                (u.abs() - l.w / 2.0).max(0.0).hypot((v.abs() - l.d / 2.0).max(0.0))
            };
            let ends = l.corners(0.0).map(|c| off(o, c)).into_iter().chain(o.corners(0.0).map(|c| off(l, c)));
            ends.fold(f32::MAX, f32::min)
        };
        let homes = self.stands_by(l.x, l.y, 30.0).into_iter().filter(|&j| {
            matches!(map.houses[j as usize].kind, 0 | 2 | 3) && area(&self.lots[j as usize]) > area(l) * 1.2
        });
        let near =
            homes.map(|j| (apart(&self.lots[j as usize]), j)).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        near.filter(|n| n.0 < 14.0).map_or(k, |n| n.1)
    }

    /// On the map each building is a rectangle about its outline, and some of these lie across each
    /// other or reach into a street. Walls are drawn back until none do; what cannot be cut is moved.
    fn settle(&mut self, map: &Map) {
        let mut lots = std::mem::take(&mut self.lots);
        // (docks reach into the water, and bunkers lie below)
        let stands = |k: usize| !matches!(map.houses[k].kind, 22 | 24);
        let round: Vec<f32> = lots.iter().map(|l| l.w.hypot(l.d) / 2.0).collect();
        let most = round.iter().copied().fold(0.0, f32::max);
        // whoever may ever touch: found once
        let mut pairs = vec![];
        for (k, l) in lots.iter().enumerate().filter(|(k, _)| stands(*k)) {
            // (the few very large ones look for the others, not the others for them)
            let far = round[k] + if round[k] > 60.0 { most } else { 60.0 } + 8.0;
            for j in map.houses_in(l.x - far, l.y - far, far * 2.0) {
                let j = j as usize;
                if j != k && stands(j) && (j > k || round[k] > 60.0 && round[j] <= 60.0) {
                    let o = &lots[j];
                    if (o.x - l.x).hypot(o.y - l.y) < round[k] + round[j] + 8.0
                        && !(j > k && round[j] > 60.0 && round[k] <= 60.0)
                    {
                        pairs.push((k, j));
                    }
                }
            }
        }
        let mut stirred = vec![true; lots.len()];
        for pass in 0..24 {
            let mut next = vec![false; lots.len()];
            for k in 0..lots.len() {
                if stirred[k] && stands(k) && self.off_road(map, &mut lots[k], pass) {
                    next[k] = true;
                }
            }
            for &(a, b) in &pairs {
                if !(stirred[a] || stirred[b] || next[a] || next[b]) {
                    continue;
                }
                let Some((d, n)) = deep(&lots[a], &lots[b]) else { continue };
                let (d, back) = (d + APART, (-n.0, -n.1));
                let (ga, gb) = (lots[a].gives(n, d), lots[b].gives(back, d));
                // whoever loses the smaller share; and if it is much for both, they part
                if pass < 12 && (ga.0 && ga.1 < 0.5 || gb.0 && gb.1 < 0.5) {
                    if gb.0 && (!ga.0 || gb.1 < ga.1) {
                        lots[b].give(back, d);
                    } else {
                        lots[a].give(n, d);
                    }
                } else {
                    let k = if round[a] < round[b] { a } else { b };
                    let n = if k == a { n } else { back };
                    lots[k].x += n.0 * d;
                    lots[k].y += n.1 * d;
                }
                (next[a], next[b]) = (true, true);
            }
            if !next.contains(&true) {
                break;
            }
            stirred = next;
        }
        // a bunker's hatch is in the yard of the house it belongs to
        for k in (0..lots.len()).filter(|&k| map.houses[k].kind == 22) {
            let (x, y) = (lots[k].x, lots[k].y);
            let near: Vec<Lot> = map
                .houses_in(x - 90.0, y - 90.0, 180.0)
                .iter()
                .filter(|&&j| j as usize != k)
                .map(|&j| lots[j as usize])
                .collect();
            let free = |l: &Lot| {
                near.iter().all(|o| deep(l, o).is_none()) && self.road(map, l.x, l.y, 40.0).is_none_or(|r| r.2 > 12.0)
            };
            let spots = (0..12).flat_map(|r| {
                (0..12).map(move |a| (r as f32 * 3.0, (a as f32 * 5.0 + k as f32) * std::f32::consts::TAU / 12.0))
            });
            if let Some(l) = spots.map(|(r, a)| Lot { x: x + r * a.cos(), y: y + r * a.sin(), ..lots[k] }).find(free) {
                lots[k] = l;
            }
        }
        self.lots = lots;
    }

    /// The nearest road is not always before the side it can be reached from: a building whose front is against
    /// a neighbor's wall is entered from another side, best from one with nothing between it and a road.
    fn open_up(&mut self, map: &Map) {
        for k in 0..self.lots.len() as u32 {
            if matches!(map.houses[k as usize].kind, 22..=24) || !self.shut(k) {
                continue;
            }
            let was = self.lots[k as usize];
            let mut best: Option<(f32, Lot)> = None;
            let mut met = vec![];
            for q in 1..4u8 {
                let mut l = was;
                l.turn = (was.turn + q) % 4;
                l.angle += f32::from(q) * std::f32::consts::FRAC_PI_2;
                if q % 2 == 1 {
                    (l.w, l.d) = (was.d, was.w);
                }
                self.lots[k as usize] = l;
                if self.shut(k) {
                    continue;
                }
                let door = l.outward((0.0, -l.d / 2.0));
                let ahead = l.outward((0.0, -l.d / 2.0 - 12.0));
                let Some((r, at, _)) = self.road(map, ahead.0, ahead.1, 200.0) else { continue };
                self.between(door, at, 0.0, &mut met);
                let clear = l.inward(at.0, at.1).1 < -l.d / 2.0 && met.iter().all(|&o| o == k);
                let far = (at.0 - door.0).hypot(at.1 - door.1) + if clear { 0.0 } else { 1000.0 };
                if best.is_none_or(|b| far < b.0) {
                    (l.road, l.far) = (at, (at.0 - l.x).hypot(at.1 - l.y));
                    l.road_kind = map.roads[r as usize].1;
                    best = Some((far, l));
                }
            }
            self.lots[k as usize] = best.map_or(was, |b| b.1);
        }
    }

    /// Whether a building has its front against a neighbor's wall.
    pub fn shut(&self, k: u32) -> bool {
        let l = &self.lots[k as usize];
        let mut met = vec![];
        let mut blocked = |f: &f32| {
            self.between(l.outward((l.w * f, -l.d / 2.0)), l.outward((l.w * f, -l.d / 2.0 - OPEN)), 0.0, &mut met);
            met.iter().any(|&o| o != k)
        };
        [-0.3, 0.0, 0.3].iter().filter(|f| blocked(f)).count() >= 2
    }

    /// Takes a building off the roads by it. Whether it had to give.
    fn off_road(&self, map: &Map, l: &mut Lot, pass: u32) -> bool {
        let mut gave = false;
        for k in self.roads_by(l.x, l.y, l.w.hypot(l.d) / 2.0 + 14.0) {
            let Some((d, n)) = self.on_road(map, l, k) else { continue };
            let d = d + 0.05;
            let (can, share) = l.gives(n, d);
            if can && share < 0.6 && pass < 12 {
                l.give(n, d);
            } else {
                (l.x, l.y) = (l.x + n.0 * d, l.y + n.1 * d);
            }
            gave = true;
        }
        gave
    }

    /// Where the roof over a gas station's pumps or before an emergency door stands, from the middle of
    /// the building: before it, or where else there is room.
    pub fn canopy(&self, map: &Map, k: u32) -> Option<P> {
        let lot = &self.lots[k as usize];
        let (a, b) = (lot.w / 2.0, lot.d / 2.0);
        let (size, at) = match map.houses[k as usize].kind {
            17 => ((11.0, 6.5), vec![(0.0, -b - 8.5), (a + 7.0, 0.0), (-a - 7.0, 0.0), (0.0, b + 5.0)]),
            8 | 9 => ((lot.w, 5.0), vec![(0.0, -b - 2.6)]),
            _ => return None,
        };
        let free = |p: &P| {
            let (x, y) = lot.outward(*p);
            let roof = Lot { x, y, w: size.0, d: size.1, ..*lot };
            let r = size.0.hypot(size.1) / 2.0;
            let all = map.houses_in(x - r - 60.0, y - r - 60.0, (r + 60.0) * 2.0);
            all.iter().all(|&j| j == k || deep(&roof, &self.lots[j as usize]).is_none())
                && self.roads_by(x, y, r + 14.0).iter().all(|&j| self.on_road(map, &roof, j).is_none())
        };
        at.into_iter().find(free)
    }

    /// The roads within about `r` m.
    pub fn roads_by(&self, x: f32, y: f32, r: f32) -> Vec<u32> {
        let mut near = vec![];
        for i in ((x - r) / ROADS).floor() as i32..=((x + r) / ROADS).floor() as i32 {
            for j in ((y - r) / ROADS).floor() as i32..=((y + r) / ROADS).floor() as i32 {
                near.extend(self.roads.get(&(i, j)).into_iter().flatten().copied());
            }
        }
        near.sort_unstable();
        near.dedup();
        near
    }

    /// The buildings that reach within about `r` m.
    pub fn stands_by(&self, x: f32, y: f32, r: f32) -> Vec<u32> {
        let mut near = vec![];
        for i in ((x - r) / ROADS).floor() as i32..=((x + r) / ROADS).floor() as i32 {
            for j in ((y - r) / ROADS).floor() as i32..=((y + r) / ROADS).floor() as i32 {
                near.extend(self.stand.get(&(i, j)).into_iter().flatten().copied());
            }
        }
        near.sort_unstable();
        near.dedup();
        near
    }

    /// How deep a building stands in a road, and the way out.
    pub fn on_road(&self, map: &Map, l: &Lot, road: u32) -> Option<(f32, P)> {
        let (r, kind) = &map.roads[road as usize];
        let long = (r[2] - r[0]).hypot(r[3] - r[1]);
        if long < 0.5 {
            return None;
        }
        let town = self.town(l.x, l.y);
        let half = WIDTH[usize::from((*kind).min(4))] / 2.0 + if town && *kind != 4 { SIDEWALK } else { SHOULDER };
        let strip = Lot {
            x: (r[0] + r[2]) / 2.0,
            y: (r[1] + r[3]) / 2.0,
            // (a road's ends are round)
            w: long + 1.7 * half,
            d: half * 2.0,
            angle: (r[3] - r[1]).atan2(r[2] - r[0]),
            ..*l
        };
        deep(l, &strip)
    }

    /// The building that is drawn at a place, or the nearest whose walls are within `slack` (at most
    /// [`ABOUT`]) m.
    pub fn house_at(&self, x: f32, y: f32, slack: f32) -> Option<u32> {
        let all = self.stand.get(&((x / ROADS).floor() as i32, (y / ROADS).floor() as i32))?;
        let dist = |k: u32| (self.lots[k as usize].x - x).hypot(self.lots[k as usize].y - y);
        let here = all.iter().copied().filter(|&k| self.lots[k as usize].holds(x, y, slack.min(ABOUT)));
        here.min_by(|&a, &b| dist(a).total_cmp(&dist(b)))
    }

    /// The buildings whose walls a straight walk comes nearer to than `slack` m.
    pub fn between(&self, a: P, b: P, slack: f32, out: &mut Vec<u32>) {
        out.clear();
        let n = (((b.0 - a.0).hypot(b.1 - a.1)) / (ROADS * 0.5)).ceil().max(1.0) as i32;
        for j in 0..=n {
            let t = j as f32 / n as f32;
            let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let Some(all) = self.stand.get(&((p.0 / ROADS).floor() as i32, (p.1 / ROADS).floor() as i32)) else {
                continue;
            };
            for &k in all {
                if !out.contains(&k) && self.lots[k as usize].crossed(a, b, slack) {
                    out.push(k);
                }
            }
        }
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
