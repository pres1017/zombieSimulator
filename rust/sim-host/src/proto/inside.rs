//! One floor of a building with its roof off: floors, walls, doors, windows and what stands about,
//! as a mesh. Walls that would hide the rooms are cut low; those behind stand as high as they are.

use sim_core::tick::rooms::{BED, BIG, HUB};

use super::build::opening as op;
use super::furnish::{Thing, What};
use super::gait::{dist, P};
use super::mesh::{dice, hex, mode, pick, plain, shade, surface as sf, Frame, Look, Mesh, Rgb};
use super::plan::{Door, Plan, Rect, Room, OUT, WALL};

/// How high walls are left that would hide what is behind them, m.
pub const LOW: f32 = 1.05;
const TALL: f32 = 2.7;
const BOARDS: f32 = 16.0;
const BROKEN: f32 = 17.0;
const CAP: Rgb = [0.90, 0.86, 0.78];
const WOOD: Rgb = [0.56, 0.40, 0.27];
const METAL: Rgb = [0.62, 0.65, 0.66];
const WHITE: Rgb = [0.90, 0.90, 0.87];

/// How things stand in there, as the engine has it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// Its people have made it stronger; somebody or something has broken in.
    pub boards: u8,
    pub breached: bool,
    /// Each room of the floor: its doors are shut, and something is pushed against them.
    pub shut: Vec<bool>,
    pub barred: Vec<bool>,
    /// 255 as on an ordinary day to 0 for nothing left.
    pub stock: u8,
    /// Where somebody lies.
    pub fallen: Vec<P>,
    /// Which way in was broken: a window (by its number), or the front door.
    pub broken: Option<usize>,
}

fn floor_of(kind: i8, r: &Room, b: u32) -> Look {
    let wood = [0xb98a5e, 0xa87850, 0xc49a6c, 0x94683f];
    let rug = [0x8d8474, 0x7a8290, 0x94786c, 0x7d8a78, 0xa3957c];
    let name = r.name.as_str();
    match () {
        _ if matches!(name, "bathroom" | "half bath" | "restroom") => plain(sf::TILES, hex(0xd2d8d4)),
        _ if name == "walk-in cooler" || name == "cold store" => plain(sf::TILES, hex(0xb8c4cc)),
        _ if matches!(kind, 0..=3 | 20) => match () {
            _ if name == "kitchen" => plain(sf::CHECKS, hex(pick(&[0xd8c4a0, 0xc9cfc8, 0xd6b8a0], b, 251))),
            _ if name == "mudroom" => plain(sf::SLABS, hex(0xa89c8a)),
            _ if name == "stairwell" || name == "walkway" => plain(sf::SLABS, hex(0xb0aaa0)),
            _ if r.flags & BED != 0 && dice(b, 252) < 0.6 => plain(sf::CARPET, hex(pick(&rug, b, 253))),
            _ => plain(sf::FLOORBOARDS, hex(pick(&wood, b, 254))),
        },
        _ if matches!(kind, 8..=10 | 21) => match name {
            "gym" => plain(sf::FLOORBOARDS, hex(0xd0a468)),
            "hallway" | "cafeteria" if kind == 10 => plain(sf::CHECKS, shade(colors(b).1, 1.25)),
            _ if kind == 21 && r.flags & (BED | HUB | BIG) != 0 => {
                plain(sf::CARPET, hex(pick(&[0xb8a090, 0x9caca2, 0xb4a486], b, 264)))
            }
            _ => plain(sf::VINYL, hex(if kind == 10 { 0xcfc3a4 } else { 0xc4d0cc })),
        },
        _ if kind == 11 && name == "fellowship hall" => plain(sf::VINYL, hex(0xcbbf9e)),
        _ if kind == 11 => plain(sf::FLOORBOARDS, hex(0xa9764a)),
        _ if matches!(kind, 13 | 14 | 16 | 22) || matches!(name, "stockroom" | "storage" | "loading dock") => {
            plain(sf::SLABS, hex(0x9c9a94))
        }
        _ if kind == 23 => plain(sf::DIRT, hex(0x9a7c5c)),
        _ if kind == 24 => plain(sf::FLOORBOARDS, hex(0x94714c)),
        _ if name == "kitchen" => plain(sf::TILES, hex(0xc8c4b8)),
        _ if name.contains("office") => plain(sf::CARPET, hex(0x7f8794)),
        _ if kind == 18 => plain(sf::CHECKS, hex(0xd0b8a0)),
        _ => plain(sf::VINYL, hex(pick(&[0xd2c8b0, 0xc6c8bc, 0xccbca4], b, 255))),
    }
}

fn wall_of(kind: i8, r: &Room, b: u32, k: usize) -> Look {
    let home = [0xd9cdb4, 0xc4ccb8, 0xd8c0a8, 0xb8c6cc, 0xd6cfa8, 0xcdb6b0];
    let c = match () {
        _ if matches!(r.name.as_str(), "bathroom" | "half bath" | "restroom") => 0xc4d4d2,
        _ if matches!(kind, 0..=3 | 20) => pick(&home, b.wrapping_add(k as u32 * 97), 256),
        _ if matches!(kind, 8 | 9 | 21) => 0xcfdad4,
        _ if kind == 10 => 0xd8ccaa,
        _ if matches!(kind, 13 | 14 | 16) => 0xb4b2aa,
        _ => pick(&[0xd8d0bc, 0xcdd0c6, 0xd2c4b0], b, 257),
    };
    plain(if matches!(kind, 23 | 24) { sf::BOARDS } else { sf::PLASTER }, hex(c))
}

/// The two colors of a school: of its lockers and doors, and the lighter one with it.
fn colors(b: u32) -> (Rgb, Rgb) {
    let (a, c) = pick(
        &[(0xa63c3c, 0xc8b48c), (0x3f68a4, 0xb8bcc0), (0x468a60, 0xc6bc94), (0x7a54a0, 0xc0b8b4), (0xc88034, 0xb8b0a0)],
        b,
        259,
    );
    (hex(a), hex(c))
}

/// How the lower part of a wall is painted where it is not as the rest: up to what height, m, and in what.
fn dado(kind: i8, r: &Room, b: u32) -> Option<(f32, Look)> {
    if matches!(r.name.as_str(), "bathroom" | "half bath" | "restroom") {
        return None;
    }
    Some(match kind {
        10 => (0.72, plain(sf::PLASTER, colors(b).0)),
        8 | 9 => (0.62, plain(sf::PLASTER, hex(pick(&[0x6fa09a, 0x7c9cb0, 0x8fae92], b, 262)))),
        21 => (0.62, plain(sf::BOARDS, hex(0xa88a68))),
        11 => (0.86, plain(sf::BOARDS, hex(0x7c5636))),
        2 if !r.is(BED) => (0.74, plain(sf::BOARDS, hex(pick(&[0xd2ccb8, 0x9fae98, 0xb08c64], b, 263)))),
        _ => return None,
    })
}

struct Maker<'a> {
    m: Mesh,
    /// The building, not of the shader's concern (its own windows are drawn as they are here).
    f: Frame,
    p: &'a Plan,
    st: &'a State,
    /// The height of the floor.
    y: f32,
    salt: u32,
    /// The refined treatment: the corners darker, and nothing quite in line.
    refined: bool,
}

/// Which sides of a building have their backs to a camera turned by `yaw`, front first: they
/// stand behind the rooms.
pub fn behind(p: &Plan, yaw: f32) -> [bool; 4] {
    let away = (-yaw.sin(), yaw.cos());
    let (s, c) = p.lot.angle.sin_cos();
    [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)]
        .map(|(a, b): (f32, f32)| (a * c - b * s) * away.0 + (a * s + b * c) * away.1 > 0.0)
}

/// A floor of a building; its middle is the mesh's origin.
pub fn draw(p: &Plan, floor: usize, st: &State, behind: [bool; 4], refined: bool) -> Mesh {
    let f = Frame { x: 0.0, y: 0.0, angle: p.lot.angle, id: -1.0 };
    let mut d = Maker { m: Mesh::default(), f, p, st, y: p.level(floor), salt: p.b ^ (floor as u32) << 20, refined };
    d.floors(floor);
    let walls = d.m.col.len();
    d.partitions(floor);
    d.outer(floor, behind);
    if refined {
        d.footed(walls);
        d.lying_about(floor);
    }
    for (k, r) in p.storeys[floor].rooms.iter().enumerate() {
        for (n, t) in r.things.iter().enumerate() {
            let from = d.m.col.len();
            d.thing(t, (k * 64 + n) as u32);
            if refined && !t.what.flat() {
                d.footed(from);
            }
        }
    }
    d.m
}

impl Maker<'_> {
    fn flat(&mut self, r: Rect, h: f32, l: Look) {
        self.f.flat(&mut self.m, (r.a0, r.b0), (r.a1, r.b1), self.y + h, l);
    }

    fn floors(&mut self, floor: usize) {
        let s = &self.p.storeys[floor];
        for r in &s.rooms {
            let l = floor_of(self.p.kind, r, self.p.b);
            if self.refined {
                self.worn(r.r, l);
            } else {
                self.flat(r.r, 0.0, l);
            }
            // shade along the walls, and under what stands there
            for t in r.things.iter().filter(|t| {
                !t.what.flat() && !matches!(t.what, What::Bars | What::Board | What::Poster | What::Drape | What::Cross)
            }) {
                let g = t.ground().grown(0.10);
                let g = Rect { a0: g.a0.max(r.r.a0), b0: g.b0.max(r.r.b0), a1: g.a1.min(r.r.a1), b1: g.b1.min(r.r.b1) };
                self.flat(g, 0.008, Look { col: shade(l.col, 0.62), ..l });
            }
        }
        for (k, at) in self.st.fallen.iter().enumerate() {
            let own = self.salt ^ (k as u32 * 7);
            let c = [0.30, 0.06, 0.05];
            for n in 0..5 {
                let r = 0.62 - 0.1 * n as f32;
                let (u, v) = (dice(own, 260 + n) - 0.5, dice(own, 270 + n) - 0.5);
                let g = Rect::about((at.0 + u * 0.9, at.1 + v * 0.9), r * 1.5, r);
                self.flat(g, 0.012 + 0.001 * n as f32, plain(sf::STUCCO, shade(c, 0.9 + 0.05 * n as f32)));
            }
        }
    }

    /// A floor that is lighter where one walks and dark along its walls, darkest in the corners.
    fn worn(&mut self, r: Rect, l: Look) {
        let e = (r.w().min(r.d()) * 0.34).min(1.1);
        let (a, b) = ([r.a0, r.a0 + e, r.a1 - e, r.a1], [r.b0, r.b0 + e, r.b1 - e, r.b1]);
        let deep = |i: usize| if i == 0 || i == 3 { 0.66 } else { 1.0 };
        for i in 0..3 {
            for j in 0..3 {
                let c = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
                self.f.sheet(&mut self.m, c.map(|(i, j)| (a[i], b[j])), self.y, l);
                let n = self.m.col.len();
                for (k, (i, j)) in c.into_iter().enumerate() {
                    let how = deep(i) * deep(j);
                    self.m.col[n - 4 + k] = [l.col[0] * how, l.col[1] * how, l.col[2] * how, 1.0];
                }
            }
        }
    }

    /// What was added since `from` stands on the floor: less light comes to its lower parts.
    fn footed(&mut self, from: usize) {
        for k in from..self.m.col.len() {
            let how = 0.68 + 0.32 * ((self.m.pos[k][1] - self.y) / 0.9).clamp(0.0, 1.0);
            for c in &mut self.m.col[k][..3] {
                *c *= how;
            }
        }
    }

    /// A piece of wall as thick as walls are, from `p` to `q`, `h0` to `h1`, a side in each room's paint.
    fn slab(&mut self, p: P, q: P, h0: f32, h1: f32, right: Look, left: Look) {
        let l = dist(p, q);
        if l < 0.02 {
            return;
        }
        let (x, y) = ((q.1 - p.1) / l * WALL, (p.0 - q.0) / l * WALL);
        let (a, b, c, d) = ((p.0 + x, p.1 + y), (q.0 + x, q.1 + y), (q.0 - x, q.1 - y), (p.0 - x, p.1 - y));
        let (h0, h1) = (self.y + h0, self.y + h1);
        let one = (1.0, 1.0);
        let cap = plain(sf::PLAIN, CAP);
        self.f.wall(&mut self.m, a, b, h0, h1, one, right);
        self.f.wall(&mut self.m, c, d, h0, h1, one, left);
        self.f.wall(&mut self.m, b, c, h0, h1, one, cap);
        self.f.wall(&mut self.m, d, a, h0, h1, one, cap);
        self.f.sheet(&mut self.m, [a, b, c, d], h1, cap);
    }

    /// A wall whose lower part may be painted otherwise on either side.
    fn painted(&mut self, p: P, q: P, h: f32, right: (Look, usize), left: (Look, usize), rooms: &[Room]) {
        self.slab(p, q, 0.0, h, right.0, left.0);
        let l = dist(p, q);
        if l < 0.02 {
            return;
        }
        for (k, right) in [(right.1, true), (left.1, false)] {
            let Some((high, look)) = dado(self.p.kind, &rooms[k], self.p.b) else { continue };
            let out = if right { WALL + 0.012 } else { -WALL - 0.012 };
            let (x, y) = ((q.1 - p.1) / l * out, (p.0 - q.0) / l * out);
            let (a, b) = ((p.0 + x, p.1 + y), (q.0 + x, q.1 + y));
            let (a, b) = if right { (a, b) } else { (b, a) };
            self.dado(a, b, high.min(h - 0.05), look);
        }
    }

    fn dado(&mut self, a: P, b: P, high: f32, look: Look) {
        self.f.wall(&mut self.m, a, b, self.y, self.y + high, (1.0, 1.0), look);
        let rail = plain(sf::PLAIN, shade(look.col, 0.6));
        self.f.wall(&mut self.m, a, b, self.y + high, self.y + high + 0.05, (1.0, 1.0), rail);
    }

    fn partitions(&mut self, floor: usize) {
        let s = &self.p.storeys[floor];
        let paint: Vec<Look> = s.rooms.iter().enumerate().map(|(k, r)| wall_of(self.p.kind, r, self.p.b, k)).collect();
        for &(i, j, p, q) in &s.walls {
            let l = dist(p, q);
            let on = |t: f32| (p.0 + (q.0 - p.0) * t / l, p.1 + (q.1 - p.1) * t / l);
            // (to the right of a wall that runs to the back is the room with the greater a)
            let upright = p.0 == q.0;
            let (ri, rj) = (s.rooms[i].r.mid(), s.rooms[j].r.mid());
            let i_right = if upright { ri.0 > rj.0 } else { ri.1 < rj.1 };
            let (right, left) = if i_right { ((paint[i], i), (paint[j], j)) } else { ((paint[j], j), (paint[i], i)) };
            let mut at = 0.0;
            // (within a room there are many such walls)
            let on_it = |d: &Door| i != j || dist(p, d.at) + dist(d.at, q) < l + 0.01;
            for d in s.doors.iter().filter(|d| (d.from, d.to) == (i, j) && on_it(d)) {
                let t = dist(p, d.at);
                self.painted(on(at), on(t - d.wide / 2.0), LOW, right, left, &s.rooms);
                at = t + d.wide / 2.0;
                if !d.open {
                    let (shut, barred) = [i, j].iter().fold((false, false), |a, &k| {
                        (a.0 || self.st.shut.get(k) == Some(&true), a.1 || self.st.barred.get(k) == Some(&true))
                    });
                    self.leaf(on(t - d.wide / 2.0), on(at), shut, [0.60, 0.44, 0.30]);
                    if barred {
                        // on the side of whoever is in there
                        let k = if self.st.barred.get(i) == Some(&true) { i } else { j };
                        let m = s.rooms[k].r.mid();
                        let sides = d.sides(0.42);
                        let [u, v] = sides;
                        self.barricade(if dist(u, m) < dist(v, m) { u } else { v }, d.upright);
                    }
                }
            }
            self.painted(on(at), q, LOW, right, left, &s.rooms);
        }
    }

    /// A door in its frame from `p` to `q`: shut, or open against the wall.
    fn leaf(&mut self, p: P, q: P, shut: bool, c: Rgb) {
        let l = dist(p, q).max(0.1);
        let (u, v) = ((q.0 - p.0) / l, (q.1 - p.1) / l);
        let look = plain(sf::BOARDS, c);
        let knob = plain(sf::PLAIN, [0.85, 0.70, 0.35]);
        for e in [p, q] {
            self.f.block(
                &mut self.m,
                e,
                (0.12 + v.abs() * 0.12, 0.12 + u.abs() * 0.12),
                self.y,
                self.y + LOW + 0.05,
                plain(sf::PLAIN, [0.80, 0.74, 0.64]),
            );
        }
        let (a, b) = if shut { (p, q) } else { (p, (p.0 - v * l * 0.92 + u * 0.1, p.1 + u * l * 0.92 + v * 0.1)) };
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let size = if (a.0 - b.0).abs() > (a.1 - b.1).abs() { (l, 0.07) } else { (0.07, l) };
        self.f.block(&mut self.m, mid, size, self.y + 0.02, self.y + LOW - 0.02, look);
        let k = (b.0 + (a.0 - b.0) * 0.14, b.1 + (a.1 - b.1) * 0.14);
        self.f.block(&mut self.m, k, (0.16, 0.16), self.y + 0.88, self.y + 0.98, knob);
    }

    /// A chest of drawers and a chair wedged against a door.
    fn barricade(&mut self, at: P, upright: bool) {
        let size = if upright { (0.5, 1.25) } else { (1.25, 0.5) };
        let (y, m) = (self.y, &mut self.m);
        self.f.block(m, at, size, y, y + 0.95, plain(sf::BOARDS, [0.46, 0.31, 0.20]));
        let up = if upright { (0.42, 0.7) } else { (0.7, 0.42) };
        self.f.block(m, at, up, y + 0.95, y + 1.3, plain(sf::CLOTH, [0.52, 0.36, 0.30]));
    }

    fn outer(&mut self, floor: usize, behind: [bool; 4]) {
        let s = &self.p.storeys[floor];
        let (hw, hd) = (self.p.lot.w / 2.0, self.p.lot.d / 2.0);
        let tall = (self.p.high - 0.15).min(TALL);
        for (side, behind) in behind.into_iter().enumerate() {
            let h = if behind { tall } else { LOW };
            // (from the corner on its right to that on its left, as seen from in there: walls face the right)
            let line = |t: f32| match side {
                0 => (t, -hd + WALL),
                1 => (hw - WALL, t),
                2 => (t, hd - WALL),
                _ => (-hw + WALL, t),
            };
            let turned = matches!(side, 0 | 1);
            for (k, r) in s.rooms.iter().enumerate() {
                let (on, t0, t1) = match side {
                    0 => (r.r.b0 < -hd + 0.01, r.r.a0, r.r.a1),
                    1 => (r.r.a1 > hw - 0.01, r.r.b0, r.r.b1),
                    2 => (r.r.b1 > hd - 0.01, r.r.a0, r.r.a1),
                    _ => (r.r.a0 < -hw + 0.01, r.r.b0, r.r.b1),
                };
                if !on {
                    continue;
                }
                let l = wall_of(self.p.kind, r, self.p.b, k);
                // the wall seen from the room
                let (a, b) = if turned { (line(t1), line(t0)) } else { (line(t0), line(t1)) };
                self.f.wall(&mut self.m, a, b, self.y, self.y + h, (1.0, 1.0), l);
                if let Some((high, look)) = dado(self.p.kind, r, self.p.b) {
                    // (just before the wall)
                    let e = 0.012;
                    let on = |p: P| match side {
                        0 => (p.0, p.1 + e),
                        1 => (p.0 - e, p.1),
                        2 => (p.0, p.1 - e),
                        _ => (p.0 + e, p.1),
                    };
                    self.dado(on(a), on(b), high.min(h - 0.05), look);
                    continue;
                }
                let skirting = plain(sf::PLAIN, shade(l.col, 1.18));
                self.f.wall(&mut self.m, a, b, self.y, self.y + 0.12, (1.0, 1.0), skirting);
            }
            let cap = plain(sf::PLAIN, CAP);
            let (lo, hi) = match side {
                0 => ((-hw, -hd), (hw, -hd + WALL)),
                1 => ((hw - WALL, -hd), (hw, hd)),
                2 => ((-hw, hd - WALL), (hw, hd)),
                _ => ((-hw, -hd), (-hw + WALL, hd)),
            };
            self.f.flat(&mut self.m, lo, hi, self.y + h + 0.004 * side as f32, cap);
        }
        for (n, w) in s.windows.iter().enumerate() {
            let side = usize::from(w.side);
            let broken = self.st.broken == Some(n) && floor == 0;
            if behind[side] {
                let glass = Look { opening: w.look, mode: mode::CUT, ..plain(sf::PLAIN, [1.0; 3]) };
                self.on_wall(w.at, side, w.wide, 0.03, glass);
                if broken {
                    self.on_wall(w.at, side, w.wide, 0.05, Look { opening: BROKEN, ..glass });
                } else if self.nailed(n, w.side) {
                    self.on_wall(w.at, side, w.wide, 0.05, Look { opening: BOARDS, ..glass });
                } else if matches!(self.p.kind, 0..=3 | 20) && w.look == op::SASH {
                    self.curtains(w.at, side, w.wide);
                }
            }
            if broken {
                self.shards(w.at, side);
            }
        }
        for d in s.doors.iter().filter(|d| d.to == OUT) {
            let side = match () {
                _ if d.upright => {
                    if d.at.0 > 0.0 {
                        1
                    } else {
                        3
                    }
                }
                _ if d.at.1 < 0.0 => 0,
                _ => 2,
            };
            let front = d == &s.doors[0];
            let broken = front && self.st.breached && self.st.broken.is_none();
            let h = if behind[side] { 2.15 } else { LOW + 0.04 };
            let (long, thick) = (d.wide, 0.26);
            let size = if d.upright { (thick, long) } else { (long, thick) };
            let c = if front { [0.46, 0.28, 0.18] } else { [0.50, 0.44, 0.38] };
            if broken {
                // off its hinges, and nothing where it was
                self.f.block(&mut self.m, d.at, size, self.y, self.y + h, plain(sf::PLAIN, [0.05, 0.05, 0.06]));
                let inward = d.sides(0.95);
                let at = if inward[0].0.abs() + inward[0].1.abs() < inward[1].0.abs() + inward[1].1.abs() {
                    inward[0]
                } else {
                    inward[1]
                };
                let g = self.f.within(at.0, at.1, 0.5 + if d.upright { 1.57 } else { 0.0 });
                g.block(&mut self.m, (0.0, 0.0), (1.0, 1.9), self.y, self.y + 0.09, plain(sf::BOARDS, c));
                self.shards(d.at, side);
            } else {
                self.f.block(&mut self.m, d.at, size, self.y, self.y + h, plain(sf::BOARDS, c));
                if self.st.boards > 24 {
                    let inside = d.sides(0.2);
                    let at = if inside[0].0.abs() + inside[0].1.abs() < inside[1].0.abs() + inside[1].1.abs() {
                        inside[0]
                    } else {
                        inside[1]
                    };
                    for y in [0.35, 0.75].into_iter().take(1 + usize::from(self.st.boards > 96)) {
                        let bar = if d.upright { (0.08, long + 0.5) } else { (long + 0.5, 0.08) };
                        self.f.block(
                            &mut self.m,
                            at,
                            bar,
                            self.y + y,
                            self.y + y + 0.16,
                            plain(sf::BOARDS, [0.72, 0.55, 0.36]),
                        );
                    }
                }
            }
        }
    }

    /// A picture on the inner side of an outer wall, `out` m before it.
    fn on_wall(&mut self, at: P, side: usize, wide: f32, out: f32, l: Look) {
        let k = WALL + out;
        let w = wide / 2.0;
        let (p, q) = match side {
            0 => ((at.0 + w, at.1 + k), (at.0 - w, at.1 + k)),
            1 => ((at.0 - k, at.1 + w), (at.0 - k, at.1 - w)),
            2 => ((at.0 - w, at.1 - k), (at.0 + w, at.1 - k)),
            _ => ((at.0 + k, at.1 - w), (at.0 + k, at.1 + w)),
        };
        // (the walls behind face the rooms: to the left of the way round the building)
        self.f.wall(&mut self.m, p, q, self.y - 0.1, self.y + 2.75, (1.0, 1.0), l);
    }

    fn curtains(&mut self, at: P, side: usize, wide: f32) {
        let c = hex(pick(&[0xc9b48c, 0x9aa88c, 0xb07c68, 0x8ca0b0, 0xd2cbb8], self.p.b, 258));
        let step = |t: f32| if side.is_multiple_of(2) { (at.0 + t, at.1) } else { (at.0, at.1 + t) };
        for t in [-1.0, 1.0] {
            let l = plain(sf::CORRUGATED, c);
            let p = step(t * wide * 0.27);
            let k = WALL + 0.09;
            let size = if side.is_multiple_of(2) { (0.36, 0.1) } else { (0.1, 0.36) };
            let q = match side {
                0 => (p.0, p.1 + k),
                1 => (p.0 - k, p.1),
                2 => (p.0, p.1 - k),
                _ => (p.0 + k, p.1),
            };
            self.f.block(&mut self.m, q, size, self.y + 0.75, self.y + 2.35, l);
        }
    }

    /// Glass and splinters on the floor inside of a way in.
    fn shards(&mut self, at: P, side: usize) {
        let into: P = [(0.0, 1.0), (-1.0, 0.0), (0.0, -1.0), (1.0, 0.0)][side];
        for k in 0..14 {
            let (u, v) = (dice(self.salt, 500 + k) - 0.5, dice(self.salt, 520 + k));
            let (along, deep) = (u * 1.9, 0.3 + 1.2 * v);
            let p = (at.0 + into.0 * deep + into.1.abs() * along, at.1 + into.1 * deep + into.0.abs() * along);
            let c = if k % 3 == 0 { [0.70, 0.54, 0.36] } else { [0.78, 0.88, 0.92] };
            let l = 0.08 + 0.16 * dice(self.salt, 540 + k);
            self.f.block(&mut self.m, p, (l, 0.09), self.y, self.y + 0.03, plain(sf::PLAIN, c));
        }
    }

    /// Whether a window is boarded up already: one after another as the work goes on.
    fn nailed(&self, window: usize, side: u8) -> bool {
        f32::from(self.st.boards) / 255.0 > 0.08 + 0.84 * dice(self.p.b ^ (window as u32 * 977 + u32::from(side)), 77)
    }

    /// Goods on shelves: the picture has four boards to 4 m, here they are some 40 cm apart.
    fn goods(&mut self, g: &Frame, (p, q): (P, P), h0: f32, h1: f32, full: bool, tint: Rgb) {
        let l = if full { plain(sf::SHELF, tint) } else { plain(sf::CORRUGATED, [0.30, 0.28, 0.26]) };
        g.wall(&mut self.m, p, q, h0, h1, (1.0, 1.0), l);
        if full {
            let n = self.m.uv.len();
            for uv in &mut self.m.uv[n - 4..] {
                *uv = [uv[0] * 1.6, (uv[1] + h0) * 2.4];
            }
        }
    }

    /// What nobody put away: shoes, a book, a toy, a towel, papers.
    fn lying_about(&mut self, floor: usize) {
        let home = matches!(self.p.kind, 0..=3 | 20);
        for (k, r) in self.p.storeys[floor].rooms.iter().enumerate() {
            let n = ((r.r.w() * r.r.d() / if home { 7.0 } else { 16.0 }) as u32).min(7);
            for j in 0..n {
                let own = self.salt ^ ((k as u32) << 8 | j).wrapping_mul(7_919);
                if dice(own, 630) < 0.35 {
                    continue;
                }
                let u = |s: u32| dice(own, s);
                let at = (r.r.a0 + 0.35 + (r.r.w() - 0.7) * u(631), r.r.b0 + 0.35 + (r.r.d() - 0.7) * u(632));
                let g = Rect::about(at, 0.5, 0.5);
                if r.things.iter().any(|t| !t.what.flat() && t.ground().meets(&g)) {
                    continue;
                }
                let g = self.f.within(at.0, at.1, std::f32::consts::TAU * u(633));
                let y = self.y + 0.026;
                let m = &mut self.m;
                match u(634) {
                    q if q < 0.30 && home => {
                        let c = plain(
                            sf::PLAIN,
                            pick(&[[0.26, 0.22, 0.20], [0.48, 0.38, 0.30], [0.60, 0.58, 0.54]], own, 635),
                        );
                        for (x, t) in [(-0.09, 0.1), (0.11, -0.5 * u(636))] {
                            g.within(x, 0.0, t).block(m, (0.0, 0.0), (0.10, 0.27), y, y + 0.08, c);
                        }
                    }
                    q if q < 0.55 => {
                        for i in 0..3u32 {
                            let (x, t) = (0.34 * (dice(own + i, 637) - 0.5), 3.0 * dice(own + i, 638));
                            let c = pick(&[[0.82, 0.80, 0.74], [0.74, 0.72, 0.68], [0.70, 0.62, 0.48]], own + i, 639);
                            g.within(x, 0.3 * (dice(own + i, 640) - 0.5), t).flat(
                                m,
                                (-0.11, -0.15),
                                (0.11, 0.15),
                                y + 0.002 * i as f32,
                                plain(sf::PLAIN, c),
                            );
                        }
                    }
                    q if q < 0.78 && home => {
                        let c = hex(pick(&[0x8a94a0, 0xa89880, 0x7c6458, 0x9aa08c], own, 641));
                        g.block(m, (0.0, 0.0), (0.46, 0.30), y, y + 0.07, plain(sf::CLOTH, c));
                        g.within(0.12, 0.13, 0.6).block(
                            m,
                            (0.0, 0.0),
                            (0.30, 0.22),
                            y,
                            y + 0.11,
                            plain(sf::CLOTH, shade(c, 0.88)),
                        );
                    }
                    _ => {
                        let c = hex(pick(&[0x8c4a3c, 0x4c6478, 0x6c7450, 0x9a8450], own, 642));
                        g.block(m, (0.0, 0.0), (0.18, 0.25), y, y + 0.05, plain(sf::PLAIN, c));
                    }
                }
            }
        }
    }

    fn thing(&mut self, t: &Thing, n: u32) {
        use What::*;
        let own = self.salt ^ n.wrapping_mul(2_654_435);
        let (mut turn, mut at) = (t.turn(), t.at);
        if self.refined {
            // moved in with, sat on and pushed back again: nothing stands to the ruler
            let loose = match t.what {
                Armchair | Plant => 0.45,
                LowTable | Dining | Crates | Pupil | Rug => 0.20,
                Sofa | Desk | Cot | Nightstand | WardBed | Tv => 0.09,
                Bed | Dresser | Seats | Till => 0.04,
                _ => 0.0,
            };
            // (never so far that a corner goes through a wall behind it)
            let most = (0.16 / t.wide.max(t.deep)).max(if loose > 0.15 { 0.10 } else { 0.0 });
            let by = ((dice(own, 620) - 0.5) * 2.0 * loose).clamp(-most * 1.6, most * 1.6);
            turn += by;
            if loose > 0.0 {
                at = t.at(0.10 * (dice(own, 621) - 0.5), t.deep / 2.0 + by.abs() * t.wide * 0.4);
            }
        }
        let g = self.f.within(at.0, at.1, turn);
        let y = self.y;
        let (w, d) = (t.wide, t.deep);
        // (its back is at +d/2)
        let b = |m: &mut Mesh, at: P, size: P, h0: f32, h1: f32, l: Look| g.block(m, at, size, y + h0, y + h1, l);
        let m = &mut self.m;
        let wood = plain(sf::BOARDS, shade(WOOD, 0.8 + 0.5 * dice(own, 600)));
        let cloth =
            plain(sf::CLOTH, hex(pick(&[0x6e7f58, 0x7c5a48, 0x5c6c84, 0x9a7a50, 0x84544c, 0x8c8a80], own, 601)));
        let white = plain(sf::PLAIN, WHITE);
        let metal = plain(sf::PLAIN, METAL);
        let dark = plain(sf::PLAIN, [0.16, 0.16, 0.18]);
        let left = f32::from(self.st.stock) / 255.0;
        let full = dice(own, 602) < left;
        match t.what {
            Bed | Cot => {
                b(m, (0.0, d / 2.0 - 0.05), (w, 0.1), 0.0, 1.05, wood);
                b(m, (0.0, -0.05), (w - 0.06, d - 0.1), 0.12, 0.46, wood);
                b(m, (0.0, -0.05), (w - 0.10, d - 0.16), 0.46, 0.58, white);
                b(m, (0.0, -d * 0.17), (w - 0.02, d * 0.60), 0.50, 0.64, cloth);
                b(
                    m,
                    (0.0, -d * 0.17 + d * 0.26),
                    (w - 0.02, 0.22),
                    0.52,
                    0.665,
                    Look { col: shade(cloth.col, 1.35), ..cloth },
                );
                let two: &[f32] = if t.what == Bed { &[-0.36, 0.36] } else { &[0.0] };
                for &x in two {
                    b(m, (x, d / 2.0 - 0.36), (0.58, 0.36), 0.58, 0.70, plain(sf::CLOTH, [0.97, 0.96, 0.92]));
                }
            }
            Bunk => {
                for h in [0.35, 1.35] {
                    b(m, (0.0, 0.0), (w, d), h, h + 0.12, metal);
                    b(m, (0.0, -0.1), (w - 0.1, d - 0.3), h + 0.12, h + 0.24, cloth);
                }
                for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    b(m, (x * (w / 2.0 - 0.04), z * (d / 2.0 - 0.04)), (0.08, 0.08), 0.0, 1.7, metal);
                }
            }
            WardBed => {
                b(m, (0.0, 0.0), (w * 0.86, d - 0.1), 0.35, 0.55, metal);
                b(m, (0.0, 0.0), (w * 0.88, d - 0.16), 0.55, 0.70, white);
                b(m, (0.0, -d * 0.16), (w * 0.9, d * 0.62), 0.6, 0.74, plain(sf::CLOTH, hex(0x9cc0bc)));
                b(m, (0.0, d / 2.0 - 0.35), (0.6, 0.36), 0.70, 0.80, white);
                b(m, (0.0, d / 2.0 - 0.04), (w * 0.86, 0.07), 0.2, 1.1, metal);
                b(m, (w / 2.0 - 0.03, d / 2.0 - 0.3), (0.05, 0.05), 0.0, 1.75, metal);
                b(m, (w / 2.0 - 0.03, d / 2.0 - 0.3), (0.16, 0.10), 1.45, 1.75, plain(sf::PLAIN, [0.80, 0.90, 0.92]));
            }
            Dresser | Nightstand => {
                let h = if t.what == Dresser { 0.95 } else { 0.55 };
                b(m, (0.0, 0.0), (w, d), 0.0, h, wood);
                for k in 1..(h / 0.28) as i32 {
                    b(m, (0.0, -d / 2.0), (w * 0.88, 0.03), k as f32 * 0.28 - 0.02, k as f32 * 0.28 + 0.01, dark);
                }
                if dice(own, 603) < 0.6 {
                    b(m, (w * 0.25, 0.0), (0.14, 0.14), h, h + 0.22, plain(sf::PLAIN, [0.42, 0.36, 0.30]));
                    b(m, (w * 0.25, 0.0), (0.30, 0.30), h + 0.22, h + 0.46, plain(sf::CLOTH, [0.93, 0.86, 0.68]));
                }
            }
            Wardrobe => {
                b(m, (0.0, 0.0), (w, d), 0.0, 1.9, wood);
                b(m, (0.0, -d / 2.0), (0.04, 0.03), 0.1, 1.8, dark);
            }
            Sofa | Armchair => {
                b(m, (0.0, 0.0), (w, d), 0.1, 0.42, Look { col: shade(cloth.col, 0.8), ..cloth });
                b(m, (0.0, d / 2.0 - 0.13), (w, 0.26), 0.1, 0.92, cloth);
                for x in [-1.0, 1.0] {
                    b(m, (x * (w / 2.0 - 0.12), -0.02), (0.24, d - 0.04), 0.1, 0.66, cloth);
                }
                let n = if t.what == Sofa { 2 } else { 1 };
                let each = (w - 0.52) / n as f32;
                for k in 0..n {
                    let x = (k as f32 + 0.5) * each - (w - 0.52) / 2.0;
                    b(
                        m,
                        (x, -0.12),
                        (each - 0.04, d - 0.32),
                        0.42,
                        0.54,
                        Look { col: shade(cloth.col, 1.16), ..cloth },
                    );
                }
                if dice(own, 604) < 0.6 {
                    let c = plain(sf::CHECKS, hex(pick(&[0xd8c49c, 0xb86a4c, 0x88a0a8], own, 605)));
                    b(m, (w * 0.22, d / 2.0 - 0.33), (0.4, 0.16), 0.54, 0.86, c);
                }
            }
            LowTable => {
                b(m, (0.0, 0.0), (w, d), 0.34, 0.42, wood);
                b(m, (0.0, 0.0), (w * 0.8, d * 0.7), 0.0, 0.34, Look { col: shade(wood.col, 0.55), ..wood });
                b(m, (0.2, 0.05), (0.26, 0.2), 0.42, 0.46, plain(sf::PLAIN, hex(0xb0503c)));
            }
            Tv => {
                b(m, (0.0, 0.0), (w, d), 0.0, 0.5, wood);
                b(m, (0.0, 0.05), (0.98, 0.10), 0.58, 1.18, dark);
                b(m, (0.0, -0.01), (0.88, 0.03), 0.63, 1.13, plain(sf::PLAIN, [0.24, 0.30, 0.36]));
            }
            Books | Shelves | Medicine => {
                let h = 1.85;
                let frame = match t.what {
                    Books => wood,
                    Medicine => white,
                    _ => plain(sf::PLAIN, [0.55, 0.52, 0.47]),
                };
                b(m, (0.0, 0.0), (w, d), 0.0, h, frame);
                if matches!(self.p.kind, 8 | 9 | 21) && t.what != Books {
                    // boxes and bottles, all of them pale
                    for k in 0..if full { 9 } else { 2 } {
                        let own = own ^ (k * 977);
                        let (x, h) = (((k % 3) as f32 + 0.5) / 3.0 * w - w / 2.0, 0.2 + 0.55 * (k / 3) as f32);
                        let c = hex(pick(&[0xe4e6e0, 0xc8d8dc, 0xd8c8a4, 0x8cb4bc, 0xc88478], own, 641));
                        let size = (w * (0.14 + 0.14 * dice(own, 642)), 0.05);
                        b(m, (x, -d / 2.0), size, h, h + 0.2 + 0.2 * dice(own, 643), plain(sf::PLAIN, c));
                    }
                    return;
                }
                let tint = if t.what == Medicine { [1.15, 1.25, 1.25] } else { [1.0; 3] };
                self.goods(
                    &g,
                    ((-w / 2.0 + 0.04, -d / 2.0 - 0.015), (w / 2.0 - 0.04, -d / 2.0 - 0.015)),
                    y + 0.08,
                    y + h - 0.05,
                    full || t.what == Books,
                    tint,
                );
            }
            Rack => {
                let h = 1.35;
                b(m, (0.0, 0.0), (w, d * 0.5), 0.0, h, plain(sf::PLAIN, [0.66, 0.64, 0.58]));
                b(m, (0.0, 0.0), (w, d), 0.0, 0.18, plain(sf::PLAIN, [0.45, 0.44, 0.42]));
                for (k, s) in [-1.0f32, 1.0].into_iter().enumerate() {
                    let full = dice(own, 606 + k as u32) < left;
                    let e = s * (d * 0.25 + 0.015);
                    if matches!(self.p.kind, 8 | 9 | 21) {
                        for j in 0..if full { 8 } else { 2 } {
                            let own = own ^ (j * 977 + k as u32 * 131);
                            let (x, h) = (((j % 4) as f32 + 0.5) / 4.0 * w - w / 2.0, 0.24 + 0.56 * (j / 4) as f32);
                            let c = hex(pick(&[0xe4e6e0, 0xc8d8dc, 0xd8c8a4, 0x8cb4bc, 0xd8d0c0], own, 641));
                            let size = (w * (0.12 + 0.1 * dice(own, 642)), 0.3);
                            let l = plain(sf::PLAIN, c);
                            g.block(&mut self.m, (x, e), size, y + h, y + h + 0.2 + 0.2 * dice(own, 643), l);
                        }
                        continue;
                    }
                    let (p, q) = ((s * w / 2.0, e), (-s * w / 2.0, e));
                    self.goods(&g, (p, q), y + 0.18, y + h - 0.03, full, [1.0; 3]);
                    if full {
                        g.block(
                            &mut self.m,
                            (0.0, s * d * 0.36),
                            (w * 0.94, d * 0.24),
                            y + 0.18,
                            y + 0.42,
                            plain(sf::SHELF, [1.05; 3]),
                        );
                    }
                }
            }
            Guns => {
                b(m, (0.0, 0.0), (w, d), 0.0, 1.9, plain(sf::BOARDS, shade(WOOD, 0.6)));
                for k in 0..if full { 7 } else { 1 } {
                    let x = (k as f32 + 0.5) / 7.0 * w - w / 2.0;
                    b(m, (x, -d / 2.0 - 0.02), (0.06, 0.05), 0.6, 1.6, dark);
                    b(m, (x, -d / 2.0 - 0.02), (0.09, 0.06), 0.5, 0.85, wood);
                }
            }
            Dining => {
                b(m, (0.0, 0.0), (w, 0.9), 0.68, 0.76, wood);
                b(m, (0.0, 0.0), (w * 0.7, 0.5), 0.0, 0.68, Look { col: shade(wood.col, 0.5), ..wood });
                for x in [-w * 0.25, w * 0.25] {
                    for s in [-1.0f32, 1.0] {
                        // (each as somebody got up from it)
                        let own = own ^ ((x * 8.0) as i32 as u32) ^ if s > 0.0 { 512 } else { 0 };
                        let (out, skew) = if self.refined {
                            (0.16 * dice(own, 622), 0.7 * (dice(own, 623) - 0.5))
                        } else {
                            (0.0, 0.0)
                        };
                        let g = g.within(x, s * (0.72 + out), skew);
                        g.block(m, (0.0, 0.0), (0.42, 0.42), y + 0.06, y + 0.46, wood);
                        g.block(m, (0.0, s * 0.20), (0.42, 0.06), y + 0.46, y + 0.95, wood);
                    }
                    b(m, (x, 0.18), (0.22, 0.22), 0.76, 0.78, white);
                }
            }
            Counter | Sink => {
                b(
                    m,
                    (0.0, 0.0),
                    (w, d),
                    0.0,
                    0.86,
                    plain(sf::BOARDS, hex(pick(&[0xc8c0a8, 0x8a9a80, 0xb08a60], self.p.b, 607))),
                );
                b(m, (0.0, 0.0), (w + 0.03, d + 0.03), 0.86, 0.92, plain(sf::STONE, [0.72, 0.70, 0.66]));
                if t.what == Sink {
                    b(m, (0.0, -0.02), (0.62, 0.42), 0.92, 0.935, plain(sf::PLAIN, [0.42, 0.46, 0.48]));
                    b(m, (0.0, d / 2.0 - 0.12), (0.06, 0.06), 0.92, 1.2, metal);
                } else {
                    b(
                        m,
                        (w * 0.2, 0.1),
                        (0.3, 0.2),
                        0.92,
                        1.14,
                        plain(sf::PLAIN, hex(pick(&[0xb8503c, 0xd8d4c8, 0x486a78], own, 608))),
                    );
                }
            }
            Stove => {
                b(m, (0.0, 0.0), (w, d), 0.0, 0.92, white);
                b(m, (0.0, -0.02), (w * 0.9, d * 0.82), 0.92, 0.935, dark);
                b(m, (0.0, -d / 2.0), (w * 0.72, 0.03), 0.25, 0.62, dark);
                for (x, z) in [(-0.18, -0.15), (0.18, -0.15), (-0.18, 0.13), (0.18, 0.13)] {
                    b(m, (x, z), (0.17, 0.17), 0.935, 0.95, plain(sf::PLAIN, [0.42, 0.40, 0.40]));
                }
            }
            Fridge => {
                b(m, (0.0, 0.0), (w, d), 0.0, 1.75, white);
                b(m, (0.0, -d / 2.0), (w * 0.96, 0.02), 1.12, 1.15, dark);
                b(m, (-w * 0.36, -d / 2.0 - 0.02), (0.05, 0.05), 0.7, 1.05, metal);
            }
            Toilet => {
                b(m, (0.0, d / 2.0 - 0.1), (0.46, 0.2), 0.0, 0.85, white);
                b(m, (0.0, -0.08), (0.36, 0.46), 0.0, 0.42, white);
                b(m, (0.0, -0.08), (0.22, 0.28), 0.42, 0.43, plain(sf::PLAIN, [0.62, 0.72, 0.76]));
            }
            Bath => {
                b(m, (0.0, 0.0), (w, d), 0.0, 0.52, white);
                b(m, (0.0, 0.0), (w - 0.2, d - 0.2), 0.52, 0.53, plain(sf::PLAIN, [0.66, 0.76, 0.80]));
            }
            Basin => {
                b(m, (0.0, 0.0), (0.18, 0.18), 0.0, 0.7, white);
                b(m, (0.0, 0.0), (w, d), 0.7, 0.88, white);
                b(m, (0.0, -0.02), (w * 0.6, d * 0.55), 0.88, 0.89, plain(sf::PLAIN, [0.56, 0.66, 0.70]));
            }
            Desk => {
                b(m, (0.0, d / 2.0 - 0.38), (w, 0.72), 0.66, 0.74, wood);
                for x in [-1.0, 1.0] {
                    b(
                        m,
                        (x * (w / 2.0 - 0.2), d / 2.0 - 0.38),
                        (0.36, 0.62),
                        0.0,
                        0.66,
                        Look { col: shade(wood.col, 0.75), ..wood },
                    );
                }
                b(m, (0.1, d / 2.0 - 0.25), (0.5, 0.08), 0.84, 1.18, dark);
                b(m, (-0.42, d / 2.0 - 0.4), (0.24, 0.32), 0.74, 0.77, white);
                b(m, (0.0, -d / 2.0 + 0.3), (0.46, 0.46), 0.08, 0.48, dark);
                b(m, (0.0, -d / 2.0 + 0.08), (0.44, 0.08), 0.48, 0.95, dark);
            }
            Files => {
                b(m, (0.0, 0.0), (w, d), 0.0, 1.3, plain(sf::PLAIN, [0.52, 0.55, 0.53]));
                for k in 1..4 {
                    b(m, (0.0, -d / 2.0), (w * 0.96, 0.02), k as f32 * 0.32, k as f32 * 0.32 + 0.03, dark);
                }
            }
            Till => {
                b(m, (0.0, 0.0), (w, d), 0.0, 0.95, plain(sf::BOARDS, [0.60, 0.46, 0.32]));
                b(m, (0.0, 0.0), (w + 0.05, d + 0.05), 0.95, 1.02, plain(sf::STONE, [0.70, 0.68, 0.64]));
                b(m, (w * 0.25, 0.0), (0.36, 0.32), 1.02, 1.3, dark);
            }
            Cooler => b(m, (0.0, 0.0), (w, d), 0.0, 1.9, white),
            Seats => {
                let n = (w / 0.6).floor().max(1.0);
                for k in 0..n as i32 {
                    let x = (k as f32 + 0.5) / n * w - w / 2.0;
                    let c = plain(sf::PLAIN, hex(pick(&[0x4c7480, 0x54708c, 0x8a6a4c], self.p.b, 609)));
                    b(m, (x, -0.04), (0.5, 0.46), 0.2, 0.44, c);
                    b(m, (x, d / 2.0 - 0.06), (0.5, 0.08), 0.44, 0.9, c);
                }
            }
            Crates => {
                let n = 1 + (dice(own, 610) * 2.99) as i32;
                let n = if full || self.p.kind < 4 { n } else { 1 };
                for k in 0..n {
                    let s = 0.96 - 0.1 * k as f32;
                    let off = (dice(own, 611 + k as u32) - 0.5) * 0.14;
                    let c = plain(sf::BOARDS, hex(pick(&[0xb8925c, 0xa07a4c, 0xc4a070], own, 615 + k as u32)));
                    b(m, (off, -off), (w * s, d * s), k as f32 * 0.62, k as f32 * 0.62 + 0.60, c);
                }
            }
            Machine => {
                b(m, (0.0, 0.0), (w, d), 0.0, 0.5, plain(sf::PLAIN, [0.34, 0.37, 0.38]));
                b(
                    m,
                    (-w * 0.2, 0.0),
                    (w * 0.5, d * 0.8),
                    0.5,
                    1.7,
                    plain(sf::CORRUGATED, hex(pick(&[0x6f8a80, 0x9a8450, 0x70808e], self.p.b, 616))),
                );
                b(m, (w * 0.28, 0.0), (w * 0.3, d * 0.6), 0.5, 0.95, metal);
                b(m, (w * 0.28, 0.0), (0.12, 0.12), 0.95, 1.5, plain(sf::PLAIN, hex(0xc06a34)));
            }
            Pew => {
                b(m, (0.0, -0.06), (w, 0.42), 0.36, 0.46, wood);
                b(m, (0.0, -d / 2.0 + 0.08), (w, 0.08), 0.0, 0.95, wood);
                for x in [-1.0, 1.0] {
                    b(m, (x * (w / 2.0 - 0.04), 0.0), (0.08, d * 0.9), 0.0, 0.7, wood);
                }
            }
            Altar => {
                b(m, (0.0, 0.0), (w, d), 0.0, 1.0, plain(sf::CLOTH, [0.93, 0.90, 0.82]));
                b(m, (0.0, d * 0.3), (0.1, 0.1), 1.0, 1.9, plain(sf::PLAIN, hex(0xc89a48)));
                b(m, (0.0, d * 0.3), (0.55, 0.1), 1.5, 1.62, plain(sf::PLAIN, hex(0xc89a48)));
            }
            Pupil => {
                b(m, (0.0, 0.2), (w * 0.9, 0.46), 0.60, 0.68, plain(sf::BOARDS, hex(0xc8a468)));
                b(m, (0.0, 0.2), (0.4, 0.3), 0.0, 0.60, metal);
                b(m, (0.0, -0.28), (0.4, 0.4), 0.1, 0.42, plain(sf::PLAIN, hex(0x486a88)));
                b(m, (0.0, -0.46), (0.4, 0.06), 0.42, 0.8, plain(sf::PLAIN, hex(0x486a88)));
            }
            Board => {
                b(m, (0.0, 0.0), (w, d), 0.85, 1.95, plain(sf::BOARDS, [0.52, 0.38, 0.24]));
                b(m, (0.0, -d / 2.0), (w - 0.14, 0.03), 0.92, 1.88, plain(sf::PLAIN, hex(0x2f5044)));
            }
            Bars => {
                for k in 0..=(w / 0.25) as i32 {
                    b(m, (k as f32 * 0.25 - w / 2.0, -1.9), (0.05, 0.05), 0.0, 1.9, dark);
                }
                b(m, (0.0, -1.9), (w, 0.07), 1.9, 1.96, dark);
            }
            Engine => {
                b(m, (0.0, 0.0), (w * 0.94, d), 0.45, 1.5, plain(sf::PLAIN, hex(0xb02c22)));
                b(m, (0.0, -d * 0.34), (w * 0.92, d * 0.28), 1.5, 2.5, plain(sf::PLAIN, hex(0xb83428)));
                b(m, (0.0, -d * 0.34), (w * 0.95, d * 0.2), 1.75, 2.2, plain(sf::PLAIN, [0.22, 0.28, 0.33]));
                b(m, (0.0, d * 0.16), (w * 0.86, d * 0.62), 1.5, 2.1, plain(sf::CORRUGATED, hex(0xa82a20)));
                b(m, (0.0, d * 0.16), (0.7, d * 0.6), 2.1, 2.25, metal);
                for (x, z) in [(-1.0, -0.32), (1.0, -0.32), (-1.0, 0.30), (1.0, 0.30)] {
                    b(m, (x * w * 0.42, z * d), (0.4, 1.0), 0.0, 1.0, dark);
                }
            }
            Lockers => {
                let c = colors(self.p.b).0;
                let n = (w / 0.45) as i32;
                b(m, (0.0, 0.0), (w, d), 0.0, 1.8, plain(sf::PLAIN, shade(c, 0.55)));
                for k in 0..n {
                    let x = (k as f32 + 0.5) * w / n as f32 - w / 2.0;
                    // (one or the other was left open in a hurry)
                    let ajar = self.st.breached && dice(own ^ k as u32, 625) < 0.25;
                    let tone = 0.9 + 0.25 * dice(own ^ k as u32, 626);
                    let door = plain(sf::PLAIN, shade(c, tone));
                    if ajar {
                        b(m, (x - 0.19, -d / 2.0 - 0.18), (0.03, 0.36), 0.12, 1.74, door);
                    } else {
                        b(m, (x, -d / 2.0), (w / n as f32 - 0.04, 0.03), 0.12, 1.74, door);
                    }
                    b(m, (x + 0.12, -d / 2.0 - 0.02), (0.05, 0.03), 0.9, 1.0, metal);
                }
            }
            Trophies => {
                b(m, (0.0, 0.0), (w, d), 0.0, 0.6, wood);
                b(m, (0.0, d / 2.0 - 0.04), (w, 0.08), 0.6, 1.8, Look { col: shade(wood.col, 0.6), ..wood });
                for k in 0..6 {
                    let x = (k as f32 + 0.5) / 6.0 * w - w / 2.0;
                    let h = 0.18 + 0.3 * dice(own ^ k, 627);
                    let c = plain(sf::PLAIN, hex(pick(&[0xd8b04c, 0xc0c0c4, 0xb87c44], own ^ k, 628)));
                    b(m, (x, 0.0), (0.12, 0.12), 0.6, 0.6 + h, c);
                    b(m, (x, 0.0), (0.2, 0.2), 0.6 + h, 0.68 + h, c);
                }
                b(m, (0.0, 0.0), (w, d), 1.8, 1.86, wood);
            }
            Poster => {
                let c = [0x5c86a8, 0xb8563c, 0xd8b85c, 0x6c9a64, 0xd8d0b8];
                b(m, (0.0, 0.0), (w, d), 1.0, 1.9, plain(sf::PLAIN, hex(0xd9d2bd)));
                // (land and sea, or what the children made)
                for k in 0..4 {
                    let x = (k as f32 + 0.5) / 4.0 * w - w / 2.0;
                    let h = 1.08 + 0.3 * dice(own ^ k, 629);
                    let size = (w * 0.2, 0.03);
                    b(m, (x, -d / 2.0), size, h, h + 0.36, plain(sf::PLAIN, hex(pick(&c, own ^ k, 630))));
                }
            }
            Flag => {
                b(m, (0.0, 0.0), (0.34, 0.34), 0.0, 0.06, metal);
                b(m, (0.0, 0.0), (0.05, 0.05), 0.06, 2.3, plain(sf::PLAIN, hex(0xc8a050)));
                for k in 0..5 {
                    let c = if k % 2 == 0 { hex(0xa8322e) } else { [0.88, 0.86, 0.80] };
                    b(m, (0.17, 0.0), (0.3, 0.07), 1.2 + 0.2 * k as f32, 1.4 + 0.2 * k as f32, plain(sf::CLOTH, c));
                }
                b(m, (0.12, 0.0), (0.21, 0.08), 1.75, 2.2, plain(sf::CLOTH, hex(0x2c3c6c)));
            }
            Mess => {
                let top = plain(sf::PLAIN, hex(pick(&[0xc8bfa8, 0xa8b4b0, 0xc0ae8c], self.p.b, 631)));
                b(m, (0.0, 0.0), (w, 0.76), 0.68, 0.74, top);
                for x in [-w * 0.3, w * 0.3] {
                    b(m, (x, 0.0), (0.08, 0.6), 0.0, 0.68, metal);
                }
                let c = plain(sf::PLAIN, if self.p.kind == 10 { colors(self.p.b).0 } else { hex(0x6c5a48) });
                for k in 0..4 {
                    for s in [-1.0, 1.0] {
                        let x = (k as f32 - 1.5) * 0.8;
                        b(m, (x, s * 0.66), (0.34, 0.34), 0.40, 0.46, c);
                        b(m, (x, s * 0.62), (0.07, 0.07), 0.0, 0.40, metal);
                    }
                }
                if dice(own, 632) < 0.7 {
                    let x = (dice(own, 633) - 0.5) * w * 0.7;
                    b(m, (x, 0.12), (0.4, 0.28), 0.74, 0.765, plain(sf::PLAIN, hex(0xb8683c)));
                }
            }
            Stand => {
                for k in 0..3 {
                    let (z, h) = (-d / 2.0 + (k as f32 + 0.5) * d / 3.0, 0.42 * (k + 1) as f32);
                    b(m, (0.0, z), (w, d / 3.0), 0.0, h - 0.06, metal);
                    b(m, (0.0, z - 0.04), (w, 0.34), h - 0.06, h, plain(sf::BOARDS, hex(0xc09458)));
                }
            }
            Drape => {
                let c = pick(&[0x8fb8b0, 0x9cb0c4, 0xb8c09c], self.p.b, 634);
                b(m, (0.0, 0.0), (w, 0.04), 1.98, 2.03, metal);
                let shut = 0.45 + 0.5 * dice(own, 636);
                let n = 4;
                for k in 0..n {
                    let x = -w / 2.0 + (k as f32 + 0.5) * w * shut / n as f32;
                    let z = if k % 2 == 0 { 0.03 } else { -0.03 };
                    b(
                        m,
                        (x, z),
                        (w * shut / n as f32, 0.05),
                        0.3,
                        1.98,
                        plain(sf::CLOTH, shade(hex(c), 0.92 + 0.1 * (k % 2) as f32)),
                    );
                }
            }
            Gurney => {
                b(m, (0.0, 0.0), (w * 0.8, d - 0.1), 0.62, 0.68, metal);
                b(m, (0.0, 0.0), (w * 0.76, d - 0.16), 0.68, 0.78, plain(sf::PLAIN, hex(0x39444c)));
                b(m, (0.0, -0.1), (w * 0.8, d * 0.5), 0.76, 0.81, white);
                for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    b(m, (x * w * 0.34, z * d * 0.4), (0.06, 0.06), 0.0, 0.62, metal);
                }
            }
            Wheelchair => {
                b(m, (0.0, -0.05), (0.46, 0.44), 0.44, 0.52, dark);
                b(m, (0.0, 0.2), (0.46, 0.06), 0.52, 0.98, dark);
                for x in [-0.29, 0.29] {
                    b(m, (x, 0.08), (0.05, 0.56), 0.0, 0.56, metal);
                    b(m, (x, -0.05), (0.06, 0.4), 0.66, 0.72, dark);
                }
                b(m, (0.0, -0.38), (0.4, 0.16), 0.1, 0.14, metal);
            }
            Pulpit => {
                b(m, (0.0, 0.0), (w * 0.8, d * 0.7), 0.0, 1.1, wood);
                b(m, (0.0, 0.0), (w, d), 1.1, 1.18, Look { col: shade(wood.col, 1.2), ..wood });
                b(m, (0.0, 0.05), (0.42, 0.3), 1.18, 1.22, white);
            }
            Piano => {
                let c = plain(sf::BOARDS, shade(WOOD, 0.55));
                b(m, (0.0, d / 2.0 - 0.18), (w, 0.36), 0.0, 1.25, c);
                b(m, (0.0, -0.08), (w, 0.4), 0.6, 0.74, c);
                b(m, (0.0, -0.16), (w * 0.9, 0.18), 0.74, 0.76, white);
                b(m, (0.0, -d / 2.0 - 0.3), (0.8, 0.32), 0.38, 0.46, c);
            }
            Cross => {
                b(m, (0.0, 0.0), (0.16, d), 0.95, 2.6, wood);
                b(m, (0.0, 0.0), (w * 0.8, d), 1.95, 2.1, wood);
            }
            Runner => {
                let c = hex(pick(&[0x7c2428, 0x6c2a34, 0x2c4468], self.p.b, 637));
                b(m, (0.0, 0.0), (w, d), 0.0, 0.012, plain(sf::CARPET, c));
                for x in [-1.0, 1.0] {
                    b(m, (x * (w / 2.0 - 0.1), 0.0), (0.07, d), 0.0, 0.016, plain(sf::CARPET, hex(0xb89450)));
                }
            }
            Lines => {
                for (k, c) in [0xb8483c, 0x3c78a0, 0xd0a840].into_iter().enumerate() {
                    b(m, ((k as f32 - 1.0) * 0.24, 0.0), (0.12, d), 0.0, 0.012, plain(sf::PLAIN, hex(c)));
                }
            }
            WoodStove => {
                b(m, (0.0, 0.0), (w + 0.2, d), 0.0, 0.05, plain(sf::STONE, [0.50, 0.46, 0.42]));
                b(m, (0.0, 0.0), (w * 0.7, d * 0.66), 0.18, 0.80, dark);
                b(m, (0.0, -d * 0.33), (w * 0.34, 0.03), 0.36, 0.6, plain(sf::PLAIN, hex(0x8c3c18)));
                b(m, (0.0, d * 0.16), (0.16, 0.16), 0.80, 2.4, dark);
            }
            Freezer => {
                b(m, (0.0, 0.0), (w, d), 0.0, 0.84, white);
                b(m, (0.0, 0.0), (w + 0.02, d + 0.02), 0.84, 0.92, plain(sf::PLAIN, [0.80, 0.80, 0.76]));
                b(m, (0.0, -d / 2.0 - 0.02), (0.2, 0.04), 0.74, 0.8, metal);
            }
            Sacks => {
                for k in 0..3 {
                    let c = hex(pick(&[0xc4a878, 0xb89a68, 0xd0c4a4], own ^ k, 638));
                    let (x, h) = ((k % 2) as f32 * 0.12 - 0.06, k as f32 * 0.2);
                    b(m, (x, 0.0), (w * 0.86, d * 0.8), h, h + 0.19, plain(sf::CLOTH, c));
                }
                b(m, (0.0, -d * 0.4), (w * 0.4, 0.02), 0.24, 0.36, plain(sf::PLAIN, hex(0x9c3c2c)));
            }
            Boots => {
                b(m, (0.0, 0.0), (w, d), 0.0, 0.05, dark);
                for k in 0..4 {
                    let x = (k as f32 + 0.5) / 4.0 * w - w / 2.0;
                    let c = plain(sf::PLAIN, hex(pick(&[0x5c4630, 0x3c4a38, 0x6c5a40], own ^ k, 640)));
                    b(m, (x, 0.0), (0.2, 0.28), 0.05, 0.14, c);
                    b(m, (x, 0.08), (0.18, 0.13), 0.14, 0.4, c);
                }
                b(m, (0.0, d / 2.0 - 0.03), (w, 0.05), 1.5, 1.6, wood);
                b(m, (-w * 0.2, d / 2.0 - 0.1), (0.4, 0.14), 0.75, 1.52, plain(sf::CLOTH, hex(0x7c6444)));
                b(m, (w * 0.22, d / 2.0 - 0.1), (0.36, 0.14), 0.85, 1.52, plain(sf::CLOTH, hex(0x4c5a70)));
            }
            Stairs => {
                let n = 8;
                for k in 0..n {
                    let x = w / 2.0 - (k as f32 + 0.5) / n as f32 * w;
                    b(m, (x, 0.0), (w / n as f32, d), 0.0, 0.2 + k as f32 * 0.19, wood);
                }
                b(m, (0.0, -d / 2.0 + 0.04), (w, 0.05), 1.0, 1.08, wood);
            }
            Plant => {
                b(m, (0.0, 0.0), (0.34, 0.34), 0.0, 0.34, plain(sf::PLAIN, hex(0xa45c3c)));
                b(m, (0.0, 0.0), (0.42, 0.42), 0.34, 0.75, plain(sf::GRASS, hex(0x5c8a48)));
                b(m, (0.05, 0.03), (0.28, 0.28), 0.75, 1.05, plain(sf::GRASS, hex(0x6c9a54)));
            }
            Court => {
                let line = plain(sf::PLAIN, [0.93, 0.92, 0.88]);
                b(m, (0.0, 0.0), (w, d), 0.0, 0.012, plain(sf::FLOORBOARDS, hex(0xc08a50)));
                let k = w / 28.0;
                let e = 0.07;
                let mut stripe = |at: P, s: P| b(m, at, s, 0.0, 0.02, line);
                for s in [-1.0, 1.0] {
                    stripe((0.0, s * (d / 2.0 - e)), (w, e * 2.0));
                    stripe((s * (w / 2.0 - e), 0.0), (e * 2.0, d));
                    // the key before each basket
                    stripe((s * (w / 2.0 - 5.8 * k), 0.0), (e * 2.0, 4.9 * k));
                    for t in [-1.0, 1.0] {
                        stripe((s * (w / 2.0 - 2.9 * k), t * 2.45 * k), (5.8 * k, e * 2.0));
                    }
                }
                stripe((0.0, 0.0), (e * 2.0, d));
                for s in [-1.0, 1.0] {
                    b(m, (s * (w / 2.0 + 0.25), 0.0), (0.14, 0.14), 0.0, 2.6, metal);
                    b(m, (s * (w / 2.0 - 0.1), 0.0), (0.06, 1.8), 2.2, 3.1, line);
                    b(m, (s * (w / 2.0 - 0.45), 0.0), (0.45, 0.45), 2.3, 2.35, plain(sf::PLAIN, hex(0xd05a24)));
                }
            }
            Rug => {
                let c = hex(pick(&[0x9a4a3c, 0x54708c, 0x8a7a4c, 0x6c5a70], own, 617));
                b(m, (0.0, 0.0), (w, d), 0.0, 0.012, plain(sf::CLOTH, c));
                b(m, (0.0, 0.0), (w - 0.3, d - 0.3), 0.0, 0.018, plain(sf::CHECKS, shade(c, 1.3)));
                b(m, (0.0, 0.0), (w - 0.8, d - 0.8), 0.0, 0.024, plain(sf::CLOTH, shade(c, 0.85)));
            }
        }
    }
}

/// Which way in was broken: the engine says that a building was, and that the dead come into the room
/// everyone goes through, not by what. So it is a window or the door of that room, always the same.
/// `at`: where in the town the wall is that gave, if that was noted. A window of that side then, or the front
/// door if it is the front.
pub fn broken_way(p: &Plan, at: Option<P>) -> Option<usize> {
    let s = &p.storeys[0];
    let hub = s.rooms.iter().position(|r| r.is(HUB))?;
    if let Some((x, y)) = at {
        let (u, v) = p.lot.inward(x, y);
        let (u, v) = (u / p.lot.w.max(1.0), v / p.lot.d.max(1.0));
        let side = match (u.abs() > v.abs(), u > 0.0, v > 0.0) {
            (true, right, _) => 3 - 2 * u8::from(right),
            (false, _, back) => 2 * u8::from(back),
        };
        // (of the room that everybody goes through if it has one there, for into that they come)
        let there = (0..s.windows.len()).filter(|&k| s.windows[k].side == side);
        let best = there.min_by_key(|&k| (s.windows[k].room != hub, (dice(p.b, 262 + k as u32) * 1e6) as u32));
        if side != 0 || dice(p.b, 262) < 0.4 {
            if best.is_some() {
                return best;
            }
        } else {
            return None;
        }
    }
    let glass: Vec<usize> = (0..s.windows.len()).filter(|&k| s.windows[k].room == hub).collect();
    let k = (dice(p.b, 262) * (glass.len() + 1) as f32) as usize;
    glass.get(k).copied()
}
