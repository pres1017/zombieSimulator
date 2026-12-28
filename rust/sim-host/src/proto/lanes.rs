//! How everything comes to a road: a lane for whoever stands too far back for a drive or whose way out
//! is built up, places to park for those with more cars than their front holds, and what is made of
//! the roads that end somewhere.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use super::chunk::WIDTH;
use super::land::{cover, on_segment, trades, Land};
use super::parking::{Grounds, Paving};
use crate::map::{class, Class, Map};
use crate::way::By;

type P = (f32, f32);

/// m along a square of the lists of what lies where.
const SQUARE: f32 = 64.0;
/// Nobody's lane is longer than about this, m.
const LONGEST: f32 = 1500.0;
/// Squares a search looks at before it gives up.
const MOST: usize = 9000;

#[derive(Debug, Clone)]
pub struct Lane {
    /// The building it belongs to.
    pub b: u32,
    /// From there to the road, or to the lane it runs into.
    pub pts: Vec<P>,
    /// Half its width, m.
    pub half: f32,
    /// To a shop, a church, a works: paved, or gravel where it is a home's.
    pub paved: bool,
    /// The lane it runs into, and at which of that one's corners one goes on.
    pub joins: Option<(u32, usize)>,
}

/// What a road that leads nowhere else ends in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum How {
    /// A circle to turn in, so many m from its middle to its rim.
    Circle(f32),
    /// Cut off straight.
    Flat,
    /// The same, with a barrier across it.
    Barrier,
    /// It goes on for so many m, into somebody's lot.
    Into(f32),
    /// Bare ground where one can turn, and a gate to the field behind.
    Gate,
}

#[derive(Debug, Clone, Copy)]
pub struct End {
    pub at: P,
    /// The way the road went.
    pub on: P,
    pub kind: u8,
    pub how: How,
}

#[derive(Default)]
pub struct Lanes {
    pub all: Vec<Lane>,
    /// By road, and whether it is the end the road is written to (or the one it is written from).
    pub ends: HashMap<(u32, bool), End>,
    /// Grounds that reach far from their building, worked out once.
    pub wide: HashMap<u32, Arc<Grounds>>,
    lane_in: HashMap<(i32, i32), Vec<u32>>,
    end_in: HashMap<(i32, i32), Vec<(u32, bool)>>,
    wide_in: HashMap<(i32, i32), Vec<u32>>,
}

fn dist(a: P, b: P) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn square(p: P) -> (i32, i32) {
    ((p.0 / SQUARE).floor() as i32, (p.1 / SQUARE).floor() as i32)
}

fn around(p: P, r: f32) -> impl Iterator<Item = (i32, i32)> {
    let ((i0, j0), (i1, j1)) = (square((p.0 - r, p.1 - r)), square((p.0 + r, p.1 + r)));
    (i0..=i1).flat_map(move |i| (j0..=j1).map(move |j| (i, j)))
}

fn wide_of(kind: u8) -> f32 {
    WIDTH[usize::from(kind.min(4))] / 2.0
}

impl Lanes {
    /// The lanes with a corner or a stretch within about `r` m.
    pub fn by(&self, p: P, r: f32) -> Vec<u32> {
        let mut all: Vec<u32> = around(p, r).filter_map(|c| self.lane_in.get(&c)).flatten().copied().collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    fn add(&mut self, l: Lane) {
        let k = self.all.len() as u32;
        for w in l.pts.windows(2) {
            let n = (dist(w[0], w[1]) / (SQUARE * 0.4)).ceil().max(1.0) as i32;
            for j in 0..=n {
                let t = j as f32 / n as f32;
                let v = self
                    .lane_in
                    .entry(square((w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t)))
                    .or_default();
                if v.last() != Some(&k) {
                    v.push(k);
                }
            }
        }
        self.all.push(l);
    }

    /// The nearest place on a lane within `r` m: which, where, how far, and the corner that comes next.
    pub fn nearest(&self, p: P, r: f32) -> Option<(u32, P, f32, usize)> {
        let mut best: Option<(u32, P, f32, usize)> = None;
        for k in self.by(p, r) {
            for (j, w) in self.all[k as usize].pts.windows(2).enumerate() {
                let q = on_segment(p, &[w[0].0, w[0].1, w[1].0, w[1].1]);
                let d = dist(p, q);
                if d <= r && best.is_none_or(|b| d < b.2) {
                    best = Some((k, q, d, j + 1));
                }
            }
        }
        best
    }

    /// Whether a place is on a lane or a turning circle, or nearer to one than `slack` m.
    pub fn holds(&self, p: P, slack: f32) -> bool {
        self.by(p, 4.0 + slack).into_iter().any(|k| {
            let l = &self.all[k as usize];
            l.pts.windows(2).any(|w| dist(p, on_segment(p, &[w[0].0, w[0].1, w[1].0, w[1].1])) < l.half + slack)
        }) || around(p, 24.0).filter_map(|c| self.end_in.get(&c)).flatten().any(|e| {
            let e = &self.ends[e];
            let from = (e.at.0 + e.on.0 * 6.0, e.at.1 + e.on.1 * 6.0);
            match e.how {
                How::Circle(r) => dist(p, e.at) < r + slack,
                How::Gate => dist(p, e.at) < wide_of(e.kind) + 5.0 + slack || dist(p, from) < 5.0 + slack,
                How::Into(l) => {
                    let to = (e.at.0 + e.on.0 * l, e.at.1 + e.on.1 * l);
                    dist(p, on_segment(p, &[e.at.0, e.at.1, to.0, to.1])) < wide_of(e.kind) + slack
                }
                How::Flat | How::Barrier => false,
            }
        })
    }

    /// From a building to the road: every corner on its lane, and on those that one runs into. From
    /// where it is nearest to `from`.
    pub fn out(&self, b: u32, from: P) -> Option<Vec<P>> {
        let mut k = self.by(from, 80.0).into_iter().filter(|&k| self.all[k as usize].b == b).min_by(|&x, &y| {
            dist(self.all[x as usize].pts[0], from).total_cmp(&dist(self.all[y as usize].pts[0], from))
        })?;
        let (mut at, mut way) = (0, vec![]);
        // (each runs into one that was there before it: this ends)
        loop {
            let l = &self.all[k as usize];
            way.extend_from_slice(&l.pts[at.min(l.pts.len() - 1)..]);
            match l.joins {
                Some((next, corner)) => (k, at) = (next, corner),
                None => return Some(way),
            }
        }
    }

    /// The buildings whose far grounds reach within about `r` m.
    pub fn wide_by(&self, p: P, r: f32) -> Vec<u32> {
        let mut all: Vec<u32> = around(p, r).filter_map(|c| self.wide_in.get(&c)).flatten().copied().collect();
        all.sort_unstable();
        all.dedup();
        all
    }
}

/// One building that looks for its way to the road.
struct Search<'a> {
    land: &'a Land,
    map: &'a Map,
    lanes: &'a Lanes,
    b: u32,
    g: &'a Grounds,
    half: f32,
    /// Interstates about: nobody drives onto one from a yard, nor across.
    barred: Vec<u32>,
}

impl Search<'_> {
    fn open(&self, p: P) -> bool {
        let near_barred = |&k: &u32| {
            let r = &self.map.roads[k as usize].0;
            dist(p, on_segment(p, r)) < WIDTH[0] / 2.0 + 3.0
        };
        self.land.house_at(p.0, p.1, self.half + 0.7).is_none_or(|k| {
            // (close by its own walls it has to be)
            k == self.b && !self.land.lots[k as usize].holds(p.0, p.1, self.half - 0.6)
        }) && !self.land.wet(self.map, p)
            && !self.barred.iter().any(near_barred)
            && !(self.g.stalls.len() > 3
                && self.g.stall_at(self.land.lots[self.b as usize].inward(p.0, p.1), self.half - 0.4))
    }

    /// Whether one can drive straight from one place to the other.
    fn clear(&self, a: P, b: P, hit: &mut Vec<u32>) -> bool {
        self.land.between(a, b, self.half + 0.6, hit);
        if hit.iter().any(|&k| k != self.b) {
            return false;
        }
        let n = (dist(a, b) / 2.5).ceil().max(1.0) as i32;
        (0..=n).all(|j| {
            let t = j as f32 / n as f32;
            self.open((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t))
        })
    }

    /// Where the road or lane is that a place touches, within `slack` m.
    fn touches(&self, p: P, slack: f32) -> Option<(P, Option<(u32, usize)>)> {
        if let Some((k, q, _, next)) = self.lanes.nearest(p, slack + 1.0) {
            return Some((q, Some((k, next))));
        }
        let far = WIDTH[1] / 2.0 + slack;
        let (k, q, d) = self.land.road(self.map, p.0, p.1, far)?;
        let kind = self.map.roads[k as usize].1;
        (kind != 0 && d < wide_of(kind) + slack).then_some((q, None))
    }

    /// A straight way to a road or a lane, the shortest there is from any of the places.
    fn straight(&self, from: &[P], reach: f32) -> Option<Vec<P>> {
        let mut hit = vec![];
        let mut all = vec![];
        for &p in from {
            for k in self.land.roads_by(p.0, p.1, reach) {
                let (r, kind) = &self.map.roads[k as usize];
                let q = on_segment(p, r);
                let d = dist(p, q);
                if *kind != 0 && d <= reach {
                    all.push((d, p, q));
                }
            }
            for k in self.lanes.by(p, reach) {
                for w in self.lanes.all[k as usize].pts.windows(2) {
                    let q = on_segment(p, &[w[0].0, w[0].1, w[1].0, w[1].1]);
                    let d = dist(p, q);
                    if d <= reach {
                        // (a road is better than the neighbors' lane, if it is not much farther)
                        all.push((d * 1.25 + 4.0, p, q));
                    }
                }
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let most = all.first()?.0 * 1.5 + 12.0;
        let near = all.iter().take_while(|x| x.0 <= most).take(10);
        near.map(|x| (x.1, x.2)).find(|&(p, q)| self.clear(p, q, &mut hit)).map(|(p, q)| vec![p, q])
    }

    /// Around whatever stands in between.
    fn winding(&self, from: &[P], far: f32) -> Option<Vec<P>> {
        let step = (far / 45.0).clamp(3.0, 9.0);
        let o = from[0];
        let at = |c: (i32, i32)| (o.0 + c.0 as f32 * step, o.1 + c.1 as f32 * step);
        // (towards the nearest road first)
        let to = self.land.road(self.map, o.0, o.1, LONGEST).map_or(o, |r| r.1);
        let left = |c: (i32, i32)| 0.9 * dist(at(c), to);
        let mut best: HashMap<(i32, i32), (f32, (i32, i32))> = HashMap::new();
        let mut heap = BinaryHeap::new();
        for p in from {
            let c = (((p.0 - o.0) / step).round() as i32, ((p.1 - o.1) / step).round() as i32);
            if best.insert(c, (dist(*p, at(c)), c)).is_none() {
                heap.push(Reverse((By(dist(*p, at(c)) + left(c)), c)));
            }
        }
        let mut seen = 0;
        while let Some(Reverse((By(f), c))) = heap.pop() {
            let g = best[&c].0;
            if f > g + left(c) + 1e-2 {
                continue;
            }
            let p = at(c);
            if let Some((q, _)) = self.touches(p, step * 0.75) {
                let mut way = vec![q, p];
                let mut k = c;
                while best[&k].1 != k {
                    k = best[&k].1;
                    way.push(at(k));
                }
                let first = from.iter().copied().min_by(|a, b| dist(*a, at(k)).total_cmp(&dist(*b, at(k))))?;
                way.push(first);
                way.reverse();
                return Some(self.pulled(way));
            }
            seen += 1;
            if seen > MOST {
                return None;
            }
            for (i, j) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let n = (c.0 + i, c.1 + j);
                let g = g + step * ((i * i + j * j) as f32).sqrt();
                if best.get(&n).is_none_or(|b| g < b.0 - 1e-3) && self.open(at(n)) {
                    best.insert(n, (g, c));
                    heap.push(Reverse((By(g + left(n)), n)));
                }
            }
        }
        None
    }

    /// As tight as it can be drawn, its corners round.
    fn pulled(&self, way: Vec<P>) -> Vec<P> {
        let mut hit = vec![];
        let mut out = vec![way[0]];
        let mut k = 0;
        while k + 1 < way.len() {
            let mut far = (k + 1..way.len()).rev();
            let next = far.find(|&j| j == k + 1 || self.clear(way[k], way[j], &mut hit)).unwrap_or(k + 1);
            out.push(way[next]);
            k = next;
        }
        for _ in 0..2 {
            if out.len() < 3 {
                break;
            }
            let mut round = vec![out[0]];
            for j in 1..out.len() - 1 {
                let (a, b, c) = (out[j - 1], out[j], out[j + 1]);
                let near = |p: P, q: P| {
                    let t = (dist(p, q) * 0.3).min(5.0) / dist(p, q).max(0.01);
                    (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t)
                };
                round.extend([near(b, a), near(b, c)]);
            }
            round.push(out[out.len() - 1]);
            out = round;
        }
        out
    }

    /// Ends a way where it first comes to a road or lane.
    fn cut(&self, way: Vec<P>) -> Lane {
        let mut pts = vec![way[0]];
        let mut joins = None;
        'all: for w in way.windows(2) {
            let n = (dist(w[0], w[1]) / 1.0).ceil().max(1.0) as i32;
            for j in 0..=n {
                let t = j as f32 / n as f32;
                let p = (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t);
                if let Some((q, lane)) = self.touches(p, 0.3) {
                    // (a little into the road, or to the middle of the lane)
                    let d = dist(p, q).max(0.01);
                    let on = if lane.is_some() { d } else { d.min(1.0) };
                    pts.push((p.0 + (q.0 - p.0) * on / d, p.1 + (q.1 - p.1) * on / d));
                    joins = lane;
                    break 'all;
                }
            }
            pts.push(w[1]);
        }
        pts.dedup_by(|p, q| dist(*p, *q) < 0.3);
        if pts.len() < 2 {
            pts.push(way[1]);
        }
        Lane { b: self.b, pts, half: self.half, paved: false, joins }
    }
}

/// Where a lane may leave a building's grounds, on the map: from the ends of the aisles of a place to
/// park, from the front of what is paved, or beside the walls where nothing is.
fn starts(g: &Grounds, lot: &super::land::Lot) -> Vec<Vec<P>> {
    let mut out: Vec<Vec<P>> = vec![];
    let front: Vec<P> = g
        .strips
        .iter()
        .filter(|s| matches!(s.paving, Paving::Lot | Paving::Yard))
        .map(|s| ((s.x.0 + s.x.1) / 2.0, (s.end.0 + s.end.1) / 2.0 + 0.8))
        .collect();
    let joined = g.strips.iter().any(|s| matches!(s.paving, Paving::Drive | Paving::Mouth));
    let fields: Vec<_> = g.strips.iter().filter(|s| s.paving == Paving::Field).collect();
    if !joined && !front.is_empty() {
        // (both sides and the middle: enough to choose from)
        let n = front.len();
        let mut some = vec![front[n / 2], front[0], front[n - 1]];
        some.dedup();
        out.push(some);
    } else if !joined && fields.is_empty() && !g.strips.iter().any(|s| s.paving == Paving::Walk) {
        let (a, b) = (lot.w / 2.0 + 2.2, lot.d / 2.0 + 2.2);
        out.push(vec![(0.0, -b), (a, 0.0), (-a, 0.0), (0.0, b)]);
    }
    for s in fields {
        let y = s.end.0 + super::parking::aisle_at(s.y0 - s.end.0);
        out.push(vec![(s.x.0 + 0.8, y), (s.x.1 - 0.8, y)]);
    }
    out.into_iter().map(|v| v.into_iter().map(|p| lot.outward(p)).collect()).collect()
}

impl Land {
    /// Under water, or off the map.
    pub(super) fn wet(&self, m: &Map, p: P) -> bool {
        if p.0 < 1.0 || p.1 < 1.0 || p.0 > m.width - 1.0 || p.1 > m.height - 1.0 {
            return true;
        }
        let (i, j) = ((p.0 / m.water_cell) as usize, (p.1 / m.water_cell) as usize);
        (i < m.water_nx && j < m.water_ny && m.water[j * m.water_nx + i] > 0)
            || matches!(self.at(p.0, p.1), cover::WATER | cover::DEEP)
    }

    /// The lanes, the places to park and the roads' ends of a county: once its buildings stand.
    pub(super) fn join_up(&mut self, map: &Map) {
        self.lanes.ends = self.road_ends(map);
        for (k, e) in &self.lanes.ends {
            self.lanes.end_in.entry(square(e.at)).or_default().push(*k);
        }
        for v in self.lanes.end_in.values_mut() {
            v.sort_unstable();
        }
        let mut lives = vec![0u32; map.houses.len()];
        for &b in map.homes.iter().filter(|b| **b >= 0) {
            lives[b as usize] += 1;
        }
        let some: Vec<u32> = (0..map.houses.len() as u32)
            .filter(|&k| {
                let kind = map.houses[k as usize].kind;
                let c = class(kind);
                let home = matches!(c, Class::Home | Class::Farm | Class::Work);
                !matches!(kind, 22..=24) && (home || trades(kind))
            })
            .collect();
        // (each by itself, so whoever is free takes the next lot of them)
        let hands = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
        let each = some.len().div_ceil(hands * 12).max(1);
        let (land, lives, next) = (&*self, &lives, AtomicUsize::new(0));
        let mut laid: Vec<(usize, Vec<Grounds>)> = std::thread::scope(|s| {
            let work = || {
                let mut mine = vec![];
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    let Some(ks) = some.chunks(each).nth(n) else { return mine };
                    let lay = |&k: &u32| land.laid_out(map, k, Some(lives[k as usize]));
                    mine.push((n, ks.iter().map(lay).collect()));
                }
            };
            let all: Vec<_> = (0..hands).map(|_| s.spawn(work)).collect();
            all.into_iter().flat_map(|h| h.join().expect("the grounds of some buildings")).collect()
        });
        laid.sort_by_key(|l| l.0);
        let laid = laid.into_iter().flat_map(|l| l.1);
        let mut wait = vec![];
        for (k, g) in some.iter().map(|k| *k as usize).zip(laid) {
            let lot = self.lots[k];
            if g.strips.iter().any(|s| s.paving == Paving::Field) {
                let g = Arc::new(g.clone());
                for s in g.strips.iter().filter(|s| s.paving == Paving::Field) {
                    let (w, d) = ((s.x.1 - s.x.0) / 2.0, (s.y0 - s.end.0) / 2.0);
                    let mid = lot.outward((s.x.0 + w, s.end.0 + d));
                    for c in around(mid, w.hypot(d)) {
                        let v = self.lanes.wide_in.entry(c).or_default();
                        if v.last() != Some(&(k as u32)) {
                            v.push(k as u32);
                        }
                    }
                }
                self.lanes.wide.insert(k as u32, g);
            }
            for from in starts(&g, &lot) {
                let far = self.road(map, from[0].0, from[0].1, LONGEST).map_or(LONGEST, |r| r.2);
                wait.push((far, k as u32, from, g.clone()));
            }
        }
        // (the nearest first: whoever lives behind them turns into their lanes)
        wait.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (far, b, from, g) in wait {
            let c = class(map.houses[b as usize].kind);
            let home = matches!(c, Class::Home | Class::Farm);
            let field = g.strips.iter().any(|s| s.paving == Paving::Field);
            let paved = !home && c != Class::Work || field;
            let half = if home && !field { 1.45 } else { 2.3 };
            let p = from[0];
            let mut barred = self.roads_by(p.0, p.1, far * 1.5 + 80.0);
            barred.retain(|&k| map.roads[k as usize].1 == 0);
            let s = Search { land: self, map, lanes: &self.lanes, b, g: &g, half, barred };
            let from: Vec<P> = {
                let open: Vec<P> = from.iter().copied().filter(|p| s.open(*p)).collect();
                if open.is_empty() {
                    from
                } else {
                    open
                }
            };
            let Some(way) = s.straight(&from, far * 1.6 + 40.0).or_else(|| s.winding(&from, far)) else { continue };
            let lane = Lane { paved, ..s.cut(way) };
            self.lanes.add(lane);
        }
        // where a lane goes on from the end of a road there is no gate
        let open: Vec<(u32, bool)> = self
            .lanes
            .ends
            .iter()
            .filter(|(_, e)| matches!(e.how, How::Gate | How::Barrier))
            .filter(|(_, e)| {
                let q = (e.at.0 + e.on.0 * 6.0, e.at.1 + e.on.1 * 6.0);
                self.lanes.nearest(q, 8.0).is_some()
            })
            .map(|(k, _)| *k)
            .collect();
        for k in open {
            if let Some(e) = self.lanes.ends.get_mut(&k) {
                e.how = How::Flat;
            }
        }
    }

    fn road_ends(&self, map: &Map) -> HashMap<(u32, bool), End> {
        let mut out = HashMap::new();
        for (k, (r, kind)) in map.roads.iter().enumerate().filter(|(_, r)| matches!(r.1, 1..=3)) {
            for (to, at, from) in [(false, (r[0], r[1]), (r[2], r[3])), (true, (r[2], r[3]), (r[0], r[1]))] {
                let l = dist(at, from);
                let edge = at.0 < 8.0 || at.1 < 8.0 || at.0 > map.width - 8.0 || at.1 > map.height - 8.0;
                if edge || l < 0.5 || map.ways.meets(at.0, at.1) != 1 {
                    continue;
                }
                let on = ((at.0 - from.0) / l, (at.1 - from.1) / l);
                let w = wide_of(*kind);
                // (one that crosses there without a node: no end at all)
                let mut others = self.roads_by(at.0, at.1, 40.0);
                others.retain(|&j| j as usize != k && dist(from, on_segment(from, &map.roads[j as usize].0)) > 1.0);
                let other = others.iter().map(|&j| dist(at, on_segment(at, &map.roads[j as usize].0)));
                let other = other.fold(f32::MAX, f32::min);
                if other < w + 3.0 {
                    continue;
                }
                let near = self.stands_by(at.0, at.1, 45.0);
                let off = |j: u32| {
                    let l = &self.lots[j as usize];
                    let (u, v) = l.inward(at.0, at.1);
                    (u.abs() - l.w / 2.0).max(0.0).hypot((v.abs() - l.d / 2.0).max(0.0))
                };
                let tight = near.iter().map(|&j| off(j)).fold(other - 6.0, f32::min);
                let home = |j: &&u32| matches!(class(map.houses[**j as usize].kind), Class::Home | Class::Farm);
                let homes = near.iter().filter(home).filter(|&&j| off(j) < 45.0).count();
                let ahead = near.iter().copied().filter(|&j| {
                    let to = (at.0 + on.0 * 32.0, at.1 + on.1 * 32.0);
                    self.lots[j as usize].crossed(at, to, 2.0)
                });
                let ahead = ahead.min_by(|&a, &b| off(a).total_cmp(&off(b)));
                let town = self.town(at.0, at.1);
                let lot = ahead.filter(|&j| trades(map.houses[j as usize].kind)).and_then(|j| {
                    let g = self.laid_out(map, j, None);
                    let p = |d: f32| self.lots[j as usize].inward(at.0 + on.0 * d, at.1 + on.1 * d);
                    (0..30).map(|d| d as f32).find(|&d| g.holds(p(d), 0.0))
                });
                let circle = [w + 6.0, w + 3.8].into_iter().find(|r| tight > r + 3.0);
                let how = match (lot, circle) {
                    (Some(d), _) => How::Into(d + 1.0),
                    (_, Some(r)) if homes >= 3 => How::Circle(r),
                    _ if town && ahead.is_none() => How::Barrier,
                    _ if !town && ahead.is_none() && homes == 0 && tight > 14.0 => How::Gate,
                    (_, Some(_)) if !town => How::Circle(w + 2.2),
                    _ => How::Flat,
                };
                out.insert((k as u32, to), End { at, on, kind: *kind, how });
            }
        }
        out
    }
}
