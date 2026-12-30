//! The refined treatment of the close-range experiment: the same buildings, but standing as their true
//! outlines have it, with wings, lower parts, porches, cross gables and dormers where there was one
//! large box under one large roof. What is inside is still laid out over the whole rectangle
//! (`super::super::plan`), so whatever is missing from it at a corner is a porch or a lower part.

use super::*;

type P = (f32, f32);

/// How high the dark along walls lies: over what is paved, under what the sun casts.
const FOOT: f32 = 0.082;

/// Part of a building seen from above: from (a0, b0) to (a1, b1).
#[derive(Debug, Clone, Copy)]
pub(super) struct Part {
    a0: f32,
    b0: f32,
    a1: f32,
    b1: f32,
}

impl Part {
    fn mid(&self) -> P {
        ((self.a0 + self.a1) / 2.0, (self.b0 + self.b1) / 2.0)
    }

    fn size(&self) -> P {
        (self.a1 - self.a0, self.b1 - self.b0)
    }

    fn has(&self, a: f32) -> bool {
        self.a0 - 0.6 < a && a < self.a1 + 0.6
    }
}

/// A building taken apart: the main part, what stands out from it to one side, and what is missing
/// beside that.
pub(super) struct Parts {
    main: Part,
    wing: Option<Part>,
    /// To which side the wing goes: front, right, back, left.
    side: usize,
    missing: Vec<Part>,
}

fn apart(w: f32, d: f32, cut: &[P; 4]) -> Parts {
    let (a, b) = (w / 2.0, d / 2.0);
    let whole = Part { a0: -a, b0: -b, a1: a, b1: b };
    // the side by which the most is missing
    let ends = |side: usize| match side {
        0 => (cut[0], cut[1]),
        1 => (cut[1], cut[2]),
        2 => (cut[3], cut[2]),
        _ => (cut[0], cut[3]),
    };
    let lost = |side: usize| {
        let (p, q) = ends(side);
        p.0 * p.1 + q.0 * q.1 + if side.is_multiple_of(2) { 0.01 } else { 0.0 }
    };
    let side = (0..4).max_by(|&i, &j| lost(i).total_cmp(&lost(j))).unwrap_or(0);
    let (p, q) = ends(side);
    if lost(side) < 3.0 {
        return Parts { main: whole, wing: None, side: 0, missing: vec![] };
    }
    // `deep` goes into the building from that side, the other along it
    let (deep, along) = if side % 2 == 0 { (p.1.max(q.1), (p.0, q.0)) } else { (p.0.max(q.0), (p.1, q.1)) };
    let long = if side % 2 == 0 { w } else { d };
    if along.0 + along.1 > long - 2.0 {
        return Parts { main: whole, wing: None, side: 0, missing: vec![] };
    }
    let strip = |from: f32, to: f32| match side {
        0 => Part { a0: from - a, a1: to - a, b0: -b, b1: -b + deep },
        2 => Part { a0: from - a, a1: to - a, b0: b - deep, b1: b },
        1 => Part { a0: a - deep, a1: a, b0: from - b, b1: to - b },
        _ => Part { a0: -a, a1: -a + deep, b0: from - b, b1: to - b },
    };
    let mut main = whole;
    match side {
        0 => main.b0 += deep,
        2 => main.b1 -= deep,
        1 => main.a1 -= deep,
        _ => main.a0 += deep,
    }
    let mut missing = vec![];
    if along.0 > 0.0 {
        missing.push(strip(0.0, along.0));
    }
    if along.1 > 0.0 {
        missing.push(strip(long - along.1, long));
    }
    Parts { main, wing: Some(strip(along.0, long - along.1)), side, missing }
}

/// How a roof goes over a part.
struct Cover {
    /// Whether its ridge runs along the front.
    along: bool,
    rise: f32,
    over: f32,
    /// How far it reaches on at its low and its high end, into another roof.
    on: (f32, f32),
    hip: bool,
}

impl Site<'_> {
    /// Marks what was added since `from` as standing within the rectangle: gone when the roof is off.
    fn within(&mut self, from: usize) {
        for c in &mut self.m.col[from..] {
            c[3] = 0.9;
        }
    }

    /// The walls about a part: front, right, back, left. What does not stand on the outer line is only
    /// there while the roof is on.
    #[allow(clippy::too_many_arguments)]
    fn about(&mut self, p: &Part, h: f32, floors: f32, skin: Look, windows: [f32; 4], bay: f32, but: Option<usize>) {
        let (a, b) = (self.w / 2.0 - 0.01, self.d / 2.0 - 0.01);
        let c = [(p.a0, p.b0), (p.a1, p.b0), (p.a1, p.b1), (p.a0, p.b1)];
        let outer = [p.b0 < -b, p.a1 > a, p.b1 > b, p.a0 < -a];
        for k in (0..4).filter(|k| Some(*k) != but) {
            let (u, v) = (c[k], c[(k + 1) % 4]);
            let l = (v.0 - u.0).hypot(v.1 - u.1);
            let n = (l / bay).round().max(1.0);
            let glass = if l < 1.8 { 0.0 } else { windows[k] };
            let look = Look { opening: glass, mode: if glass > 0.0 { mode::WINDOWS } else { mode::NONE }, ..skin };
            let from = self.m.col.len();
            self.f.wall(self.m, u, v, 0.0, h, (n, floors), look);
            self.dark.band(&self.f, u, v, 1.3, FOOT, 0.46);
            if !outer[k] {
                self.within(from);
            }
        }
    }

    /// A roof over a part, with gables where nothing takes it on.
    fn cover(&mut self, p: &Part, h: f32, how: &Cover, l: Look, wall: Look) {
        let ((w, d), mid) = (p.size(), p.mid());
        let (a, b) = if how.along { (w / 2.0, d / 2.0) } else { (d / 2.0, w / 2.0) };
        let turn = if how.along { 0.0 } else { std::f32::consts::FRAC_PI_2 };
        let f = self.f.within(mid.0, mid.1, turn);
        let eb = b + how.over;
        let drop = how.rise * how.over / b.max(0.1);
        let (lo, hi) = (h - drop, h + how.rise);
        // (each end: where the eaves end, where the ridge does)
        let end = |s: f32, on: f32| match () {
            _ if on > 0.0 => (s * (a + on), s * (a + on)),
            _ if how.hip => (s * (a + how.over), s * (a - b * 0.8).max(0.0)),
            _ => (s * (a + how.over), s * (a + how.over)),
        };
        let ((e0, r0), (e1, r1)) = (end(-1.0, how.on.0), end(1.0, how.on.1));
        let trim = plain(sf::PLAIN, shade(TRIM, 0.90));
        for s in [-1.0, 1.0] {
            let mut c = [[e0, eb * s, lo], [e1, eb * s, lo], [r1, 0.0, hi], [r0, 0.0, hi]];
            if s > 0.0 {
                c = [c[1], c[0], c[3], c[2]];
            }
            f.slab(self.m, c, None, l);
            if self.detail {
                let c = [[e0, eb * s, lo - 0.18], [e1, eb * s, lo - 0.18], [e1, eb * s, lo], [e0, eb * s, lo]];
                f.slab(self.m, c, Some((0.0, s)), trim);
            }
        }
        for (s, e, r, on) in [(-1.0, e0, r0, how.on.0), (1.0, e1, r1, how.on.1)] {
            if on > 0.0 {
                continue;
            }
            if how.hip {
                f.slab(self.m, [[e, -eb, lo], [e, eb, lo], [r, 0.0, hi], [r, 0.0, hi]], None, l);
                continue;
            }
            let (u, v) = if s > 0.0 { ((a, -b), (a, b)) } else { ((-a, b), (-a, -b)) };
            f.gable(self.m, u, v, h, hi, wall);
            if self.detail {
                for t in [-1.0, 1.0] {
                    let c = [[e, eb * t, lo - 0.2], [e, eb * t, lo], [e, 0.0, hi], [e, 0.0, hi - 0.2]];
                    f.slab(self.m, c, Some((s, 0.0)), trim);
                }
            }
        }
    }

    /// Walls and pitched roofs of the whole. How high the highest ridge is over the walls.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pitched_parts(
        &mut self,
        cut: &[P; 4],
        h: f32,
        floors: f32,
        skin: Look,
        windows: [f32; 4],
        bay: f32,
        slope: f32,
        roof: Look,
        home: bool,
        shut_at: Option<f32>,
    ) -> f32 {
        let parts = apart(self.w, self.d, cut);
        let m = parts.main;
        let (mw, md) = m.size();
        let along = mw >= md;
        let rise = (mw.min(md) * slope).clamp(0.8, 5.5);
        // the gables of some houses are clad otherwise than the walls
        let gable = match self.dice(610) {
            k if k < 0.3 && home => Look { col: shade(skin.col, 0.84), ..skin },
            k if k < 0.45 && home => plain(sf::BOARDS, shade(skin.col, 0.95)),
            _ => skin,
        };
        self.about(&m, h, floors, skin, windows, bay, None);
        let hip = home && parts.wing.is_none() && self.dice(7) < 0.28;
        let mut over = Cover { along, rise, over: 0.5, on: (0.0, 0.0), hip };
        let long = mw.max(md);
        let end = home && parts.wing.is_none() && !hip && long > 11.0 && self.dice(611) < 0.42;
        if end {
            // the end of the house under a lower roof: a room built on, or the garage
            let share = 0.27 + 0.10 * self.dice(612);
            let right = !along || garage(0, self.w, self.id) || self.dice(613) < 0.5;
            let at = long * share;
            let (mut body, mut low) = (m, m);
            match (along, right) {
                (true, true) => (body.a1, low.a0) = (m.a1 - at, m.a1 - at),
                (true, false) => (body.a0, low.a1) = (m.a0 + at, m.a0 + at),
                (false, _) => (body.b1, low.b0) = (m.b1 - at, m.b1 - at),
            }
            self.cover(&body, h, &over, roof, gable);
            let high = !along || right;
            over.on = if high { (0.05, 0.0) } else { (0.0, 0.05) };
            over.rise = rise * 0.66;
            self.cover(&low, h - 0.02, &over, roof, gable);
        } else {
            self.cover(&m, h, &over, roof, gable);
        }
        if let Some(w) = parts.wing {
            let back = (parts.side + 2) % 4;
            self.about(&w, h, floors, skin, windows, bay, Some(back));
            let out = parts.side % 2 == 1; // (whether it stands out to the right or left)
            let half = if out { w.size().1 } else { w.size().0 } / 2.0;
            // its ridge runs on into the main roof, a little lower
            let into = if along == out { 0.05 } else { mw.min(md) / 2.0 };
            let on = match parts.side {
                0 | 3 => (0.0, into),
                _ => (into, 0.0),
            };
            let up = (half * 2.0 * slope).clamp(0.6, rise * 0.90);
            self.cover(&w, h - 0.01, &Cover { along: out, rise: up, over: 0.45, on, hip: false }, roof, gable);
        } else if home && self.w > 8.5 && self.dice(614) < 0.55 && along {
            // a gable to the street, flush with the front
            let wide = self.w * (0.30 + 0.14 * self.dice(615));
            let at =
                if self.dice(616) < 0.5 { -1.0 } else { 1.0 } * (self.w - wide) / 2.0 * (0.55 + 0.35 * self.dice(617));
            let p = Part { a0: at - wide / 2.0, a1: at + wide / 2.0, b0: m.b0, b1: m.b0 + 0.1 };
            let up = (wide * slope * 1.12).min(rise * 0.92);
            // (as far back as where the main roof is as high)
            let into = md / 2.0 * (up / rise).min(1.0) + 0.6;
            self.cover(&p, h, &Cover { along: false, rise: up, over: 0.4, on: (0.0, into), hip: false }, roof, gable);
            if self.detail && up > 1.2 {
                let b = m.b0 - 0.04;
                let vent = Look { opening: op::HIGH, mode: mode::ONE, ..plain(sf::PLAIN, TRIM) };
                let y = h + up * 0.34 - 1.55;
                let from = self.m.col.len();
                self.f.wall(
                    self.m,
                    (at - 0.9, b),
                    (at + 0.9, b),
                    y,
                    y + 2.0,
                    (1.0, 1.0),
                    Look { surface: gable.surface, col: gable.col, ..vent },
                );
                let _ = from;
            }
        }
        if home && self.detail && !end && along && md > 8.0 && rise > 2.0 && self.dice(618) < 0.35 {
            self.dormers(&m, h, rise, roof, skin);
        }
        for p in &parts.missing {
            let shut = !home || shut_at.is_some_and(|a| p.has(a) && p.b0 < -self.d / 2.0 + 0.01);
            self.filled(p, &m, h, skin, windows, roof, shut);
        }
        rise
    }

    /// Small windows that look out of the roof to the street.
    fn dormers(&mut self, m: &Part, h: f32, rise: f32, roof: Look, skin: Look) {
        let (w, d) = m.size();
        let n = if w > 14.0 { 2 } else { 1 };
        for k in 0..n {
            let a = m.a0 + w * (k as f32 + 0.5 + 0.18 * (self.dice(620 + k) - 0.5)) / n as f32;
            // (its front stands on the roof a third of the way up)
            let (b, y) = (m.b0 + d * 0.16, h + rise * 0.32);
            let (wide, high) = (1.0, 1.15);
            let deep = d / 2.0 / rise * (high + 0.5);
            let p = Part { a0: a - wide, a1: a + wide, b0: b, b1: b + 0.1 };
            let f = self.f;
            f.wall(self.m, (p.a0, b), (p.a1, b), y - 0.3, y + high, (1.0, 1.0), skin);
            let glass = Look { opening: op::SASH, mode: mode::CUT, ..plain(sf::PLAIN, [1.0; 3]) };
            f.wall(self.m, (a - 1.35, b - 0.03), (a + 1.35, b - 0.03), y - 0.92, y + 1.78, (1.0, 1.0), glass);
            for (u, v) in [((p.a1, b), (p.a1, b + deep)), ((p.a0, b + deep), (p.a0, b))] {
                f.wall(self.m, u, v, y - 0.3, y + high, (1.0, 1.0), skin);
            }
            let c = Cover { along: false, rise: 0.55, over: 0.2, on: (0.0, deep + 0.6), hip: false };
            self.cover(&p, y + high, &c, roof, skin);
        }
    }

    /// Where a corner is missing: a lower part of the house, or a porch with a low wall about it.
    #[allow(clippy::too_many_arguments)]
    fn filled(&mut self, p: &Part, m: &Part, h: f32, skin: Look, windows: [f32; 4], roof: Look, shut: bool) {
        let (a, b) = (self.w / 2.0, self.d / 2.0);
        let low = if shut { (h * 0.86).clamp(2.5, 3.1) } else { 2.45 };
        // the roof leans on the wall that is the longer of the two it has behind it
        let (w, d) = p.size();
        let back = p.b0 > -b + 0.01; // (it lies towards the back)
        let right = p.a1 > a - 0.01;
        let beside = |x: f32, y: f32| (x - y).abs() < 0.02;
        // (what the missing part was cut from: the main part lies before or behind it, or to a side)
        let by_main = beside(p.b0, m.b1) || beside(p.b1, m.b0);
        let up = (0.30 * if by_main { d } else { w }).clamp(0.3, 1.3).min((h - low + 0.6).max(0.3));
        let o = 0.35;
        let c = if by_main {
            let (out, wall) = if back { (p.b1 + o, p.b0) } else { (p.b0 - o, p.b1) };
            [
                [p.a0 - 0.05, out, low],
                [p.a1 + 0.05, out, low],
                [p.a1 + 0.05, wall, low + up],
                [p.a0 - 0.05, wall, low + up],
            ]
        } else {
            let (out, wall) = if right { (p.a1 + o, p.a0) } else { (p.a0 - o, p.a1) };
            [
                [out, p.b0 - 0.05, low],
                [out, p.b1 + 0.05, low],
                [wall, p.b1 + 0.05, low + up],
                [wall, p.b0 - 0.05, low + up],
            ]
        };
        self.f.slab(self.m, c, None, roof);
        let trim = plain(sf::PLAIN, shade(TRIM, 0.88));
        if self.detail {
            let e = [c[0], c[1], [c[1][0], c[1][1], low + 0.02], [c[0][0], c[0][1], low + 0.02]];
            let e = [[e[0][0], e[0][1], low - 0.2], [e[1][0], e[1][1], low - 0.2], e[2], e[3]];
            let out = match (by_main, back, right) {
                (true, true, _) => (0.0, 1.0),
                (true, false, _) => (0.0, -1.0),
                (_, _, true) => (1.0, 0.0),
                _ => (-1.0, 0.0),
            };
            self.f.slab(self.m, e, Some(out), trim);
        }
        let sides = [
            (!back, (p.a0, p.b0), (p.a1, p.b0)),
            (right, (p.a1, p.b0), (p.a1, p.b1)),
            (back, (p.a1, p.b1), (p.a0, p.b1)),
            (!right, (p.a0, p.b1), (p.a0, p.b0)),
        ];
        for (k, (is, u, v)) in sides.into_iter().enumerate() {
            if !is {
                continue;
            }
            let l = (v.0 - u.0).hypot(v.1 - u.1);
            if shut {
                let n = (l / 3.0).round().max(1.0);
                let glass = if l < 1.8 { 0.0 } else { windows[k] };
                let look = Look { opening: glass, mode: if glass > 0.0 { mode::WINDOWS } else { mode::NONE }, ..skin };
                // (up to the leaning roof, behind which nothing shows)
                self.f.wall(self.m, u, v, 0.0, low, (n, low / 3.0), look);
                self.dark.band(&self.f, u, v, 1.2, FOOT, 0.44);
                let along = matches!(k, 0 | 2);
                if along != by_main {
                    // the slanting piece under its end
                    let (lo, hi) = if by_main == (back == (k == 1)) { (v, u) } else { (u, v) };
                    let (x, y) = if by_main {
                        let (o, i) = if back { (p.b1, p.b0) } else { (p.b0, p.b1) };
                        ((lo.0, o), (lo.0, i))
                    } else {
                        let (o, i) = if right { (p.a1, p.a0) } else { (p.a0, p.a1) };
                        ((o, hi.1), (i, hi.1))
                    };
                    let out = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)][k];
                    let e = [[x.0, x.1, low], [y.0, y.1, low], [y.0, y.1, low + up], [y.0, y.1, low + up]];
                    self.f.slab(self.m, e, Some(out), skin);
                }
            } else {
                // a low wall to lean on, and posts
                self.f.wall(self.m, u, v, 0.0, 0.85, (1.0, 1.0), skin);
                self.dark.band(&self.f, u, v, 0.8, FOOT, 0.40);
                self.f.wall(self.m, v, u, 0.25, 0.85, (1.0, 1.0), plain(skin.surface, shade(skin.col, 0.8)));
                if self.detail {
                    let n = (l / 2.8).round().max(1.0) as i32;
                    for j in 0..=n {
                        let t = j as f32 / n as f32;
                        let (x, y) = (u.0 + (v.0 - u.0) * t, u.1 + (v.1 - u.1) * t);
                        let (x, y) = (x.clamp(p.a0 + 0.1, p.a1 - 0.1), y.clamp(p.b0 + 0.1, p.b1 - 0.1));
                        self.f.block(self.m, (x, y), (0.18, 0.18), 0.0, low, trim);
                    }
                }
            }
        }
        if !shut {
            let from = self.m.col.len();
            self.f.flat(self.m, (p.a0, p.b0), (p.a1, p.b1), 0.24, plain(sf::FLOORBOARDS, shade(WOOD, 1.1)));
            self.within(from);
        }
    }

    /// Walls and flat roofs of the whole: what is missing at a corner is a lower part. The middle and
    /// the width of the front that is as high as the walls.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn flat_parts(
        &mut self,
        cut: &[P; 4],
        h: f32,
        floors: f32,
        skin: Look,
        windows: [f32; 4],
        bay: f32,
    ) -> (f32, f32) {
        let parts = apart(self.w, self.d, cut);
        let mut front = (0.0, self.w);
        let one = |s: &mut Self, p: &Part, h: f32, floors: f32, but: Option<usize>| {
            s.about(p, h, floors, skin, windows, bay, but);
            let (f, w, d) = (s.f, s.w, s.d);
            let mid = p.mid();
            s.f = f.within(mid.0, mid.1, 0.0);
            (s.w, s.d) = p.size();
            s.flat_roof(h, skin);
            (s.f, s.w, s.d) = (f, w, d);
        };
        one(self, &parts.main, h, floors, None);
        if let Some(w) = parts.wing {
            one(self, &w, h - 0.01, floors, Some((parts.side + 2) % 4));
            if parts.side == 0 {
                front = (w.mid().0, w.size().0);
            }
        }
        for p in &parts.missing {
            let low = if floors > 1.0 { h * (floors - 1.0) / floors } else { (h * 0.78).max(3.4) };
            one(self, p, low, (floors - 1.0).max(1.0), None);
            if parts.side % 2 == 1 && p.b0 < -self.d / 2.0 + 0.01 {
                // (the front goes on low there)
                let m = parts.main;
                front = (m.mid().0, m.size().0);
            }
        }
        front
    }
}
