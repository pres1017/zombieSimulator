//! What stands about a farm and along the roads between them (Phase 5B): an open shed with hay under it, a tank for
//! gas, a windpump over its trough, a feed bin, a pen of pipe, an old tractor; bales in the fields, and the posts of
//! the fences by the road. All of it was there before the outbreak, and none of it is known to the engine.

use std::f32::consts::{FRAC_PI_4, TAU};

use super::super::mesh::{shade, V3};
use super::*;

type P = (f32, f32);

/// How one of these things is made: whose dice, and where it stands.
type Make = fn(&mut Maker<'_>, u32, &Frame);

const TIN: [f32; 3] = [0.66, 0.68, 0.67];
const HAY: [f32; 3] = [0.74, 0.62, 0.36];
const RUST: [f32; 3] = [0.48, 0.30, 0.22];

impl Maker<'_> {
    /// About the house of a farm, behind it and to its sides, wherever there is room.
    pub(super) fn farmyard(&mut self, k: u32, f: &Frame, a: f32, b: f32) {
        let mut taken: Vec<(P, f32)> = vec![];
        let side = if dice(k, 950) < 0.5 { 1.0 } else { -1.0 };
        // what there is, how many farms have it, how much room it takes, and where one would put it
        let all: [(Make, f32, f32, P); 7] = [
            (|m, id, g| m.open_shed(id, g), 0.62, 5.6, (side * (a + 13.0), b + 9.0)),
            (|m, id, g| m.pen(id, g), 0.45, 5.4, (-side * (a + 14.0), b + 15.0)),
            (|m, id, g| m.windpump(id, g), 0.34, 2.4, (side * (a * 0.3), b + 24.0)),
            (|m, id, g| m.feed_bin(id, g), 0.30, 2.2, (side * (a + 5.0), b + 19.0)),
            (|m, id, g| m.gas_tank(id, g), 0.66, 1.7, (-side * (a + 6.5), b + 1.5)),
            (|m, id, g| m.tractor(id, g), 0.42, 2.4, (side * (a + 9.0), -b * 0.2)),
            (|m, id, g| m.bales(id, g), 0.50, 3.6, (-side * (a + 3.0), b + 11.5)),
        ];
        for (n, (make, share, r, at)) in all.into_iter().enumerate() {
            let own = k.wrapping_mul(1_013) ^ (n as u32 + 1);
            if dice(own, 951) > share {
                continue;
            }
            // (three tries, each a little elsewhere)
            let spot = (0..3).map(|t| {
                let d = 2.0 + 5.0 * t as f32;
                (at.0 + d * (dice(own, 952 + t) - 0.5), at.1 + d * (dice(own, 956 + t) - 0.3))
            });
            let Some(at) = spot.into_iter().find(|p| self.vacant(k, f, *p, r, &taken)) else { continue };
            taken.push((at, r));
            let turn = (dice(own, 960) * 4.0).floor() * TAU / 4.0 + 0.3 * (dice(own, 961) - 0.5);
            make(self, own, &f.within(at.0, at.1, turn));
        }
    }

    /// A drum lying along x, or standing: eight sides are round enough from up here.
    #[allow(clippy::too_many_arguments)]
    fn drum(&mut self, g: &Frame, at: V3, r: f32, long: f32, stands: bool, round: Look, end: Look) {
        let p = |k: usize| {
            let t = (k as f32 + 0.5) * FRAC_PI_4;
            (t.cos() * r, t.sin() * r)
        };
        let s = &mut self.c.solid;
        for k in 0..8 {
            let (u, v) = (p(k), p(k + 1));
            if stands {
                let (u, v) = ((at[0] + u.0, at[1] + u.1), (at[0] + v.0, at[1] + v.1));
                g.wall(s, u, v, at[2], at[2] + long, (1.0, 1.0), round);
            } else {
                let (h, x) = (at[2] + r, long / 2.0);
                let c = [
                    [at[0] - x, at[1] + u.0, h + u.1],
                    [at[0] + x, at[1] + u.0, h + u.1],
                    [at[0] + x, at[1] + v.0, h + v.1],
                    [at[0] - x, at[1] + v.0, h + v.1],
                ];
                g.slab(s, c, Some((0.0, (u.0 + v.0).signum())), round);
            }
        }
        // (the ends, each of three pieces)
        for (i, j) in [((0, 1), (2, 3)), ((3, 4), (7, 0)), ((4, 5), (6, 7))] {
            let q = [i.0, i.1, j.0, j.1].map(p);
            if stands {
                g.slab(s, q.map(|q| [at[0] + q.0, at[1] + q.1, at[2] + long]), None, end);
            } else {
                for e in [-1.0f32, 1.0] {
                    let c = q.map(|q| [at[0] + e * long / 2.0, at[1] + q.0, at[2] + r + q.1]);
                    g.slab(s, c, Some((e, 0.0)), end);
                }
            }
        }
    }

    pub(super) fn bale(&mut self, id: u32, g: &Frame, at: P, h: f32) {
        let c = shade(HAY, 0.82 + 0.3 * dice(id, 962));
        let (round, end) = (plain(sf::CORRUGATED, c), plain(sf::DIRT, shade(c, 0.86)));
        self.drum(g, [at.0, at.1, h], 0.72, 1.35, false, round, end);
        if h == 0.0 {
            self.c.dark.footed(g, at, (1.4, 1.2), 0.6, layer::LINE, 0.42);
        }
    }

    fn bales(&mut self, id: u32, g: &Frame) {
        let n = 3 + (dice(id, 963) * 3.0) as u32;
        for j in 0..n {
            self.bale(id + j, g, (j as f32 * 1.45 - n as f32 * 0.72, 0.12 * (dice(id + j, 964) - 0.5)), 0.0);
        }
        if n > 3 {
            for j in 0..n - 2 {
                self.bale(id + j + 9, g, (j as f32 * 1.45 - n as f32 * 0.72 + 1.45, 0.0), 1.3);
            }
        }
    }

    /// A roof on posts, one long side walled, for hay and machines.
    fn open_shed(&mut self, id: u32, g: &Frame) {
        let (w, d, h) = (8.6, 5.6, 3.1);
        let wood = plain(sf::BOARDS, [0.46, 0.38, 0.30]);
        let tin = plain(sf::CORRUGATED, pick(&[TIN, [0.58, 0.44, 0.36], [0.50, 0.56, 0.52]], id, 965));
        let s = &mut self.c.solid;
        for i in 0..4 {
            let x = -w / 2.0 + w * i as f32 / 3.0;
            for y in [-d / 2.0, d / 2.0] {
                g.block(s, (x, y), (0.2, 0.2), 0.0, if y < 0.0 { h + 0.5 } else { h }, wood);
            }
        }
        let back = d / 2.0 + 0.02;
        g.wall(s, (w / 2.0, back), (-w / 2.0, back), 0.0, h, (1.0, 1.0), tin);
        g.wall(s, (-w / 2.0, back - 0.05), (w / 2.0, back - 0.05), 0.0, h, (1.0, 1.0), tin);
        let (e, y0, y1) = (w / 2.0 + 0.35, -d / 2.0 - 0.6, d / 2.0 + 0.4);
        let roof = Look { col: shade(tin.col, 1.05), ..plain(sf::SEAMED, tin.col) };
        g.slab(s, [[-e, y0, h + 0.6], [e, y0, h + 0.6], [e, y1, h], [-e, y1, h]], None, roof);
        g.wall(s, (-e, y0), (e, y0), h + 0.42, h + 0.6, (1.0, 1.0), wood);
        g.flat(
            &mut self.c.ground,
            (-w / 2.0, -d / 2.0),
            (w / 2.0, d / 2.0),
            layer::YARD,
            plain(sf::DIRT, [0.52, 0.45, 0.36]),
        );
        self.c.dark.footed(g, (0.0, 0.0), (w, d), 1.0, layer::LINE, 0.5);
        for j in 0..3 {
            if dice(id + j, 966) < 0.75 {
                self.bale(id + j, g, (-2.9 + 1.5 * j as f32, 1.4), 0.0);
            }
        }
    }

    /// A pen of pipe with a trough and a gate that stands open.
    fn pen(&mut self, id: u32, g: &Frame) {
        let steel = plain(sf::PLAIN, pick(&[[0.50, 0.44, 0.38], [0.44, 0.50, 0.46], RUST], id, 967));
        let (w, d) = (8.4, 6.2);
        let s = &mut self.c.solid;
        for (x, y, along, long) in [
            (0.0, d / 2.0, true, w),
            (-w / 2.0, 0.0, false, d),
            (w / 2.0, 0.0, false, d),
            (-1.4, -d / 2.0, true, w - 2.8),
        ] {
            for high in [0.45, 0.85, 1.25] {
                let size = if along { (long, 0.07) } else { (0.07, long) };
                g.block(s, (x, y), size, high, high + 0.07, steel);
            }
            let n = (long / 2.1).round() as i32;
            for i in 0..=n {
                let t = (i as f32 / n as f32 - 0.5) * long;
                let at = if along { (x + t, y) } else { (x, y + t) };
                g.block(s, at, (0.11, 0.11), 0.0, 1.42, steel);
            }
        }
        let gate = g.within(w / 2.0, -d / 2.0, 0.9);
        for high in [0.35, 0.75, 1.15] {
            gate.block(s, (-1.3, 0.0), (2.6, 0.06), high, high + 0.06, plain(sf::PLAIN, TIN));
        }
        g.block(s, (-1.8, 1.9), (2.2, 0.7), 0.0, 0.5, plain(sf::CORRUGATED, TIN));
        g.block(s, (-1.8, 1.9), (2.0, 0.5), 0.5, 0.51, plain(sf::PLAIN, [0.20, 0.27, 0.28]));
        g.flat(
            &mut self.c.ground,
            (-w / 2.0, -d / 2.0),
            (w / 2.0, d / 2.0),
            layer::YARD,
            plain(sf::DIRT, [0.50, 0.42, 0.33]),
        );
    }

    /// A tank on two saddles, for a house that no gas line comes to.
    fn gas_tank(&mut self, _id: u32, g: &Frame) {
        let white = plain(sf::PLAIN, [0.80, 0.80, 0.76]);
        for x in [-0.75, 0.75] {
            g.block(&mut self.c.solid, (x, 0.0), (0.22, 0.7), 0.0, 0.34, plain(sf::SLABS, CONCRETE));
        }
        self.drum(g, [0.0, 0.0, 0.26], 0.47, 2.5, false, white, plain(sf::PLAIN, [0.72, 0.72, 0.68]));
        g.block(&mut self.c.solid, (0.0, 0.0), (0.42, 0.34), 1.16, 1.36, plain(sf::PLAIN, [0.62, 0.62, 0.60]));
        self.c.dark.footed(g, (0.0, 0.0), (2.5, 0.9), 0.5, layer::LINE, 0.4);
    }

    /// Tin on a ring of concrete, a cone on top.
    fn feed_bin(&mut self, _id: u32, g: &Frame) {
        let tin = plain(sf::CORRUGATED, TIN);
        self.drum(g, [0.0, 0.0, 0.0], 1.75, 0.2, true, plain(sf::SLABS, CONCRETE), plain(sf::SLABS, CONCRETE));
        self.drum(g, [0.0, 0.0, 0.2], 1.6, 4.4, true, tin, tin);
        let p = |k: i32| {
            let t = (k as f32 + 0.5) * FRAC_PI_4;
            [t.cos() * 1.72, t.sin() * 1.72, 4.55]
        };
        for k in 0..8 {
            let top = [0.0, 0.0, 5.6];
            g.slab(&mut self.c.solid, [p(k), p(k + 1), top, top], None, plain(sf::SEAMED, shade(TIN, 0.94)));
        }
        self.c.dark.footed(g, (0.0, 0.0), (3.2, 3.2), 0.9, layer::LINE, 0.5);
    }

    /// A windpump over a trough: four legs, a wheel that nobody oils, a vane.
    fn windpump(&mut self, id: u32, g: &Frame) {
        let steel = plain(sf::PLAIN, [0.52, 0.51, 0.49]);
        let high = 8.2;
        let s = &mut self.c.solid;
        let leg = |h: f32| 1.05 - 0.92 * h / high;
        for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            // (in steps, each a little farther in)
            for i in 0..5 {
                let (h0, h1) = (high * i as f32 / 5.0, high * (i + 1) as f32 / 5.0);
                let r = leg((h0 + h1) / 2.0);
                g.block(s, (a * r, b * r), (0.12, 0.12), h0, h1 + 0.05, steel);
            }
        }
        for h in [1.7, 3.4, 5.0, 6.5] {
            let r = leg(h);
            for (x, y, along) in [(0.0, -r, true), (0.0, r, true), (-r, 0.0, false), (r, 0.0, false)] {
                g.block(s, (x, y), if along { (r * 2.0, 0.07) } else { (0.07, r * 2.0) }, h, h + 0.07, steel);
            }
        }
        // the wheel, seen from both sides
        let top = g.within(0.0, 0.0, dice(id, 968) * TAU);
        for k in 0..12 {
            let (t, u) = (k as f32 / 12.0 * TAU, (k as f32 + 0.62) / 12.0 * TAU);
            let p = |t: f32, r: f32| [t.cos() * r, -0.35, high + 0.2 + t.sin() * r];
            let c = [p(t, 0.35), p(u, 0.35), p(u, 1.5), p(t, 1.5)];
            let blade = plain(sf::PLAIN, shade(if dice(id + k, 969) < 0.3 { RUST } else { TIN }, 0.95));
            top.slab(s, c, Some((0.0, -1.0)), blade);
            top.slab(s, c, Some((0.0, 1.0)), blade);
        }
        top.block(s, (0.0, 0.5), (0.08, 1.9), high + 0.15, high + 0.23, steel);
        top.block(s, (0.0, 1.6), (0.05, 0.9), high - 0.15, high + 0.6, plain(sf::PLAIN, RUST));
        self.drum(
            g,
            [2.1, 0.0, 0.0],
            1.0,
            0.55,
            true,
            plain(sf::CORRUGATED, TIN),
            plain(sf::PLAIN, [0.20, 0.28, 0.29]),
        );
        self.c.dark.footed(g, (2.1, 0.0), (2.0, 2.0), 0.5, layer::LINE, 0.4);
    }

    fn tractor(&mut self, id: u32, g: &Frame) {
        let paint =
            plain(sf::PLAIN, pick(&[[0.34, 0.46, 0.26], [0.62, 0.24, 0.18], [0.30, 0.40, 0.56], RUST], id, 970));
        let dark = plain(sf::PLAIN, [0.15, 0.15, 0.16]);
        let s = &mut self.c.solid;
        g.block(s, (0.75, 0.0), (1.9, 0.62), 0.62, 1.32, paint);
        g.block(s, (1.72, 0.0), (0.06, 0.5), 0.70, 1.26, dark);
        g.block(s, (-0.55, 0.0), (0.9, 0.9), 0.55, 0.95, paint);
        g.block(s, (-0.62, 0.0), (0.46, 0.46), 0.95, 1.22, dark);
        g.block(s, (-0.86, 0.0), (0.08, 0.46), 1.22, 1.62, dark);
        g.block(s, (0.72, 0.18), (0.08, 0.08), 1.32, 1.95, dark);
        for y in [-0.82, 0.82] {
            // (the large wheels, of three boxes each)
            for (w, h0, h1) in [(1.42, 0.38, 1.04), (1.10, 0.14, 1.28), (0.62, 0.0, 1.42)] {
                g.block(s, (-0.55, y), (w, 0.34), h0, h1, dark);
            }
            g.block(s, (-0.55, y * 1.02), (0.5, 0.36), 0.48, 0.94, plain(sf::PLAIN, [0.70, 0.62, 0.34]));
            for (w, h0, h1) in [(0.70, 0.18, 0.52), (0.44, 0.0, 0.70)] {
                g.block(s, (1.35, y * 0.72), (w, 0.22), h0, h1, dark);
            }
        }
        self.c.dark.footed(g, (0.3, 0.0), (3.2, 1.8), 0.6, layer::LINE, 0.44);
    }

    /// What stands about a shop, an office or a school: a bench, boxes with newspapers, an ice chest or tubs of
    /// flowers by the front, and a dumpster and pallets behind.
    pub(super) fn shopyard(&mut self, k: u32, f: &Frame, kind: i8, a: f32, b: f32) {
        let door = build::front_door(kind, a * 2.0, k);
        let shop = matches!(class(kind), Class::Shop);
        let mut x = -a + 1.2;
        for n in 0..6u32 {
            let own = k.wrapping_mul(1_019) ^ (n + 1);
            x += 1.4 + 4.5 * dice(own, 980);
            if x > a - 1.0 {
                break;
            }
            let g = f.within(x, -b - 0.62, 0.0);
            let p = g.at(0.0, 0.0, 0.0);
            if (x - door).abs() < 2.6 || !self.free(p[0] + self.c.x, self.c.y - p[2], 0.7, k) {
                continue;
            }
            let s = &mut self.c.solid;
            let foot = match dice(own, 981) {
                r if r < 0.34 => {
                    let c = plain(sf::BOARDS, pick(&[[0.44, 0.33, 0.24], [0.30, 0.38, 0.32]], own, 982));
                    g.block(s, (0.0, -0.05), (1.7, 0.46), 0.40, 0.47, c);
                    g.block(s, (0.0, 0.2), (1.7, 0.07), 0.55, 0.92, c);
                    for u in [-0.7, 0.7] {
                        g.block(s, (u, 0.0), (0.08, 0.46), 0.0, 0.42, plain(sf::PLAIN, [0.22, 0.22, 0.23]));
                    }
                    (1.7, 0.6)
                }
                r if r < 0.56 && shop => {
                    for (j, u) in [-0.5, 0.0, 0.5].into_iter().enumerate() {
                        let c =
                            pick(&[[0.66, 0.24, 0.20], [0.24, 0.38, 0.58], [0.78, 0.66, 0.26]], own + j as u32, 983);
                        g.block(s, (u, 0.1), (0.42, 0.40), 0.32, 1.12, plain(sf::PLAIN, c));
                        g.block(s, (u, -0.105), (0.30, 0.02), 0.72, 1.02, plain(sf::PLAIN, [0.78, 0.77, 0.70]));
                        g.block(s, (u, 0.1), (0.12, 0.12), 0.0, 0.32, plain(sf::PLAIN, [0.24, 0.24, 0.25]));
                    }
                    (1.5, 0.5)
                }
                r if r < 0.76 && shop => {
                    // (ice)
                    g.block(s, (0.0, 0.1), (1.7, 0.8), 0.08, 1.75, plain(sf::PLAIN, [0.76, 0.78, 0.78]));
                    g.block(s, (0.0, -0.31), (1.5, 0.03), 1.32, 1.66, plain(sf::PLAIN, [0.26, 0.42, 0.62]));
                    g.block(s, (0.0, -0.31), (0.05, 0.05), 0.4, 1.2, plain(sf::PLAIN, [0.40, 0.42, 0.44]));
                    (1.7, 0.9)
                }
                _ => {
                    g.block(s, (0.0, 0.0), (1.2, 0.5), 0.0, 0.46, plain(sf::SLABS, [0.58, 0.56, 0.52]));
                    for j in 0..2 {
                        let p = g.at(j as f32 * 0.5 - 0.25, 0.0, 0.0);
                        let tone = 0.9 + 0.2 * dice(own + j, 41);
                        self.c.plants.extend([p[0], 0.42, p[2], 1.6, 25.0, tone, j as f32, 0.0]);
                    }
                    (1.2, 0.5)
                }
            };
            self.c.dark.footed(&g, (0.0, 0.0), foot, 0.4, layer::LINE, 0.36);
        }
        for (n, share, r) in [(0u32, 0.75, 1.5f32), (1, 0.45, 1.0)] {
            let own = k.wrapping_mul(1_021) ^ (n + 1);
            let at = ((dice(own, 984) - 0.5) * a * 1.5, b + r + 0.3);
            if dice(own, 985) > share || !self.vacant(k, f, at, r, &[]) {
                continue;
            }
            let g = f.within(at.0, at.1, 0.16 * (dice(own, 986) - 0.5));
            let s = &mut self.c.solid;
            if n == 0 {
                let c = pick(&[[0.24, 0.36, 0.28], [0.26, 0.32, 0.42], [0.42, 0.28, 0.22]], own, 987);
                g.block(s, (0.0, 0.0), (2.1, 1.35), 0.12, 1.25, plain(sf::CORRUGATED, c));
                g.block(s, (-0.53, 0.0), (1.04, 1.40), 1.25, 1.34, plain(sf::PLAIN, shade(c, 0.62)));
                g.block(s, (0.53, 0.0), (1.04, 1.40), 1.25, 1.34, plain(sf::PLAIN, shade(c, 0.70)));
                self.c.dark.footed(&g, (0.0, 0.0), (2.1, 1.35), 0.6, layer::LINE, 0.46);
            } else {
                for j in 0..2 + (dice(own, 988) * 4.0) as u32 {
                    let h = 0.15 * j as f32;
                    let g = g.within(0.0, 0.0, 0.14 * (dice(own + j, 989) - 0.5));
                    let c = shade([0.60, 0.48, 0.34], 0.8 + 0.3 * dice(own + j, 990));
                    g.block(s, (0.0, 0.0), (1.2, 1.0), h, h + 0.13, plain(sf::BOARDS, c));
                }
                self.c.dark.footed(&g, (0.0, 0.0), (1.2, 1.0), 0.5, layer::LINE, 0.4);
            }
        }
    }

    /// The posts of the fences along roads in the country: along pasture and field, with gaps where nobody
    /// ever put one up.
    pub(super) fn roadside(&mut self) {
        const EVERY: f32 = 4.5;
        if !self.near() || !self.land.refined {
            return;
        }
        let mid = (self.c.x + self.size / 2.0, self.c.y + self.size / 2.0);
        for k in self.land.roads_by(mid.0, mid.1, self.size / 2.0 + 8.0) {
            let (r, kind) = self.map.roads[k as usize];
            let kind = kind.min(4);
            let long = (r[2] - r[0]).hypot(r[3] - r[1]);
            if long < EVERY * 2.0 || kind == 4 {
                continue;
            }
            let u = ((r[2] - r[0]) / long, (r[3] - r[1]) / long);
            let away = WIDTH[usize::from(kind)] / 2.0 + 4.6;
            for side in [-1.0f32, 1.0] {
                for j in 1..(long / EVERY) as u32 {
                    let t = j as f32 * EVERY;
                    let (x, y) = (r[0] + u.0 * t - u.1 * away * side, r[1] + u.1 * t + u.0 * away * side);
                    if !self.holds(x, y) || self.land.dense(x, y) >= 3 || noise(x, y, 340.0, 41 + side as u32) < 0.42 {
                        continue;
                    }
                    let open = matches!(self.land.at(x, y), cover::PASTURE | cover::DRY | cover::CROP | cover::PLOWED);
                    if !open
                        || self.land.house_at(x, y, 4.0).is_some()
                        || self.paved(x, y, 3.0)
                        || self.land.road(self.map, x, y, 12.0).is_some_and(|q| q.2 < away - 0.4)
                    {
                        continue;
                    }
                    let id = k.wrapping_mul(131) ^ (j * 2 + u32::from(side > 0.0));
                    let f = self.frame(x, y, u.1.atan2(u.0) + 0.3 * (dice(id, 971) - 0.5));
                    let wood = plain(sf::BOARDS, shade([0.50, 0.44, 0.36], 0.8 + 0.4 * dice(id, 972)));
                    f.block(&mut self.c.solid, (0.0, 0.0), (0.16, 0.16), 0.0, 1.15 + 0.2 * dice(id, 973), wood);
                }
            }
        }
    }
}
