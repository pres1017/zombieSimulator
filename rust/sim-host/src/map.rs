//! What of the county never changes while a run is played: read once, shared by everyone.

use std::collections::HashMap;

use sim_core::state::generated::{Sim, WorldFootValUnion, WorldWaterCellUnion};
use sim_core::tick::rooms;

use crate::proto::folk::Folk;
use crate::way::Ways;

/// How big a building of each type is where the map does not say, m (`viewer/layout.py`'s sizes,
/// roughly): width along the road, depth.
const SIZES: [(f32, f32); 25] = [
    (13.0, 10.0),
    (30.0, 16.0),
    (15.0, 11.0),
    (9.0, 7.0),
    (46.0, 32.0),
    (22.0, 15.0),
    (24.0, 17.0),
    (18.0, 13.0),
    (72.0, 44.0),
    (26.0, 17.0),
    (66.0, 38.0),
    (28.0, 17.0),
    (30.0, 20.0),
    (64.0, 42.0),
    (58.0, 38.0),
    (30.0, 20.0),
    (26.0, 20.0),
    (22.0, 14.0),
    (20.0, 14.0),
    (20.0, 13.0),
    (40.0, 14.0),
    (44.0, 24.0),
    (7.0, 5.0),
    (7.0, 5.0),
    (6.0, 12.0),
];

/// Which buildings look alike on the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Class {
    Home,
    Farm,
    Shop,
    Medical,
    School,
    Church,
    Work,
    Emergency,
    Other,
}

pub fn class(building_type: i8) -> Class {
    match building_type {
        0 | 1 | 20 => Class::Home,
        2 | 3 | 23 => Class::Farm,
        4..=7 | 17 | 18 => Class::Shop,
        8 | 9 | 21 => Class::Medical,
        10 => Class::School,
        11 => Class::Church,
        12..=14 | 19 => Class::Work,
        15 | 16 => Class::Emergency,
        _ => Class::Other,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct House {
    pub x: f32,
    pub y: f32,
    /// Along its front, and away from the road, m.
    pub w: f32,
    pub d: f32,
    /// Of its front, radians from east, counterclockwise (north is up).
    pub angle: f32,
    pub kind: i8,
}

impl House {
    /// `u`, `v` (-0.5 to 0.5 across it) as a place on the map.
    pub fn at(&self, u: f32, v: f32) -> (f32, f32) {
        let (s, c) = self.angle.sin_cos();
        let (a, b) = (u * self.w, v * self.d);
        (self.x + a * c - b * s, self.y + a * s + b * c)
    }

    fn holds(&self, x: f32, y: f32, slack: f32) -> bool {
        let (s, c) = self.angle.sin_cos();
        let (dx, dy) = (x - self.x, y - self.y);
        (dx * c + dy * s).abs() <= self.w / 2.0 + slack && (dy * c - dx * s).abs() <= self.d / 2.0 + slack
    }
}

/// A building as its true outline on the map has it. [`House`] is the rectangle the engine reckons
/// with, which is on the whole half as large again and turned a little (`osm_build._oriented` takes the
/// spread of an outline's corners for its sides).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outline {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub d: f32,
    pub angle: f32,
    /// What is missing from the rectangle at each corner, m along `w` and `d`: front left, front right,
    /// back right, back left.
    pub cut: [(f32, f32); 4],
}

pub struct Town {
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub r: f32,
    /// People, and how much the name matters: 2 the seat, 1 a town, 0 a hamlet.
    pub rank: u8,
}

pub struct Map {
    pub name: String,
    /// m; the origin is the southwest corner.
    pub width: f32,
    pub height: f32,
    /// Each road once: from, to, and what kind (0 interstate, 1 highway, 2 county road, 3 street, 4 track).
    /// Those that lead out of the county go on to the edge of the map ([`crate::beyond`]).
    pub roads: Vec<([f32; 4], u8)>,
    pub houses: Vec<House>,
    /// The true outline of each, where the map has one.
    pub outlines: Vec<Option<Outline>>,
    pub towns: Vec<Town>,
    /// Rows from the south: 0 land, 1 water, 2 deep water.
    pub water: Vec<u8>,
    pub water_nx: usize,
    pub water_ny: usize,
    pub water_cell: f32,
    pub lake: Option<(String, f32, f32)>,
    pub attribution: String,
    pub ways: Ways,
    /// Out in the country, with a stove: when somebody is in it by day its chimney smokes, and the engine lets
    /// people find a place by that (`decide::rural_target`).
    pub stoves: Vec<bool>,
    /// How many floors each building has.
    pub floors: Vec<i8>,
    /// What the engine's rooms go by beside a building's type and floors: how many fit in, and how many lived there.
    pub fits: Vec<(i32, u16)>,
    /// Where each person lives, or -1.
    pub homes: Vec<i32>,
    /// How each person looks.
    pub folk: Vec<Folk>,
    /// Who owns each car: what they do (`history::facts::JOBS`), or -1.
    pub drivers: Vec<i8>,
    /// The buildings in each square of [`CELL`] m.
    grid: HashMap<(i32, i32), Vec<u32>>,
}

const CELL: f32 = 200.0;

impl Map {
    pub fn read(s: &Sim, families: &[i32]) -> Map {
        let w = &s.world;
        let xy = |n: i32| (w.node_x.data[n as usize], w.node_y.data[n as usize]);
        let mut roads = vec![];
        let mut seen = std::collections::HashSet::new();
        // which way the road runs at each node, for the fronts of the buildings on it
        let mut runs = vec![f32::NAN; w.node_x.data.len()];
        for e in 0..w.e_u.data.len() {
            let (u, v) = (w.e_u.data[e], w.e_v.data[e]);
            let ((x1, y1), (x2, y2)) = (xy(u), xy(v));
            for n in [u, v] {
                if runs[n as usize].is_nan() {
                    runs[n as usize] = (y2 - y1).atan2(x2 - x1);
                }
            }
            if seen.insert((u.min(v), u.max(v))) {
                roads.push(([x1, y1, x2, y2], w.e_class.data[e].max(0) as u8));
            }
        }
        roads.extend(crate::beyond::roads(w));
        // (the big roads last, on top)
        roads.sort_by_key(|r| std::cmp::Reverse(r.1));
        let foot = |key: &str| {
            let v = w.foot.as_ref()?.0.iter().find(|(k, _)| k == key)?;
            match &v.1 {
                WorldFootValUnion::V0(a) => Some(&a.data),
                _ => None,
            }
        };
        let (fw, fd, fang) = (foot("fw"), foot("fd"), foot("fang"));
        let whole = |key: &str| {
            let v = w.foot.as_ref()?.0.iter().find(|(k, _)| k == key)?;
            match &v.1 {
                WorldFootValUnion::V2(a) => Some(&a.data),
                _ => None,
            }
        };
        let outlines = match (foot("poly_xy"), whole("poly_ptr")) {
            (Some(xy), Some(at)) => (0..w.b.x.data.len())
                .map(|k| {
                    let (i, j) = (*at.get(k)? as usize, *at.get(k + 1)? as usize);
                    outline(xy.get(2 * i..2 * j)?.as_chunks::<2>().0)
                })
                .collect(),
            _ => vec![None; w.b.x.data.len()],
        };
        let b = &w.b;
        let houses: Vec<House> = (0..b.x.data.len())
            .map(|k| {
                let size = SIZES.get(b.r#type.data[k].max(0) as usize).copied().unwrap_or((12.0, 10.0));
                let of = |a: Option<&Vec<f32>>, none: f32| a.map(|a| a[k]).filter(|x| *x > 0.5).unwrap_or(none);
                let road = runs.get(b.node.data[k].max(0) as usize).copied().unwrap_or(0.0);
                let angle = fang.map_or(road, |a| a[k]);
                House {
                    x: b.x.data[k],
                    y: b.y.data[k],
                    w: of(fw, size.0),
                    d: of(fd, size.1),
                    angle: if angle.is_nan() { 0.0 } else { angle },
                    kind: b.r#type.data[k],
                }
            })
            .collect();
        let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (k, h) in houses.iter().enumerate() {
            grid.entry(square(h.x, h.y)).or_default().push(k as u32);
        }
        let [water_ny, water_nx] = w.water.shape;
        let towns = w.towns.iter().map(|t| Town {
            name: t.name.clone(),
            x: t.x as f32,
            y: t.y as f32,
            r: t.r as f32,
            rank: if t.seat { 2 } else { u8::from(t.hamlet != Some(true)) },
        });
        Map {
            name: w.name.clone(),
            width: w.width as f32,
            height: w.height as f32,
            roads,
            houses,
            outlines,
            towns: towns.collect(),
            water: w.water.data.iter().zip(&w.deep.data).map(|(&w, &d)| u8::from(w) + u8::from(w && d)).collect(),
            water_nx,
            water_ny,
            water_cell: match w.water_cell {
                WorldWaterCellUnion::V0(c) => c as f32,
                WorldWaterCellUnion::V1(c) => c as f32,
            },
            lake: match (&w.lake.name, w.lake.x, w.lake.y) {
                (Some(n), Some(x), Some(y)) => Some((n.clone(), x as f32, y as f32)),
                _ => None,
            },
            attribution: w.attribution.clone().unwrap_or_default(),
            ways: Ways::read(w),
            stoves: (b.stove.data.iter().zip(&b.town.data)).map(|(&s, &t)| s && t < 0).collect(),
            floors: b.floors.data.clone(),
            fits: (b.cap.data.iter().zip(rooms::residents(s))).map(|(&c, n)| (c, n.clamp(0, 65535) as u16)).collect(),
            homes: s.H.home.data[..s.H.n as usize].to_vec(),
            folk: (0..s.H.n as usize).map(|p| Folk::of(s, p, families[p])).collect(),
            drivers: s.V.owner.data.iter().map(|&p| usize::try_from(p).map_or(-1, |p| s.H.job.data[p])).collect(),
            grid,
        }
    }

    /// The buildings whose middles may lie in a square, by its southwest corner and side (m).
    pub fn houses_in(&self, x: f32, y: f32, size: f32) -> Vec<u32> {
        let (a, b) = (square(x, y), square(x + size, y + size));
        let all = (a.0..=b.0).flat_map(|i| (a.1..=b.1).map(move |j| (i, j)));
        all.filter_map(|k| self.grid.get(&k)).flatten().copied().collect()
    }

    /// The building at a place, or the nearest whose walls are within `slack` m.
    pub fn house_at(&self, x: f32, y: f32, slack: f32) -> Option<u32> {
        let far = slack + 60.0;
        let (a, b) = (square(x - far, y - far), square(x + far, y + far));
        let near = (a.0..=b.0).flat_map(|i| (a.1..=b.1).map(move |j| (i, j)));
        let all = near.filter_map(|k| self.grid.get(&k)).flatten().copied();
        let dist = |k: u32| (self.houses[k as usize].x - x).hypot(self.houses[k as usize].y - y);
        let here = all.filter(|&k| self.houses[k as usize].holds(x, y, slack));
        // (a shed beside its house: the one whose middle is nearest)
        here.min_by(|&a, &b| dist(a).total_cmp(&dist(b)))
    }
}

/// The least rectangle about an outline, and what is missing from it at its corners.
fn outline(p: &[[f32; 2]]) -> Option<Outline> {
    let o = *p.first()?;
    let q: Vec<(f32, f32)> = p.iter().map(|c| (c[0] - o[0], c[1] - o[1])).collect();
    let sides = || q.iter().zip(q.iter().cycle().skip(1)).take(q.len());
    let area = sides().map(|(a, b)| a.0 * b.1 - a.1 * b.0).sum::<f32>().abs() / 2.0;
    if area < 4.0 {
        return None;
    }
    let mut best: Option<(f32, f32, [f32; 4])> = None;
    for (a, b) in sides().filter(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1) > 0.8) {
        let t = (b.1 - a.1).atan2(b.0 - a.0);
        let (s, c) = t.sin_cos();
        let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for &(x, y) in &q {
            let (u, v) = (x * c + y * s, y * c - x * s);
            r = [r[0].min(u), r[1].min(v), r[2].max(u), r[3].max(v)];
        }
        let size = (r[2] - r[0]) * (r[3] - r[1]);
        if best.is_none_or(|b| size < b.0 - 0.01) {
            best = Some((size, t, r));
        }
    }
    let (_, angle, r) = best?;
    let (s, c) = angle.sin_cos();
    let (w, d) = (r[2] - r[0], r[3] - r[1]);
    if w < 2.0 || d < 2.0 {
        return None;
    }
    let inside = |u: f32, v: f32| {
        let (x, y) = (u * c - v * s, u * s + v * c);
        let over = sides().filter(|(a, b)| (a.1 > y) != (b.1 > y) && x < a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1));
        over.count() % 2 == 1
    };
    // laid out in small squares: from each corner the largest rectangle that is as good as empty
    const N: usize = 16;
    let mut full = [[false; N]; N];
    for (j, row) in full.iter_mut().enumerate() {
        for (i, f) in row.iter_mut().enumerate() {
            *f = inside(r[0] + (i as f32 + 0.5) / N as f32 * w, r[1] + (j as f32 + 0.5) / N as f32 * d);
        }
    }
    let mut cut = [(0.0, 0.0); 4];
    for (k, cut) in cut.iter_mut().enumerate() {
        let (right, back) = (k == 1 || k == 2, k >= 2);
        let at = |i: usize, j: usize| full[if back { N - 1 - j } else { j }][if right { N - 1 - i } else { i }];
        let mut most = N * N / 16; // (less than that is no corner missing)
        for n in 1..=N * 3 / 4 {
            for m in 1..=N * 3 / 4 {
                let taken = (0..m).flat_map(|j| (0..n).map(move |i| (i, j))).filter(|&(i, j)| at(i, j)).count();
                if n * m > most && taken * 12 <= n * m {
                    most = n * m;
                    *cut = (n as f32 / N as f32 * w, m as f32 / N as f32 * d);
                }
            }
        }
        if cut.0 < 1.4 || cut.1 < 1.4 {
            *cut = (0.0, 0.0);
        }
    }
    let (u, v) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
    Some(Outline { x: o[0] + u * c - v * s, y: o[1] + u * s + v * c, w, d, angle, cut })
}

fn square(x: f32, y: f32) -> (i32, i32) {
    ((x / CELL).floor() as i32, (y / CELL).floor() as i32)
}
