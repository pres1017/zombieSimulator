//! Somebody's portrait: their head as a solid, lit and seen by a camera, and then made as coarse as is
//! wanted. Who it is can be told by their hair, skin, age and beard, and no more than that; whoever
//! got up again is the same head, rotted. Its colors are those of their figure in the town ([`super::folk`]).
//!
//! A picture takes about 20 ms, so [`Faces`] makes them on a thread of their own.

use super::gallery::Gallery;
use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, Sender};

pub type V = [f32; 3];

/// Looks along one side of a cell: the mean of so many squared is its color.
const LOOKS: usize = 4;

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, k: f32) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: V) -> f32 {
    dot(a, a).sqrt()
}
fn norm(a: V) -> V {
    mul(a, 1.0 / len(a).max(1e-6))
}
fn mix(a: V, b: V, k: f32) -> V {
    let k = k.clamp(0.0, 1.0);
    add(mul(a, 1.0 - k), mul(b, k))
}
fn step(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// An ellipsoid, near enough.
fn egg(p: V, c: V, r: V) -> f32 {
    let q = sub(p, c);
    let a = len([q[0] / r[0], q[1] / r[1], q[2] / r[2]]);
    let b = len([q[0] / (r[0] * r[0]), q[1] / (r[1] * r[1]), q[2] / (r[2] * r[2])]);
    if b < 1e-6 {
        -r[0].min(r[1]).min(r[2])
    } else {
        a * (a - 1.0) / b
    }
}
fn rod(p: V, a: V, b: V, ra: f32, rb: f32) -> f32 {
    let (pa, ba) = (sub(p, a), sub(b, a));
    let h = (dot(pa, ba) / dot(ba, ba)).clamp(0.0, 1.0);
    len(sub(pa, mul(ba, h))) - (ra + (rb - ra) * h)
}
fn join(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}
fn cut(a: f32, b: f32, k: f32) -> f32 {
    -join(-a, b, k)
}
fn dice(n: u32, k: u32) -> f32 {
    let mut h = n.wrapping_mul(0x9e37_79b1) ^ k.wrapping_mul(0x85eb_ca77).wrapping_add(0x1234_5671);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h & 0xff_ffff) as f32 / 16_777_216.0
}
fn noise(p: V, seed: u32) -> f32 {
    let f = [p[0].floor(), p[1].floor(), p[2].floor()];
    let t = [p[0] - f[0], p[1] - f[1], p[2] - f[2]];
    let t = [t[0] * t[0] * (3.0 - 2.0 * t[0]), t[1] * t[1] * (3.0 - 2.0 * t[1]), t[2] * t[2] * (3.0 - 2.0 * t[2])];
    let at = |i: i32, j: i32, k: i32| {
        dice(
            (f[0] as i32 + i).wrapping_mul(73) as u32
                ^ (f[1] as i32 + j).wrapping_mul(19349) as u32
                ^ (f[2] as i32 + k).wrapping_mul(83492) as u32,
            seed,
        )
    };
    let l = |a: f32, b: f32, k: f32| a + (b - a) * k;
    let y = |j: i32, k: i32| l(at(0, j, k), at(1, j, k), t[0]);
    l(l(y(0, 0), y(1, 0), t[1]), l(y(0, 1), y(1, 1), t[1]), t[2])
}

/// How they are: alive, dead, or up again, as one of many or as one of the few that are more than that.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum How {
    Well,
    Dead,
    Up,
    /// Huge, all neck and jaw, bruised dark.
    Brute,
    /// Its jaw torn wide open, white as chalk.
    Howler,
    /// Hardly to be seen: a dark face with pale eyes.
    Lurker,
    /// Gaunt, the skin gone from the flesh, the teeth bare.
    Runner,
    /// Wounded, and alive; and of whom it is known that they carry it. Only the gallery of Phase 5 shows these.
    Hurt,
    Ill,
}

pub const HOWS: [How; 9] =
    [How::Well, How::Dead, How::Up, How::Brute, How::Howler, How::Lurker, How::Runner, How::Hurt, How::Ill];

/// Whose face it is: a number of their own, and what is known of their looks.
#[derive(Clone, Copy)]
pub struct Who {
    pub id: u32,
    pub age: i16,
    /// 0 a man, 1 a woman, 2 a child; 3 a girl, where that is known.
    pub body: u8,
    pub skin: V,
    pub hair: V,
    pub top: V,
    pub how: How,
}

/// The shape of a head: all of it follows from who it is.
struct Head {
    w: Who,
    yaw: f32,
    pitch: f32,
    roll: f32,
    wide: f32,
    jaw: f32,
    long: f32,
    nose: f32,
    brow: f32,
    eyes: f32,
    lips: f32,
    full: f32,
    style: u8,
    line: f32,
    beard: u8,
    old: f32,
    child: bool,
    woman: bool,
    up: bool,
    torn: f32,
}
/// What a place on it is made of.
const SKIN: u8 = 0;
const HAIR: u8 = 1;
const EYE: u8 = 2;
const TOP: u8 = 3;
const LIP: u8 = 4;

impl Head {
    fn new(w: Who) -> Head {
        let d = |k: u32| dice(w.id, 900 + k);
        let up = !matches!(w.how, How::Well | How::Dead | How::Hurt | How::Ill);
        let is = |h: How| w.how == h;
        let up_kind = up && !is(How::Up);
        let child = w.age < 13 && !is(How::Brute);
        let woman = w.body == 1 || child && d(1) < 0.5;
        let side = if d(2) < 0.5 { -1.0 } else { 1.0 };
        // styles: 0 cropped, 1 short, 2 swept, 3 bald on top, 4 bald, 5 to the chin, 6 long, 7 tied back, 8 full and curly
        let r = d(3);
        let style = if woman && !child || child && woman {
            match r {
                r if r < 0.38 => 6,
                r if r < 0.6 => 5,
                r if r < 0.8 => 7,
                r if r < 0.92 => 8,
                _ => 1,
            }
        } else if w.age > 42 && r < 0.42 {
            if r < 0.14 {
                4
            } else {
                3
            }
        } else {
            match d(4) {
                r if r < 0.3 => 0,
                r if r < 0.7 => 1,
                r if r < 0.92 => 2,
                _ => 8,
            }
        };
        let style = if woman && w.age > 60 && style == 6 { 5 } else { style };
        // (of a brute and a lurker the hair has gone)
        let style = match w.how {
            How::Brute | How::Lurker => 4,
            How::Runner if style != 4 => 2,
            _ => style,
        };
        let beard = if !up_kind && !woman && !child && w.age > 19 {
            match d(5) {
                r if r < 0.22 => 3,
                r if r < 0.36 => 2,
                r if r < 0.6 => 1,
                _ => 0,
            }
        } else {
            0
        };
        Head {
            w,
            up,
            child,
            woman,
            style,
            beard,
            yaw: side * (0.16 + 0.34 * d(6)),
            pitch: match w.how {
                How::Howler => -0.34,
                How::Runner | How::Lurker => 0.22,
                _ => (d(7) - 0.5) * 0.16 + if up { 0.10 } else { 0.0 },
            },
            roll: (d(8) - 0.5) * 0.10 + if is(How::Up) || is(How::Runner) { side * -(0.10 + 0.16 * d(9)) } else { 0.0 },
            wide: 0.95 + 0.13 * d(10) - if woman { 0.03 } else { 0.0 } + if child { 0.03 } else { 0.0 }
                - match w.how {
                    How::Well | How::Dead | How::Brute => 0.0,
                    How::Runner | How::Howler => 0.12,
                    _ => 0.05,
                },
            jaw: if is(How::Brute) {
                1.42
            } else if child {
                0.86
            } else if woman {
                0.80 + 0.14 * d(11)
            } else {
                0.95 + 0.2 * d(11)
            },
            long: if child { 0.86 } else { 0.96 + 0.10 * d(12) },
            nose: if child { 0.6 } else { 0.8 + 0.45 * d(13) - if woman { 0.12 } else { 0.0 } },
            brow: if woman || child { 0.4 } else { 0.8 + 0.5 * d(14) },
            eyes: 0.94 + 0.12 * d(15),
            lips: if woman { 1.15 } else { 0.85 } + 0.3 * d(16),
            full: d(17),
            line: 0.56 + 0.10 * d(18),
            old: ((w.age as f32 - 40.0) / 35.0).clamp(0.0, 1.0),
            torn: if is(How::Up) { d(19) } else { 0.0 },
        }
    }

    fn is(&self, how: How) -> bool {
        self.w.how == how
    }

    /// How far, and of what.
    fn map(&self, p: V) -> (f32, u8) {
        let s = self;
        let side = [p[0].abs(), p[1], p[2]];
        let skull = egg(p, [0.0, 0.22, -0.06], [0.74 * s.wide, 0.80, 0.84]);
        let jaw = egg(p, [0.0, -0.40 * s.long, 0.16], [0.57 * s.wide * s.jaw, 0.52 * s.long, 0.55]);
        let mut d = join(skull, jaw, 0.34);
        let thin = if s.up { 0.05 } else { 0.0 };
        let cheek = egg(side, [0.36 * s.wide, -0.08, 0.50], [0.20, 0.17 + 0.06 * s.full, 0.20 - thin]);
        d = join(d, cheek, 0.18);
        let drop = if s.is(How::Howler) { 0.30 } else { 0.0 };
        let chin = egg(p, [0.0, -0.78 * s.long - drop, 0.50 - drop * 0.4], [0.17 * s.jaw, 0.12 + drop * 0.5, 0.13]);
        d = join(d, chin, 0.2);
        d = join(d, rod(side, [0.10, 0.30, 0.71], [0.40 * s.wide, 0.31, 0.60], 0.06, 0.05), 0.10 + 0.06 * s.brow);
        // the sockets, and hollow cheeks
        d = cut(d, egg(side, [0.29 * s.eyes, 0.13, 0.86], [0.19, 0.13 + thin, 0.20 + thin]), 0.12);
        if s.up || s.old > 0.5 {
            d = cut(d, egg(side, [0.50 * s.wide, -0.34, 0.60], [0.15, 0.22, 0.10 + thin]), 0.16);
        }
        let nose = rod(p, [0.0, 0.18, 0.78], [0.0, -0.14, 0.86 + 0.10 * s.nose], 0.045, 0.075 + 0.03 * s.nose);
        let wings = egg(side, [0.075 * s.nose.max(0.7), -0.17, 0.80], [0.075, 0.06, 0.09]);
        let nose = if s.up && s.torn > 0.72 { 1.0 } else { join(nose, wings, 0.06) };
        d = join(d, nose, 0.09);
        if s.up && s.torn > 0.72 {
            d = cut(d, egg(p, [0.0, -0.08, 0.92], [0.09, 0.13, 0.14]), 0.05);
        }
        d = join(d, egg(side, [0.75 * s.wide, 0.04, -0.06], [0.06, 0.17, 0.12]), 0.05);
        let neck = match s.w.how {
            How::Brute => 0.86,
            How::Runner => 0.27,
            _ if s.woman || s.child => 0.32,
            _ => 0.42,
        };
        d = join(d, rod(p, [0.0, -0.62, -0.12], [0.0, -1.6, -0.24], neck, neck.max(0.42)), 0.14);
        if s.is(How::Brute) {
            // the neck goes straight into the shoulders
            d = join(d, rod(side, [0.35, -0.55, -0.25], [1.7, -1.35, -0.3], 0.52, 0.62), 0.3);
        }
        let mut m = SKIN;
        let mut put = |x: f32, of: u8, d: &mut f32| {
            if x < *d {
                *d = x;
                m = of;
            }
        };
        let open = match s.w.how {
            How::Well | How::Dead | How::Brute | How::Lurker => 0.0,
            How::Runner => 0.02,
            _ => 0.07 + 0.07 * s.torn,
        };
        if s.is(How::Howler) {
            d = cut(d, egg(p, [0.0, -0.68, 0.62], [0.27, 0.36, 0.42]), 0.04);
        } else if open > 0.0 {
            d = cut(d, egg(p, [0.0, -0.46, 0.72], [0.20, open, 0.22]), 0.03);
        }
        // the mouth
        let lip = |y: f32, r: f32| egg(p, [0.0, y, 0.655 + 0.02 * s.lips], [0.20, r, 0.10]);
        if !(s.is(How::Howler) || s.is(How::Runner)) {
            put(lip(-0.415 + open * 0.8, 0.042 * s.lips), LIP, &mut d);
            put(lip(-0.495 - open * 0.9, 0.052 * s.lips), LIP, &mut d);
        }
        put(len(sub(side, [0.28 * s.eyes, 0.125, 0.545])) - 0.125, EYE, &mut d);
        // clothes
        let low = if s.is(How::Brute) { 0.12 } else { 0.0 };
        let top = join(
            egg(p, [0.0, -1.98 - low, -0.22], [1.45, 0.62, 0.62]),
            rod(p, [0.0, -1.38, -0.2], [0.0, -1.8, -0.2], 0.42, 0.7),
            0.2,
        );
        put(top, TOP, &mut d);
        put(self.mane(p, side), HAIR, &mut d);
        (d, m)
    }

    /// How far from the hair.
    fn mane(&self, p: V, side: V) -> f32 {
        let s = self;
        if s.style == 4 {
            return 9.0;
        }
        let grow = match s.style {
            0 => 0.05,
            3 => 0.06,
            1 => {
                if s.woman {
                    0.15
                } else {
                    0.11
                }
            }
            2 => 0.13,
            8 => 0.24,
            7 => 0.05,
            _ => 0.10,
        };
        let rough = (noise(mul(p, if s.style == 8 { 5.0 } else { 7.0 }), s.w.id) - 0.5)
            * if s.style == 8 { 0.16 } else { 0.05 };
        let mut d = egg(p, [0.0, 0.24, -0.08], [0.74 * s.wide + grow, 0.80 + grow, 0.84 + grow]) + rough;
        // free of the face: higher at the temples, and to the ears at the sides
        let part = if s.style == 2 || s.style == 6 { 0.16 * (p[0] * 2.4 + 0.5).sin() } else { 0.0 };
        let front =
            s.line + part - 0.9 * (side[0] - 0.30).max(0.0) - if s.style == 5 && s.full > 0.5 { 0.26 } else { 0.0 };
        let low = front - p[1];
        let face = low.min(p[2] - 0.05 + 0.25 * (side[0] - 0.6).max(0.0));
        d = d.max(face.min(0.6));
        if s.style <= 3 || s.style == 7 {
            // (short: no lower than the ears, and the neck behind)
            d = d.max(-0.12 - p[1] + if p[2] > -0.2 { 0.16 } else { -0.2 });
        }
        // (bald on top: what is left goes around the back, from ear to ear)
        if s.style == 3 {
            d = d.max(p[1] - 0.36 - 0.10 * s.full).max(p[2] - 0.10);
        }
        if s.style == 5 || s.style == 6 {
            let to = if s.style == 5 { -0.52 } else { -1.35 };
            let fall = rod(
                side,
                [0.64 * s.wide, 0.35, -0.02],
                [0.70 * s.wide + 0.06 * s.full, to, 0.04],
                0.19,
                if s.style == 5 { 0.20 } else { 0.22 },
            );
            let behind = egg(p, [0.0, to * 0.5 + 0.1, -0.42], [0.72 * s.wide, 0.55 - to * 0.5, 0.42]);
            d = join(d, fall.min(behind) + rough, 0.10);
        }
        if s.style == 7 {
            d = d.min(len(sub(p, [0.0, 0.62 + 0.3 * s.full, -0.92 + 0.2 * s.full])) - 0.26);
        }
        if s.up {
            d += 0.09 * (noise(mul(p, 2.6), s.w.id ^ 77) - 0.35).max(0.0) * 2.0;
        }
        d
    }

    fn normal(&self, p: V) -> V {
        let e = 0.012;
        let f = |q: V| self.map(q).0;
        norm([
            f(add(p, [e, 0.0, 0.0])) - f(sub(p, [e, 0.0, 0.0])),
            f(add(p, [0.0, e, 0.0])) - f(sub(p, [0.0, e, 0.0])),
            f(add(p, [0.0, 0.0, e])) - f(sub(p, [0.0, 0.0, e])),
        ])
    }

    /// What color it is there, and how much it shines.
    fn stuff(&self, p: V, m: u8) -> (V, f32) {
        let s = self;
        let side = [p[0].abs(), p[1], p[2]];
        let n = noise(mul(p, 3.1), s.w.id ^ 5);
        let fine = noise(mul(p, 11.0), s.w.id ^ 9);
        match m {
            HAIR => {
                let strand = noise([p[0] * 13.0, p[1] * 2.2, p[2] * 13.0], s.w.id ^ 31);
                let c = mix(mul(s.w.hair, 0.62), mul(s.w.hair, 1.35), strand);
                (if s.up { mix(mul(c, 0.7), [0.20, 0.18, 0.15], 0.35) } else { c }, 0.25)
            }
            EYE => {
                let front = [0.28 * s.eyes, 0.13, 0.69];
                let off = len([side[0] - front[0], p[1] - front[1], 0.0]);
                if s.is(How::Lurker) {
                    // (they give back what light there is)
                    return (mix([1.05, 1.1, 0.72], [0.16, 0.19, 0.17], step(0.04, 0.09, off)), 0.0);
                }
                if s.up {
                    return (mix([0.40, 0.40, 0.34], [0.24, 0.25, 0.22], step(0.03, 0.07, off)), 0.2);
                }
                (
                    if off < 0.072 {
                        mix([0.05, 0.04, 0.04], [0.26, 0.17, 0.10], dice(s.w.id, 940))
                    } else {
                        mix([0.62, 0.57, 0.53], mul(s.w.skin, 0.8), 0.35)
                    },
                    0.3,
                )
            }
            TOP => (mul(if s.up { mix(s.w.top, [0.22, 0.18, 0.15], 0.55) } else { s.w.top }, 0.85 + 0.3 * n), 0.0),
            _ => {
                let mut c = s.w.skin;
                // warmer where the blood is near: cheeks, nose, ears
                let red = (1.0 - len(sub(side, [0.40, -0.12, 0.62])) / 0.30).max(0.0)
                    + (1.0 - len(sub(p, [0.0, -0.14, 0.92])) / 0.2).max(0.0) * 0.8;
                c = mix(
                    c,
                    [c[0] * 1.02, c[1] * 0.70, c[2] * 0.66],
                    if s.up { 0.0 } else { red * (0.45 + 0.3 * s.full) },
                );
                c = mul(c, 0.95 + 0.1 * n);
                // under and over the eyes
                let round = len([side[0] - 0.28, (p[1] - 0.10) * 1.3, 0.0]);
                if p[2] > 0.2 {
                    c = mix(
                        c,
                        mul(c, if s.up { 0.38 } else { 0.60 }),
                        (1.0 - step(0.10, 0.25, round)) * if s.up { 1.0 } else { 0.55 + 0.4 * s.old },
                    );
                }
                if s.old > 0.0 && p[2] > 0.1 {
                    let fold = (1.0 - (side[0] - 0.22 - (-0.16 - p[1]) * 0.35).abs() / 0.05).max(0.0)
                        * step(-0.5, -0.4, p[1])
                        * step(-0.12, -0.2, p[1]);
                    c = mix(c, mul(c, 0.66), fold * s.old * 0.9);
                }
                let brow = (p[1] - 0.325 - 0.05 * (1.0 - ((side[0] - 0.30) / 0.2).powi(2))).abs();
                if p[2] > 0.3 && side[0] > 0.10 && side[0] < 0.47 && brow < if s.woman { 0.028 } else { 0.045 } {
                    c = mix(c, mul(s.w.hair, 0.7), 0.85);
                }
                if s.beard > 0 && p[2] > -0.1 {
                    let edge = step(
                        -0.20,
                        -0.34,
                        p[1] + 0.35 * (0.45 - side[0]).max(0.0)
                            - if side[0] < 0.24 && p[1] > -0.42 { 0.10 } else { 0.0 },
                    );
                    let lower =
                        if s.beard == 2 { edge * step(0.36, 0.26, side[0]) } else { edge * step(-1.0, -0.9, p[1]) };
                    c = mix(c, mul(s.w.hair, 0.75 + 0.5 * fine), lower * [0.0, 0.32, 0.85, 0.88][s.beard as usize]);
                }
                if m == LIP {
                    c = if s.woman && !s.child {
                        mix(c, [0.62, 0.22, 0.20], 0.55)
                    } else {
                        mix(c, [c[0] * 0.85, c[1] * 0.52, c[2] * 0.50], 0.65)
                    };
                }
                if s.up && !s.is(How::Up) {
                    c = s.rare(p, side, c, n, fine);
                } else if s.up {
                    // the blood has left it: gray and green, dark where it has settled, wet where it is open
                    let l = 0.3 * c[0] + 0.55 * c[1] + 0.15 * c[2];
                    c = mix(c, [l * 0.50 + 0.075, l * 0.54 + 0.09, l * 0.44 + 0.065], 0.86);
                    c = mix(c, [0.24, 0.22, 0.20], step(0.52, 0.80, n) * 0.75);
                    c = mix(c, [0.34, 0.25, 0.28], step(0.58, 0.8, noise(mul(p, 4.3), s.w.id ^ 21)) * 0.5);
                    let wound = |at: V, r: f32| 1.0 - step(r * 0.55, r, len(sub(p, at)) + 0.10 * (fine - 0.5));
                    let lr = if dice(s.w.id, 950) < 0.5 { -1.0 } else { 1.0 };
                    let gash = wound([lr * (0.42 + 0.1 * s.full), -0.16 - 0.2 * s.torn, 0.52], 0.17 + 0.14 * s.torn)
                        .max(wound([-lr * 0.3, 0.52, 0.62], 0.12 + 0.12 * s.full) * step(0.4, 0.5, s.torn));
                    c = mix(c, [0.27, 0.06, 0.05], gash * 0.95);
                    let mouth = (1.0 - step(0.10, 0.34, len([p[0] * 0.8, p[1] + 0.56, 0.0]) + 0.12 * (n - 0.5)))
                        * step(0.0, 0.2, p[2]);
                    c = mix(c, [0.26, 0.05, 0.045], mouth * (0.55 + 0.4 * s.torn));
                    // (in the open mouth: dark, with teeth)
                    if side[0] < 0.19 && p[2] < 0.66 && p[2] > 0.3 && (p[1] + 0.455).abs() < 0.13 {
                        c = if (p[1] + 0.455).abs() > 0.055 { [0.55, 0.50, 0.38] } else { [0.07, 0.03, 0.03] };
                    }
                }
                (c, 0.12)
            }
        }
    }

    /// The skin of one of the few, each unlike all others.
    fn rare(&self, p: V, side: V, c: V, n: f32, fine: f32) -> V {
        let l = 0.3 * c[0] + 0.55 * c[1] + 0.15 * c[2];
        let blotch = noise(mul(p, 4.3), self.w.id ^ 21);
        let front = step(0.0, 0.2, p[2]);
        match self.w.how {
            How::Brute => {
                let c = [0.20 + 0.13 * l, 0.165 + 0.11 * l, 0.16 + 0.11 * l];
                let c = mix(c, [0.13, 0.075, 0.12], step(0.48, 0.72, n) * 0.85);
                let c = mix(c, [0.27, 0.25, 0.15], step(0.60, 0.8, blotch) * 0.5);
                // small eyes deep under the brow, and a wide mouth that does not close over the teeth
                let eyes = len([side[0] - 0.28, (p[1] - 0.12) * 1.3, 0.0]);
                let c = mix(c, [0.05, 0.03, 0.04], (1.0 - step(0.14, 0.26, eyes)) * front);
                let mouth = (p[1] + 0.52 + 0.25 * side[0] * side[0]).abs();
                if side[0] < 0.36 && mouth < 0.085 && p[2] > 0.1 {
                    return if mouth < 0.045 { [0.56, 0.48, 0.32] } else { [0.14, 0.03, 0.03] };
                }
                c
            }
            How::Howler => {
                let c = mix([0.66, 0.67, 0.62], mul([0.66, 0.67, 0.62], 0.7), step(0.55, 0.8, n));
                let eyes = len([side[0] - 0.28, (p[1] - 0.10) * 1.1, 0.0]);
                let c = mix(c, [0.10, 0.08, 0.09], (1.0 - step(0.13, 0.27, eyes)) * front);
                // the blood has run from its mouth down to the chest
                let run = step(0.42, 0.24, side[0] + 0.14 * (fine - 0.5)) * step(-0.86, -1.0, p[1]);
                let c = mix(c, [0.30, 0.05, 0.05], run * front.max(step(-1.0, -1.1, p[1])) * 0.9);
                let hole = len([p[0] / 0.25, (p[1] + 0.68) / 0.34, 0.0]);
                if hole < 1.0 && p[2] > 0.0 {
                    let teeth = hole > 0.72 && side[0] < 0.17 && p[2] > 0.45;
                    return if teeth { [0.62, 0.55, 0.40] } else { [0.05, 0.01, 0.015] };
                }
                c
            }
            How::Lurker => {
                let c = [0.075 + 0.05 * l, 0.095 + 0.06 * l, 0.115 + 0.07 * l];
                mix(c, mul(c, 0.45), step(0.45, 0.75, n))
            }
            _ => {
                // the flesh, with what is left of the skin above and behind
                let grain = noise([p[0] * 9.0, p[1] * 2.5, p[2] * 4.0], self.w.id ^ 60);
                let flesh = mix([0.33, 0.10, 0.075], [0.17, 0.045, 0.04], step(0.3, 0.7, grain));
                let skin = [l * 0.50 + 0.10, l * 0.50 + 0.10, l * 0.42 + 0.07];
                let gone = p[1] + 1.1 * (blotch - 0.5) - 0.25 * front;
                let c = mix(flesh, skin, step(-0.02, 0.16, gone));
                let eyes = len([side[0] - 0.28, (p[1] - 0.10) * 1.2, 0.0]);
                let c = mix(c, [0.06, 0.025, 0.025], (1.0 - step(0.12, 0.24, eyes)) * front);
                // (no lips: both rows of teeth to the back)
                let mouth = p[1] + 0.43 + 0.55 * side[0] * side[0];
                if side[0] < 0.34 && mouth.abs() < 0.10 && p[2] > 0.1 {
                    let gap = mouth.abs() < 0.018 || (side[0] * 11.0).fract() < 0.16;
                    return if gap { [0.12, 0.05, 0.04] } else { [0.62, 0.55, 0.40] };
                }
                c
            }
        }
    }

    /// What is seen at (u, v) of the picture, both from -1 to 1.
    fn see(&self, u: f32, v: f32, back: V) -> V {
        let turn = |p: V, (cy, sy): (f32, f32), (cp, sp): (f32, f32), (cr, sr): (f32, f32)| {
            let p = [p[0] * cr - p[1] * sr, p[0] * sr + p[1] * cr, p[2]];
            let p = [p[0], p[1] * cp - p[2] * sp, p[1] * sp + p[2] * cp];
            [p[0] * cy + p[2] * sy, p[1], -p[0] * sy + p[2] * cy]
        };
        let (y, x, r) = (
            (self.yaw.cos(), self.yaw.sin()),
            (self.pitch.cos(), self.pitch.sin()),
            (self.roll.cos(), self.roll.sin()),
        );
        let t = |p: V| turn(p, y, x, r);
        let size = match self.w.how {
            How::Brute => 1.24,
            How::Howler => 1.16,
            _ if self.child => 1.12,
            _ => 1.06,
        };
        let v = if self.is(How::Howler) { v - 0.12 } else { v };
        let (o, dir) = (t([u * 0.16, v * 0.16 - 0.06, 6.0]), t(norm([u * size * 0.17, v * size * 0.17, -1.0])));
        let mut far = 4.2;
        for _ in 0..56 {
            let p = add(o, mul(dir, far));
            let (d, m) = self.map(p);
            if d < 0.004 {
                let n = self.normal(p);
                let (c, shine) = self.stuff(p, m);
                let key = t(norm([-0.62, 0.62, 0.72]));
                let fill = t(norm([0.85, 0.05, 0.45]));
                let shut = |by: V, k: f32| ((self.map(add(p, mul(by, k))).0) / k).clamp(0.0, 1.0);
                let open = 0.35 + 0.65 * (0.5 * shut(n, 0.10) + 0.5 * shut(n, 0.28));
                let lit = dot(n, key).max(0.0) * (0.25 + 0.75 * step(0.0, 0.5, shut(key, 0.18).min(shut(key, 0.42))));
                let side = dot(n, fill).max(0.0);
                let half = norm(sub(key, dir));
                let gloss = dot(n, half).max(0.0).powi(18) * shine;
                let rim = (1.0 + dot(n, dir)).max(0.0).powi(3) * 0.16;
                let warm = [1.10, 1.0, 0.88];
                let cold = [0.62, 0.72, 0.88];
                let mut out = [0.0; 3];
                for k in 0..3 {
                    out[k] = c[k]
                        * (0.40 * open * [0.94, 0.97, 1.04][k] + 1.08 * lit * warm[k] + 0.26 * side * cold[k] * open)
                        + (gloss * 0.35 + rim * 0.5) * warm[k] * open;
                }
                return out;
            }
            far += d * 0.85;
            if far > 9.0 {
                break;
            }
        }
        let glow = 1.0 - 0.45 * ((u + 0.4).powi(2) + (v - 0.3).powi(2)).sqrt();
        mul(back, 0.75 + 0.55 * glow.max(0.0))
    }
}

/// The picture of somebody, `n` by `n`, row by row from the top.
pub fn portrait(w: Who, n: usize) -> Vec<[u8; 3]> {
    let k = LOOKS;
    let h = Head::new(w);
    let backs = [[0.30, 0.33, 0.35], [0.36, 0.33, 0.29], [0.27, 0.32, 0.30], [0.33, 0.30, 0.33], [0.40, 0.38, 0.34]];
    let mut back: V = backs[(dice(w.id, 960) * 5.0) as usize % 5];
    if w.how != How::Well {
        back = match w.how {
            How::Brute => [0.23, 0.27, 0.28],
            How::Howler => [0.16, 0.12, 0.13],
            How::Lurker => [0.05, 0.06, 0.07],
            How::Runner => [0.22, 0.23, 0.20],
            _ => [0.17, 0.18, 0.17],
        };
    }
    let m = n * k;
    let lin = |c: V| [c[0].max(0.0).powf(2.0), c[1].max(0.0).powf(2.0), c[2].max(0.0).powf(2.0)];
    (0..n * n)
        .map(|i| {
            let mut sum = [0.0; 3];
            for j in 0..k * k {
                let (x, y) = ((i % n) * k + j % k, (i / n) * k + j / k);
                let (u, v) = ((x as f32 + 0.5) / m as f32 * 2.0 - 1.0, 1.0 - (y as f32 + 0.5) / m as f32 * 2.0);
                sum = add(sum, lin(h.see(u * 0.93, v * 0.93 - 0.02, back)));
            }
            let mut c = mul(sum, 1.0 / (k * k) as f32);
            c = [c[0].sqrt(), c[1].sqrt(), c[2].sqrt()];
            for q in &mut c {
                *q = 1.22 * *q / (1.0 + 0.38 * *q);
            }
            if w.how == How::Dead {
                let l = 0.3 * c[0] + 0.55 * c[1] + 0.15 * c[2];
                c = mul(mix(c, [l * 0.98, l, l * 1.04], 0.88), 0.62);
            }
            [0, 1, 2].map(|q| (((c[q] - 0.5) * 1.08 + 0.5).clamp(0.0, 1.0) * 255.0) as u8)
        })
        .collect()
}

/// A portrait that is made: what it was asked for by, its cells from side to side, red, green, blue for each.
pub type Made = (String, usize, Vec<u8>);

enum Asked {
    Face(String, Who, usize),
    Heads(Vec<u8>),
}

/// Portraits made on a thread, each once. Whoever asks says what to know one by: by all that goes into it, for
/// the same number is somebody else in another run.
pub struct Faces {
    ask: Sender<Asked>,
    made: Receiver<Made>,
    asked: HashSet<String>,
}

impl Default for Faces {
    fn default() -> Faces {
        let (ask, asked) = channel::<Asked>();
        let (make, made) = channel();
        let work = move || {
            let mut heads = Gallery::default();
            while let Ok(a) = asked.recv() {
                let (key, w, n) = match a {
                    Asked::Heads(all) => {
                        heads = Gallery::of(all);
                        continue;
                    }
                    Asked::Face(key, w, n) => (key, w, n),
                };
                let made = if heads.is_there() { heads.portrait(w, n) } else { portrait(w, n) };
                if make.send((key, n, made.concat())).is_err() {
                    return;
                }
            }
        };
        std::thread::Builder::new().name("faces".into()).spawn(work).expect("a thread");
        Faces { ask, made, asked: HashSet::new() }
    }
}

impl Faces {
    /// Asks for one, `n` by `n`; asked for before, it is on its way.
    pub fn want(&mut self, key: String, w: Who, n: usize) {
        if self.asked.insert(key.clone()) {
            let _ = self.ask.send(Asked::Face(key, w, n));
        }
    }

    /// From here on they are made of these heads ([`super::gallery`]); of none, as before.
    pub fn heads(&mut self, all: Vec<u8>) {
        self.asked.clear();
        let _ = self.ask.send(Asked::Heads(all));
    }

    /// Those that have been made since.
    pub fn made(&self) -> Vec<Made> {
        self.made.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(id: u32, how: How) -> Who {
        Who { id, age: 40, body: 0, skin: [0.9, 0.7, 0.55], hair: [0.3, 0.2, 0.15], top: [0.35, 0.45, 0.55], how }
    }

    #[test]
    fn a_face_is_always_the_same_and_no_two_are() {
        assert_eq!(portrait(who(7, How::Well), 18), portrait(who(7, How::Well), 18));
        assert_ne!(portrait(who(7, How::Well), 18), portrait(who(8, How::Well), 18));
    }

    /// The skin of whoever got up is no longer that of the living, and nothing in the face glows red.
    #[test]
    fn who_got_up_looks_dead() {
        for id in 0..12 {
            let (well, up) = (portrait(who(id, How::Well), 18), portrait(who(id, How::Up), 18));
            // (how much redder than green the middle of the face is)
            let rosy = |of: &[[u8; 3]]| {
                let middle = (0..18 * 18).filter(|k| (6..12).contains(&(k % 18)) && (5..12).contains(&(k / 18)));
                middle.map(|k| i32::from(of[k][0]) - i32::from(of[k][1])).sum::<i32>() / 42
            };
            assert!(rosy(&well) > 2 * rosy(&up).max(6), "{id}: {} and {}", rosy(&well), rosy(&up));
            let glows = up.iter().filter(|c| c[0] > 200 && c[0] > c[1].max(c[2]) + 70).count();
            assert_eq!(glows, 0, "{id}");
        }
    }

    /// No kind of the few can be taken for another, or for one of the many: far more than a wound apart.
    #[test]
    fn the_few_are_unlike_all_others() {
        let mean = |a: &[[u8; 3]], b: &[[u8; 3]]| {
            let off = |(x, y): (&[u8; 3], &[u8; 3])| (0..3).map(|k| i32::from(x[k].abs_diff(y[k]))).sum::<i32>();
            a.iter().zip(b).map(off).sum::<i32>() / (3 * a.len() as i32)
        };
        for id in 0..8 {
            let all: Vec<_> = HOWS[2..7].iter().map(|&h| portrait(who(id, h), 18)).collect();
            for (k, a) in all.iter().enumerate() {
                all[..k].iter().for_each(|b| assert!(mean(a, b) >= 20, "{id}, {k}: {}", mean(a, b)));
            }
        }
    }

    #[test]
    fn each_is_made_once_and_the_same_number_in_another_run_is_somebody_else() {
        let mut f = Faces::default();
        let (a, b) = (who(3, How::Dead), Who { hair: [0.8, 0.8, 0.8], age: 70, ..who(3, How::Dead) });
        (0..3).for_each(|_| f.want("a".into(), a, 13));
        f.want("b".into(), b, 13);
        let mut got = vec![];
        for _ in 0..400 {
            got.extend(f.made());
            std::thread::sleep(std::time::Duration::from_millis(5));
            if got.len() > 1 {
                break;
            }
        }
        let as_asked = |key: &str, w| (key.to_string(), 13, portrait(w, 13).concat());
        assert_eq!(got, [as_asked("a", a), as_asked("b", b)]);
        assert_ne!(got[0].2, got[1].2);
    }
}
