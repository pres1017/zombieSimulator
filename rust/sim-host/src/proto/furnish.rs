//! What stands in a room, by what the engine calls it. Things are only looked at: nobody uses them,
//! and how much is on a shelf is the engine's to say.

use super::gait::P;
use super::mesh::dice;
use super::plan::{Rect, Room, WALL};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Bed,
    Cot,
    Bunk,
    WardBed,
    Dresser,
    Wardrobe,
    Nightstand,
    Sofa,
    Armchair,
    LowTable,
    Tv,
    Books,
    Dining,
    Counter,
    Sink,
    Stove,
    Fridge,
    Toilet,
    Bath,
    Basin,
    Desk,
    Files,
    /// Goods to both sides, in the middle of a shop.
    Rack,
    /// Goods against a wall.
    Shelves,
    /// Medicine behind the counter, guns on the wall.
    Medicine,
    Guns,
    Till,
    Cooler,
    Seats,
    Crates,
    Machine,
    Pew,
    Altar,
    Pupil,
    Board,
    Bars,
    Engine,
    Stairs,
    Plant,
    Rug,
}

impl What {
    /// Can be stepped on.
    pub fn flat(self) -> bool {
        self == What::Rug
    }

    /// May be left out if it stands in the way.
    pub fn moves(self) -> bool {
        !matches!(self, What::Rug | What::Stairs)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thing {
    pub what: What,
    pub at: P,
    /// Along the wall it stands against, and out from it, m.
    pub wide: f32,
    pub deep: f32,
    /// That wall: 0 the front, 1 the right, 2 the back, 3 the left.
    pub side: u8,
}

impl Thing {
    pub fn ground(&self) -> Rect {
        let (w, d) = if self.side.is_multiple_of(2) { (self.wide, self.deep) } else { (self.deep, self.wide) };
        Rect::about(self.at, w, d)
    }

    /// Radians to turn something that has its back to the back wall.
    pub fn turn(&self) -> f32 {
        use std::f32::consts::{FRAC_PI_2, PI};
        [PI, -FRAC_PI_2, 0.0, FRAC_PI_2][usize::from(self.side % 4)]
    }

    /// Within the building, a place given as along it and out from its back.
    pub fn at(&self, along: f32, out: f32) -> P {
        let (s, c) = self.turn().sin_cos();
        let (x, y) = (along, self.deep / 2.0 - out);
        (self.at.0 + x * c - y * s, self.at.1 + x * s + y * c)
    }
}

struct Fit<'a> {
    room: &'a mut Room,
    keep: &'a [Rect],
    salt: u32,
    n: u32,
}

impl Fit<'_> {
    fn dice(&mut self) -> f32 {
        self.n += 1;
        dice(self.salt, 300 + self.n)
    }

    fn fits(&self, t: &Thing, room: f32) -> bool {
        let g = t.ground();
        let r = self.room.r.grown(-WALL + 0.005);
        g.a0 >= r.a0
            && g.b0 >= r.b0
            && g.a1 <= r.a1
            && g.b1 <= r.b1
            && !self.keep.iter().any(|k| k.meets(&g))
            && !self.room.things.iter().any(|o| !o.what.flat() && o.ground().grown(room).meets(&g))
    }

    /// Against a wall, from a corner on.
    fn wall(&mut self, what: What, wide: f32, deep: f32, sides: &[u8]) -> Option<Thing> {
        self.along(what, wide, deep, sides, false)
    }

    /// Against a wall, as near to its middle as there is room.
    fn amid(&mut self, what: What, wide: f32, deep: f32, sides: &[u8]) -> Option<Thing> {
        self.along(what, wide, deep, sides, true)
    }

    fn along(&mut self, what: What, wide: f32, deep: f32, sides: &[u8], amid: bool) -> Option<Thing> {
        let first = (self.dice() * sides.len() as f32) as usize;
        let from_end = self.dice() < 0.5;
        let r = self.room.r.grown(-WALL);
        for k in 0..sides.len() {
            let side = sides[(first + k) % sides.len()];
            let l = if side.is_multiple_of(2) { r.w() } else { r.d() };
            let steps = ((l - wide) / 0.25).floor();
            for s in 0..=steps.max(-1.0) as i32 {
                let t = (s as f32 * 0.25).min(l - wide) + wide / 2.0;
                let t = match (amid, from_end) {
                    (true, _) => l / 2.0 + if s % 2 == 0 { 0.125 } else { -0.125 } * (s + 1) as f32,
                    (_, true) => l - t,
                    _ => t,
                };
                let at = match side {
                    0 => (r.a0 + t, r.b0 + deep / 2.0),
                    1 => (r.a1 - deep / 2.0, r.b0 + t),
                    2 => (r.a0 + t, r.b1 - deep / 2.0),
                    _ => (r.a0 + deep / 2.0, r.b0 + t),
                };
                let thing = Thing { what, at, wide, deep, side };
                if self.fits(&thing, 0.02) {
                    self.room.things.push(thing);
                    return Some(thing);
                }
            }
        }
        None
    }

    fn any(&mut self, what: What, wide: f32, deep: f32) -> Option<Thing> {
        self.wall(what, wide, deep, &[0, 1, 2, 3])
    }

    /// As near to a place as there is room for it.
    fn by(&mut self, what: What, wide: f32, deep: f32, side: u8, near: P, room: f32) -> Option<Thing> {
        let mut best: Option<(f32, Thing)> = None;
        let r = self.room.r;
        for i in 0..=(r.w() / 0.3) as i32 {
            for j in 0..=(r.d() / 0.3) as i32 {
                let at = (r.a0 + i as f32 * 0.3, r.b0 + j as f32 * 0.3);
                let far = super::gait::dist(at, near);
                let t = Thing { what, at, wide, deep, side };
                if best.is_none_or(|b| far < b.0) && self.fits(&t, room) {
                    best = Some((far, t));
                }
            }
        }
        let t = best?.1;
        self.room.things.push(t);
        Some(t)
    }

    /// Row upon row, with aisles between, clear of the walls.
    #[allow(clippy::too_many_arguments)]
    fn rows(&mut self, what: What, wide: f32, deep: f32, aisle: f32, gap: f32, side: u8, most: usize) {
        let r = self.room.r.grown(-1.15);
        let (l, across) = if side.is_multiple_of(2) { (r.w(), r.d()) } else { (r.d(), r.w()) };
        let (n, m) = (((l + gap) / (wide + gap)).floor(), ((across + aisle) / (deep + aisle)).floor());
        if n < 1.0 || m < 1.0 {
            return;
        }
        let (u0, v0) = ((l - n * (wide + gap) + gap) / 2.0, (across - m * (deep + aisle) + aisle) / 2.0);
        let mut left = most;
        for j in 0..m as i32 {
            for i in 0..n as i32 {
                let (u, v) = (u0 + i as f32 * (wide + gap) + wide / 2.0, v0 + j as f32 * (deep + aisle) + deep / 2.0);
                let at = if side.is_multiple_of(2) { (r.a0 + u, r.b0 + v) } else { (r.a0 + v, r.b0 + u) };
                let t = Thing { what, at, wide, deep, side };
                if left > 0 && self.fits(&t, 0.02) {
                    left -= 1;
                    self.room.things.push(t);
                }
            }
        }
    }

    fn longer(&self) -> u8 {
        u8::from(self.room.r.w() < self.room.r.d())
    }

    fn beds(&mut self, what: What, wide: f32, deep: f32, n: usize) {
        for _ in 0..n {
            if self.any(what, wide, deep).is_none() {
                return;
            }
        }
    }

    /// Something to step on, under what is there already.
    fn rug(&mut self, at: P, wide: f32, deep: f32, side: u8) {
        let rug = Thing { what: What::Rug, at, wide, deep, side };
        let (g, r) = (rug.ground(), self.room.r.grown(-0.3));
        if g.a0 >= r.a0 && g.b0 >= r.b0 && g.a1 <= r.a1 && g.b1 <= r.b1 {
            self.room.things.insert(0, rug);
        }
    }

    fn living(&mut self) {
        let area = self.room.r.area();
        let tv = self.amid(What::Tv, 1.4, 0.5, &[0, 1, 2, 3]);
        if let Some(t) = tv {
            // the sofa across from it, away from the wall if there is room for that
            let (back, before) = ((t.side + 2) % 4, t.at(0.0, 3.1));
            let deep = if t.side.is_multiple_of(2) { self.room.r.d() } else { self.room.r.w() };
            let s = if deep > 4.6 { self.by(What::Sofa, 2.1, 0.95, back, before, 0.2) } else { None };
            let s = s.or_else(|| self.wall(What::Sofa, 2.0, 0.9, &[back, (t.side + 1) % 4, (t.side + 3) % 4]));
            if let Some(s) = s {
                let mid = s.at(0.0, 1.55);
                self.by(What::LowTable, 1.1, 0.6, s.side, mid, 0.2);
                self.rug(mid, 3.0, 2.0, s.side);
                if area > 20.0 {
                    self.by(What::Armchair, 0.95, 0.95, (s.side + 1) % 4, s.at(-1.9, 1.4), 0.25);
                }
            }
        }
        self.any(What::Books, 1.2, 0.35);
        self.any(What::Plant, 0.45, 0.45);
        if area > 32.0 {
            let far = tv.map_or(self.room.r.mid(), |t| {
                let m = self.room.r.mid();
                (2.0 * m.0 - t.at.0, 2.0 * m.1 - t.at.1)
            });
            if let Some(t) = self.by(What::Dining, 1.6, 2.1, self.longer(), far, 0.5) {
                self.rug(t.at, 2.8, 2.9, t.side);
            }
            self.any(What::Books, 1.2, 0.35);
            self.any(What::Dresser, 1.3, 0.5);
        }
        if area > 55.0 {
            self.any(What::Desk, 1.3, 1.2);
            self.any(What::Sofa, 1.8, 0.9);
            self.any(What::Books, 1.2, 0.35);
            self.any(What::Plant, 0.45, 0.45);
        }
    }

    fn kitchen(&mut self) {
        let area = self.room.r.area();
        if let Some(c) = self.amid(What::Sink, 1.7, 0.65, &[0, 1, 2, 3]) {
            let on = [c.side];
            let near = [c.side, (c.side + 1) % 4, (c.side + 3) % 4];
            for (what, w, d) in [(What::Counter, 1.0, 0.65), (What::Stove, 0.75, 0.65), (What::Fridge, 0.8, 0.75)] {
                // (one beside the other)
                let by = c.at(0.0, d / 2.0);
                let beside = self.by(what, w, d, c.side, by, 0.0).filter(|t| {
                    let r = self.room.r.grown(-WALL - 0.12);
                    let g = t.ground();
                    let on_wall = [g.b0 < r.b0, g.a1 > r.a1, g.b1 > r.b1, g.a0 < r.a0][usize::from(c.side)];
                    if !on_wall {
                        self.room.things.pop();
                    }
                    on_wall
                });
                if beside.is_none() && self.wall(what, w, d, &on).is_none() {
                    self.wall(what, w, d, &near);
                }
            }
            self.wall(What::Counter, 1.4, 0.65, &near);
        }
        if area > 11.0 {
            self.by(What::Dining, 1.6, 2.1, self.longer(), self.room.r.mid(), 0.35);
        }
        if area > 30.0 {
            self.any(What::Counter, 2.0, 0.65);
            self.any(What::Shelves, 1.4, 0.45);
            self.any(What::Plant, 0.45, 0.45);
        }
    }

    fn bath(&mut self, tub: bool) {
        if tub {
            self.any(What::Bath, 1.7, 0.75);
        }
        self.any(What::Toilet, 0.5, 0.7);
        self.any(What::Basin, 0.6, 0.45);
        if self.room.r.area() > 9.0 {
            self.any(What::Wardrobe, 0.8, 0.45);
            self.rug(self.room.r.mid(), 1.3, 0.8, self.longer());
        }
    }

    fn bedroom(&mut self, big: bool) {
        let area = self.room.r.area();
        let all = [0, 1, 2, 3];
        let bed = if big { self.amid(What::Bed, 1.6, 2.05, &all) } else { None };
        let bed = bed.or_else(|| self.any(What::Cot, 1.0, 2.0));
        if let Some(b) = bed {
            for s in [-1.0, 1.0] {
                self.by(What::Nightstand, 0.45, 0.45, b.side, b.at(s * (b.wide / 2.0 + 0.28), 0.25), 0.0);
            }
            if area > 12.0 {
                self.rug(b.at(0.0, 2.2), b.wide + 1.2, 1.6, b.side);
            }
        }
        if !big && area > 9.0 {
            self.any(What::Cot, 1.0, 2.0);
        }
        self.any(What::Dresser, 1.2, 0.5);
        if area > 11.0 {
            self.any(What::Wardrobe, 1.1, 0.6);
        }
        if area > 20.0 {
            self.any(What::Desk, 1.3, 1.2);
            self.any(What::Armchair, 0.9, 0.9);
            self.any(What::Books, 1.2, 0.35);
        }
        if area > 34.0 {
            self.any(What::Sofa, 1.8, 0.9);
            self.any(What::Wardrobe, 1.1, 0.6);
            self.any(What::Plant, 0.45, 0.45);
        }
    }

    fn offices(&mut self) {
        let area = self.room.r.area();
        if area > 34.0 {
            let side = self.longer();
            self.rows(What::Desk, 1.4, 1.3, 1.1, 0.9, side, 24);
        } else {
            self.any(What::Desk, 1.4, 1.3);
        }
        self.any(What::Files, 1.0, 0.55);
        if area > 14.0 {
            self.any(What::Books, 1.2, 0.35);
        }
        self.any(What::Plant, 0.45, 0.45);
    }

    fn stores(&mut self, what: What) {
        let area = self.room.r.area();
        for _ in 0..((area / 5.0) as usize).clamp(1, 10) {
            self.any(what, 1.8, 0.5);
        }
        if area > 16.0 {
            self.rows(What::Crates, 1.2, 1.2, 1.4, 0.9, 0, 12);
        }
    }

    fn shop(&mut self) {
        // the till near the front, shelves behind it
        let r = self.room.r;
        let front = (r.mid().0 + r.w() * 0.25, r.b0 + 2.0);
        self.by(What::Till, 2.0, 0.8, 0, front, 0.6);
        for _ in 0..((r.w() + r.d()) / 4.0) as usize {
            self.wall(What::Shelves, 2.0, 0.5, &[1, 2, 3]);
        }
        let side = if r.w() > r.d() { 1 } else { 0 };
        self.rows(What::Rack, 3.0, 0.9, 1.3, 1.2, side, 60);
    }
}

/// Puts into a room what belongs there. `up`: it has the stairs, and whether they lead on up; then
/// the foot of them is what comes back.
pub fn furnish(kind: i8, room: &mut Room, keep: &[Rect], up: Option<bool>, salt: u32) -> Option<P> {
    use What::*;
    let name = room.name.clone();
    let area = room.r.area();
    let mut f = Fit { room, keep, salt, n: 0 };
    let stairs = up.map(|_| {
        let all = f.any(Stairs, 2.8, 1.1).or_else(|| f.any(Stairs, 1.8, 0.9)).or_else(|| f.any(Stairs, 1.4, 0.6));
        // (where there is no room for any they are beyond the end of the hall)
        let (r, end) = (f.room.r, 0.5);
        let beyond = if r.w() > r.d() { (r.a0 + end, r.mid().1) } else { (r.mid().0, r.b0 + end) };
        all.map_or(beyond, |t| t.at(t.wide / 2.0 - 0.4, t.deep + 0.35))
    });
    let home = matches!(kind, 0..=3 | 20);
    match name.as_str() {
        "living room" => f.living(),
        "kitchen" => f.kitchen(),
        "bathroom" => f.bath(true),
        "half bath" | "restroom" => f.bath(false),
        "main bedroom" | "bedroom" => f.bedroom(true),
        n if n.ends_with("bedroom") => f.bedroom(false),
        n if n.starts_with("apartment") => {
            f.bedroom(true);
            f.any(Sink, 1.6, 0.65);
            f.any(Stove, 0.75, 0.65);
            f.any(Fridge, 0.8, 0.75);
            f.any(Sofa, 2.0, 0.9);
        }
        n if n.starts_with("room ") => {
            f.beds(Bed, 1.5, 2.0, 2);
            f.any(Tv, 1.3, 0.45);
            f.bath(true);
        }
        n if n.starts_with("resident room") => {
            f.beds(WardBed, 1.0, 2.1, 2);
            f.any(Dresser, 1.2, 0.5);
            f.any(Armchair, 0.9, 0.9);
        }
        "attic" => {
            for _ in 0..(area / 9.0) as usize {
                f.any(Crates, 1.2, 1.0);
            }
        }
        "mudroom" => {
            f.any(Wardrobe, 1.1, 0.5);
            f.any(Counter, 1.4, 0.6);
        }
        "emergency room" | "patient rooms" | "operating room" => {
            f.beds(WardBed, 1.0, 2.1, ((area / 14.0) as usize).clamp(2, 14));
            f.any(Medicine, 2.0, 0.5);
            f.rows(WardBed, 1.0, 2.1, 2.0, 2.2, 0, 24);
        }
        n if n.starts_with("ward") => {
            f.beds(WardBed, 1.0, 2.1, ((area / 9.0) as usize).clamp(2, 24));
            f.any(Medicine, 1.6, 0.5);
            f.rows(WardBed, 1.0, 2.1, 1.8, 1.6, 0, 24);
        }
        n if n.starts_with("exam") => {
            f.any(WardBed, 1.0, 2.1);
            f.any(Basin, 0.6, 0.45);
            f.any(Medicine, 1.2, 0.45);
        }
        "nurse's office" => {
            f.beds(WardBed, 1.0, 2.1, 2);
            f.any(Desk, 1.4, 1.3);
        }
        "waiting room" | "lobby" | "front desk" => {
            f.any(Till, 2.4, 0.8);
            for _ in 0..((area / 12.0) as usize).clamp(2, 14) {
                f.any(Seats, 2.4, 0.65);
            }
            f.rows(Seats, 2.4, 0.65, 2.0, 1.4, 0, 12);
            f.any(Plant, 0.45, 0.45);
        }
        "nurses' station" => {
            f.any(Till, 2.4, 0.8);
            f.any(Desk, 1.4, 1.3);
            f.any(Files, 1.0, 0.55);
        }
        "pharmacy" | "dispensary" => {
            for _ in 0..((area / 5.0) as usize).clamp(2, 8) {
                f.any(Medicine, 1.8, 0.5);
            }
            f.any(Till, 1.8, 0.7);
        }
        "gun vault" | "armory" => {
            for _ in 0..((area / 5.0) as usize).clamp(2, 6) {
                f.any(Guns, 1.8, 0.4);
            }
            f.any(Crates, 1.1, 0.9);
        }
        "shop floor" | "sales floor" | "store" | "showroom" => f.shop(),
        "walk-in cooler" | "cold store" => {
            for _ in 0..((area / 5.0) as usize).clamp(1, 6) {
                f.any(Shelves, 1.8, 0.5);
            }
        }
        "stockroom" | "storage" | "supply room" | "supply closet" | "linen room" | "janitor's closet" | "tool crib" => {
            f.stores(Shelves);
        }
        "dining room" | "cafeteria" | "break room" | "fellowship hall" => {
            f.any(Counter, 2.4, 0.65);
            f.any(Fridge, 0.8, 0.75);
            let side = f.longer();
            f.rows(Dining, 1.6, 2.1, 0.8, 1.0, side, 40);
        }
        "gym" => {
            for _ in 0..6 {
                f.any(Seats, 2.4, 0.65);
            }
        }
        n if n.starts_with("classroom") => {
            f.wall(Board, 3.0f32.min(f.room.r.w().min(f.room.r.d()) - 0.6), 0.1, &[1]);
            f.any(Desk, 1.4, 1.3);
            f.rows(Pupil, 0.7, 1.1, 0.75, 0.7, 1, 30);
            f.any(Books, 1.2, 0.35);
        }
        "nave" => {
            f.wall(Altar, 2.2, 1.0, &[2]);
            f.rows(Pew, 3.2, 0.7, 0.75, 1.5, 2, 40);
        }
        "choir loft" => f.rows(Pew, 3.2, 0.7, 0.9, 1.5, 2, 10),
        "holding cells" => {
            f.any(Bars, 3.0, 0.1);
            f.beds(Cot, 0.9, 2.0, 4);
            f.any(Toilet, 0.5, 0.7);
        }
        "bunk room" | "bunker" => {
            f.beds(Bunk, 1.0, 2.0, ((area / 9.0) as usize).clamp(1, 8));
            f.any(Wardrobe, 1.1, 0.6);
            if name == "bunker" {
                f.any(Shelves, 1.8, 0.5);
            }
        }
        "apparatus bay" => {
            f.rows(Engine, 2.6, 7.6, 2.0, 1.8, 0, 3);
            f.any(Shelves, 1.8, 0.5);
        }
        "factory floor" => {
            let side = f.longer();
            f.rows(Machine, 3.2, 1.8, 2.4, 2.0, side, 30);
            f.stores(Crates);
        }
        "warehouse" | "loading dock" | "mezzanine" => {
            let side = f.longer();
            if name == "warehouse" {
                f.rows(Rack, 3.0, 1.1, 2.2, 1.2, side, 60);
            }
            f.stores(Crates);
        }
        "shed" | "boathouse" | "main room" | "back room" => {
            f.any(Counter, 1.6, 0.6);
            f.any(Shelves, 1.8, 0.5);
            if area > 40.0 {
                f.stores(Crates);
            }
        }
        "conference room" => {
            f.by(Dining, 1.6, 2.1, f.longer(), f.room.r.mid(), 0.4);
            f.any(Board, 2.0, 0.1);
        }
        "apartment upstairs" => {
            f.bedroom(true);
            f.any(Sofa, 2.0, 0.9);
        }
        "studio" | "transmitter room" => {
            f.any(Desk, 1.4, 1.3);
            f.any(Files, 1.0, 0.55);
            f.any(Files, 1.0, 0.55);
        }
        "day room" => {
            f.living();
            f.any(Dining, 1.6, 2.1);
        }
        n if n.contains("office") => f.offices(),
        _ if home => {
            f.any(Plant, 0.45, 0.45);
        }
        // halls, landings, corridors
        _ if area > 14.0 => {
            f.any(Seats, 2.4, 0.65);
            f.any(Plant, 0.45, 0.45);
        }
        _ => {}
    }
    let mut beds = vec![];
    for t in &f.room.things {
        // (heads to the wall; a pair in a double bed, two in a bunk)
        let head = t.turn() + std::f32::consts::FRAC_PI_2;
        match t.what {
            Bed => beds.extend([-0.37, 0.37].map(|a| (t.at(a, 1.0), head))),
            Cot | WardBed | Bunk => beds.push((t.at(0.0, 1.0), head)),
            _ => {}
        }
    }
    let mut seats = vec![];
    for t in &f.room.things {
        let out = t.turn() - std::f32::consts::FRAC_PI_2;
        let into = t.turn() + std::f32::consts::FRAC_PI_2;
        let (w, d) = (t.wide, t.deep);
        match t.what {
            Sofa => seats.extend([-w * 0.2, w * 0.2].map(|x| (t.at(x, 0.52), out))),
            Armchair => seats.push((t.at(0.0, 0.52), out)),
            Dining => seats.extend(
                [-w * 0.25, w * 0.25]
                    .iter()
                    .flat_map(|&x| [(t.at(x, d / 2.0 + 0.72), into), (t.at(x, d / 2.0 - 0.72), out)]),
            ),
            Desk => seats.push((t.at(0.0, d - 0.3), into)),
            Seats => {
                let n = (w / 0.6).floor().max(1.0);
                seats.extend((0..n as i32).map(|k| (t.at((k as f32 + 0.5) / n * w - w / 2.0, 0.38), out)));
            }
            Pew => seats.extend([-1.1, 0.0, 1.1].map(|x| (t.at(x, d / 2.0 + 0.04), into))),
            Pupil => seats.push((t.at(0.0, d / 2.0 + 0.26), into)),
            _ => {}
        }
    }
    f.room.beds = beds;
    f.room.seats = seats;
    stairs
}
