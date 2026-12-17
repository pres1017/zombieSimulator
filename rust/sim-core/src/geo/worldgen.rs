//! `zombiesim/worldgen.py::generate`: the synthetic county (configs/small.yaml).
//!
//! A line-by-line port. Every draw is made in the reference's order (Python evaluates call
//! arguments, f-strings and conditional expressions left to right, and `and`/`or` short-circuit,
//! so a draw guarded by them happens only when the reference makes it), and every float is
//! computed with the same operations in the same order:
//!
//! - `math.hypot` is CPython's own algorithm ([`crate::router::hypot`]), `np.hypot` is the C
//!   library's (`f64::hypot`); they differ in the last bit now and then;
//! - `math.sin/cos/atan2` and `np.sin` on float64 arrays give the C library's results (`np.sin`
//!   checked against `math.sin` on 400,000 values with and without AVX-512);
//! - `np.arctan2` on float64 arrays uses SVML when the CPU has AVX-512 and then differs from the C
//!   library in the last bit for some inputs (about 7% of the lake grid's cells for small.yaml);
//!   without AVX-512 (`NPY_DISABLE_CPU_FEATURES`) it is the C library's `atan2`, which is what
//!   this port computes. The lake outline is the only place it is used, and in the worlds
//!   checked (small.yaml world seeds 1-100, the default county 1-20) no cell of the outline
//!   changed with it, so the reference's world did not depend on the CPU there;
//! - `x ** 2` on an array is `x * x`; `np.sum` is NumPy's pairwise sum ([`np_sum`]);
//!   `np.linspace` is [`linspace`].
//!
//! The reference reuses the name `k` for the 52-km scale factor, a loop index and several
//! KD-tree answers; the hamlets read whatever `k` last held ([`KVar`]), so with the tree
//! answers it normally holds no hamlet fits and none is made. That is kept.

use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

use super::csgraph::connected_components;
use super::edt::edt;
use super::kdtree::KdTree;
use super::names::{BUSINESS_WORDS, LAST};
use super::World;
use crate::bail;
use crate::error::{Error, Result};
use crate::init::py::Py;
use crate::init::stage::int_of;
use crate::rng::{cdf, search_right, Generator};
use crate::router::hypot as py_hypot;
use crate::state::codec::{Dict, Nd};
use crate::state::generated::{WorldB, WorldExitsItem, WorldLake, WorldTownsItem, WorldWaterCellUnion};

// road classes (constants.py)
const R_INTERSTATE: i64 = 0;
const R_HIGHWAY: i64 = 1;
const R_COUNTY: i64 = 2;
const R_STREET: i64 = 3;
const R_TRACK: i64 = 4;

/// SPEED[cls], LANES[cls]
const SPEED: [f64; 5] = [31.0, 25.0, 20.0, 11.0, 7.0];
const LANES: [i64; 5] = [2, 1, 1, 1, 1];

// building types (constants.py)
const B_HOUSE: i64 = 0;
const B_APARTMENT: i64 = 1;
const B_FARMHOUSE: i64 = 2;
const B_CABIN: i64 = 3;
const B_GROCERY: i64 = 4;
const B_STORE: i64 = 5;
const B_PHARMACY: i64 = 6;
const B_GUNSHOP: i64 = 7;
const B_HOSPITAL: i64 = 8;
const B_CLINIC: i64 = 9;
const B_SCHOOL: i64 = 10;
const B_CHURCH: i64 = 11;
const B_OFFICE: i64 = 12;
const B_FACTORY: i64 = 13;
const B_DEPOT: i64 = 14;
const B_SHERIFF: i64 = 15;
const B_FIRE: i64 = 16;
const B_GAS: i64 = 17;
const B_RESTAURANT: i64 = 18;
const B_RADIO: i64 = 19;
const B_MOTEL: i64 = 20;
const B_NURSING: i64 = 21;
const B_BUNKER: i64 = 22;
const B_DOCK: i64 = 24;

/// BSPEC[type]: (capacity, floors, barricade hp, holding capacity)
const BSPEC: [(i64, i64, f64, f64); 25] = [
    (6, 1, 60.0, 10.0),
    (60, 3, 90.0, 30.0),
    (8, 1, 70.0, 12.0),
    (6, 1, 40.0, 8.0),
    (80, 1, 80.0, 30.0),
    (40, 1, 60.0, 20.0),
    (30, 1, 70.0, 20.0),
    (25, 2, 1100.0, 320.0),
    (420, 4, 200.0, 90.0),
    (40, 1, 80.0, 25.0),
    (600, 2, 120.0, 40.0),
    (200, 1, 80.0, 30.0),
    (60, 2, 80.0, 25.0),
    (300, 1, 150.0, 60.0),
    (420, 1, 900.0, 1100.0),
    (60, 2, 260.0, 90.0),
    (30, 1, 150.0, 40.0),
    (15, 1, 40.0, 12.0),
    (80, 1, 60.0, 20.0),
    (20, 2, 120.0, 30.0),
    (80, 2, 60.0, 20.0),
    (120, 1, 80.0, 25.0),
    (6, 1, 1e9, 1e9),
    (2, 1, 50.0, 6.0),
    (10, 1, 20.0, 5.0),
];

const TWO_PI: f64 = 2.0 * PI;

// ------------------------------------------------------------------------------ numerics

/// NumPy's `pairwise_sum` for float64 (what `arr.sum()` of a contiguous 1-d array computes;
/// the reduction starts from 0.0).
pub fn np_sum(a: &[f64]) -> f64 {
    0.0 + pairwise(a)
}

fn pairwise(a: &[f64]) -> f64 {
    let n = a.len();
    if n < 8 {
        let mut res = 0.0;
        for &x in a {
            res += x;
        }
        res
    } else if n <= 128 {
        let mut r = [0.0; 8];
        r.copy_from_slice(&a[..8]);
        let mut i = 8;
        while i < n - n % 8 {
            for j in 0..8 {
                r[j] += a[i + j];
            }
            i += 8;
        }
        let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        while i < n {
            res += a[i];
            i += 1;
        }
        res
    } else {
        let mut n2 = n / 2;
        n2 -= n2 % 8;
        pairwise(&a[..n2]) + pairwise(&a[n2..])
    }
}

/// `np.linspace(start, stop, num)` for float64: `arange(num) * step + start`, the last
/// entry set to `stop`.
pub fn linspace(start: f64, stop: f64, num: usize) -> Vec<f64> {
    if num == 0 {
        return vec![];
    }
    let div = num - 1;
    let delta = stop - start;
    let mut y: Vec<f64> = (0..num).map(|i| i as f64).collect();
    if div > 0 {
        let step = delta / div as f64;
        if step == 0.0 {
            for v in &mut y {
                *v = *v / div as f64 * delta;
            }
        } else {
            for v in &mut y {
                *v *= step;
            }
        }
    } else {
        for v in &mut y {
            *v *= delta;
        }
    }
    for v in &mut y {
        *v += start;
    }
    if num > 1 {
        y[num - 1] = stop;
    }
    y
}

/// `np.clip(x, lo, hi)` of scalars: `min(max(x, lo), hi)`.
fn np_clip(x: f64, lo: f64, hi: f64) -> f64 {
    let m = if x < lo { lo } else { x };
    if m > hi {
        hi
    } else {
        m
    }
}

/// Python's `int(x)` of a float.
fn py_int(x: f64, what: &str) -> Result<i64> {
    if !x.is_finite() || x.abs() >= 9.2e18 {
        bail!("synthetic county: int({x}) for {what}");
    }
    Ok(x.trunc() as i64)
}

/// `math.radians(x)`
fn radians(x: f64) -> f64 {
    x * (PI / 180.0)
}

/// What the reference's variable `k` last held when the hamlets read it.
#[derive(Clone, Copy)]
enum KVar {
    F(f64),
    I(i64),
}

impl KVar {
    /// `6000 * k` (an int stays an int)
    fn times_6000(self) -> f64 {
        match self {
            KVar::F(v) => 6000.0 * v,
            KVar::I(i) => (6000 * i) as f64,
        }
    }
}

/// A dict keyed by `K` in insertion order (an assignment to a present key keeps its place).
struct OrdMap<K, V> {
    items: Vec<(K, V)>,
    idx: HashMap<K, usize>,
}

impl<K: std::hash::Hash + Eq + Copy, V> OrdMap<K, V> {
    fn new() -> Self {
        OrdMap { items: vec![], idx: HashMap::new() }
    }
    fn get(&self, k: &K) -> Option<&V> {
        self.idx.get(k).map(|&i| &self.items[i].1)
    }
    fn insert(&mut self, k: K, v: V) {
        match self.idx.get(&k) {
            Some(&i) => self.items[i].1 = v,
            None => {
                self.idx.insert(k, self.items.len());
                self.items.push((k, v));
            }
        }
    }
}

// ------------------------------------------------------------------------------ helpers

/// `WaterGrid`: a boolean grid of `cell`-metre squares, row-major `[ny, nx]`.
struct WaterGrid {
    cell: f64,
    nx: usize,
    ny: usize,
    g: Vec<bool>,
}

impl WaterGrid {
    fn new(width: f64, height: f64, cell: f64) -> Result<Self> {
        let nx = py_int((width / cell).ceil(), "the water grid width")?;
        let ny = py_int((height / cell).ceil(), "the water grid height")?;
        if nx <= 0 || ny <= 0 {
            bail!("synthetic county: a {ny} x {nx} water grid is not supported");
        }
        let (nx, ny) = (nx as usize, ny as usize);
        Ok(WaterGrid { cell, nx, ny, g: vec![false; nx * ny] })
    }

    /// `cx[.., i]` = `(i + 0.5) * cell`
    #[inline]
    fn cx(&self, i: usize) -> f64 {
        (i as f64 + 0.5) * self.cell
    }

    #[inline]
    fn cy(&self, j: usize) -> f64 {
        (j as f64 + 0.5) * self.cell
    }

    fn disk(&mut self, x: f64, y: f64, r: f64, value: bool) {
        let c = self.cell;
        let tr = |v: f64| v as i64; // int() of a float: towards zero
        let i0 = tr((x - r) / c).max(0);
        let i1 = (tr((x + r) / c) + 1).min(self.nx as i64);
        let j0 = tr((y - r) / c).max(0);
        let j1 = (tr((y + r) / c) + 1).min(self.ny as i64);
        if i0 >= i1 || j0 >= j1 {
            return;
        }
        let rr = r * r;
        for j in j0 as usize..j1 as usize {
            let dy = self.cy(j) - y;
            let dy2 = dy * dy;
            for i in i0 as usize..i1 as usize {
                let dx = self.cx(i) - x;
                if dx * dx + dy2 <= rr {
                    self.g[j * self.nx + i] = value;
                }
            }
        }
    }

    fn polyline(&mut self, pts: &[(f64, f64)], halfw: f64, value: bool) {
        for w in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            let d = py_hypot(x1 - x0, y1 - y0);
            let n = ((d / (self.cell * 0.4)) as i64).max(1);
            for k in 0..=n {
                let t = k as f64 / n as f64;
                self.disk(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, halfw, value);
            }
        }
    }

    /// `at(x, y)` for one point
    #[inline]
    fn at(&self, x: f64, y: f64) -> bool {
        let ix = ((x / self.cell) as i64).clamp(0, self.nx as i64 - 1) as usize;
        let iy = ((y / self.cell) as i64).clamp(0, self.ny as i64 - 1) as usize;
        self.g[iy * self.nx + ix]
    }

    fn water_len(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
        let d = py_hypot(x1 - x0, y1 - y0);
        let n = ((d / 15.0) as i64).max(2) as usize;
        let t = linspace(0.0, 1.0, n);
        let wet = t.iter().filter(|&&t| self.at(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)).count();
        wet as f64 / n as f64 * d
    }
}

/// `Roads`: nodes, and undirected edges keyed (low, high) in first-insertion order.
struct Roads {
    x: Vec<f64>,
    y: Vec<f64>,
    edges: OrdMap<(usize, usize), i64>,
    forced_bridge: HashSet<(usize, usize)>,
}

impl Roads {
    fn node(&mut self, x: f64, y: f64) -> usize {
        self.x.push(x);
        self.y.push(y);
        self.x.len() - 1
    }

    fn edge(&mut self, a: usize, b: usize, cls: i64, force_bridge: bool) {
        if a == b {
            return;
        }
        let k = if a < b { (a, b) } else { (b, a) };
        match self.edges.get(&k) {
            Some(&old) if cls >= old => {}
            _ => self.edges.insert(k, cls),
        }
        if force_bridge {
            self.forced_bridge.insert(k);
        }
    }

    fn polyline(&mut self, pts: &[(f64, f64)], cls: i64, step: f64) -> Vec<usize> {
        let mut ids = vec![];
        for w in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            let d = py_hypot(x1 - x0, y1 - y0);
            let n = ((d / step).round_ties_even() as i64).max(1);
            for k in 0..n {
                let t = k as f64 / n as f64;
                ids.push(self.node(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t));
            }
        }
        let last = pts[pts.len() - 1];
        ids.push(self.node(last.0, last.1));
        for w in ids.windows(2) {
            self.edge(w[0], w[1], cls, false);
        }
        ids
    }
}

/// `wobble`: a gently curving polyline between two points (fixed endpoints).
fn wobble(p0: (f64, f64), p1: (f64, f64), rng: &mut Generator, amp: f64, n: usize) -> Result<Vec<(f64, f64)>> {
    let ((x0, y0), (x1, y1)) = (p0, p1);
    let mut d = py_hypot(x1 - x0, y1 - y0);
    if d == 0.0 {
        d = 1.0;
    }
    let (nx_, ny_) = (-(y1 - y0) / d, (x1 - x0) / d);
    let mut ph = [0.0; 2];
    rng.uniform_fill(0.0, TWO_PI, &mut ph)?;
    let f1 = rng.uniform(0.8, 1.6)?;
    let f2 = rng.uniform(2.0, 3.5)?;
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let off = amp * (PI * t).sin() * (0.7 * (f1 * PI * t + ph[0]).sin() + 0.3 * (f2 * PI * t + ph[1]).sin());
        pts.push((x0 + (x1 - x0) * t + nx_ * off, y0 + (y1 - y0) * t + ny_ * off));
    }
    Ok(pts)
}

fn ray_to_boundary(x: f64, y: f64, ang: f64, w: f64, h: f64) -> Result<(f64, f64)> {
    let margin = 1.0;
    let (dx, dy) = (ang.cos(), ang.sin());
    let mut ts = vec![];
    if dx > 1e-9 {
        ts.push((w - margin - x) / dx);
    }
    if dx < -1e-9 {
        ts.push((margin - x) / dx);
    }
    if dy > 1e-9 {
        ts.push((h - margin - y) / dy);
    }
    if dy < -1e-9 {
        ts.push((margin - y) / dy);
    }
    let mut best: Option<f64> = None;
    for t in ts.into_iter().filter(|&t| t > 0.0) {
        if best.is_none_or(|b| t < b) {
            best = Some(t);
        }
    }
    let Some(t) = best else { bail!("synthetic county: a road from ({x}, {y}) never reaches the boundary") };
    Ok((x + dx * t, y + dy * t))
}

// ------------------------------------------------------------------------------ config

fn cfg_num(cc: &Py, key: &str) -> Result<f64> {
    match cc.get(key) {
        Some(p @ (Py::Int(_) | Py::Float(_) | Py::Bool(_))) => Ok(p.as_f64().unwrap()),
        Some(p) => bail!("synthetic county: county.{key} is a {} (only numbers are supported)", p.type_name()),
        None => bail!("synthetic county: config has no county.{key}"),
    }
}

fn cfg_str(cc: &Py, key: &str) -> Result<String> {
    match cc.get(key) {
        Some(Py::Str(s)) => Ok(s.clone()),
        Some(p) => bail!("synthetic county: county.{key} is a {} (only str is supported)", p.type_name()),
        None => bail!("synthetic county: config has no county.{key}"),
    }
}

fn cfg_list<'a>(cc: &'a Py, key: &str) -> Result<&'a [Py]> {
    match cc.get(key) {
        Some(Py::List(v)) => Ok(v),
        Some(p) => bail!("synthetic county: county.{key} is a {} (only a list is supported)", p.type_name()),
        None => bail!("synthetic county: config has no county.{key}"),
    }
}

fn name_of(p: &Py, what: &str) -> Result<String> {
    match p {
        Py::Str(s) => Ok(s.clone()),
        _ => bail!("synthetic county: a {} in {what} (only str names are supported)", p.type_name()),
    }
}

/// `int(pop * share)` for an int or float share.
fn int_times(pop: i64, share: &Py, what: &str) -> Result<i64> {
    match share {
        Py::Int(_) | Py::Bool(_) => pop
            .checked_mul(share.as_i64().unwrap())
            .ok_or_else(|| Error::new(format!("synthetic county: {what} overflows"))),
        Py::Float(f) => py_int(pop as f64 * f, what),
        p => bail!("synthetic county: {what} is a {} (only numbers are supported)", p.type_name()),
    }
}

// ------------------------------------------------------------------------------ the county

struct Town {
    name: String,
    x: f64,
    y: f64,
    pop: i64,
    seat: bool,
    r: f64,
    hamlet: bool,
}

/// `town_radius(p, density)`
fn town_radius(p: i64, density: f64) -> f64 {
    (p as f64 / density / PI).sqrt() * 1000.0
}

/// One building row before the dtype casts (`B_COLUMNS` with their defaults).
#[derive(Clone)]
struct Row {
    typ: i64,
    x: f64,
    y: f64,
    cap: i64,
    floors: i64,
    hp: f64,
    hold: f64,
    town: i64,
    node: i64,
    food: f64,
    water: f64,
    meds: f64,
    chronic: f64,
    ammo: f64,
    guns: i64,
    fuel: f64,
    well: bool,
    stove: bool,
    hens: i64,
    crop: f64,
    combine: bool,
    generator: i64,
    gen_fuel: f64,
    fenced: bool,
    floodlight: bool,
    radio: i64,
    boats: i64,
    parent: i64,
    child: i64,
    island: bool,
    dogs: i64,
    lakeside: bool,
    core: bool,
}

impl Default for Row {
    fn default() -> Self {
        Row {
            typ: 0,
            x: 0.0,
            y: 0.0,
            cap: 0,
            floors: 1,
            hp: 0.0,
            hold: 0.0,
            town: -1,
            node: -1,
            food: 0.0,
            water: 0.0,
            meds: 0.0,
            chronic: 0.0,
            ammo: 0.0,
            guns: 0,
            fuel: 0.0,
            well: false,
            stove: false,
            hens: 0,
            crop: 0.0,
            combine: false,
            generator: 0,
            gen_fuel: 0.0,
            fenced: false,
            floodlight: false,
            radio: 0,
            boats: 0,
            parent: -1,
            child: -1,
            island: false,
            dogs: 0,
            lakeside: false,
            core: false,
        }
    }
}

type Lot = (f64, f64, f64);

/// The building phase: `add_b`, `take_lot`, `place` and what they share.
struct Bld<'a> {
    rng: &'a mut Generator,
    rows: Vec<Row>,
    names: Vec<(i64, String)>,
    pois: Vec<(String, i64)>,
    lots: Vec<Vec<Lot>>,
    towns: &'a [Town],
    node_tree: &'a KdTree,
}

impl Bld<'_> {
    fn add_b(&mut self, btype: i64, x: f64, y: f64, town: i64, kw: impl FnOnce(&mut Row)) -> usize {
        let (cap, floors, hp, hold) = BSPEC[btype as usize];
        let mut row = Row { typ: btype, x, y, cap, floors, hp, hold, town, ..Row::default() };
        row.node = self.node_tree.query([x, y], 1, f64::INFINITY)[0].1 as i64;
        kw(&mut row);
        self.rows.push(row);
        self.rows.len() - 1
    }

    fn name(&mut self, bid: usize, name: String) {
        // every building id is named at most once: a plain insertion
        self.names.push((bid as i64, name));
    }

    fn poi(&mut self, role: &str, bid: usize) {
        match self.pois.iter_mut().find(|(r, _)| r == role) {
            Some(slot) => slot.1 = bid as i64,
            None => self.pois.push((role.to_string(), bid as i64)),
        }
    }

    fn take_lot(&mut self, ti: usize, near_center: bool, max_d: Option<f64>, min_d: f64) -> Option<Lot> {
        let lots = &mut self.lots[ti];
        if lots.is_empty() {
            return None;
        }
        if near_center || max_d.is_some() {
            let mut best: Option<f64> = None;
            let mut bk: Option<usize> = None;
            for (k, &(_, _, d)) in lots.iter().enumerate() {
                if d < min_d {
                    continue;
                }
                if max_d.is_some_and(|m| d > m) {
                    continue;
                }
                if near_center {
                    if best.is_none_or(|b| d < b) {
                        best = Some(d);
                        bk = Some(k);
                    }
                } else {
                    bk = Some(k);
                    break;
                }
            }
            return bk.map(|k| lots.remove(k));
        }
        lots.pop()
    }

    #[allow(clippy::too_many_arguments)]
    fn place(
        &mut self,
        btype: i64,
        ti: usize,
        name: Option<String>,
        role: Option<&str>,
        core: bool,
        max_d: Option<f64>,
        min_d: f64,
        kw: impl FnOnce(&mut Row),
    ) -> Result<usize> {
        let mut lot = self.take_lot(ti, core, max_d, min_d);
        if lot.is_none() {
            lot = self.take_lot(ti, false, None, 0.0);
        }
        let lot = match lot {
            Some(l) => l,
            None => {
                let t = &self.towns[ti];
                let x = t.x + self.rng.uniform(-100.0, 100.0)?;
                let y = t.y + self.rng.uniform(-100.0, 100.0)?;
                (x, y, 0.0)
            }
        };
        let bid = self.add_b(btype, lot.0, lot.1, ti as i64, |r| {
            r.core = core;
            kw(r)
        });
        if let Some(n) = name.filter(|n| !n.is_empty()) {
            self.name(bid, n);
        }
        if let Some(role) = role.filter(|r| !r.is_empty()) {
            self.poi(role, bid);
        }
        Ok(bid)
    }

    /// `bizname(kind)`
    fn bizname(&mut self, kind: &str) -> Result<String> {
        let i = self.rng.integers(0, BUSINESS_WORDS.len() as i64)? as usize;
        Ok(format!("{} {kind}", BUSINESS_WORDS[i]))
    }

    /// `add_bunker(parent, food, timer)`
    fn add_bunker(&mut self, parent: usize, food: f64, timer: bool) -> Result<usize> {
        let (px, py, town) = (self.rows[parent].x, self.rows[parent].y, self.rows[parent].town);
        let gen_fuel = self.rng.uniform(180.0, 260.0)?;
        let ammo = self.rng.uniform(200.0, 1200.0)?;
        let bid = self.add_b(B_BUNKER, px, py, town, |r| {
            r.food = food;
            r.water = food;
            r.well = true;
            r.generator = if timer { 2 } else { 1 };
            r.gen_fuel = gen_fuel;
            r.parent = parent as i64;
            r.ammo = ammo;
            r.meds = 6.0;
            r.chronic = 200.0;
        });
        self.rows[parent].child = bid as i64;
        Ok(bid)
    }
}

fn int_col<T: TryFrom<i64>>(rows: &[Row], f: impl Fn(&Row) -> i64, what: &str) -> Result<Nd<T, 1>> {
    let data = rows
        .iter()
        .map(|r| T::try_from(f(r)).map_err(|_| Error::new(format!("synthetic county: b.{what} {} out of range", f(r)))))
        .collect::<Result<Vec<T>>>()?;
    Ok(Nd { shape: [data.len()], data })
}

fn f32_col(rows: &[Row], f: impl Fn(&Row) -> f64) -> Nd<f32, 1> {
    let data: Vec<f32> = rows.iter().map(|r| f(r) as f32).collect();
    Nd { shape: [data.len()], data }
}

fn bool_col(rows: &[Row], f: impl Fn(&Row) -> bool) -> Nd<bool, 1> {
    let data: Vec<bool> = rows.iter().map(f).collect();
    Nd { shape: [data.len()], data }
}

/// `generate(cfg, rng)` with rng = `default_rng([world_seed, 11])`.
// `!(a < b)` is the reference's `not a < b`, kept as written (it differs from `a >= b` for NaN)
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn generate(cfg: &Py, rng: &mut Generator) -> Result<World> {
    let cc = cfg.get("county").ok_or_else(|| Error::new("config has no county"))?;
    let w = cfg_num(cc, "width_km")? * 1000.0;
    let h = cfg_num(cc, "height_km")? * 1000.0;
    let (cell, cell_py) = match cfg.path("world.water_cell_m") {
        Some(Py::Int(i)) if *i > 0 => (*i as f64, WorldWaterCellUnion::V0(*i)),
        Some(Py::Float(f)) if *f > 0.0 => (*f, WorldWaterCellUnion::V1(*f)),
        Some(p) => bail!("synthetic county: world.water_cell_m {} is not supported (a positive number)", p.type_name()),
        None => bail!("config has no world.water_cell_m"),
    };
    if !(w > 0.0 && h > 0.0) {
        bail!("synthetic county: a {w} x {h} m county is not supported");
    }
    let mut water = WaterGrid::new(w, h, cell)?;
    let mut roads = Roads { x: vec![], y: vec![], edges: OrdMap::new(), forced_bridge: HashSet::new() };

    let seat_x = w * 0.47 + rng.uniform(-1500.0, 1500.0)?;
    let seat_y = h * 0.50 + rng.uniform(-1500.0, 1500.0)?;
    let pop = int_of(cc.get("population"), "county.population")?;
    let seat_name = cfg_str(cc, "seat")?;
    let county_name = cfg_str(cc, "name")?;

    // ---------------------------------------------------------------- towns
    let seat_share = cc.get("seat_share").ok_or_else(|| Error::new("config has no county.seat_share"))?;
    let p0 = int_times(pop, seat_share, "county.population * county.seat_share")?;
    let mut towns = vec![Town {
        name: seat_name.clone(),
        x: seat_x,
        y: seat_y,
        pop: p0,
        seat: true,
        r: town_radius(p0, 1050.0),
        hamlet: false,
    }];
    let lake_ang = radians(-40.0 + rng.uniform(-15.0, 15.0)?);
    let mut town_angles = vec![];
    for a in [95.0, 185.0, 265.0] {
        town_angles.push(radians(a + rng.uniform(-18.0, 18.0)?));
    }
    let mut k = KVar::F(w.min(h) / 52000.0);
    let kf = w.min(h) / 52000.0;
    let town_dists =
        [rng.uniform(13000.0, 17000.0)? * kf, rng.uniform(15000.0, 19000.0)? * kf, rng.uniform(10500.0, 14000.0)? * kf];
    let cc_towns = cfg_list(cc, "towns")?;
    let cc_shares = cfg_list(cc, "town_shares")?;
    for (((name, share), &ang), &dist) in cc_towns.iter().zip(cc_shares).zip(&town_angles).zip(&town_dists) {
        let tx = np_clip(seat_x + ang.cos() * dist, 4000.0 * kf, w - 4000.0 * kf);
        let ty = np_clip(seat_y + ang.sin() * dist, 4000.0 * kf, h - 4000.0 * kf);
        let p = int_times(pop, share, "county.population * a town share")?;
        let name = name_of(name, "county.towns")?;
        towns.push(Town { name, x: tx, y: ty, pop: p, seat: false, r: town_radius(p, 1500.0), hamlet: false });
    }

    // ---------------------------------------------------------------- water
    let mut river_pts = vec![];
    let mut ph = [0.0; 3];
    rng.uniform_fill(0.0, TWO_PI, &mut ph)?;
    for x in linspace(0.0, w, 220) {
        let y = seat_y
            + 1250.0
            + 1500.0 * (x / 7500.0 + ph[0]).sin() * 1.0f64.min((x - seat_x).abs() / 6000.0)
            + 300.0 * (x / 1900.0 + ph[1]).sin()
            + 150.0 * (x / 700.0 + ph[2]).sin();
        river_pts.push((x, y));
    }
    water.polyline(&river_pts, 32.0, true);

    // reservoir with an island
    let lake_cx = seat_x + lake_ang.cos() * rng.uniform(11500.0, 13500.0)? * kf;
    let lake_cy = seat_y + lake_ang.sin() * rng.uniform(11500.0, 13500.0)? * kf;
    let lake_cx = np_clip(lake_cx, 7000.0 * kf, w - 7000.0 * kf);
    let lake_cy = np_clip(lake_cy, 6000.0 * kf, h - 6000.0 * kf);
    let a = rng.uniform(4500.0, 5500.0)? * py_max(kf, 0.6);
    let bax = rng.uniform(1900.0, 2400.0)? * py_max(kf, 0.75);
    let rot = rng.uniform(0.0, PI)?;
    let (cr, sr) = (rot.cos(), rot.sin());
    let mut lph = [0.0; 3];
    rng.uniform_fill(0.0, TWO_PI, &mut lph)?;
    let (nx, ny) = (water.nx, water.ny);
    let mut lake_mask = vec![false; nx * ny];
    for j in 0..ny {
        let dyc = water.cy(j) - lake_cy;
        for i in 0..nx {
            let dxc = water.cx(i) - lake_cx;
            let u = dxc * cr + dyc * sr;
            let v = -dxc * sr + dyc * cr;
            let (ua, vb) = (u / a, v / bax);
            let th = vb.atan2(ua);
            let bound = 1.0
                + 0.16 * (3.0 * th + lph[0]).sin()
                + 0.08 * (5.0 * th + lph[1]).sin()
                + 0.05 * (9.0 * th + lph[2]).sin();
            lake_mask[j * nx + i] = (ua * ua + vb * vb).sqrt() < bound;
        }
    }
    let mut deep = WaterGrid::new(w, h, cell)?;
    for (c, &m) in lake_mask.iter().enumerate() {
        water.g[c] |= m;
        deep.g[c] |= m;
    }
    // island: a water cell about 700 m from any shore
    let dist_to_land: Vec<f64> = edt(&lake_mask, ny, nx)?.into_iter().map(|d| d * cell).collect();
    let mut cand: Vec<usize> = (0..nx * ny).filter(|&c| dist_to_land[c] > 620.0 && dist_to_land[c] < 780.0).collect();
    if cand.is_empty() {
        let mx = dist_to_land.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        cand = (0..nx * ny).filter(|&c| dist_to_land[c] == mx).collect();
    }
    let c = cand[rng.integers(0, cand.len() as i64)? as usize];
    let (iy, ix) = (c / nx, c % nx);
    let (island_x, island_y) = (water.cx(ix), water.cy(iy));
    let island_r = 190.0;
    water.disk(island_x, island_y, island_r, false);
    deep.disk(island_x, island_y, island_r, false);

    // stock ponds
    let n_ponds = py_int(80.0 * w * h / 2_704_000_000.0, "the pond count")?;
    for _ in 0..n_ponds {
        let px = rng.uniform(2000.0, w - 2000.0)?;
        let py = rng.uniform(2000.0, h - 2000.0)?;
        let near = towns.iter().map(|t| py_hypot(px - t.x, py - t.y) - t.r).fold(f64::INFINITY, py_min);
        if near < 800.0 {
            continue;
        }
        let pr = rng.uniform(25.0, 60.0)?;
        water.disk(px, py, pr, true);
        deep.disk(px, py, pr, true);
    }

    // ---------------------------------------------------------------- interstate & highways
    let inter_x = seat_x + towns[0].r * 0.55;
    let ctrl = [
        (inter_x + rng.uniform(-3000.0, 3000.0)?, 1.0),
        (inter_x + rng.uniform(-1200.0, 1200.0)?, h * 0.25),
        (inter_x, seat_y),
        (inter_x + rng.uniform(-1200.0, 1200.0)?, h * 0.75),
        (inter_x + rng.uniform(-3000.0, 3000.0)?, h - 1.0),
    ];
    let mut inter_pts: Vec<(f64, f64)> = vec![];
    for p in ctrl.windows(2) {
        let seg = wobble(p[0], p[1], rng, 500.0, 8)?;
        let skip = usize::from(!inter_pts.is_empty());
        inter_pts.extend_from_slice(&seg[skip..]);
    }
    let inter_nodes = roads.polyline(&inter_pts, R_INTERSTATE, 900.0);
    let iname = cfg_str(cc, "interstate_name")?;
    let mut exits: Vec<(i64, String, Option<bool>)> = vec![
        (inter_nodes[0] as i64, format!("{iname} south"), None),
        (inter_nodes[inter_nodes.len() - 1] as i64, format!("{iname} north"), None),
    ];
    let mut hw_nodes_all: Vec<usize> = inter_nodes.clone();
    let hw_names = ["State Highway 22", "State Highway 31", "FM 709", "US 287"];
    for (ki, t) in towns[1..].iter().enumerate() {
        k = KVar::I(ki as i64);
        let ang = (t.y - seat_y).atan2(t.x - seat_x);
        let end = ray_to_boundary(t.x, t.y, ang, w, h)?;
        let mut pts = wobble((seat_x, seat_y), (t.x, t.y), rng, 900.0, 10)?;
        pts.extend_from_slice(&wobble((t.x, t.y), end, rng, 700.0, 8)?[1..]);
        let ids = roads.polyline(&pts, R_HIGHWAY, 1000.0);
        hw_nodes_all.extend_from_slice(&ids);
        exits.push((ids[ids.len() - 1] as i64, format!("{} out", hw_names[ki]), None));
    }
    for e in exits.iter_mut().skip(2) {
        let (xn, yn) = (roads.x[e.0 as usize], roads.y[e.0 as usize]);
        let d = if xn < 50.0 {
            "west"
        } else if xn > w - 50.0 {
            "east"
        } else if yn < 50.0 {
            "south"
        } else {
            "north"
        };
        let head = e.1.rsplit_once(' ').map_or(e.1.as_str(), |(a, _)| a).to_string();
        e.1 = format!("{head} {d}");
    }
    let east_end = ray_to_boundary(seat_x, seat_y, radians(rng.uniform(10.0, 25.0)?), w, h)?;
    let ids = roads.polyline(&wobble((seat_x, seat_y), east_end, rng, 900.0, 12)?, R_HIGHWAY, 1000.0);
    hw_nodes_all.extend_from_slice(&ids);
    exits.push((ids[ids.len() - 1] as i64, format!("{} east", hw_names[3]), None));

    // ---------------------------------------------------------------- towns: street grids
    let mut town_nodes: Vec<Vec<usize>> = vec![];
    for t in &towns {
        let spacing = if t.seat { 150.0 } else { 175.0 };
        let big_r = t.r;
        let n = py_int(big_r / spacing, "a town grid")? + 2;
        let tang = rng.uniform(-0.15, 0.15)?;
        let (ca, sa) = (tang.cos(), tang.sin());
        let mut grid: OrdMap<(i64, i64), usize> = OrdMap::new();
        let mut tph = [0.0; 4];
        rng.uniform_fill(0.0, TWO_PI, &mut tph)?;
        let core = big_r * 0.38;
        for i in -n..=n {
            for j in -n..=n {
                let (mut gx, mut gy) = (i as f64 * spacing, j as f64 * spacing);
                let r0 = py_hypot(gx, gy);
                let th_ = gy.atan2(gx);
                let rr = big_r * (1.0 + 0.14 * (3.0 * th_ + tph[0]).sin() + 0.07 * (5.0 * th_ + tph[1]).sin());
                if r0 > rr {
                    continue;
                }
                let f = py_min(1.0, py_max(0.0, (r0 - core) / py_max(1.0, big_r - core)));
                if f > 0.0 && i != 0 && j != 0 {
                    if rng.random() < 0.06 * f {
                        continue; // a missing block corner
                    }
                    let amp = 0.95 * spacing * f;
                    gx += amp * (gy / (3.2 * spacing) + tph[2]).sin() + rng.uniform(-0.12, 0.12)? * spacing * f;
                    gy += amp * (gx / (3.2 * spacing) + tph[3]).sin() + rng.uniform(-0.12, 0.12)? * spacing * f;
                }
                let x = t.x + gx * ca - gy * sa;
                let y = t.y + gx * sa + gy * ca;
                if !(0.0 < x && x < w && 0.0 < y && y < h) || water.at(x, y) {
                    continue;
                }
                grid.insert((i, j), roads.node(x, y));
            }
        }
        for &((i, j), a_) in &grid.items {
            for (di, dj) in [(1, 0), (0, 1)] {
                let Some(&b_) = grid.get(&(i + di, j + dj)) else { continue };
                let main = (j == 0 && dj == 0) || (i == 0 && di == 0);
                let outer = py_hypot(i as f64 * spacing, j as f64 * spacing) > core;
                if main || rng.random() < (if outer { 0.84 } else { 0.95 }) {
                    roads.edge(a_, b_, R_STREET, i == 0 && di == 0);
                }
            }
        }
        town_nodes.push(grid.items.iter().map(|&(_, v)| v).collect());
    }
    // connect highways / interstate passing through or near town
    let all_hw = hw_nodes_all;
    let hwx: Vec<f64> = all_hw.iter().map(|&n| roads.x[n]).collect();
    let hwy: Vec<f64> = all_hw.iter().map(|&n| roads.y[n]).collect();
    for (ti, t) in towns.iter().enumerate() {
        let nodes = town_nodes[ti].clone();
        if nodes.is_empty() {
            continue;
        }
        let tree = KdTree::new(nodes.iter().map(|&n| [roads.x[n], roads.y[n]]).collect());
        let lim = t.r * 1.15 + 300.0;
        for (q, &hn) in all_hw.iter().enumerate() {
            if !((hwx[q] - t.x).hypot(hwy[q] - t.y) < lim) {
                continue;
            }
            let (d, kk) = tree.query([roads.x[hn], roads.y[hn]], 1, f64::INFINITY)[0];
            k = KVar::I(kk as i64);
            if d < 400.0 {
                roads.edge(hn, nodes[kk], R_STREET, false);
            }
        }
    }

    // ---------------------------------------------------------------- county road grid
    let spacing = 3300.0;
    let gnx = py_int(w / spacing, "the county grid")? + 1;
    let gny = py_int(h / spacing, "the county grid")? + 1;
    let mut cgrid: Vec<((i64, i64), (f64, f64))> = vec![];
    for i in 0..=gnx {
        for j in 0..=gny {
            let x = py_min(w - 1.0, py_max(1.0, i as f64 * spacing + rng.uniform(-700.0, 700.0)?));
            let y = py_min(h - 1.0, py_max(1.0, j as f64 * spacing + rng.uniform(-700.0, 700.0)?));
            if water.at(x, y) {
                continue;
            }
            if towns.iter().any(|t| py_hypot(x - t.x, y - t.y) < t.r + 250.0) {
                continue;
            }
            cgrid.push(((i, j), (x, y)));
        }
    }
    let mut gid: OrdMap<(i64, i64), usize> = OrdMap::new();
    for &(key, (x, y)) in &cgrid {
        let id = roads.node(x, y);
        gid.insert(key, id);
    }
    let mut rural_edges: Vec<(usize, usize)> = vec![];
    for &((i, j), a_) in &gid.items {
        for (di, dj) in [(1, 0), (0, 1)] {
            let Some(&b_) = gid.get(&(i + di, j + dj)) else { continue };
            if rng.random() > 0.86 {
                continue;
            }
            let (ax, ay, bx, by) = (roads.x[a_], roads.y[a_], roads.x[b_], roads.y[b_]);
            if water.water_len(ax, ay, bx, by) > 160.0 {
                continue;
            }
            let pts = wobble((ax, ay), (bx, by), rng, 250.0, 4)?;
            let n_seg = py_int(py_hypot(bx - ax, by - ay) / 1100.0, "a county road")?.max(1);
            let mut prev = a_;
            let mut mids = vec![];
            let last = pts.len() - 1;
            for s in 1..n_seg {
                let t_ = s as f64 / n_seg as f64;
                let kv = t_ * last as f64;
                k = KVar::F(kv);
                let k0 = kv as usize;
                let f = kv - k0 as f64;
                let k1 = (k0 + 1).min(last);
                let x = pts[k0].0 + (pts[k1].0 - pts[k0].0) * f;
                let y = pts[k0].1 + (pts[k1].1 - pts[k0].1) * f;
                mids.push(roads.node(x, y));
            }
            mids.push(b_);
            for m in mids {
                roads.edge(prev, m, R_COUNTY, false);
                rural_edges.push((prev, m));
                prev = m;
            }
        }
    }
    // link county grid to highways and towns
    let (rx_all, ry_all) = (roads.x.clone(), roads.y.clone());
    let mut county_nodes: Vec<usize> =
        rural_edges.iter().flat_map(|&(a, b)| [a, b]).chain(gid.items.iter().map(|e| e.1)).collect();
    county_nodes.sort_unstable();
    county_nodes.dedup();
    let hw_tree = KdTree::new(all_hw.iter().map(|&n| [rx_all[n], ry_all[n]]).collect());
    for &cn in &county_nodes {
        let (d, kk) = hw_tree.query([rx_all[cn], ry_all[cn]], 1, f64::INFINITY)[0];
        k = KVar::I(kk as i64);
        if d < 1300.0 && !(water.water_len(rx_all[cn], ry_all[cn], hwx[kk], hwy[kk]) > 100.0) {
            roads.edge(cn, all_hw[kk], R_COUNTY, false);
        }
    }
    for (ti, t) in towns.iter().enumerate() {
        let nodes = &town_nodes[ti];
        if nodes.is_empty() {
            continue;
        }
        let tree = KdTree::new(nodes.iter().map(|&n| [rx_all[n], ry_all[n]]).collect());
        for &cn in &county_nodes {
            let dc = py_hypot(rx_all[cn] - t.x, ry_all[cn] - t.y);
            if dc < t.r + 3000.0 {
                let (d, kk) = tree.query([rx_all[cn], ry_all[cn]], 1, f64::INFINITY)[0];
                k = KVar::I(kk as i64);
                let nk = nodes[kk];
                if d < 3200.0 && water.water_len(rx_all[cn], ry_all[cn], rx_all[nk], ry_all[nk]) < 100.0 {
                    roads.edge(cn, nk, R_COUNTY, false);
                }
            }
        }
    }

    // ---------------------------------------------------------------- hamlets (crossroads villages)
    let cc_hamlets = cfg_list(cc, "hamlets")?;
    let mut hamlets: Vec<(Town, usize)> = vec![];
    let k6000 = k.times_6000();
    for name in cc_hamlets {
        for _ in 0..200 {
            if county_nodes.is_empty() {
                bail!("synthetic county: no county road to put a hamlet on (the reference fails here too)");
            }
            let cn = county_nodes[rng.integers(0, county_nodes.len() as i64)? as usize];
            let (x, y) = (rx_all[cn], ry_all[cn]);
            let clear =
                towns.iter().chain(hamlets.iter().map(|h| &h.0)).all(|t| py_hypot(x - t.x, y - t.y) > t.r + k6000);
            if clear && 3000.0 < x && x < w - 3000.0 && 3000.0 < y && y < h - 3000.0 {
                let p = hamlet_pop(pop, cc, cc_hamlets.len())?;
                let name = name_of(name, "county.hamlets")?;
                hamlets.push((Town { name, x, y, pop: p, seat: false, r: town_radius(p, 900.0), hamlet: true }, cn));
                break;
            }
        }
    }
    for (hm, hub) in hamlets {
        let sp = 170.0;
        let n = py_int(hm.r / sp, "a hamlet grid")? + 1;
        let mut grid: OrdMap<(i64, i64), usize> = OrdMap::new();
        for i in -n..=n {
            for j in -n..=n {
                let (x, y) = (hm.x + i as f64 * sp, hm.y + j as f64 * sp);
                if py_hypot(i as f64 * sp, j as f64 * sp) > hm.r || water.at(x, y) {
                    continue;
                }
                let id = if (i, j) == (0, 0) { hub } else { roads.node(x, y) };
                grid.insert((i, j), id);
            }
        }
        for &((i, j), a_) in &grid.items {
            for (di, dj) in [(1, 0), (0, 1)] {
                if let Some(&b_) = grid.get(&(i + di, j + dj)) {
                    roads.edge(a_, b_, R_STREET, false);
                }
            }
        }
        town_nodes.push(grid.items.iter().map(|&(_, v)| v).collect());
        towns.push(hm);
    }

    // ---------------------------------------------------------------- finalize road graph
    let (rx_all, ry_all) = (roads.x.clone(), roads.y.clone());
    let mut keep_edges: Vec<((usize, usize), i64)> = vec![];
    let mut bridges: HashSet<(usize, usize)> = HashSet::new();
    let mut bridge_list: Vec<(usize, usize)> = vec![];
    for &((a_, b_), cls) in &roads.edges.items {
        let (ax, ay, bx, by) = (rx_all[a_], ry_all[a_], rx_all[b_], ry_all[b_]);
        let wl = water.water_len(ax, ay, bx, by);
        if wl <= 0.0 {
            keep_edges.push(((a_, b_), cls));
            continue;
        }
        let lakeish = wl > 170.0;
        let keep = if cls <= R_HIGHWAY {
            true
        } else if cls == R_STREET {
            roads.forced_bridge.contains(&(a_, b_)) || (!lakeish && rng.random() < 0.1)
        } else {
            !lakeish && rng.random() < 0.55
        };
        if keep {
            keep_edges.push(((a_, b_), cls));
            bridges.insert((a_, b_));
            bridge_list.push((a_, b_));
        }
    }
    // clearing cells is order-independent: the set's iteration order does not matter
    for &(a_, b_) in &bridge_list {
        let seg = [(rx_all[a_], ry_all[a_]), (rx_all[b_], ry_all[b_])];
        water.polyline(&seg, 12.0, false);
        deep.polyline(&seg, 12.0, false);
    }

    // drop nodes in water / unused, connect components
    let mut used: Vec<usize> = keep_edges.iter().flat_map(|&((a, b), _)| [a, b]).collect();
    used.sort_unstable();
    used.dedup();
    let mut remap: HashMap<usize, usize> = HashMap::with_capacity(used.len());
    for (new, &old) in used.iter().enumerate() {
        remap.insert(old, new);
    }
    let nxs: Vec<f64> = used.iter().map(|&n| rx_all[n]).collect();
    let nys: Vec<f64> = used.iter().map(|&n| ry_all[n]).collect();
    let mut e_list: Vec<(usize, usize, i64, bool)> =
        keep_edges.iter().map(|&((a, b), cls)| (remap[&a], remap[&b], cls, bridges.contains(&(a, b)))).collect();
    let n_nodes = used.len();
    for _ in 0..50 {
        if e_list.is_empty() {
            break;
        }
        let pairs: Vec<(usize, usize)> = e_list.iter().map(|e| (e.0, e.1)).collect();
        let (ncomp, lab) = connected_components(n_nodes, &pairs);
        if ncomp == 1 {
            break;
        }
        let mut count = vec![0usize; ncomp];
        for &l in &lab {
            count[l as usize] += 1;
        }
        let mut big = 0;
        for c in 1..ncomp {
            if count[c] > count[big] {
                big = c;
            }
        }
        let main_idx: Vec<usize> = (0..n_nodes).filter(|&i| lab[i] as usize == big).collect();
        let tree = KdTree::new(main_idx.iter().map(|&i| [nxs[i], nys[i]]).collect());
        for c in 0..ncomp {
            if c == big {
                continue;
            }
            let idx: Vec<usize> = (0..n_nodes).filter(|&i| lab[i] as usize == c).collect();
            let mut best: Option<(f64, usize, usize)> = None;
            for &i in &idx {
                let (d, kk) = tree.query([nxs[i], nys[i]], 1, f64::INFINITY)[0];
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, i, kk));
                }
            }
            let (_, a_, kk) = best.unwrap();
            let b_ = main_idx[kk];
            let br = water.water_len(nxs[a_], nys[a_], nxs[b_], nys[b_]) > 0.0;
            e_list.push((a_, b_, R_TRACK, br));
            if br {
                let seg = [(nxs[a_], nys[a_]), (nxs[b_], nys[b_])];
                water.polyline(&seg, 12.0, false);
                deep.polyline(&seg, 12.0, false);
            }
        }
    }
    let m = e_list.len() * 2;
    let (mut e_u, mut e_v, mut e_cls, mut e_br) =
        (Vec::with_capacity(m), Vec::with_capacity(m), Vec::with_capacity(m), Vec::with_capacity(m));
    for &(a_, b_, cls, br) in &e_list {
        e_u.extend([a_, b_]);
        e_v.extend([b_, a_]);
        e_cls.extend([cls, cls]);
        e_br.extend([br, br]);
    }
    let e_len: Vec<f32> =
        e_u.iter().zip(&e_v).map(|(&u, &v)| ((nxs[u] - nxs[v]).hypot(nys[u] - nys[v]) * 1.04 + 1.0) as f32).collect();
    let e_speed: Vec<f32> = e_cls.iter().map(|&c| SPEED[c as usize] as f32).collect();
    let e_lanes: Vec<i8> = e_cls.iter().map(|&c| LANES[c as usize] as i8).collect();
    let mut exits: Vec<(i64, String, Option<bool>)> = exits
        .into_iter()
        .map(|(n, name, minor)| (remap.get(&(n as usize)).map_or(-1, |&v| v as i64), name, minor))
        .filter(|e| e.0 >= 0)
        .collect();
    // every county road that reaches the boundary is a minor exit too
    let mut has_edge = vec![false; n_nodes];
    for &u in &e_u {
        has_edge[u] = true;
    }
    for nid in 0..n_nodes {
        if has_edge[nid]
            && (nxs[nid] < 400.0 || nxs[nid] > w - 400.0 || nys[nid] < 400.0 || nys[nid] > h - 400.0)
            && exits.iter().all(|e| nid as i64 != e.0)
        {
            exits.push((nid as i64, "county road".to_string(), Some(true)));
        }
    }
    let town_nodes: Vec<Vec<usize>> =
        town_nodes.iter().map(|tn| tn.iter().filter_map(|n| remap.get(n).copied()).collect()).collect();
    let node_tree = KdTree::new(nxs.iter().zip(&nys).map(|(&x, &y)| [x, y]).collect());

    // ---------------------------------------------------------------- buildings
    // lots along town streets
    let mut eset: OrdMap<(usize, usize), i64> = OrdMap::new();
    for q in 0..e_u.len() {
        if e_u[q] < e_v[q] {
            eset.insert((e_u[q], e_v[q]), e_cls[q]);
        }
    }
    let mut lots_by_town: Vec<Vec<Lot>> = vec![];
    for (ti, t) in towns.iter().enumerate() {
        let tn: HashSet<usize> = town_nodes[ti].iter().copied().collect();
        let mut lots = vec![];
        for &((a_, b_), cls) in &eset.items {
            if cls != R_STREET || !tn.contains(&a_) || !tn.contains(&b_) {
                continue;
            }
            let (ax, ay, bx, by) = (nxs[a_], nys[a_], nxs[b_], nys[b_]);
            let l = py_hypot(bx - ax, by - ay);
            if l < 40.0 {
                continue;
            }
            let (ux, uy) = ((bx - ax) / l, (by - ay) / l);
            let mut s = 16.0;
            while s < l - 16.0 {
                for side in [-1.0, 1.0] {
                    let x = ax + ux * s - uy * 20.0 * side;
                    let y = ay + uy * s + ux * 20.0 * side;
                    if !water.at(x, y) {
                        lots.push((x, y, py_hypot(x - t.x, y - t.y)));
                    }
                }
                s += 30.0;
            }
        }
        let order = rng.permutation(lots.len());
        lots_by_town.push(order.iter().map(|&o| lots[o as usize]).collect());
    }

    let seat_r = towns[0].r;
    let mut b = Bld {
        rng,
        rows: vec![],
        names: vec![],
        pois: vec![],
        lots: lots_by_town,
        towns: &towns,
        node_tree: &node_tree,
    };
    let scale = pop as f64 / 57200.0;
    let n_of = |f: f64| py_int(f * scale, "a building count");
    let s_ = &seat_name;
    // --- seat core: Main Street
    b.place(B_SHERIFF, 0, Some(format!("{county_name} Sheriff's Office")), Some("sheriff"), true, None, 0.0, |r| {
        r.ammo = 9000.0;
        r.guns = 40;
        r.generator = 1;
        r.gen_fuel = 48.0;
        r.radio = 2;
        r.food = 400.0;
        r.water = 300.0;
    })?;
    let owner = LAST[b.rng.integers(0, LAST.len() as i64)? as usize];
    let gs = b.place(B_GUNSHOP, 0, Some(format!("{owner}'s Guns & Ammo")), Some("gunshop"), true, None, 0.0, |r| {
        r.ammo = 6000.0;
        r.guns = 60;
        r.food = 20.0;
    })?;
    b.place(B_PHARMACY, 0, Some("Main Street Pharmacy".into()), Some("main_pharmacy"), true, None, 0.0, |r| {
        r.meds = 320.0;
        r.chronic = 18000.0;
        r.food = 150.0;
        r.water = 200.0;
    })?;
    let mut letters = [0usize; 3];
    b.rng.choice_fill(10, &mut letters)?;
    let letters: String = letters.iter().map(|&i| b"BCDHKLMRTW"[i] as char).collect();
    let f1 = b.rng.integers(88, 108)?;
    let f2 = b.rng.integers(1, 9)?;
    b.place(B_RADIO, 0, Some(format!("K{letters} {f1}.{f2} FM")), Some("radio_station"), true, None, 0.0, |r| {
        r.radio = 2;
        r.generator = 1;
        r.gen_fuel = 96.0;
        r.food = 30.0;
    })?;
    for _ in 0..n_of(14.0)? {
        let food = b.rng.uniform(50.0, 400.0)?;
        let wat = b.rng.uniform(20.0, 200.0)?;
        b.place(B_STORE, 0, None, None, true, None, 0.0, |r| {
            r.food = food;
            r.water = wat;
        })?;
    }
    for _ in 0..n_of(10.0)? {
        let food = b.rng.uniform(300.0, 900.0)?;
        b.place(B_RESTAURANT, 0, None, None, true, None, 0.0, |r| {
            r.food = food;
            r.water = 100.0;
        })?;
    }
    for _ in 0..n_of(12.0)? {
        b.place(B_OFFICE, 0, None, None, true, None, 0.0, |r| r.food = 20.0)?;
    }
    // --- seat: institutions
    b.place(
        B_HOSPITAL,
        0,
        Some(format!("{s_} Regional Medical Center")),
        Some("hospital"),
        false,
        Some(seat_r * 0.55),
        500.0,
        |r| {
            r.meds = 900.0;
            r.chronic = 12000.0;
            r.food = 3500.0;
            r.water = 2500.0;
            r.generator = 1;
            r.gen_fuel = 72.0;
            r.radio = 1;
        },
    )?;
    let nm = format!("{} Care Home", b.bizname("Gardens")?);
    b.place(B_NURSING, 0, Some(nm), Some("nursing_home"), false, Some(seat_r * 0.8), 0.0, |r| {
        r.chronic = 4000.0;
        r.food = 1500.0;
        r.water = 800.0;
        r.meds = 40.0;
    })?;
    b.place(B_PHARMACY, 0, Some(format!("{s_} Discount Drug")), None, false, Some(seat_r * 0.8), 0.0, |r| {
        r.meds = 200.0;
        r.chronic = 12000.0;
        r.food = 200.0;
        r.water = 300.0;
    })?;
    b.place(
        B_FIRE,
        0,
        Some(format!("{s_} Fire Station 1")),
        Some("fire_station"),
        false,
        Some(seat_r * 0.6),
        0.0,
        |r| {
            r.food = 100.0;
            r.generator = 1;
            r.gen_fuel = 48.0;
            r.radio = 1;
        },
    )?;
    for _ in 0..n_of(3.0)?.max(2) {
        let nm = b.bizname("Market")?;
        let food = b.rng.uniform(5000.0, 11000.0)?;
        let wat = b.rng.uniform(1500.0, 4000.0)?;
        b.place(B_GROCERY, 0, Some(nm), None, false, Some(seat_r * 0.9), 0.0, |r| {
            r.food = food;
            r.water = wat;
            r.chronic = 500.0;
        })?;
    }
    for kk in 0..n_of(4.0)?.max(2) {
        let nm = format!("{s_} {} School", ["High", "Middle", "Elementary", "Primary"][(kk % 4) as usize]);
        let food = b.rng.uniform(600.0, 1500.0)?;
        b.place(B_SCHOOL, 0, Some(nm), None, false, None, 0.0, |r| {
            r.food = food;
            r.water = 300.0;
        })?;
    }
    const CHURCHES: [&str; 9] = [
        "First Baptist",
        "First Methodist",
        "St. Mary",
        "Church of Christ",
        "Grace",
        "Calvary",
        "Iglesia Bautista",
        "Faith Lutheran",
        "Assembly of God",
    ];
    for kk in 0..n_of(9.0)? {
        let nm = format!("{} Church", CHURCHES[(kk % 9) as usize]);
        let food = b.rng.uniform(20.0, 150.0)?;
        b.place(B_CHURCH, 0, Some(nm), None, false, None, 0.0, |r| r.food = food)?;
    }
    for _ in 0..n_of(5.0)? {
        let fuel = b.rng.uniform(20000.0, 45000.0)?;
        let food = b.rng.uniform(200.0, 500.0)?;
        let wat = b.rng.uniform(200.0, 600.0)?;
        b.place(B_GAS, 0, None, None, false, None, 300.0, |r| {
            r.fuel = fuel;
            r.food = food;
            r.water = wat;
        })?;
    }
    for _ in 0..n_of(30.0)? {
        let food = b.rng.uniform(20.0, 600.0)?;
        let wat = b.rng.uniform(10.0, 300.0)?;
        b.place(B_STORE, 0, None, None, false, None, 500.0, |r| {
            r.food = food;
            r.water = wat;
        })?;
    }
    for _ in 0..n_of(18.0)? {
        let food = b.rng.uniform(300.0, 900.0)?;
        b.place(B_RESTAURANT, 0, None, None, false, None, 500.0, |r| {
            r.food = food;
            r.water = 100.0;
        })?;
    }
    for _ in 0..n_of(22.0)? {
        b.place(B_OFFICE, 0, None, None, false, None, 400.0, |r| r.food = 20.0)?;
    }
    for kind in ["Plastics", "Glass Works"] {
        let nm = b.bizname(kind)?;
        b.place(B_FACTORY, 0, Some(nm), None, false, None, seat_r * 0.7, |r| r.food = 100.0)?;
    }
    for _ in 0..n_of(3.0)? {
        let nm = b.bizname("Family Clinic")?;
        b.place(B_CLINIC, 0, Some(nm), None, false, None, 0.0, |r| {
            r.meds = 80.0;
            r.chronic = 2500.0;
            r.food = 40.0;
        })?;
    }

    // depot: wholesale food warehouse beside the interstate north of town
    let ixy: Vec<(f64, f64)> = inter_nodes.iter().filter_map(|n| remap.get(n)).map(|&i| (nxs[i], nys[i])).collect();
    if ixy.is_empty() {
        bail!("synthetic county: no interstate node survived (the reference fails here too)");
    }
    let target_y = seat_y + seat_r + 2500.0;
    let kd = argmin(ixy.iter().map(|&(_, y)| (y - target_y).abs() + if y < seat_y { 1e6 } else { 0.0 }));
    let dx_side = 260.0;
    let (mut dep_x, dep_y) = (ixy[kd].0 + dx_side, ixy[kd].1);
    if water.at(dep_x, dep_y) {
        dep_x = ixy[kd].0 - dx_side;
    }
    let food = b.rng.uniform(52000.0, 65000.0)?;
    let wat = b.rng.uniform(8000.0, 14000.0)?;
    let dep = b.add_b(B_DEPOT, dep_x, dep_y, -1, |r| {
        r.food = food;
        r.water = wat;
        r.fenced = true;
        r.floodlight = true;
        r.generator = 1;
        r.gen_fuel = 420.0;
        r.fuel = 6000.0;
        r.radio = 1;
        r.chronic = 300.0;
        r.meds = 30.0;
    });
    let nm = format!("{} distribution depot", b.bizname("Wholesale Foods")?);
    b.name(dep, nm);
    b.poi("depot", dep);
    // motels by the interstate
    let jm = argmin(ixy.iter().map(|&(_, y)| (y - seat_y).abs()));
    for km in 0..2usize {
        let j = (km + jm).min(ixy.len() - 1);
        b.add_b(B_MOTEL, ixy[j].0 - 180.0, ixy[j].1 + 120.0 * km as f64, 0, |r| r.food = 60.0);
    }

    // small towns and hamlets
    for (ti, t) in towns.iter().enumerate().skip(1) {
        let nm = &t.name;
        if !t.hamlet {
            let food = b.rng.uniform(1500.0, 3500.0)?;
            let wat = b.rng.uniform(400.0, 1200.0)?;
            b.place(B_GROCERY, ti, Some(format!("{nm} Grocery")), None, true, None, 0.0, |r| {
                r.food = food;
                r.water = wat;
            })?;
            let meds = b.rng.uniform(40.0, 120.0)?;
            let chronic = b.rng.uniform(2000.0, 6000.0)?;
            b.place(B_PHARMACY, ti, Some(format!("{nm} Pharmacy")), None, true, None, 0.0, |r| {
                r.meds = meds;
                r.chronic = chronic;
                r.food = 50.0;
            })?;
            b.place(B_CLINIC, ti, Some(format!("{nm} Clinic")), None, true, None, 0.0, |r| {
                r.meds = 40.0;
                r.chronic = 1500.0;
            })?;
            let food = b.rng.uniform(300.0, 700.0)?;
            b.place(B_SCHOOL, ti, Some(format!("{nm} School")), None, false, None, 0.0, |r| {
                r.food = food;
                r.water = 150.0;
            })?;
            b.place(B_FIRE, ti, Some(format!("{nm} Volunteer Fire Dept")), None, true, None, 0.0, |r| {
                r.radio = 1;
                r.food = 40.0;
            })?;
            for kind in ["Baptist", "Methodist"] {
                let food = b.rng.uniform(10.0, 80.0)?;
                b.place(B_CHURCH, ti, Some(format!("{nm} {kind} Church")), None, false, None, 0.0, |r| r.food = food)?;
            }
            for _ in 0..2 {
                let fuel = b.rng.uniform(8000.0, 20000.0)?;
                let food = b.rng.uniform(100.0, 300.0)?;
                let wat = b.rng.uniform(100.0, 300.0)?;
                b.place(B_GAS, ti, None, None, false, None, 0.0, |r| {
                    r.fuel = fuel;
                    r.food = food;
                    r.water = wat;
                })?;
            }
            for ks in 0..py_int(t.pop as f64 / 600.0, "a store count")? {
                let food = b.rng.uniform(20.0, 300.0)?;
                let wat = b.rng.uniform(10.0, 150.0)?;
                b.place(B_STORE, ti, None, None, ks < 3, None, 0.0, |r| {
                    r.food = food;
                    r.water = wat;
                })?;
            }
            for _ in 0..py_int(t.pop as f64 / 800.0, "a restaurant count")? {
                let food = b.rng.uniform(150.0, 500.0)?;
                b.place(B_RESTAURANT, ti, None, None, true, None, 0.0, |r| {
                    r.food = food;
                    r.water = 60.0;
                })?;
            }
        } else {
            let fuel = b.rng.uniform(3000.0, 9000.0)?;
            let food = b.rng.uniform(200.0, 700.0)?;
            let wat = b.rng.uniform(100.0, 300.0)?;
            b.place(B_GAS, ti, Some(format!("{nm} General Store")), None, true, None, 0.0, |r| {
                r.fuel = fuel;
                r.food = food;
                r.water = wat;
            })?;
            b.place(B_CHURCH, ti, Some(format!("{nm} Church")), None, false, None, 0.0, |r| r.food = 30.0)?;
        }
    }

    // ---------------------------------------------------------------- homes
    let hh_mean = 2.55;
    let n_households = py_int(pop as f64 / hh_mean, "the household count")?;
    let town_hh: Vec<i64> =
        towns.iter().map(|t| py_int(t.pop as f64 / hh_mean, "a household count")).collect::<Result<_>>()?;
    let mut rural_hh = (n_households - town_hh.iter().sum::<i64>()).max(0);
    let mut residences: Vec<i64> = vec![];
    for (ti, t) in towns.iter().enumerate() {
        let mut need = town_hh[ti];
        if t.seat {
            let n_apts = py_int(need as f64 * 0.14 / 22.0, "the apartment count")?;
            for _ in 0..n_apts {
                let bid = b.place(B_APARTMENT, ti, None, None, false, None, 300.0, |r| r.water = 0.0)?;
                residences.extend(std::iter::repeat_n(bid as i64, 22));
            }
            need -= n_apts * 22;
        }
        for _ in 0..need {
            match b.take_lot(ti, false, None, 0.0) {
                None => rural_hh += 1,
                Some(lot) => residences.push(b.add_b(B_HOUSE, lot.0, lot.1, ti as i64, |_| {}) as i64),
            }
        }
    }

    // rural farms along county roads
    let rural_e: Vec<(usize, usize)> = eset
        .items
        .iter()
        .filter(|&&((a_, _), cls)| {
            (cls == R_COUNTY || cls == R_HIGHWAY || cls == R_TRACK)
                && !towns.iter().any(|t| py_hypot(nxs[a_] - t.x, nys[a_] - t.y) < t.r + 200.0)
        })
        .map(|e| e.0)
        .collect();
    let lens: Vec<f64> = rural_e.iter().map(|&(a_, b_)| py_hypot(nxs[b_] - nxs[a_], nys[b_] - nys[a_])).collect();
    let total = np_sum(&lens);
    let probs: Vec<f64> = lens.iter().map(|&l| l / total).collect();
    let mut placed = 0;
    let mut tries = 0;
    let mut farm_ids: Vec<usize> = vec![];
    let probs_cdf = if rural_hh > 0 {
        Generator::check_p(&probs, probs.len())?;
        if probs.is_empty() {
            bail!("synthetic county: no rural road for the farms (the reference fails here too)");
        }
        cdf(&probs)
    } else {
        vec![]
    };
    let radio_p = [0.5, 0.32, 0.18];
    while placed < rural_hh && tries < rural_hh * 20 {
        tries += 1;
        let (a_, b_) = rural_e[search_right(&probs_cdf, b.rng.random())];
        let f = b.rng.uniform(0.05, 0.95)?;
        let (ax, ay, bx, by) = (nxs[a_], nys[a_], nxs[b_], nys[b_]);
        let mut l = py_hypot(bx - ax, by - ay);
        if l == 0.0 {
            l = 1.0;
        }
        let off = b.rng.uniform(60.0, 650.0)? * [-1.0, 1.0][b.rng.choice(2)?];
        let x = ax + (bx - ax) * f - (by - ay) / l * off;
        let y = ay + (by - ay) * f + (bx - ax) / l * off;
        if !(50.0 < x && x < w - 50.0 && 50.0 < y && y < h - 50.0) || water.at(x, y) {
            continue;
        }
        if towns.iter().any(|t| py_hypot(x - t.x, y - t.y) < t.r + 150.0) {
            continue;
        }
        let farm = b.rng.random() < 0.62;
        let bid = if farm {
            let well = b.rng.random() < 0.8;
            let stove = b.rng.random() < 0.55;
            let hens = if b.rng.random() < 0.45 { b.rng.integers(8, 60)? } else { 0 };
            let crop = if b.rng.random() < 0.3 { b.rng.uniform(800.0, 3000.0)? } else { 0.0 };
            let combine = b.rng.random() < 0.16;
            let fuel = if b.rng.random() < 0.5 { b.rng.uniform(100.0, 900.0)? } else { 0.0 };
            let generator = if b.rng.random() < 0.3 { 1 } else { 0 };
            let gen_fuel = b.rng.uniform(20.0, 80.0)?;
            let radio = b.rng.choice_p(&radio_p)? as i64; // 2 = CB / ham set
            let bid = b.add_b(B_FARMHOUSE, x, y, -1, |r| {
                r.well = well;
                r.stove = stove;
                r.hens = hens;
                r.crop = crop;
                r.combine = combine;
                r.fuel = fuel;
                r.generator = generator;
                r.gen_fuel = gen_fuel;
                r.radio = radio;
            });
            farm_ids.push(bid);
            bid
        } else {
            let well = b.rng.random() < 0.35;
            let stove = b.rng.random() < 0.3;
            b.add_b(B_HOUSE, x, y, -1, |r| {
                r.well = well;
                r.stove = stove;
            })
        };
        residences.push(bid as i64);
        placed += 1;
    }

    // lake: shore cabins, a marina, and the island cabin
    let not_water: Vec<bool> = water.g.iter().map(|&g| !g).collect();
    let to_water = edt(&not_water, ny, nx)?;
    let mut sh: Vec<(usize, usize)> = vec![];
    for j in 0..ny {
        for i in 0..nx {
            let c = j * nx + i;
            let (x, y) = (water.cx(i), water.cy(j));
            if !water.g[c]
                && to_water[c] * cell < 120.0
                && (x - lake_cx).hypot(y - lake_cy) < a * 1.6
                && !((x - island_x).hypot(y - island_y) < island_r + 60.0)
            {
                sh.push((j, i));
            }
        }
    }
    let lake_name = cfg_str(cc, "lake_name")?;
    if !sh.is_empty() {
        let kd = argmin(sh.iter().map(|&(j, i)| (water.cx(i) - island_x).hypot(water.cy(j) - island_y)));
        let (mx, my) = (water.cx(sh[kd].1), water.cy(sh[kd].0));
        let dock = b.add_b(B_DOCK, mx, my, -1, |r| {
            r.boats = 4;
            r.fuel = 300.0;
            r.food = 20.0;
            r.lakeside = true;
        });
        b.name(dock, format!("{lake_name} marina"));
        b.poi("marina", dock);
        let size = (sh.len() as i64).min(py_int(26.0 * scale, "the cabin count")?);
        if size < 0 {
            bail!("synthetic county: a negative cabin count is not supported");
        }
        for idx in b.rng.choice_without_replacement(sh.len(), size as usize, true)? {
            let (j, i) = sh[idx as usize];
            let boats = if b.rng.random() < 0.6 { 1 } else { 0 };
            let stove = b.rng.random() < 0.5;
            let bid = b.add_b(B_CABIN, water.cx(i), water.cy(j), -1, |r| {
                r.boats = boats;
                r.lakeside = true;
                r.stove = stove;
            });
            residences.push(bid as i64);
        }
    }
    let food = b.rng.uniform(25.0, 45.0)?;
    let isl = b.add_b(B_CABIN, island_x, island_y, -1, |r| {
        r.boats = 1;
        r.island = true;
        r.stove = true;
        r.food = food;
        r.water = 20.0;
    });
    b.name(isl, format!("the cabin on the island in {lake_name}"));
    b.poi("island_cabin", isl);
    residences.push(isl as i64);

    // bunkers: under the gun shop, and a few prepper homes
    let gsb = b.add_bunker(gs, 365.0, true)?;
    let gs_name = b.names.iter().find(|(id, _)| *id == gs as i64).map(|(_, n)| n.clone()).unwrap_or_default();
    b.name(gsb, format!("the bunker under {gs_name}"));
    b.poi("gunshop_bunker", gsb);
    let nb = py_int(farm_ids.len() as f64 * 0.006, "the bunker count")?.max(1);
    for r in b.rng.choice_without_replacement(farm_ids.len(), nb as usize, true)? {
        let food = b.rng.uniform(120.0, 400.0)?;
        let timer = b.rng.random() < 0.5;
        b.add_bunker(farm_ids[r as usize], food, timer)?;
    }

    // ---------------------------------------------------------------- the World
    let rows = &b.rows;
    let bcols = WorldB {
        r#type: int_col(rows, |r| r.typ, "type")?,
        x: f32_col(rows, |r| r.x),
        y: f32_col(rows, |r| r.y),
        cap: int_col(rows, |r| r.cap, "cap")?,
        floors: int_col(rows, |r| r.floors, "floors")?,
        hp: f32_col(rows, |r| r.hp),
        hold: f32_col(rows, |r| r.hold),
        town: int_col(rows, |r| r.town, "town")?,
        node: int_col(rows, |r| r.node, "node")?,
        food: f32_col(rows, |r| r.food),
        water: f32_col(rows, |r| r.water),
        meds: f32_col(rows, |r| r.meds),
        chronic: f32_col(rows, |r| r.chronic),
        ammo: f32_col(rows, |r| r.ammo),
        guns: int_col(rows, |r| r.guns, "guns")?,
        fuel: f32_col(rows, |r| r.fuel),
        well: bool_col(rows, |r| r.well),
        stove: bool_col(rows, |r| r.stove),
        hens: int_col(rows, |r| r.hens, "hens")?,
        crop: f32_col(rows, |r| r.crop),
        combine: bool_col(rows, |r| r.combine),
        generator: int_col(rows, |r| r.generator, "generator")?,
        gen_fuel: f32_col(rows, |r| r.gen_fuel),
        fenced: bool_col(rows, |r| r.fenced),
        floodlight: bool_col(rows, |r| r.floodlight),
        radio: int_col(rows, |r| r.radio, "radio")?,
        boats: int_col(rows, |r| r.boats, "boats")?,
        parent: int_col(rows, |r| r.parent, "parent")?,
        child: int_col(rows, |r| r.child, "child")?,
        island: bool_col(rows, |r| r.island),
        dogs: int_col(rows, |r| r.dogs, "dogs")?,
        lakeside: bool_col(rows, |r| r.lakeside),
        core: bool_col(rows, |r| r.core),
    };
    let n_b = rows.len() as i64;
    let names = std::mem::take(&mut b.names);
    let pois = std::mem::take(&mut b.pois);
    let residences = residences
        .into_iter()
        .map(|r| i32::try_from(r).map_err(|_| Error::new("synthetic county: a residence id out of int32 range")))
        .collect::<Result<Vec<i32>>>()?;
    let nd1 = |v: Vec<i32>| Nd { shape: [v.len()], data: v };
    let to_i32 = |v: &[usize]| -> Result<Vec<i32>> {
        v.iter()
            .map(|&x| i32::try_from(x).map_err(|_| Error::new("synthetic county: a node id out of int32 range")))
            .collect()
    };
    let n_edges = e_u.len() as i64;
    Ok(World {
        name: county_name,
        seat: seat_name,
        width: w,
        height: h,
        water_cell: cell_py,
        water: Nd { shape: [ny, nx], data: water.g },
        node_x: Nd { shape: [n_nodes], data: nxs.iter().map(|&v| v as f32).collect() },
        node_y: Nd { shape: [n_nodes], data: nys.iter().map(|&v| v as f32).collect() },
        e_u: nd1(to_i32(&e_u)?),
        e_v: nd1(to_i32(&e_v)?),
        e_len: Nd { shape: [e_len.len()], data: e_len },
        e_class: Nd { shape: [e_cls.len()], data: e_cls.iter().map(|&c| c as i8).collect() },
        e_lanes: Nd { shape: [e_lanes.len()], data: e_lanes },
        e_speed: Nd { shape: [e_speed.len()], data: e_speed },
        e_bridge: Nd { shape: [e_br.len()], data: e_br },
        exits: exits.into_iter().map(|(node, name, minor)| WorldExitsItem { node, name, minor, cls: None }).collect(),
        b: bcols,
        b_names: Dict(names),
        towns: towns
            .iter()
            .map(|t| WorldTownsItem {
                name: t.name.clone(),
                x: t.x,
                y: t.y,
                pop: t.pop,
                seat: t.seat,
                r: t.r,
                hamlet: t.hamlet.then_some(true),
            })
            .collect(),
        pois: Dict(pois),
        lake: WorldLake {
            name: Some(lake_name),
            x: Some(lake_cx),
            y: Some(lake_cy),
            island_x: Some(island_x),
            island_y: Some(island_y),
        },
        river_name: cfg_str(cc, "river_name")?,
        evac_exit: 1,
        n_nodes: n_nodes as i64,
        n_edges,
        n_b,
        ny: ny as i64,
        nx: nx as i64,
        residences: Nd { shape: [residences.len()], data: residences },
        deep: Nd { shape: [ny, nx], data: deep.g },
        foot: None,
        attribution: None,
        elev: None,
        projection: None,
    })
}

/// `int(pop * cc.hamlet_share / len(cc.hamlets))`
fn hamlet_pop(pop: i64, cc: &Py, n: usize) -> Result<i64> {
    let share = cc.get("hamlet_share").ok_or_else(|| Error::new("config has no county.hamlet_share"))?;
    let num = match share {
        Py::Int(_) | Py::Bool(_) => {
            let v = int_times(pop, share, "county.population * county.hamlet_share")?;
            if v.unsigned_abs() > 1 << 53 {
                bail!("synthetic county: hamlet population {v} is too large");
            }
            v as f64
        }
        Py::Float(f) => pop as f64 * f,
        p => bail!("synthetic county: county.hamlet_share is a {} (only numbers are supported)", p.type_name()),
    };
    py_int(num / n as f64, "a hamlet population")
}

/// Python's `max(a, b)` of floats: `a` unless `b > a`.
fn py_max(a: f64, b: f64) -> f64 {
    if b > a {
        b
    } else {
        a
    }
}

/// Python's `min(a, b)` of floats: `a` unless `b < a`.
fn py_min(a: f64, b: f64) -> f64 {
    if b < a {
        b
    } else {
        a
    }
}

/// `np.argmin`: the first smallest (no NaN arises here).
fn argmin(v: impl Iterator<Item = f64>) -> usize {
    let mut best = (0, f64::INFINITY);
    for (i, x) in v.enumerate() {
        if i == 0 || x < best.1 {
            best = (i, x);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linspace_like_numpy() {
        assert_eq!(linspace(0.0, 1.0, 2), vec![0.0, 1.0]);
        assert_eq!(linspace(0.0, 1.0, 5), vec![0.0, 0.25, 0.5, 0.75, 1.0]);
        // arange * step, not start + i * (stop - start) / div
        let v = linspace(0.0, 24000.0, 220);
        assert_eq!(v[1], 24000.0 / 219.0);
        assert_eq!(v[219], 24000.0);
    }

    #[test]
    fn pairwise_sum_blocks() {
        let v: Vec<f64> = (0..1000).map(|i| (i as f64 * 0.37).sin() * 1e3 + 1e-3).collect();
        // known structure: small sums are sequential
        assert_eq!(np_sum(&v[..5]), (((v[0] + v[1]) + v[2]) + v[3]) + v[4]);
        let r: Vec<f64> = (0..8).map(|j| v[j] + v[j + 8]).collect();
        assert_eq!(np_sum(&v[..17]), ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7])) + v[16]);
        assert_eq!(np_sum(&v), pairwise(&v[..496]) + pairwise(&v[496..]));
    }

    #[test]
    fn python_min_max_keep_the_first() {
        assert_eq!(py_max(1.0, 0.5), 1.0);
        assert_eq!(py_min(1.0, 2.0), 1.0);
        assert_eq!(np_clip(5.0, 0.0, 3.0), 3.0);
        assert_eq!(np_clip(-1.0, 0.0, 3.0), 0.0);
    }

    /// configs/small.yaml with world seed 1, against values the reference engine gives
    /// (tools/phase3/export_stage.py export --scenario small --no-derived).
    #[test]
    fn small_county_as_the_reference() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let cfg = crate::init::config::Config::load(
            crate::init::config::BUNDLED_DEFAULTS,
            Some(&root.join("configs/small.yaml")),
            &[],
        )
        .unwrap();
        let mut g = Generator::new(&[1, 11]);
        let w = generate(&cfg.resolved, &mut g).unwrap();
        let st = g.state();
        let m = u128::from(u64::MAX);
        assert_eq!(
            [(st.state >> 64) as u64, (st.state & m) as u64, (st.inc >> 64) as u64, (st.inc & m) as u64],
            [15090501237288825039, 13220445503452352859, 4551948537334441863, 13417079012012991483]
        );
        assert_eq!((st.has_uint32, st.uinteger), (false, 172528081));
        assert_eq!((w.n_nodes, w.n_edges, w.n_b, w.exits.len(), w.towns.len()), (541, 1556, 3786, 71, 4));
        let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
        assert_eq!(bits(&w.b.x.data[..3]), [0x461bb9bd, 0x461b29a9, 0x461bb8f5]);
        assert_eq!(bits(&w.e_len.data[..3]), [0x44441133, 0x44441133, 0x444e2f6f]);
        assert_eq!(w.water.data.iter().filter(|&&c| c).count(), 6390);
        assert_eq!(w.deep.data.iter().filter(|&&c| c).count(), 5781);
    }
}
