//! The buildings: what each looks like follows from what it is, how large the map says it is, and
//! its number. A house is some 40 faces; windows and brick are pictures (`godot/proto/art`).

use super::land::Lot;
use super::mesh::{dice, hex, mode, pick, plain, shade, surface as sf, Frame, Look, Mesh, Rgb};
use crate::map::House;

/// Rows of `openings.png`.
pub mod opening {
    pub const SHUTTERS: f32 = 1.0;
    pub const SASH: f32 = 2.0;
    pub const FRONT_DOOR: f32 = 3.0;
    pub const SHOP: f32 = 4.0;
    pub const SHOP_DOOR: f32 = 5.0;
    pub const OFFICE: f32 = 6.0;
    pub const CLASSROOM: f32 = 7.0;
    pub const GARAGE: f32 = 8.0;
    pub const ROLL_UP: f32 = 9.0;
    pub const CHURCH: f32 = 10.0;
    pub const ENGINE_BAY: f32 = 11.0;
    pub const WARD: f32 = 12.0;
    pub const EMERGENCY: f32 = 13.0;
    pub const HIGH: f32 = 14.0;
    pub const PLANK_DOOR: f32 = 15.0;
    pub const SIGNS: f32 = 18.0;
    pub const CROSS: f32 = 22.0;
    pub const STAR: f32 = 23.0;
}
use opening as op;

mod wings;

pub const STOREY: f32 = 3.0;

const SIDING: [u32; 12] = [
    0xe6e0d0, 0xe2d9c2, 0xd9dcd6, 0xb9c4c4, 0xb4bfa4, 0xd6c6a0, 0xc9b18c, 0xcfc9bd, 0xa9b4bd, 0xe0d2b4, 0xc4a690,
    0xdedccf,
];
const BRICKS: [u32; 6] = [0xa0604a, 0x9a5442, 0xb07a5c, 0xb89470, 0x8c5648, 0xa86a50];
const ROOFS: [u32; 9] = [0x6e6a6c, 0x5c5a60, 0x7c7068, 0x6a5a50, 0x84786c, 0x58606a, 0x74625a, 0x68706c, 0x8a8078];
const METAL: [u32; 6] = [0xa9aca8, 0x8f9a9a, 0xb4a48c, 0x9a7e68, 0xc0bcb0, 0x7f8c88];
const TRIM: Rgb = [0.90, 0.87, 0.80];
const WOOD: Rgb = [0.52, 0.40, 0.29];

/// Which sign hangs over a door, by the building's type.
fn sign(kind: i8) -> Option<f32> {
    Some(match kind {
        4 => 1.0,
        5 => 2.0,
        6 => 0.0,
        7 => 11.0,
        8 => 5.0,
        9 => 4.0,
        10 => 6.0,
        12 => 12.0,
        14 => 13.0,
        15 => 7.0,
        16 => 8.0,
        17 => 3.0,
        18 => 9.0,
        19 => 14.0,
        20 => 10.0,
        21 => 15.0,
        _ => return None,
    })
}

struct Site<'a> {
    m: &'a mut Mesh,
    f: Frame,
    id: u32,
    w: f32,
    d: f32,
    /// Close enough for porches, vents and doors.
    detail: bool,
    canopy: Option<(f32, f32)>,
    /// What is missing at its corners (`Land::cuts`): only in the refined treatment.
    cut: Option<[(f32, f32); 4]>,
    /// The dark along its foot ([`Mesh::band`]).
    dark: Mesh,
}

/// How high the walls of a building are, m.
pub fn height(h: &House, floors: i8) -> f32 {
    let n = f32::from(floors.max(1));
    match h.kind {
        10 => 3.6 * n + 0.6,
        11 => 4.6,
        13 | 14 => 6.0f32.max(n * 3.4),
        16 => 5.0,
        4 | 5 | 17 | 18 | 6 | 7 => 3.4 * n + 0.6,
        23 => {
            if h.w * h.d > 90.0 {
                3.8
            } else {
                2.4
            }
        }
        24 => 0.5,
        _ => STOREY * n,
    }
}

/// How high it is with its roof: for shadows, and to find what was touched.
pub fn top(h: &House, floors: i8) -> f32 {
    height(h, floors) + if pitched(h.kind) { (h.w.min(h.d) * 0.3).min(4.0) } else { 0.8 }
}

/// Whether a house has a garage door at the right end of its front.
pub fn garage(kind: i8, w: f32, id: u32) -> bool {
    kind == 0 && w > 13.0 && dice(id, 8) < 0.6
}

/// Where the front door is, m from the middle of the front to the right.
pub fn front_door(kind: i8, w: f32, id: u32) -> f32 {
    let at = |bays: f32, k: f32| (k + 0.5) * w / bays - w / 2.0;
    match kind {
        0 | 2 | 3 => {
            let bays = (w / 3.0).round().max(1.0);
            let last = if garage(kind, w, id) { bays - 1.0 } else { bays };
            at(bays, (dice(id, 9) * last).floor().min(last - 1.0).max(0.0))
        }
        1 | 20 => {
            let doors = (w / 6.0).floor().max(1.0);
            at(doors, (doors / 2.0).floor())
        }
        11 | 13 | 14 | 21..=24 => 0.0,
        _ => {
            let bays = (w / 3.4).round().max(1.0);
            at(bays, (bays / 2.0).floor())
        }
    }
}

fn pitched(kind: i8) -> bool {
    matches!(kind, 0 | 2 | 3 | 11 | 13 | 14 | 21 | 23)
}

/// `canopy`: where a roof of its own has room ([`super::land::Land::canopy`]).
#[allow(clippy::too_many_arguments)]
pub fn build(
    m: &mut Mesh,
    h: &House,
    lot: &Lot,
    floors: i8,
    id: u32,
    like: Option<(u32, i8)>,
    origin: (f32, f32),
    detail: bool,
    canopy: Option<(f32, f32)>,
    cut: Option<[(f32, f32); 4]>,
) -> Mesh {
    let f = Frame { x: lot.x - origin.0, y: lot.y - origin.1, angle: lot.angle, id: id as f32 };
    let mut s = Site { m, f, id, w: lot.w.max(3.0), d: lot.d.max(3.0), detail, canopy, cut, dark: Mesh::default() };
    let tall = height(h, floors);
    match h.kind {
        0 | 2 | 3 => s.house(tall, floors, h.kind),
        1 | 20 | 21 => s.flats(tall, floors, h.kind),
        11 => s.church(tall),
        13 | 14 => s.shed(tall, true, None),
        23 => s.shed(tall, false, like),
        22 => s.bunker(),
        24 => s.dock(),
        _ => s.shop(tall, floors, h.kind),
    }
    s.dark
}

/// What a house's walls and roof are of.
fn coat(id: u32, kind: i8) -> (Look, Look) {
    let dice = |salt: u32| dice(id, salt);
    let old = kind == 3;
    let skin = match () {
        _ if old => plain(sf::BOARDS, shade(WOOD, 0.9 + 0.4 * dice(2))),
        _ if dice(1) < 0.26 && kind == 0 => plain(sf::BRICK, hex(pick(&BRICKS, id, 2))),
        _ => plain(sf::SIDING, hex(pick(&SIDING, id, 2))),
    };
    let tin = old || kind == 2 && dice(4) < 0.5 || dice(4) < 0.10;
    let roof = if tin {
        plain(sf::SEAMED, hex(pick(&METAL, id, 5)))
    } else {
        plain(sf::SHINGLE, hex(pick(&ROOFS, id, 5)))
    };
    (skin, roof)
}

impl Site<'_> {
    fn dice(&self, salt: u32) -> f32 {
        dice(self.id, salt)
    }

    /// Four walls, `windows` in the bays of each: front, right, back, left.
    fn walls(&mut self, h: f32, floors: f32, skin: Look, windows: [f32; 4], bay: f32) {
        let (a, b) = (self.w / 2.0, self.d / 2.0);
        let c = [(-a, -b), (a, -b), (a, b), (-a, b)];
        for k in 0..4 {
            let (p, q) = (c[k], c[(k + 1) % 4]);
            let l = (q.0 - p.0).hypot(q.1 - p.1);
            let n = (l / bay).round().max(1.0);
            let look =
                Look { opening: windows[k], mode: if windows[k] > 0.0 { mode::WINDOWS } else { mode::NONE }, ..skin };
            self.f.wall(self.m, p, q, 0.0, h, (n, floors), look);
        }
    }

    /// Something in a wall, `out` m before it: its middle along the front, how wide, from `h0` to `h1`.
    fn front(&mut self, at: f32, wide: f32, h0: f32, h1: f32, out: f32, l: Look) {
        let b = -self.d / 2.0 - out;
        self.f.wall(self.m, (at - wide / 2.0, b), (at + wide / 2.0, b), h0, h1, (1.0, 1.0), l);
    }

    fn sign(&mut self, which: f32, at: f32, wide: f32, h: f32, out: f32) {
        // (a quarter of a square each)
        let (row, layer) = (which % 4.0, (which / 4.0).floor());
        let b = -self.d / 2.0 - out;
        let (p, q) = ((at - wide / 2.0, b), (at + wide / 2.0, b));
        let c = [
            self.f.at(p.0, p.1, h),
            self.f.at(q.0, q.1, h),
            self.f.at(q.0, q.1, h + wide / 4.0),
            self.f.at(p.0, p.1, h + wide / 4.0),
        ];
        let (y0, y1) = (1.0 - row / 4.0 - 0.25, 1.0 - row / 4.0);
        let l = Look { opening: op::SIGNS + layer, mode: mode::ONE, ..plain(sf::PLAIN, [1.0; 3]) };
        let out = super::mesh::sub(self.f.at(0.0, -1.0, 0.0), self.f.at(0.0, 0.0, 0.0));
        self.m.face(c, [[0.0; 2]; 4], [[0.0, y0], [1.0, y0], [1.0, y1], [0.0, y1]], out, l, self.f.id);
        self.f.wall(self.m, (q.0, b), (q.0, b + 0.12), h, h + wide / 4.0, (1.0, 1.0), plain(sf::PLAIN, [0.25; 3]));
    }

    /// A roof with its ridge along the longer side; `hip`: sloping at the ends too.
    fn roof(&mut self, h: f32, rise: f32, over: f32, l: Look, wall: Look, hip: bool) {
        let along = self.w >= self.d;
        let (a, b) = if along { (self.w / 2.0, self.d / 2.0) } else { (self.d / 2.0, self.w / 2.0) };
        let f = if along { self.f } else { self.f.within(0.0, 0.0, std::f32::consts::FRAC_PI_2) };
        let (ea, eb) = (a + over, b + over);
        let drop = rise * over / b.max(0.1);
        let ridge = if hip { (a - b * 0.8).max(0.0) } else { ea };
        let (lo, hi) = (h - drop, h + rise);
        for s in [-1.0, 1.0] {
            f.slab(
                self.m,
                [[-ea * s, eb * s, lo], [ea * s, eb * s, lo], [ridge * s, 0.0, hi], [-ridge * s, 0.0, hi]],
                None,
                l,
            );
            // the eaves' edge
            if self.detail {
                let trim = plain(sf::PLAIN, shade(TRIM, 0.92));
                f.slab(
                    self.m,
                    [[-ea, eb * s, lo - 0.18], [ea, eb * s, lo - 0.18], [ea, eb * s, lo], [-ea, eb * s, lo]],
                    Some((0.0, s)),
                    trim,
                );
            }
            if hip {
                f.slab(
                    self.m,
                    [[ea * s, -eb * s, lo], [ea * s, eb * s, lo], [ridge * s, 0.0, hi], [ridge * s, 0.0, hi]],
                    None,
                    l,
                );
            } else {
                let (p, q) = if s > 0.0 { ((a, -b), (a, b)) } else { ((-a, b), (-a, -b)) };
                f.gable(self.m, p, q, h, h + rise, wall);
                if self.detail {
                    let trim = plain(sf::PLAIN, shade(TRIM, 0.95));
                    for t in [-1.0, 1.0] {
                        let e = [
                            [ea * s, eb * t, lo - 0.2],
                            [ea * s, eb * t, lo],
                            [ea * s, 0.0, hi],
                            [ea * s, 0.0, hi - 0.2],
                        ];
                        f.slab(self.m, e, Some((s, 0.0)), trim);
                    }
                }
            }
        }
    }

    /// A flat roof behind a low wall.
    fn flat_roof(&mut self, h: f32, skin: Look) {
        let (a, b, up, t) = (self.w / 2.0, self.d / 2.0, 0.7, 0.35);
        let tar = shade(pick(&[hex(0x8a8680), hex(0x767678), hex(0x9a948a), hex(0x6c6c70)], self.id, 31), 1.0);
        self.f.flat(self.m, (-a, -b), (a, b), h, plain(sf::TAR, tar));
        let c = [(-a, -b), (a, -b), (a, b), (-a, b)];
        let cap = plain(sf::PLAIN, shade(skin.col, 1.12));
        for k in 0..4 {
            let (p, q) = (c[k], c[(k + 1) % 4]);
            self.f.wall(self.m, p, q, h, h + up, (1.0, 1.0), Look { opening: 0.0, mode: mode::NONE, ..skin });
            let s = |p: (f32, f32)| (p.0 * (1.0 - t / a), p.1 * (1.0 - t / b));
            let (pi, qi) = (s(p), s(q));
            self.f.wall(self.m, qi, pi, h, h + up, (1.0, 1.0), plain(sf::PLAIN, shade(skin.col, 0.7)));
            let top = [[p.0, p.1, h + up], [q.0, q.1, h + up], [qi.0, qi.1, h + up], [pi.0, pi.1, h + up]];
            self.f.slab(self.m, top, None, cap);
        }
        if self.detail {
            // mended in places, and pipes and skylights
            let on = |s: &Self, k: u32, w: f32, d: f32| {
                ((s.dice(300 + k) - 0.5) * (s.w - w - 1.4).max(0.0), (s.dice(330 + k) - 0.5) * (s.d - d - 1.4).max(0.0))
            };
            let much = self.w * self.d;
            for k in 0..((much / 90.0) as u32).clamp(1, 9) {
                let (w, d) = (
                    (1.5 + 4.0 * self.dice(360 + k)).min(self.w * 0.4),
                    (1.2 + 2.6 * self.dice(380 + k)).min(self.d * 0.4),
                );
                let at = on(self, k, w, d);
                let c = shade(tar, 0.74 + 0.40 * self.dice(400 + k));
                self.f.flat(
                    self.m,
                    (at.0 - w / 2.0, at.1 - d / 2.0),
                    (at.0 + w / 2.0, at.1 + d / 2.0),
                    h + 0.03 + 0.004 * k as f32,
                    plain(sf::TAR, c),
                );
            }
            for k in 0..((much / 110.0) as u32).clamp(1, 8) {
                let at = on(self, 12 + k, 0.4, 0.4);
                self.f.block(self.m, at, (0.26, 0.26), h, h + 0.7, plain(sf::PLAIN, [0.52, 0.53, 0.54]));
            }
            if much > 260.0 {
                for k in 0..((much / 260.0) as u32).min(5) {
                    let at = on(self, 22 + k, 2.4, 1.4);
                    self.f.block(self.m, at, (2.2, 1.2), h, h + 0.35, plain(sf::PLAIN, [0.60, 0.61, 0.60]));
                    self.f.flat(
                        self.m,
                        (at.0 - 0.95, at.1 - 0.45),
                        (at.0 + 0.95, at.1 + 0.45),
                        h + 0.37,
                        plain(sf::PLAIN, [0.42, 0.54, 0.60]),
                    );
                }
            }
            let n = ((self.w * self.d / 160.0) as u32).clamp(1, 7);
            for k in 0..n {
                let at = (
                    (self.dice(40 + k) - 0.5) * (self.w - 4.0).max(0.0),
                    (self.dice(50 + k) - 0.5) * (self.d - 4.0).max(0.0),
                );
                let gray = shade([0.66, 0.67, 0.66], 0.85 + 0.25 * self.dice(60 + k));
                self.f.block(self.m, at, (1.8, 1.4), h, h + 1.1, plain(sf::CORRUGATED, gray));
                self.f.flat(
                    self.m,
                    (at.0 - 0.5, at.1 - 0.5),
                    (at.0 + 0.5, at.1 + 0.5),
                    h + 1.12,
                    plain(sf::PLAIN, [0.24, 0.25, 0.27]),
                );
            }
        }
    }

    fn house(&mut self, h: f32, floors: i8, kind: i8) {
        let old = kind == 3;
        let (skin, roof) = coat(self.id, kind);
        let win = if self.dice(3) < 0.4 { op::SHUTTERS } else { op::SASH };
        let short = self.w.min(self.d);
        let rise = short * (0.24 + 0.10 * self.dice(6));
        let hip = self.dice(7) < 0.28 && !old;
        let (n, windows) = (f32::from(floors.max(1)), [win, op::SASH, op::SASH, op::SASH]);
        let rise = if let Some(cut) = self.cut {
            let door = front_door(kind, self.w, self.id);
            let slope = 0.27 + 0.13 * self.dice(6);
            self.pitched_parts(&cut, h, n, skin, windows, 3.0, slope, roof, true, Some(door))
        } else {
            self.walls(h, n, skin, windows, 3.0);
            self.roof(h, rise, 0.5, roof, skin, hip);
            rise
        };
        if !self.detail {
            return;
        }
        // foundation
        for (p, q) in ring(self.w / 2.0 + 0.04, self.d / 2.0 + 0.04) {
            self.f.wall(self.m, p, q, 0.0, 0.35, (1.0, 1.0), plain(sf::STONE, [0.55, 0.53, 0.50]));
        }
        let bays = (self.w / 3.0).round().max(1.0);
        let bay = self.w / bays;
        let half = self.w / 2.0;
        let slot = |k: f32| (k + 0.5) * bay - half;
        // a garage takes the end of a wide house
        let garage = garage(kind, self.w, self.id);
        let patch = Look { ..skin };
        if garage {
            self.front(slot(bays - 1.0), bay, 0.0, 3.0, 0.02, patch);
            self.front(
                slot(bays - 1.0),
                bay.min(3.4),
                0.0,
                2.7,
                0.05,
                Look { opening: op::GARAGE, mode: mode::ONE, ..skin },
            );
        }
        let at = front_door(kind, self.w, self.id);
        self.front(at, bay, 0.0, 3.0, 0.02, patch);
        self.front(at, 2.9, 0.0, 2.9, 0.05, Look { opening: op::FRONT_DOOR, mode: mode::ONE, ..skin });
        // the porch: a step, or a deck with a roof on posts
        let paint = shade(TRIM, 0.9 + 0.1 * self.dice(12));
        let b = -self.d / 2.0;
        if self.dice(10) < 0.68 && self.w > 6.0 {
            let wide = (bay * (1.0 + (self.dice(11) * 2.2).floor())).clamp(3.0, self.w * 0.8);
            let mid = at.clamp(-self.w / 2.0 + wide / 2.0, self.w / 2.0 - wide / 2.0);
            let deep = 2.1;
            self.f.block(
                self.m,
                (mid, b - deep / 2.0),
                (wide, deep),
                0.0,
                0.32,
                plain(sf::FLOORBOARDS, shade(WOOD, 1.25)),
            );
            let eave = 2.45;
            let l = Look { ..roof };
            let (p, q) = (mid - wide / 2.0 - 0.3, mid + wide / 2.0 + 0.3);
            self.f.slab(
                self.m,
                [[p, b - deep - 0.3, eave], [q, b - deep - 0.3, eave], [q, b, eave + 0.75], [p, b, eave + 0.75]],
                None,
                l,
            );
            let trim = plain(sf::PLAIN, paint);
            self.f.wall(self.m, (p, b - deep - 0.3), (q, b - deep - 0.3), eave - 0.2, eave, (1.0, 1.0), trim);
            self.f.wall(self.m, (q, b - deep - 0.3), (q, b), eave - 0.2, eave, (1.0, 1.0), trim);
            self.f.wall(self.m, (p, b), (p, b - deep - 0.3), eave - 0.2, eave, (1.0, 1.0), trim);
            let posts = (wide / 2.6).round().max(1.0);
            for k in 0..=posts as i32 {
                let x = mid - wide / 2.0 + 0.12 + (wide - 0.24) * k as f32 / posts;
                self.f.block(self.m, (x, b - deep + 0.12), (0.17, 0.17), 0.32, eave, trim);
                if k > 0 {
                    // a rail, open at the door
                    let y = x - (wide - 0.24) / posts;
                    if at < y || at > x {
                        self.f.wall(self.m, (y, b - deep + 0.1), (x, b - deep + 0.1), 0.95, 1.05, (1.0, 1.0), trim);
                        let l = Look { opening: super::chunk::PICKETS, mode: mode::CUT, ..trim };
                        self.f.wall(
                            self.m,
                            (y, b - deep + 0.1),
                            (x, b - deep + 0.1),
                            0.32,
                            1.0,
                            ((x - y) / 1.5, 1.0),
                            l,
                        );
                    }
                }
            }
            // the lantern by the door
            self.front(
                at + 0.95,
                0.2,
                1.75,
                2.1,
                0.12,
                Look { mode: mode::GLOW, ..plain(sf::PLAIN, [1.0, 0.82, 0.48]) },
            );
        } else {
            self.f.block(self.m, (at, b - 0.6), (1.8, 1.2), 0.0, 0.25, plain(sf::SLABS, [0.70, 0.68, 0.64]));
            let hood = [[at - 1.0, b - 1.0, 2.45], [at + 1.0, b - 1.0, 2.45], [at + 1.0, b, 2.85], [at - 1.0, b, 2.85]];
            self.f.slab(self.m, hood, None, roof);
        }
        if self.dice(13) < 0.42 {
            let x = (self.dice(14) - 0.5) * self.w * 0.6;
            let c = plain(sf::BRICK, hex(pick(&BRICKS, self.id, 15)));
            self.f.block(self.m, (x, self.d * 0.18), (0.8, 0.7), h * 0.9, h + rise + 0.7, c);
            self.f.block(
                self.m,
                (x, self.d * 0.18),
                (0.95, 0.85),
                h + rise + 0.6,
                h + rise + 0.8,
                plain(sf::STONE, [0.5, 0.48, 0.46]),
            );
        }
        if self.dice(16) < 0.5 {
            // the air conditioner, behind
            self.f.block(
                self.m,
                (self.w * 0.3, self.d / 2.0 + 0.7),
                (0.9, 0.9),
                0.0,
                0.9,
                plain(sf::CORRUGATED, [0.70, 0.71, 0.69]),
            );
        }
    }

    fn flats(&mut self, h: f32, floors: i8, kind: i8) {
        let skin = match kind {
            1 => plain(sf::BRICK, hex(pick(&BRICKS, self.id, 2))),
            20 => plain(sf::STUCCO, hex(pick(&[0xd8c49a, 0xc9b6a0, 0xb9c2b0], self.id, 2))),
            _ => plain(sf::BRICK, hex(0xb89478)),
        };
        let n = f32::from(floors.max(1));
        let roof = plain(sf::SHINGLE, hex(pick(&ROOFS, self.id, 5)));
        match self.cut {
            Some(cut) if pitched(kind) => {
                self.pitched_parts(&cut, h, n, skin, [op::SASH; 4], 3.0, 0.22, roof, false, None);
            }
            Some(cut) => {
                self.flat_parts(&cut, h, n, skin, [op::SASH; 4], 3.0);
            }
            None => self.walls(h, n, skin, [op::SASH; 4], 3.0),
        }
        if self.cut.is_some() {
        } else if pitched(kind) {
            self.roof(
                h,
                (self.w.min(self.d) * 0.22).min(3.5),
                0.6,
                plain(sf::SHINGLE, hex(pick(&ROOFS, self.id, 5))),
                skin,
                true,
            );
        } else {
            self.flat_roof(h, skin);
        }
        if !self.detail {
            return;
        }
        if kind == 1 || kind == 20 {
            // walkways along the front, floor by floor, and stairs
            let b = -self.d / 2.0;
            let deck = plain(sf::SLABS, [0.68, 0.66, 0.62]);
            let rail = Look { opening: super::chunk::PICKETS, mode: mode::CUT, ..plain(sf::PLAIN, [0.34, 0.33, 0.33]) };
            for k in 0..floors.max(1) {
                let y = f32::from(k) * STOREY;
                if k > 0 {
                    self.f.block(self.m, (0.0, b - 0.8), (self.w, 1.6), y - 0.15, y, deck);
                    self.f.wall(
                        self.m,
                        (-self.w / 2.0, b - 1.55),
                        (self.w / 2.0, b - 1.55),
                        y,
                        y + 1.0,
                        (self.w / 1.5, 1.0),
                        rail,
                    );
                }
                let doors = (self.w / 6.0).floor().max(1.0);
                for j in 0..doors as i32 {
                    let x = (j as f32 + 0.5) / doors * self.w - self.w / 2.0;
                    self.front(x, 2.9, y, y + 2.95, 0.05, Look { opening: op::FRONT_DOOR, mode: mode::ONE, ..skin });
                }
            }
            for j in 0..=(self.w / 6.0) as i32 {
                let x = -self.w / 2.0 + 0.15 + (self.w - 0.3) * j as f32 / (self.w / 6.0).floor().max(1.0);
                self.f.block(self.m, (x, b - 1.5), (0.18, 0.18), 0.0, h - 0.1, plain(sf::PLAIN, shade(TRIM, 0.8)));
            }
            self.f.block(self.m, (0.0, b - 0.8), (self.w + 0.4, 1.7), h - 0.12, h + 0.08, deck);
        } else {
            self.front(0.0, 4.4, 0.0, 3.0, 0.05, Look { opening: op::SHOP_DOOR, mode: mode::ONE, ..skin });
        }
        if let Some(s) = sign(kind) {
            self.sign(s, -self.w * 0.28, 5.0, h - 1.4, if kind == 20 { 1.75 } else { 0.1 });
        }
    }

    fn shop(&mut self, h: f32, floors: i8, kind: i8) {
        let n = f32::from(floors.max(1));
        let skin = match kind {
            8 | 9 => plain(sf::STUCCO, hex(pick(&[0xdcd8c8, 0xd2cabc, 0xcfd4d0], self.id, 2))),
            10 => plain(sf::BRICK, hex(pick(&[0xb58a66, 0xa86a50, 0xba9874], self.id, 2))),
            17 => plain(sf::STUCCO, hex(0xe0dccc)),
            _ if self.dice(1) < 0.62 || kind == 6 => plain(sf::BRICK, hex(pick(&BRICKS, self.id, 2))),
            _ if self.dice(1) < 0.8 => plain(sf::STONE, hex(pick(&[0xc9b896, 0xbfb09a, 0xd4c8ae], self.id, 2))),
            _ => plain(sf::STUCCO, hex(pick(&[0xcdbb98, 0xc2b8a4, 0xa8b0a8, 0xc49a7c], self.id, 2))),
        };
        let side = match kind {
            8 | 9 => op::WARD,
            10 => op::CLASSROOM,
            12 | 15 => op::OFFICE,
            _ if n > 1.0 => op::SASH,
            _ => op::HIGH,
        };
        let shopfront = matches!(kind, 4..=7 | 17 | 18);
        let front = if shopfront && n == 1.0 { op::SHOP } else { side };
        let bay = if kind == 10 { 4.0 } else { 3.4 };
        let (mid, broad) = if let Some(cut) = self.cut {
            self.flat_parts(&cut, h, n, skin, [front, side, side, side], bay)
        } else {
            self.walls(h, n, skin, [front, side, side, side], bay);
            self.flat_roof(h, skin);
            (0.0, self.w)
        };
        if !self.detail {
            return;
        }
        let b = -self.d / 2.0;
        let bays = (self.w / 3.4).round().max(1.0);
        let bay = self.w / bays;
        if shopfront && n > 1.0 {
            for k in 0..bays as i32 {
                let x = (k as f32 + 0.5) * bay - self.w / 2.0;
                self.front(x, bay, 0.0, 3.4, 0.04, Look { opening: op::SHOP, mode: mode::ONE, ..skin });
            }
        }
        let at = front_door(kind, self.w, self.id);
        self.front(at, bay, 0.0, 3.5, 0.06, skin);
        let door = match kind {
            8 | 9 => op::EMERGENCY,
            16 => op::PLANK_DOOR,
            _ => op::SHOP_DOOR,
        };
        self.front(at, 3.2, 0.0, 3.0, 0.09, Look { opening: door, mode: mode::ONE, ..skin });
        if kind == 16 {
            for k in 0..bays as i32 {
                let x = (k as f32 + 0.5) * bay - self.w / 2.0;
                if (x - at).abs() > 1.0 {
                    self.front(
                        x,
                        bay.min(4.2),
                        0.0,
                        4.2,
                        0.06,
                        Look { opening: op::ENGINE_BAY, mode: mode::ONE, ..skin },
                    );
                }
            }
        }
        if shopfront && kind != 17 {
            // the awning, striped: a face for each stripe
            let c = match kind {
                6 => hex(0x3f8f80),
                _ => hex(pick(&[0x9a4a3c, 0x3e6e5c, 0x486a88, 0xa8763a, 0x74505c], self.id, 20)),
            };
            let stripes = (self.w / 0.9).round().max(2.0);
            let step = self.w / stripes;
            for k in 0..stripes as i32 {
                let x = k as f32 * step - self.w / 2.0;
                let l = plain(sf::CLOTH, if k % 2 == 0 { c } else { [0.88, 0.85, 0.76] });
                self.f.slab(
                    self.m,
                    [[x, b - 1.5, 2.55], [x + step, b - 1.5, 2.55], [x + step, b, 3.25], [x, b, 3.25]],
                    None,
                    l,
                );
                self.f.wall(
                    self.m,
                    (x, b - 1.5),
                    (x + step, b - 1.5),
                    2.25,
                    2.55,
                    (1.0, 1.0),
                    Look { col: shade(l.col, 0.9), ..l },
                );
            }
        }
        if let Some(s) = sign(kind) {
            let wide = (broad * 0.55).clamp(3.2, 7.0);
            self.sign(s, mid, wide, h - wide / 4.0 + 0.45, 0.14);
        }
        if kind == 6 {
            let l = Look { opening: op::CROSS, mode: mode::CUT, ..plain(sf::PLAIN, [1.0; 3]) };
            self.front(self.w * 0.40, 1.9, h - 1.1, h + 0.8, 0.22, l);
            let l = Look { opening: op::STAR, mode: mode::CUT, ..plain(sf::PLAIN, [1.0; 3]) };
            let a = self.w / 2.0 + 0.03;
            self.f.wall(self.m, (a, -2.4), (a, 2.4), 0.4, 4.0, (1.0, 1.0), l);
            self.f.wall(self.m, (-a, 2.4), (-a, -2.4), 0.4, 4.0, (1.0, 1.0), l);
        }
        if matches!(kind, 8 | 9) && self.canopy.is_some() {
            // a roof over the drive to the emergency door
            let (deep, wide) = (5.0, 8.0f32.min(self.w));
            self.f.block(self.m, (at, b - deep / 2.0), (wide, deep), 3.2, 3.6, plain(sf::PLAIN, [0.86, 0.86, 0.82]));
            for (x, y) in [(-1.0, 0.95), (1.0, 0.95)] {
                self.f.block(
                    self.m,
                    (at + x * (wide / 2.0 - 0.3), b - deep * y),
                    (0.35, 0.35),
                    0.0,
                    3.2,
                    plain(sf::PLAIN, [0.7, 0.7, 0.68]),
                );
            }
        }
        if let Some((x0, y)) = self.canopy.filter(|_| kind == 17) {
            // pumps under a roof of their own
            let wide = 11.0;
            self.f.block(self.m, (x0, y), (wide, 6.5), 4.4, 5.1, plain(sf::PLAIN, hex(0xc84a3c)));
            self.f.flat(
                self.m,
                (x0 - wide / 2.0 + 0.2, y - 3.05),
                (x0 + wide / 2.0 - 0.2, y + 3.05),
                5.12,
                plain(sf::TAR, [0.80, 0.79, 0.76]),
            );
            for x in [x0 - 3.6, x0 + 3.6] {
                self.f.block(self.m, (x, y), (0.4, 0.4), 0.0, 4.4, plain(sf::PLAIN, [0.78; 3]));
                self.f.block(self.m, (x, y), (1.0, 3.6), 0.0, 0.2, plain(sf::SLABS, [0.7; 3]));
                for z in [-1.1, 1.1] {
                    self.f.block(self.m, (x, y + z), (0.6, 0.8), 0.2, 1.75, plain(sf::PLAIN, hex(0xd8d4c8)));
                    self.f.block(
                        self.m,
                        (x, y + z),
                        (0.62, 0.5),
                        1.1,
                        1.5,
                        Look { mode: mode::GLOW, ..plain(sf::PLAIN, [0.5, 0.6, 0.62]) },
                    );
                }
            }
        }
        if kind == 10 {
            let x = -self.w * 0.3;
            self.flag(x, b - 5.0);
        }
        if matches!(kind, 15 | 16) {
            self.flag(self.w * 0.42, b - 3.0);
        }
    }

    fn flag(&mut self, a: f32, b: f32) {
        self.f.block(self.m, (a, b), (0.14, 0.14), 0.0, 8.0, plain(sf::PLAIN, [0.82; 3]));
        let l = Look { opening: op::STAR, mode: mode::CUT, ..plain(sf::PLAIN, [1.0; 3]) };
        self.f.wall(self.m, (a + 0.05, b), (a + 2.4, b), 6.2, 7.9, (1.0, 1.0), l);
        self.f.wall(self.m, (a + 2.4, b + 0.02), (a + 0.05, b + 0.02), 6.2, 7.9, (1.0, 1.0), l);
    }

    fn church(&mut self, h: f32) {
        let skin = if self.dice(1) < 0.55 {
            plain(sf::SIDING, hex(0xeae6da))
        } else {
            plain(sf::BRICK, hex(pick(&BRICKS, self.id, 2)))
        };
        let rise = (self.w.min(self.d) * 0.42).min(6.0);
        let roof = plain(sf::SHINGLE, hex(pick(&ROOFS, self.id, 5)));
        let windows = [0.0, op::CHURCH, 0.0, op::CHURCH];
        let rise = if let Some(cut) = self.cut {
            self.pitched_parts(&cut, h, 1.0, skin, windows, 3.4, 0.42, roof, false, None)
        } else {
            self.walls(h, 1.0, skin, windows, 3.4);
            self.roof(h, rise, 0.5, roof, skin, false);
            rise
        };
        let b = -self.d / 2.0;
        // the steeple over the door
        let (t, wide) = (h + rise + 2.0, 3.0);
        self.f.block(self.m, (0.0, b + 0.9), (wide, wide), 0.0, t, skin);
        for k in 0..4 {
            let g = self.f.within(0.0, b + 0.9, k as f32 * std::f32::consts::FRAC_PI_2);
            let e = wide / 2.0 + 0.15;
            g.slab(
                self.m,
                [[-e, -e, t], [e, -e, t], [0.0, 0.0, t + 5.0], [0.0, 0.0, t + 5.0]],
                Some((0.0, -1.0)),
                roof,
            );
        }
        let c = plain(sf::PLAIN, [0.92, 0.90, 0.82]);
        self.f.block(self.m, (0.0, b + 0.9), (0.12, 0.12), t + 4.8, t + 6.4, c);
        self.f.block(self.m, (0.0, b + 0.9), (0.8, 0.12), t + 5.6, t + 5.75, c);
        let y = b + 0.9 - wide / 2.0 - 0.05;
        self.f.wall(
            self.m,
            (-1.4, y),
            (1.4, y),
            0.0,
            2.9,
            (1.0, 1.0),
            Look { opening: op::FRONT_DOOR, mode: mode::ONE, ..skin },
        );
        self.f.wall(
            self.m,
            (-1.4, y),
            (1.4, y),
            3.6,
            6.4,
            (1.0, 1.0),
            Look { opening: op::CHURCH, mode: mode::ONE, ..skin },
        );
    }

    /// Sheds, barns, and with `works` factories and depots. One that belongs to a house is `like` it.
    fn shed(&mut self, h: f32, works: bool, like: Option<(u32, i8)>) {
        let barn = !works && self.w * self.d > 90.0;
        let skin = match () {
            _ if barn && self.dice(1) < 0.45 => plain(sf::BOARDS, hex(0x8e4638)),
            _ if barn => plain(sf::CORRUGATED, hex(pick(&METAL, self.id, 2))),
            _ if works => plain(sf::CORRUGATED, hex(pick(&[0xb4b8b4, 0xa8b4b8, 0xc0b49c], self.id, 2))),
            _ if self.dice(1) < 0.5 => plain(sf::BOARDS, shade(WOOD, 0.8 + 0.6 * self.dice(2))),
            _ => plain(sf::CORRUGATED, hex(pick(&METAL, self.id, 2))),
        };
        let win = if works { op::HIGH } else { 0.0 };
        let short = self.w.min(self.d);
        let (slope, roof) = (if barn { 0.36 } else { 0.2 }, plain(sf::SEAMED, hex(pick(&METAL, self.id, 5))));
        let (skin, roof) = like.map_or((skin, roof), |(id, kind)| coat(id, kind));
        if let Some(cut) = self.cut {
            self.pitched_parts(&cut, h, 1.0, skin, [0.0, win, win, win], 5.0, slope, roof, false, None);
        } else {
            self.walls(h, 1.0, skin, [0.0, win, win, win], 5.0);
            self.roof(h, (short * slope).min(4.5), 0.3, roof, skin, false);
        }
        if works {
            let n = (self.w / 9.0).floor().max(1.0);
            for k in 0..n as i32 {
                let x = (k as f32 + 0.5) / n * self.w - self.w / 2.0;
                self.front(x, 4.2, 0.0, 4.2, 0.05, Look { opening: op::ROLL_UP, mode: mode::ONE, ..skin });
            }
            if self.detail {
                self.sign(13.0, 0.0, 6.0, h - 1.6, 0.1);
            }
        } else if barn {
            self.front(0.0, 4.0, 0.0, 3.5, 0.05, Look { opening: op::ROLL_UP, mode: mode::ONE, ..skin });
        } else {
            self.front(0.0, 2.2, 0.0, 2.2, 0.04, Look { opening: op::PLANK_DOOR, mode: mode::ONE, ..skin });
        }
    }

    fn bunker(&mut self) {
        self.f.block(self.m, (0.0, 0.0), (self.w, self.d), 0.0, 0.5, plain(sf::STONE, [0.5, 0.5, 0.47]));
        self.f.block(self.m, (0.0, 0.0), (1.4, 1.4), 0.5, 0.75, plain(sf::CORRUGATED, [0.38, 0.40, 0.36]));
    }

    fn dock(&mut self) {
        self.f.block(self.m, (0.0, 0.0), (self.w, self.d), 0.2, 0.5, plain(sf::FLOORBOARDS, shade(WOOD, 1.2)));
    }
}

/// The four sides of a rectangle, each facing out.
pub fn ring(a: f32, b: f32) -> [((f32, f32), (f32, f32)); 4] {
    let c = [(-a, -b), (a, -b), (a, b), (-a, b)];
    [0, 1, 2, 3].map(|k| (c[k], c[(k + 1) % 4]))
}
