//! A building's rooms as a place one can walk through: the engine's own rooms
//! (`sim_core::tick::rooms`: names, uses, shares of the floor) laid onto the building as it is
//! drawn, with doors, windows and stairs between them.
//!
//! It is worked out when a building is opened and thrown away after. It follows from the building
//! alone, so it is the same every time, and nothing in it is known to the engine: which room
//! somebody is in is the engine's, where in the room they stand is made up here.

use std::collections::BinaryHeap;

use sim_core::tick::rooms::{self, BED, HOME, HUB, LOCK, MEAL};

use super::bays::{self, GAP};
use super::build::{self, garage, opening as op};
use super::furnish::{furnish, Thing};
use super::gait::{dist, P};
use super::land::{Land, Lot};
use super::mesh::dice;
use crate::map::Map;

/// In a [`Door`]: the open air.
pub const OUT: usize = usize::MAX;
/// m along a cell of the ground that is walked on.
const CELL: f32 = 0.25;
/// Half a wall, m.
pub const WALL: f32 = 0.10;

/// m, `a` along the building's front and `b` from the front to the back, from its middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub a0: f32,
    pub b0: f32,
    pub a1: f32,
    pub b1: f32,
}

impl Rect {
    pub fn about(at: P, w: f32, d: f32) -> Rect {
        Rect { a0: at.0 - w / 2.0, b0: at.1 - d / 2.0, a1: at.0 + w / 2.0, b1: at.1 + d / 2.0 }
    }

    pub fn mid(&self) -> P {
        ((self.a0 + self.a1) / 2.0, (self.b0 + self.b1) / 2.0)
    }

    pub fn w(&self) -> f32 {
        self.a1 - self.a0
    }

    pub fn d(&self) -> f32 {
        self.b1 - self.b0
    }

    pub fn area(&self) -> f32 {
        self.w() * self.d()
    }

    pub fn grown(&self, by: f32) -> Rect {
        Rect { a0: self.a0 - by, b0: self.b0 - by, a1: self.a1 + by, b1: self.b1 + by }
    }

    pub fn holds(&self, p: P) -> bool {
        p.0 >= self.a0 && p.0 <= self.a1 && p.1 >= self.b0 && p.1 <= self.b1
    }

    pub fn meets(&self, o: &Rect) -> bool {
        self.a0 < o.a1 && o.a0 < self.a1 && self.b0 < o.b1 && o.b0 < self.b1
    }
}

#[derive(Debug, Clone)]
pub struct Room {
    /// As the engine calls it.
    pub name: String,
    pub flags: u8,
    pub r: Rect,
    pub things: Vec<Thing>,
    /// Where one can stand, the likeliest first.
    pub spots: Vec<P>,
    /// Where one lies: the place, and which way the head is, radians in the building's own frame.
    pub beds: Vec<(P, f32)>,
    /// Where one sits, and which way one looks there.
    pub seats: Vec<(P, f32)>,
}

impl Room {
    pub fn is(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }
}

/// A way through a wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Door {
    pub from: usize,
    /// Another room, or [`OUT`].
    pub to: usize,
    pub at: P,
    /// The wall runs from the front to the back.
    pub upright: bool,
    pub wide: f32,
    /// Without a door in it: an arch.
    pub open: bool,
}

impl Door {
    /// The two sides of it, `by` m from the wall: the lesser side first.
    pub fn sides(&self, by: f32) -> [P; 2] {
        let (x, y) = if self.upright { (by, 0.0) } else { (0.0, by) };
        [(self.at.0 - x, self.at.1 - y), (self.at.0 + x, self.at.1 + y)]
    }
}

/// `side`: 0 the front, 1 the right, 2 the back, 3 the left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Window {
    pub room: usize,
    pub side: u8,
    pub at: P,
    pub wide: f32,
    /// A row of `openings.png`.
    pub look: f32,
}

#[derive(Debug, Clone)]
pub struct Storey {
    pub rooms: Vec<Room>,
    pub doors: Vec<Door>,
    pub windows: Vec<Window>,
    /// The foot of the stairs, in the room that everyone goes through.
    pub stairs: Option<P>,
    /// Walls between rooms: the rooms, from where to where. The same room twice: a wall within it.
    pub walls: Vec<(usize, usize, P, P)>,
    nx: usize,
    ny: usize,
    free: Vec<bool>,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub b: u32,
    pub kind: i8,
    pub lot: Lot,
    pub storeys: Vec<Storey>,
    /// m from floor to floor.
    pub high: f32,
}

/// On the few floors larger than this, m2, bays are larger and things stand wider apart, so many times: a
/// phone has to hold all of them at once.
fn sparse(area: f32) -> f32 {
    (area / 15_000.0).sqrt().clamp(1.0, 2.2)
}

/// Where two lines meet, if they do.
fn crossing(p: P, q: P, a: P, b: P) -> Option<P> {
    let (r, s) = ((q.0 - p.0, q.1 - p.1), (b.0 - a.0, b.1 - a.1));
    let by = r.0 * s.1 - r.1 * s.0;
    if by.abs() < 1e-6 {
        return None;
    }
    let o = (a.0 - p.0, a.1 - p.1);
    let (t, u) = ((o.0 * s.1 - o.1 * s.0) / by, (o.0 * r.1 - o.1 * r.0) / by);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((p.0 + r.0 * t, p.1 + r.1 * t))
}

/// The wall that is shared by two rooms, if it is.
fn shared(p: &Rect, q: &Rect) -> Option<(bool, P, P)> {
    const NEAR: f32 = 0.02;
    let (b0, b1) = (p.b0.max(q.b0), p.b1.min(q.b1));
    let (a0, a1) = (p.a0.max(q.a0), p.a1.min(q.a1));
    if ((p.a1 - q.a0).abs() < NEAR || (q.a1 - p.a0).abs() < NEAR) && b1 - b0 > 0.05 {
        let a = if (p.a1 - q.a0).abs() < NEAR { p.a1 } else { p.a0 };
        return Some((true, (a, b0), (a, b1)));
    }
    if ((p.b1 - q.b0).abs() < NEAR || (q.b1 - p.b0).abs() < NEAR) && a1 - a0 > 0.05 {
        let b = if (p.b1 - q.b0).abs() < NEAR { p.b1 } else { p.b0 };
        return Some((false, (a0, b), (a1, b)));
    }
    None
}

/// The windows of a side, as [`super::build`] draws them from outside: which, and m from one to the next.
fn windows(kind: i8, floors: usize, side: u8) -> (f32, f32) {
    match kind {
        0..=3 | 20 | 21 => (op::SASH, 3.0),
        11 => (if side % 2 == 1 { op::CHURCH } else { 0.0 }, 3.4),
        13 | 14 => (if side == 0 { 0.0 } else { op::HIGH }, 5.0),
        22..=24 => (0.0, 5.0),
        4..=7 | 17 | 18 if side == 0 && floors == 1 => (op::SHOP, 3.4),
        8 | 9 => (op::WARD, 3.4),
        10 => (op::CLASSROOM, 4.0),
        12 | 15 => (op::OFFICE, 3.4),
        _ if floors > 1 => (op::SASH, 3.4),
        _ => (op::HIGH, 3.4),
    }
}

impl Plan {
    pub fn new(map: &Map, land: &Land, b: u32) -> Plan {
        let k = b as usize;
        let (h, lot, floors) = (&map.houses[k], land.lots[k], map.floors[k].max(1));
        let (fits, lived) = map.fits[k];
        let all = rooms::layout(h.kind.into(), floors.into(), fits.into(), lived.into());
        let door = build::front_door(h.kind, lot.w, b);
        // the way in leads to the room that the engine lets people come in by, if either way round does
        let u = door / lot.w + 0.5;
        let into =
            |u: f64| all[0].iter().any(|r| r.flags & HUB != 0 && r.rect[1] < 1e-6 && r.rect[0] < u && u < r.rect[2]);
        let turned = match (into(u.into()), into(1.0 - f64::from(u))) {
            (true, false) => false,
            (false, true) => true,
            _ => dice(b, 201) < 0.5,
        };
        let n = all.len();
        let high = build::height(h, floors) / n as f32;
        let storeys = all.iter().enumerate().map(|(f, rs)| storey(h.kind, &lot, b, f, n, rs, turned, door)).collect();
        Plan { b, kind: h.kind, lot, storeys, high }
    }

    /// How high a floor lies, m.
    pub fn level(&self, floor: usize) -> f32 {
        floor as f32 * self.high + 0.13
    }

    pub fn floor(&self, floor: i8) -> usize {
        (floor.max(0) as usize).min(self.storeys.len() - 1)
    }

    /// The door that one comes in by.
    pub fn entry(&self) -> P {
        self.storeys[0].doors.iter().find(|d| d.to == OUT).map_or((0.0, 0.0), |d| d.at)
    }

    pub fn bytes(&self) -> usize {
        let of = |s: &Storey| {
            let rooms: usize = s
                .rooms
                .iter()
                .map(|r| {
                    std::mem::size_of::<Room>()
                        + r.name.capacity()
                        + r.things.capacity() * std::mem::size_of::<Thing>()
                        + r.spots.capacity() * 8
                        + (r.beds.capacity() + r.seats.capacity()) * 12
                })
                .sum();
            rooms
                + s.free.capacity()
                + s.doors.capacity() * std::mem::size_of::<Door>()
                + s.windows.capacity() * std::mem::size_of::<Window>()
                + s.walls.capacity() * 32
        };
        self.storeys.iter().map(of).sum()
    }
}

#[allow(clippy::too_many_arguments)]
fn storey(
    kind: i8,
    lot: &Lot,
    b: u32,
    floor: usize,
    floors: usize,
    all: &[rooms::Room],
    turned: bool,
    door: f32,
) -> Storey {
    let (w, d) = (lot.w, lot.d);
    let salt = b.wrapping_mul(31).wrapping_add(floor as u32 * 7919);
    let mut rooms: Vec<Room> = all
        .iter()
        .map(|r| {
            let [x0, y0, x1, y1] = r.rect.map(|v| v as f32);
            let (x0, x1) = if turned { (1.0 - x1, 1.0 - x0) } else { (x0, x1) };
            let r0 = Rect { a0: (x0 - 0.5) * w, b0: (y0 - 0.5) * d, a1: (x1 - 0.5) * w, b1: (y1 - 0.5) * d };
            Room {
                name: r.name.clone(),
                flags: r.flags,
                r: r0,
                things: vec![],
                spots: vec![],
                beds: vec![],
                seats: vec![],
            }
        })
        .collect();
    let n = rooms.len();
    let mut walls = vec![];
    for i in 0..n {
        for j in i + 1..n {
            if let Some((_, p, q)) = shared(&rooms[i].r, &rooms[j].r) {
                walls.push((i, j, p, q));
            }
        }
    }
    let long = |w: &(usize, usize, P, P)| dist(w.2, w.3);
    // doors: out from the room everyone goes through, and what has none yet from the best of its neighbors
    let hub = rooms.iter().position(|r| r.is(HUB)).unwrap_or(0);
    let mut doors: Vec<Door> = vec![];
    let mut there = vec![false; n];
    there[hub] = true;
    let worth = |r: &Room, k: usize| match () {
        _ if k == hub => 4,
        _ if !r.is(LOCK) => 3,
        _ if !r.is(BED) => 2,
        _ => 1,
    };
    let put = |w: &(usize, usize, P, P), doors: &mut Vec<Door>| {
        let (p, q, l) = (w.2, w.3, long(w));
        let (i, j) = (&rooms[w.0], &rooms[w.1]);
        // (where people live the kitchen is open to the day room, as a ward is to its hall)
        let day = |r: &Room| r.is(HOME) && !r.is(BED) || r.is(HUB) && !r.is(LOCK);
        let open =
            !i.is(LOCK) && !j.is(LOCK) && day(i) && (day(j) || j.is(MEAL)) || l > 6.0 && !i.is(LOCK) && !j.is(LOCK);
        let wide = if open { (l * 0.45).clamp(1.0, 2.6) } else { 1.0f32.min(l - 0.2) };
        let t = 0.3 + 0.4 * dice(salt, 210 + (w.0 * 16 + w.1) as u32);
        let from = (l * t).clamp(wide / 2.0 + 0.1, (l - wide / 2.0 - 0.1).max(wide / 2.0 + 0.1));
        let at = (p.0 + (q.0 - p.0) * from / l, p.1 + (q.1 - p.1) * from / l);
        doors.push(Door { from: w.0, to: w.1, at, upright: p.0 == q.0, wide, open });
    };
    while there.iter().any(|t| !t) {
        let next = walls
            .iter()
            .filter(|w| there[w.0] != there[w.1] && long(w) > 0.75)
            .max_by(|v, w| {
                let rank = |w: &(usize, usize, P, P)| {
                    let k = if there[w.0] { w.0 } else { w.1 };
                    (worth(&rooms[k], k), (long(w) * 100.0) as i32)
                };
                rank(v).cmp(&rank(w))
            })
            .or_else(|| walls.iter().filter(|w| there[w.0] != there[w.1]).max_by(|v, w| long(v).total_cmp(&long(w))));
        let Some(w) = next else { break };
        put(w, &mut doors);
        (there[w.0], there[w.1]) = (true, true);
    }
    // outside: the front door where it is drawn, and another way out where people cook, store or pass
    let (hw, hd) = (w / 2.0, d / 2.0);
    let on = |rooms: &[Room], p: P| rooms.iter().position(|r| r.r.grown(0.01).holds(p));
    if floor == 0 {
        let wide = if matches!(kind, 0..=3 | 20 | 22..=24) { 1.1 } else { 2.0 };
        if let Some(k) = on(&rooms, (door, -hd)) {
            doors.insert(0, Door { from: k, to: OUT, at: (door, -hd), upright: false, wide, open: false });
        }
        let hall = &rooms[hub].r;
        if hall.w() > w - 0.1 && hall.b0 > -hd + 0.1 {
            let a = if door < 0.0 { hw } else { -hw };
            doors.push(Door { from: hub, to: OUT, at: (a, hall.mid().1), upright: true, wide: 1.2, open: false });
        } else if !matches!(kind, 22..=24) && n > 1 {
            let back = (0..n).filter(|&k| (rooms[k].r.b1 - hd).abs() < 0.02 && rooms[k].r.w() > 1.6);
            let best = back.max_by_key(|&k| match rooms[k].name.as_str() {
                "mudroom" | "stockroom" | "loading dock" => 9,
                "kitchen" => 8,
                _ if !rooms[k].is(LOCK) => 5,
                _ if !rooms[k].is(BED) => 2,
                _ => 0,
            });
            if let Some(k) = best {
                let r = &rooms[k].r;
                let a = r.a0 + r.w() * if dice(salt, 230) < 0.5 { 0.3 } else { 0.7 };
                doors.push(Door { from: k, to: OUT, at: (a, hd), upright: false, wide: 1.1, open: false });
            }
        }
    }
    let mut glass = vec![];
    for side in 0..4u8 {
        let l = if side % 2 == 0 { w } else { d };
        let (look, bay) = windows(kind, floors, side);
        let bays = (l / bay).round().max(1.0);
        for k in 0..if look > 0.0 { bays as i32 } else { 0 } {
            let t = (k as f32 + 0.5) / bays * l - l / 2.0;
            let at = match side {
                0 => (t, -hd),
                1 => (hw, t),
                2 => (t, hd),
                _ => (-hw, t),
            };
            let taken = doors.iter().any(|d| d.to == OUT && dist(d.at, at) < d.wide / 2.0 + 1.0)
                || side == 0 && floor == 0 && garage(kind, w, b) && k == bays as i32 - 1;
            if let Some(room) = on(&rooms, at).filter(|_| !taken) {
                glass.push(Window { room, side, at, wide: l / bays, look });
            }
        }
    }
    let sparse = sparse(w * d);
    let (nx, ny) = ((w / CELL).ceil() as usize, (d / CELL).ceil() as usize);
    let mut s = Storey { rooms: vec![], doors, windows: glass, stairs: None, walls, nx, ny, free: vec![] };
    for (k, r) in rooms.iter_mut().enumerate() {
        // (nothing stands in a doorway)
        let mut keep: Vec<Rect> = vec![];
        for d in s.doors.iter().filter(|d| d.from == k || d.to == k) {
            let (x, y) = if d.upright { (0.95, d.wide / 2.0 + 0.15) } else { (d.wide / 2.0 + 0.15, 0.95) };
            keep.push(Rect { a0: d.at.0 - x, b0: d.at.1 - y, a1: d.at.0 + x, b1: d.at.1 + y });
        }
        let up = (k == hub && floors > 1).then_some(floor + 1 < floors);
        let salt = salt ^ (k as u32).wrapping_mul(104_729);
        // (a hall is divided, and each part furnished as a room of its own)
        let large = bays::divide(kind, r, &keep, salt, sparse).is_some();
        let stairs = furnish(kind, r, &keep, up, salt, large, sparse);
        s.stairs = s.stairs.or(stairs);
        if !large {
            continue;
        }
        keep.extend(r.things.iter().map(|t| t.ground().grown(0.9)));
        let Some((parts, screens)) = bays::divide(kind, r, &keep, salt, sparse) else { continue };
        for w in &screens {
            s.walls.push((k, k, w.p, w.q));
            if let Some(at) = w.gap {
                let upright = w.p.0 == w.q.0;
                s.doors.push(Door { from: k, to: k, at, upright, wide: GAP, open: true });
                let (x, y) = if upright { (0.8, GAP / 2.0) } else { (GAP / 2.0, 0.8) };
                keep.push(Rect { a0: at.0 - x, b0: at.1 - y, a1: at.0 + x, b1: at.1 + y });
            }
        }
        for (n, bay) in parts.into_iter().enumerate() {
            let mut part = Room {
                name: bay.what.into(),
                flags: r.flags,
                r: bay.r,
                things: vec![],
                spots: vec![],
                beds: vec![],
                seats: vec![],
            };
            let by: Vec<Rect> = keep.iter().filter(|k| k.meets(&part.r)).copied().collect();
            furnish(kind, &mut part, &by, None, salt ^ (n as u32 + 1).wrapping_mul(15_485_863), false, sparse);
            r.things.append(&mut part.things);
            r.beds.append(&mut part.beds);
            r.seats.append(&mut part.seats);
        }
    }
    s.rooms = rooms;
    s.clear_ways(lot, hub);
    s.find_spots(lot, salt);
    s
}

impl Storey {
    fn place(&self, lot: &Lot, k: usize) -> P {
        (((k % self.nx) as f32 + 0.5) * CELL - lot.w / 2.0, ((k / self.nx) as f32 + 0.5) * CELL - lot.d / 2.0)
    }

    fn cell(&self, lot: &Lot, p: P) -> usize {
        let i = ((p.0 + lot.w / 2.0) / CELL).clamp(0.0, self.nx as f32 - 1.0) as usize;
        let j = ((p.1 + lot.d / 2.0) / CELL).clamp(0.0, self.ny as f32 - 1.0) as usize;
        j * self.nx + i
    }

    /// Where one can walk: not through walls and not through what stands there.
    fn survey(&mut self, lot: &Lot) {
        self.free = vec![false; self.nx * self.ny];
        let mut mark = |r: Rect, v: bool| {
            let (i0, j0) =
                (((r.a0 + lot.w / 2.0) / CELL).ceil().max(0.0), ((r.b0 + lot.d / 2.0) / CELL).ceil().max(0.0));
            let (i1, j1) = (((r.a1 + lot.w / 2.0) / CELL).floor(), ((r.b1 + lot.d / 2.0) / CELL).floor());
            for j in j0 as usize..(j1.max(0.0) as usize).min(self.ny) {
                for i in i0 as usize..(i1.max(0.0) as usize).min(self.nx) {
                    self.free[j * self.nx + i] = v;
                }
            }
        };
        for r in &self.rooms {
            mark(r.r.grown(-0.13), true);
            for t in r.things.iter().filter(|t| !t.what.flat()) {
                let g = t.ground().grown(0.12);
                mark(
                    Rect { a0: g.a0.max(r.r.a0), b0: g.b0.max(r.r.b0), a1: g.a1.min(r.r.a1), b1: g.b1.min(r.r.b1) },
                    false,
                );
            }
        }
        for w in self.walls.iter().filter(|w| w.0 == w.1) {
            let r = Rect { a0: w.2 .0, b0: w.2 .1, a1: w.3 .0, b1: w.3 .1 };
            mark(r.grown(0.2), false);
            // (the squares the wall itself is in, wherever it is between two)
            let snug = |v: f32, half: f32| ((v + half) / CELL).floor() * CELL - half;
            let (a0, b0) = (snug(r.a0, lot.w / 2.0), snug(r.b0, lot.d / 2.0));
            let (a1, b1) = (snug(r.a1, lot.w / 2.0) + CELL, snug(r.b1, lot.d / 2.0) + CELL);
            mark(Rect { a0, b0, a1, b1 }.grown(0.01), false);
        }
        for d in &self.doors {
            let (x, y) = if d.upright { (0.65, d.wide / 2.0 - 0.05) } else { (d.wide / 2.0 - 0.05, 0.65) };
            mark(Rect { a0: d.at.0 - x, b0: d.at.1 - y, a1: d.at.0 + x, b1: d.at.1 + y }, true);
        }
    }

    fn reached(&self, from: usize) -> Vec<bool> {
        let mut seen = vec![false; self.free.len()];
        let mut open = vec![from];
        while let Some(k) = open.pop() {
            if std::mem::replace(&mut seen[k], true) {
                continue;
            }
            open.extend(self.around(k).map(|x| x.0).filter(|&n| !seen[n]));
        }
        seen
    }

    fn around(&self, k: usize) -> impl Iterator<Item = (usize, f32)> + '_ {
        let (i, j) = ((k % self.nx) as isize, (k / self.nx) as isize);
        let free = move |i: isize, j: isize| {
            (i >= 0 && j >= 0 && i < self.nx as isize && j < self.ny as isize)
                .then(|| j as usize * self.nx + i as usize)
                .filter(|&n| self.free[n])
        };
        [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)].into_iter().filter_map(move |(u, v)| {
            let n = free(i + u, j + v)?;
            // (not across a corner)
            (u == 0 || v == 0 || free(i + u, j).is_some() && free(i, j + v).is_some())
                .then_some((n, if u == 0 || v == 0 { CELL } else { CELL * 1.414 }))
        })
    }

    /// From every door one gets to every other: what stands in the way is taken out again.
    fn clear_ways(&mut self, lot: &Lot, hub: usize) {
        loop {
            self.survey(lot);
            let Some(first) = self.doors.first().map(|d| self.cell(lot, d.at)) else { return };
            let seen = self.reached(first);
            let mut goals: Vec<(usize, P)> = vec![];
            for d in &self.doors {
                goals.extend([d.from, d.to].into_iter().filter(|&k| k != OUT).map(|k| (k, d.at)));
            }
            goals.extend(self.stairs.map(|p| (hub, p)));
            let lost = |g: &&(usize, P)| !seen[self.cell(lot, g.1)];
            // (what is nearest to the door that cannot be reached is what stands before it)
            let far = |t: &Thing, p: P| dist(t.at, p);
            let blocks = |&(k, p): &(usize, P)| {
                let all = self.rooms[k].things.iter().enumerate().filter(|(_, t)| t.what.moves());
                all.min_by(|a, b| far(a.1, p).total_cmp(&far(b.1, p))).map(|(n, _)| (k, n))
            };
            let Some((k, n)) = goals.iter().filter(lost).find_map(blocks) else { return };
            self.rooms[k].things.remove(n);
        }
    }

    fn find_spots(&mut self, lot: &Lot, salt: u32) {
        // (a floor that is one room has no doors: from the stairs)
        let from = self.doors.first().map(|d| d.at).or(self.stairs).map_or(0, |p| self.cell(lot, p));
        let seen = self.reached(from);
        for k in 0..self.rooms.len() {
            let r = self.rooms[k].r;
            let step = 0.8f32.max((r.area() / 400.0).sqrt());
            let (n, m) = ((r.w() / step) as i32, (r.d() / step) as i32);
            let mut spots: Vec<(u32, P)> = vec![];
            for i in 0..n.max(1) {
                for j in 0..m.max(1) {
                    let own = salt ^ (k as u32 * 65_537 + (i * 1009 + j) as u32);
                    let at = (
                        r.a0 + (i as f32 + 0.5 + 0.3 * (dice(own, 240) - 0.5)) * r.w() / n.max(1) as f32,
                        r.b0 + (j as f32 + 0.5 + 0.3 * (dice(own, 241) - 0.5)) * r.d() / m.max(1) as f32,
                    );
                    let door = self.doors.iter().any(|d| dist(d.at, at) < 0.9);
                    if seen[self.cell(lot, at)] && !door && r.grown(-0.35).holds(at) {
                        // (company stands in the middle of a room rather than along its walls)
                        let far = dist(at, r.mid()) / r.w().max(r.d());
                        spots.push((((dice(own, 242) * 0.7 + far) * 1e4) as u32, at));
                    }
                }
            }
            if spots.is_empty() {
                // wherever there is room at all
                let all = (0..seen.len()).filter(|&c| seen[c]).map(|c| self.place(lot, c)).filter(|p| r.holds(*p));
                spots.extend(all.min_by(|p, q| dist(*p, r.mid()).total_cmp(&dist(*q, r.mid()))).map(|p| (0, p)));
            }
            spots.sort_by_key(|s| s.0);
            self.rooms[k].spots = spots.into_iter().map(|s| s.1).collect();
            if self.rooms[k].spots.is_empty() {
                self.rooms[k].spots.push(r.mid());
            }
        }
    }

    pub fn room_at(&self, p: P) -> Option<usize> {
        self.rooms.iter().position(|r| r.r.holds(p))
    }

    /// The way on foot from one place on this floor to another, through its doors, or straight there if none is free.
    pub fn way(&self, lot: &Lot, from: P, to: P) -> Vec<P> {
        self.reach(lot, from, to).unwrap_or_else(|| vec![from, to])
    }

    /// The same, if there is one that nothing stands in.
    pub fn reach(&self, lot: &Lot, from: P, to: P) -> Option<Vec<P>> {
        let near = |p: P| {
            let c = self.cell(lot, p);
            if self.free[c] {
                return Some(c);
            }
            let (i, j) = ((c % self.nx) as isize, (c / self.nx) as isize);
            let around = (-6..=6).flat_map(|v| (-6..=6).map(move |u| (i + u, j + v)));
            around
                .filter(|&(u, v)| u >= 0 && v >= 0 && u < self.nx as isize && v < self.ny as isize)
                .map(|(u, v)| v as usize * self.nx + u as usize)
                .filter(|&k| self.free[k])
                .min_by(|&k, &l| dist(self.place(lot, k), p).total_cmp(&dist(self.place(lot, l), p)))
        };
        let (a, b) = (near(from)?, near(to)?);
        let mut far = vec![f32::MAX; self.free.len()];
        let mut back = vec![u32::MAX; self.free.len()];
        let goal = self.place(lot, b);
        let mut open = BinaryHeap::from([(std::cmp::Reverse(0u32), a)]);
        far[a] = 0.0;
        while let Some((_, k)) = open.pop() {
            if k == b {
                break;
            }
            for (n, l) in self.around(k) {
                if far[k] + l < far[n] {
                    (far[n], back[n]) = (far[k] + l, k as u32);
                    open.push((std::cmp::Reverse(((far[n] + dist(self.place(lot, n), goal)) * 64.0) as u32), n));
                }
            }
        }
        if far[b] == f32::MAX {
            return None;
        }
        let mut all = vec![to];
        let mut k = b;
        while k != a {
            all.push(self.place(lot, k));
            k = back[k] as usize;
        }
        all.push(from);
        all.reverse();
        // straight wherever nothing is between
        let mut out = vec![from];
        let mut at = 0;
        while at + 1 < all.len() {
            let next =
                (at + 2..all.len().min(at + 60)).rev().find(|&n| self.clear(lot, all[at], all[n])).unwrap_or(at + 1);
            out.push(all[next]);
            at = next;
        }
        Some(out)
    }

    /// Whether no wall is between two places on this floor, but for its doors. From or to outside: only
    /// through a window or a door of the outer wall.
    pub fn sees(&self, lot: &Lot, p: P, q: P) -> bool {
        let door = |at: P| self.doors.iter().any(|d| dist(d.at, at) < d.wide / 2.0);
        let window = |at: P| self.windows.iter().any(|w| dist(w.at, at) < w.wide / 2.0 + 0.3);
        let within = |(_, _, a, b): &(usize, usize, P, P)| crossing(p, q, *a, *b).is_none_or(door);
        let (w, d) = (lot.w / 2.0, lot.d / 2.0);
        let c = [(-w, -d), (w, -d), (w, d), (-w, d)];
        self.walls.iter().all(within)
            && (0..4).all(|k| crossing(p, q, c[k], c[(k + 1) % 4]).is_none_or(|at| door(at) || window(at)))
    }

    /// The place at a window nearest to `own` that can be reached and from where one sees `to`, which is outside;
    /// `free`: whether nobody stands there.
    pub fn window(&self, lot: &Lot, own: P, to: P, free: &dyn Fn(P) -> bool) -> Option<P> {
        let at = self.windows.iter().flat_map(|w| {
            let (u, v) = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)][usize::from(w.side.min(3))];
            [0.0, 0.55, -0.55].map(|k| (w.at.0 - u * 0.6 + v * k, w.at.1 - v * 0.6 + u * k))
        });
        let mut at: Vec<P> = at
            .filter(|q| dist(*q, own) < 15.0 && self.walkable(lot, *q) && free(*q) && self.sees(lot, *q, to))
            .collect();
        at.sort_by(|a, b| dist(*a, own).total_cmp(&dist(*b, own)));
        at.into_iter().find(|q| self.reach(lot, own, *q).is_some())
    }

    /// Whether nothing is between two places.
    pub fn clear(&self, lot: &Lot, p: P, q: P) -> bool {
        let n = (dist(p, q) / 0.1).ceil().max(1.0) as i32;
        (0..=n).all(|k| {
            let t = k as f32 / n as f32;
            self.free[self.cell(lot, (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t))]
        })
    }

    pub fn walkable(&self, lot: &Lot, p: P) -> bool {
        self.free[self.cell(lot, p)]
    }
}
