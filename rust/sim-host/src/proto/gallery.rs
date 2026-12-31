//! Portraits of Phase 5: heads that were modeled and lit beforehand (godot/proto/art/faces_blender.py), given the
//! colors of whoever it is and what has become of them, and made coarse, in few colors. The same people as in the
//! streets, near enough: by their sex, age, skin and hair.

use super::face::{How, Who, V};

/// The heads: `SIDE` by `SIDE` each, `ROW` to a row, red green blue and what it is of.
pub const SIDE: usize = 96;
const ROW: usize = 8;
/// Two to each of three origins, of four ages, of two sexes.
pub const HEADS: usize = 48;
/// All of them three times: alive, undead, and undead with the mouth wide open. An undead head hangs to one side,
/// down or back, and each looks another way. Then the brutes, of whom nobody could say who they were.
const BRUTES: usize = 16;
const ALL: usize = HEADS * 3 + BRUTES;

const SKIN: u8 = 255;
const FLESH: u8 = 230;
const HAIR: u8 = 204;
const WORN: u8 = 153;
const TEETH: u8 = 128;
const EYE: u8 = 102;
const TONGUE: u8 = 77;

#[derive(Default)]
pub struct Gallery(Vec<u8>);

fn mix(a: V, b: V, k: f32) -> V {
    let k = k.clamp(0.0, 1.0);
    [0, 1, 2].map(|q| a[q] + (b[q] - a[q]) * k)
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
/// Blotches: 0 to 1, about `1 / scale` across.
fn blotch(x: f32, y: f32, scale: f32, seed: u32) -> f32 {
    let (x, y) = (x * scale, y * scale);
    let (i, j) = (x.floor(), y.floor());
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (s(x - i), s(y - j));
    let at = |a: f32, b: f32| dice((i + a) as u32 * 57 + (j + b) as u32 * 131, seed);
    let (a, b) = (at(0.0, 0.0) * (1.0 - u) + at(1.0, 0.0) * u, at(0.0, 1.0) * (1.0 - u) + at(1.0, 1.0) * u);
    a * (1.0 - v) + b * v
}
fn near(d: f32, r: f32) -> f32 {
    (1.0 - d / r).clamp(0.0, 1.0)
}

/// Which of the heads is theirs.
pub fn head_of(w: &Who) -> usize {
    let woman = w.body % 3 == 1 || w.body == 3;
    let age = match w.age {
        ..13 => 3,
        13..42 => 0,
        42..60 => 1,
        _ => 2,
    };
    let light = 0.3 * w.skin[0] + 0.55 * w.skin[1] + 0.15 * w.skin[2];
    let origin = if light < 0.5 {
        1
    } else if light < 0.72 && dice(w.id, 701) < 0.35 {
        2
    } else {
        0
    };
    usize::from(woman) * 24 + age * 6 + origin * 2 + usize::from(dice(w.id, 702) < 0.5)
}

impl Gallery {
    /// The picture's bytes, red green blue alpha; one of another size is no gallery.
    pub fn of(all: Vec<u8>) -> Gallery {
        Gallery(if all.len() == ALL * SIDE * SIDE * 4 { all } else { vec![] })
    }

    pub fn is_there(&self) -> bool {
        !self.0.is_empty()
    }

    fn at(&self, head: usize, x: usize, y: usize) -> &[u8] {
        let (cx, cy) = (head % ROW * SIDE + x, head / ROW * SIDE + y);
        &self.0[(cy * ROW * SIDE + cx) * 4..][..4]
    }

    /// The middle of both eyes, in shares of the side.
    fn eyes(&self, head: usize) -> [(f32, f32); 2] {
        let mut all: Vec<(f32, f32)> = vec![];
        for y in SIDE / 5..SIDE * 4 / 5 {
            for x in 0..SIDE {
                if self.at(head, x, y)[3] == EYE {
                    all.push(((x as f32 + 0.5) / SIDE as f32, (y as f32 + 0.5) / SIDE as f32));
                }
            }
        }
        if all.is_empty() {
            return [(0.38, 0.45), (0.55, 0.45)];
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        // (the widest gap between them is the nose; with one eye under the hair there is none)
        let gap = (1..all.len()).max_by(|&a, &b| (all[a].0 - all[a - 1].0).total_cmp(&(all[b].0 - all[b - 1].0)));
        let mean = |of: &[(f32, f32)]| {
            let n = of.len().max(1) as f32;
            (of.iter().map(|p| p.0).sum::<f32>() / n, of.iter().map(|p| p.1).sum::<f32>() / n)
        };
        match gap.filter(|&k| all[k].0 - all[k - 1].0 > 0.04) {
            Some(k) => [mean(&all[..k]), mean(&all[k..])],
            None => {
                let m = mean(&all);
                let other = if m.0 < 0.45 { 0.17 } else { -0.15 };
                if other > 0.0 {
                    [m, (m.0 + other, m.1)]
                } else {
                    [(m.0 + other, m.1), m]
                }
            }
        }
    }

    /// The picture of somebody, `n` by `n`, row by row from the top.
    pub fn portrait(&self, w: Who, n: usize) -> Vec<[u8; 3]> {
        let up = !matches!(w.how, How::Well | How::Dead | How::Hurt | How::Ill);
        let wide = matches!(w.how, How::Howler | How::Runner);
        let head = if w.how == How::Brute {
            // (the first half of them were men)
            let woman = w.body % 3 == 1 || w.body == 3;
            HEADS * 3 + usize::from(woman) * BRUTES / 2 + (dice(w.id, 703) * (BRUTES / 2) as f32) as usize
        } else {
            head_of(&w) + if wide { HEADS * 2 } else { HEADS * usize::from(up) }
        };
        // (half of the undead the other way around)
        let turned = up && dice(w.id, 963) < 0.5;
        let across = |x: usize| if turned { SIDE - 1 - x } else { x };
        let (eyes, mouth, apart);
        if up {
            let spot = |k: usize| {
                let p = self.at(head, k, 0);
                let u = f32::from(p[0]) / 255.0;
                (if turned { 1.0 - u } else { u }, f32::from(p[1]) / 255.0)
            };
            (eyes, mouth, apart) = ([spot(0), spot(1)], spot(2), 0.15);
        } else {
            eyes = self.eyes(head);
            apart = (eyes[1].0 - eyes[0].0).max(0.12);
            mouth = ((eyes[0].0 + eyes[1].0) / 2.0 - apart * 0.12, (eyes[0].1 + eyes[1].1) / 2.0 + apart * 1.18);
        }
        let gray = |c: V| 0.3 * c[0] + 0.55 * c[1] + 0.15 * c[2];
        let is = |h: How| w.how == h;
        let back: V = match w.how {
            How::Well | How::Hurt | How::Ill => {
                [[0.20, 0.26, 0.30], [0.22, 0.25, 0.22], [0.27, 0.24, 0.20], [0.19, 0.22, 0.27]]
                    [(dice(w.id, 960) * 4.0) as usize % 4]
            }
            How::Dead => [0.15, 0.17, 0.18],
            How::Lurker => [0.03, 0.04, 0.05],
            How::Howler => [0.17, 0.09, 0.09],
            _ => [0.12, 0.15, 0.11],
        };
        let skin = match w.how {
            How::Well | How::Hurt => w.skin,
            How::Ill => mix(w.skin, [0.80, 0.82, 0.66], 0.45),
            How::Dead => mix(w.skin, [0.62, 0.66, 0.68], 0.6),
            How::Up => mix(w.skin, [0.60, 0.66, 0.50], 0.72),
            How::Brute => mix(w.skin, [0.50, 0.43, 0.42], 0.80),
            How::Howler => mix(w.skin, [0.92, 0.92, 0.86], 0.88),
            How::Lurker => mix(w.skin, [0.16, 0.19, 0.22], 0.90),
            How::Runner => mix(w.skin, [0.55, 0.30, 0.24], 0.80),
        };
        let iris: V = [[0.30, 0.20, 0.12], [0.24, 0.17, 0.10], [0.25, 0.38, 0.48], [0.28, 0.38, 0.26]]
            [(dice(w.id, 961) * if gray(w.skin) < 0.6 { 2.0 } else { 4.0 }) as usize % 4];

        let k = (SIDE / n).max(1);
        let mut out = Vec::with_capacity(n * n);
        for cell in 0..n * n {
            let (cx, cy) = (cell % n, cell / n);
            let mut sum = [0.0f32; 3];
            for j in 0..k * k {
                let x = (cx * SIDE / n + j % k).min(SIDE - 1);
                let y = (cy * SIDE / n + j / k).min(SIDE - 1);
                let (u, v) = ((x as f32 + 0.5) / SIDE as f32, (y as f32 + 0.5) / SIDE as f32);
                let p = self.at(head, across(x), y);
                let l: V = [0, 1, 2].map(|q| f32::from(p[q]) / 255.0);
                let lit = |c: V, by: f32| [0, 1, 2].map(|q| c[q] * l[q] * by);
                let hole =
                    eyes.iter().map(|e| near(((u - e.0) / 1.25).hypot(v - e.1), apart * 0.62)).fold(0.0, f32::max);
                let lips = near(((u - mouth.0) / 1.5).hypot(v - mouth.1), apart * 0.55);
                // (dried: dark, and with the light of what it is on)
                let blood: V = [0, 1, 2].map(|q| [0.40, 0.07, 0.055][q] * (0.18 + 1.05 * l[q]));
                let spots = blotch(u, v, 9.0, w.id ^ 77) * 0.6 + blotch(u, v, 21.0, w.id ^ 78) * 0.4;
                let c: V = match p[3] {
                    SKIN => {
                        let mut c = lit(skin, 1.72);
                        match w.how {
                            How::Well => {}
                            How::Hurt => {
                                // a cut at the brow, dirt
                                c = mix(c, [0.16, 0.13, 0.10], (spots - 0.52) * 1.5);
                                let side = eyes[usize::from(dice(w.id, 962) < 0.5)];
                                let run = near((u - side.0 - 0.02).abs(), 0.022)
                                    * f32::from(u8::from(v > side.1 - 0.13))
                                    * near((v - side.1).abs(), 0.26);
                                c = mix(c, blood, run * 2.4 + near((u - side.0).hypot(v - side.1 + 0.12), 0.05) * 2.0);
                            }
                            How::Ill => {
                                c = mix(c, [0.24, 0.13, 0.17], hole * 1.0);
                                c = mix(c, [0.45, 0.30, 0.20], (spots - 0.55) * 1.4);
                            }
                            How::Dead => c = mix(c, [0.12, 0.12, 0.16], hole * 0.8),
                            How::Brute => {
                                // bruised in patches, yellow where it is stretched, and wet with what comes out of it
                                c = mix(c, [0.44 * l[0], 0.27 * l[1], 0.36 * l[2]], (spots - 0.44) * 3.0);
                                c = mix(c, [0.50, 0.42, 0.24], (blotch(u, v, 6.0, w.id ^ 80) - 0.62) * 1.6);
                                c = mix(c, blood, (blotch(u, v, 8.0, w.id ^ 79) - 0.70) * 2.4 + lips * spots * 0.8);
                                c = mix(c, [0.05, 0.02, 0.02], near(l[1], 0.20) * 1.6);
                            }
                            _ => {
                                c = mix(c, [0.05, 0.04, 0.04], hole * if is(How::Howler) { 1.15 } else { 0.95 });
                                c = mix(
                                    c,
                                    [0.24, 0.20, 0.13],
                                    (spots - 0.42) * if is(How::Howler) { 0.7 } else { 2.0 },
                                );
                                if !is(How::Lurker) {
                                    c = mix(
                                        c,
                                        blood,
                                        (lips + (spots - 0.55) * 1.3) * 1.5 * f32::from(u8::from(lips > 0.02)),
                                    );
                                    let drip =
                                        near((u - mouth.0).abs(), apart * 0.42) * f32::from(u8::from(v > mouth.1));
                                    c = mix(c, blood, drip * spots * 1.1);
                                    c = mix(c, blood, (blotch(u, v, 7.0, w.id ^ 79) - 0.70) * 4.0);
                                }
                                // the lips have shrunk and gone dark, and what is behind them is black
                                c = mix(c, [0.07, 0.03, 0.03], near(l[1], 0.20) * lips.min(0.4) * 5.0);
                            }
                        }
                        c
                    }
                    FLESH => mix(lit([0.36, 0.085, 0.075], 1.6), [0.11, 0.02, 0.025], (spots - 0.36) * 2.4),
                    HAIR => {
                        let of = if up { mix(w.hair, [0.16, 0.15, 0.12], 0.6) } else { w.hair };
                        let mut c = lit(mix(of, [0.10, 0.08, 0.07], 0.12), 1.75);
                        if up {
                            // (stuck together with dirt, and with blood where they lay)
                            c = mix(c, [0.13 * l[0], 0.11 * l[1], 0.08 * l[2]], (spots - 0.40) * 2.4);
                            c = mix(c, blood, (blotch(u, v, 8.0, w.id ^ 81) - 0.66) * 2.6);
                        }
                        c
                    }
                    WORN => {
                        let mut c = lit(w.top, 1.65);
                        if up || is(How::Hurt) {
                            c = mix(c, blood, (spots - if up { 0.40 } else { 0.55 }) * 3.0);
                        }
                        c
                    }
                    TEETH => mix(lit([0.60, 0.54, 0.38], 1.5), blood, 0.25 + 0.5 * spots),
                    TONGUE => lit([0.24, 0.13, 0.14], 1.2),
                    EYE => {
                        let e = eyes[usize::from((u - eyes[1].0).abs() < (u - eyes[0].0).abs())];
                        let d = ((u - e.0) / 0.9).hypot(v - e.1);
                        match w.how {
                            // clouded over: off-white, dull, without a pupil, and only the lid throws a shadow on it. (Not
                            // by the light on the model: that one has the eyes of the living)
                            // (a brute's is out of its socket, a ball in the light, red about the edges)
                            How::Brute => {
                                let c = lit(mix([0.50, 0.48, 0.40], [0.30, 0.31, 0.29], near(d, 0.024) * 2.0), 1.5);
                                mix(c, blood, (blotch(u, v, 40.0, w.id ^ 82) - 0.50) * 2.2 + near(l[1], 0.36) * 1.5)
                            }
                            _ if up => {
                                let c = mix([0.56, 0.55, 0.48], [0.49, 0.50, 0.45], near(d, 0.030) * 1.5);
                                let lid = 1.0 - 0.35 * near((v - e.1 + 0.022).max(0.0), 0.020);
                                c.map(|q| q * lid * if is(How::Lurker) { 0.72 } else { 1.0 })
                            }
                            _ if is(How::Dead) => [0.42, 0.44, 0.44],
                            _ => {
                                let white = if is(How::Ill) { [0.74, 0.55, 0.48] } else { [0.74, 0.72, 0.68] };
                                mix(mix(white, iris, near(d, 0.034) * 5.0), [0.04, 0.03, 0.03], near(d, 0.016) * 5.0)
                            }
                        }
                    }
                    _ => {
                        // a cloth behind them, darker toward the edges
                        let g = 1.15 - 0.9 * ((u - 0.4).powi(2) + (v - 0.35).powi(2)).sqrt();
                        back.map(|q| q * g * (0.94 + 0.10 * blotch(u, v, 13.0, w.id)))
                    }
                };
                sum = [0, 1, 2].map(|q| sum[q] + c[q].max(0.0).powi(2));
            }
            let mut c = sum.map(|q| (q / (k * k) as f32).sqrt());
            if is(How::Dead) {
                c = mix(c, [gray(c) * 0.95, gray(c), gray(c) * 1.05], 0.72).map(|q| q * 0.72);
            }
            // few colors, mixed by a pattern, as a picture on a disc had
            const GRID: [f32; 16] = [0., 8., 2., 10., 12., 4., 14., 6., 3., 11., 1., 9., 15., 7., 13., 5.];
            let d = (GRID[cy % 4 * 4 + cx % 4] + 0.5) / 16.0 - 0.5;
            const STEPS: f32 = 22.0;
            out.push(c.map(|q| {
                let q = ((q - 0.5) * 1.12 + 0.52).clamp(0.0, 1.0);
                (((q * STEPS + d * 0.8).round() / STEPS).clamp(0.0, 1.0) * 255.0) as u8
            }));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_has_a_head() {
        for id in 0..300 {
            for body in 0..4 {
                for age in [4, 20, 50, 80] {
                    let w = Who { id, age, body, skin: [0.8, 0.6, 0.5], hair: [0.2; 3], top: [0.4; 3], how: How::Well };
                    assert!(head_of(&w) < HEADS);
                    assert_eq!(head_of(&w) >= 24, body == 1 || body == 3);
                }
            }
        }
    }

    #[test]
    fn a_picture_of_another_size_is_no_gallery() {
        assert!(!Gallery::of(vec![0; 12]).is_there());
        assert!(Gallery::of(vec![51; ALL * SIDE * SIDE * 4]).is_there());
    }
}
