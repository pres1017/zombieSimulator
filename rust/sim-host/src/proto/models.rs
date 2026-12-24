//! Things made of a few boxes: vehicles, each once, to be drawn many times in many paints.

use super::mesh::{hex, mode, plain, surface as sf, Frame, Look, Mesh, Rgb};

/// The vehicles there are, by number.
pub const VEHICLES: [&str; 8] = ["sedan", "suv", "pickup", "truck", "cruiser", "ambulance", "bus", "engine"];

const GLASS: Rgb = [0.20, 0.25, 0.30];
const RUBBER: Rgb = [0.13, 0.13, 0.14];

fn paint(k: f32) -> Look {
    Look { mode: mode::PAINT, ..plain(sf::PLAIN, [k; 3]) }
}

struct Car {
    /// With wheels and lamps, or for looking from far away.
    fine: bool,
    m: Mesh,
    f: Frame,
}

impl Car {
    /// From `a0` to `a1` along it, `b` to each side, `h0` to `h1`; the top `t` m shorter at each end
    /// and narrower at the sides.
    #[allow(clippy::too_many_arguments)]
    fn hull(&mut self, a0: f32, a1: f32, b: f32, h0: f32, h1: f32, t: (f32, f32, f32), side: Look, top: Look) {
        let (p0, p1, q) = (a0 + t.0, a1 - t.1, b - t.2);
        let f = self.f;
        let m = &mut self.m;
        for s in [-1.0, 1.0] {
            f.slab(m, [[a0, b * s, h0], [a1, b * s, h0], [p1, q * s, h1], [p0, q * s, h1]], Some((0.0, s)), side);
        }
        f.slab(m, [[a1, -b, h0], [a1, b, h0], [p1, q, h1], [p1, -q, h1]], Some((1.0, 0.0)), side);
        f.slab(m, [[a0, -b, h0], [a0, b, h0], [p0, q, h1], [p0, -q, h1]], Some((-1.0, 0.0)), side);
        f.flat(m, (p0, -q), (p1, q), h1, top);
    }

    fn wheels(&mut self, at: &[f32], b: f32, r: f32) {
        if !self.fine {
            return;
        }
        for &a in at {
            for s in [-1.0, 1.0] {
                self.f.block(&mut self.m, (a, s * (b - 0.08)), (r * 1.7, 0.24), 0.0, r * 2.0, plain(sf::PLAIN, RUBBER));
                self.f.block(
                    &mut self.m,
                    (a, s * (b + 0.02)),
                    (r * 0.8, 0.08),
                    r * 0.55,
                    r * 1.45,
                    plain(sf::PLAIN, [0.55; 3]),
                );
            }
        }
    }

    fn lights(&mut self, front: f32, back: f32, b: f32, h: f32) {
        if !self.fine {
            return;
        }
        for s in [-1.0, 1.0] {
            let y = s * (b - 0.28);
            self.f.block(
                &mut self.m,
                (front, y),
                (0.08, 0.36),
                h,
                h + 0.2,
                Look { mode: mode::GLOW, ..plain(sf::PLAIN, [1.0, 0.94, 0.74]) },
            );
            self.f.block(
                &mut self.m,
                (back, y),
                (0.08, 0.36),
                h,
                h + 0.2,
                Look { mode: mode::GLOW, ..plain(sf::PLAIN, [0.92, 0.16, 0.12]) },
            );
        }
    }
}

/// How long and wide each of those that people drive is, m.
pub const SIZE: [(f32, f32); 5] = [(4.75, 1.9), (4.75, 2.0), (5.65, 2.05), (14.0, 2.55), (4.75, 1.9)];

/// The same, made once.
pub fn shared(which: usize) -> &'static Mesh {
    static ALL: std::sync::OnceLock<Vec<Mesh>> = std::sync::OnceLock::new();
    &ALL.get_or_init(|| (0..VEHICLES.len()).map(|k| vehicle(k, true)).collect())[which]
}

/// Along +x (east), its middle at the origin.
pub fn vehicle(which: usize, fine: bool) -> Mesh {
    let mut c = Car { fine, m: Mesh::default(), f: Frame { x: 0.0, y: 0.0, angle: 0.0, id: -1.0 } };
    let glass = plain(sf::PLAIN, GLASS);
    let dark = plain(sf::PLAIN, [0.22, 0.22, 0.24]);
    match which {
        0 | 4 => {
            c.wheels(&[-1.45, 1.4], 0.9, 0.33);
            c.hull(-2.35, 2.35, 0.92, 0.3, 0.95, (0.08, 0.12, 0.04), paint(0.92), paint(1.0));
            c.hull(-1.55, 0.95, 0.84, 0.95, 1.45, (0.55, 0.65, 0.12), glass, paint(1.05));
            c.lights(2.3, -2.3, 0.92, 0.62);
            if which == 4 {
                let white = plain(sf::PLAIN, [0.90, 0.90, 0.88]);
                for s in [-1.0, 1.0] {
                    c.f.block(&mut c.m, (-0.2, s * 0.92), (1.9, 0.06), 0.42, 0.92, white);
                }
                c.f.block(
                    &mut c.m,
                    (-0.25, -0.32),
                    (0.28, 0.56),
                    1.45,
                    1.6,
                    Look { mode: mode::FLAME, ..plain(sf::PLAIN, [1.0, 0.16, 0.12]) },
                );
                c.f.block(
                    &mut c.m,
                    (-0.25, 0.32),
                    (0.28, 0.56),
                    1.45,
                    1.6,
                    Look { mode: mode::FLAME, ..plain(sf::PLAIN, [0.20, 0.36, 1.0]) },
                );
            }
        }
        1 => {
            c.wheels(&[-1.45, 1.45], 0.95, 0.38);
            c.hull(-2.35, 2.35, 0.97, 0.38, 1.08, (0.05, 0.10, 0.04), paint(0.92), paint(1.0));
            c.hull(-2.25, 1.0, 0.90, 1.08, 1.72, (0.22, 0.55, 0.12), glass, paint(1.05));
            c.lights(2.3, -2.3, 0.97, 0.72);
        }
        2 => {
            c.wheels(&[-1.75, 1.75], 0.98, 0.40);
            c.hull(-2.8, 2.8, 1.0, 0.42, 1.08, (0.04, 0.10, 0.03), paint(0.92), paint(1.0));
            // the bed: a dark floor with sides
            c.f.flat(&mut c.m, (-2.7, -0.82), (-0.75, 0.82), 1.085, dark);
            for s in [-1.0, 1.0] {
                c.f.block(&mut c.m, (-1.72, s * 0.92), (2.1, 0.14), 1.08, 1.28, paint(0.98));
            }
            c.f.block(&mut c.m, (-2.72, 0.0), (0.12, 1.9), 1.08, 1.28, paint(0.98));
            c.hull(-0.75, 1.25, 0.92, 1.08, 1.78, (0.12, 0.55, 0.12), glass, paint(1.05));
            c.lights(2.75, -2.8, 1.0, 0.78);
        }
        3 => {
            c.wheels(&[-6.0, -4.8, 3.2, 5.4], 1.2, 0.5);
            c.hull(
                -7.0,
                3.2,
                1.25,
                1.1,
                3.9,
                (0.0, 0.0, 0.0),
                plain(sf::CORRUGATED, [0.82, 0.82, 0.79]),
                plain(sf::SEAMED, [0.86, 0.86, 0.83]),
            );
            c.hull(3.5, 6.9, 1.2, 0.6, 1.9, (0.0, 0.1, 0.03), paint(0.92), paint(1.0));
            c.hull(3.5, 5.6, 1.15, 1.9, 2.9, (0.0, 0.4, 0.08), glass, paint(1.05));
            c.lights(6.85, -7.0, 1.2, 0.95);
        }
        5 => {
            let white = plain(sf::PLAIN, [0.90, 0.89, 0.85]);
            c.wheels(&[-1.9, 1.95], 1.05, 0.42);
            c.hull(-3.1, 1.2, 1.12, 0.45, 2.65, (0.0, 0.05, 0.03), white, white);
            c.hull(1.2, 3.1, 1.0, 0.45, 1.25, (0.0, 0.12, 0.03), white, white);
            c.hull(1.2, 2.5, 0.95, 1.25, 2.05, (0.0, 0.55, 0.1), glass, white);
            for s in [-1.0, 1.0] {
                c.f.block(&mut c.m, (-0.95, s * 1.12), (4.2, 0.05), 1.05, 1.38, plain(sf::PLAIN, hex(0xc03a2c)));
                c.f.block(&mut c.m, (-1.2, s * 1.13), (0.24, 0.05), 1.55, 2.25, plain(sf::PLAIN, hex(0x3a5a9a)));
                c.f.block(&mut c.m, (-1.2, s * 1.13), (0.7, 0.05), 1.78, 2.02, plain(sf::PLAIN, hex(0x3a5a9a)));
            }
            for (a, r) in [(1.0, 1.0), (-2.9, 0.0)] {
                c.f.block(
                    &mut c.m,
                    (a, -0.6),
                    (0.25, 0.6),
                    2.65,
                    2.85,
                    Look { mode: mode::FLAME, ..plain(sf::PLAIN, [1.0, 0.16, 0.12]) },
                );
                let b = if r > 0.0 { [0.20, 0.36, 1.0] } else { [1.0, 0.16, 0.12] };
                c.f.block(
                    &mut c.m,
                    (a, 0.6),
                    (0.25, 0.6),
                    2.65,
                    2.85,
                    Look { mode: mode::FLAME, ..plain(sf::PLAIN, b) },
                );
            }
            c.lights(3.05, -3.1, 1.0, 0.8);
        }
        6 => {
            let y = plain(sf::PLAIN, hex(0xdc9a28));
            c.wheels(&[-3.4, 3.2], 1.15, 0.5);
            c.hull(-5.4, 4.0, 1.2, 0.55, 1.75, (0.0, 0.0, 0.0), y, y);
            c.hull(-5.4, 4.0, 1.2, 1.75, 2.35, (0.0, 0.1, 0.02), glass, y);
            c.hull(-5.4, 3.9, 1.2, 2.35, 2.95, (0.15, 0.2, 0.25), y, y);
            c.hull(4.0, 5.5, 1.0, 0.55, 1.45, (0.0, 0.15, 0.05), y, y);
            for s in [-1.0, 1.0] {
                c.f.block(&mut c.m, (-0.7, s * 1.21), (9.2, 0.04), 1.3, 1.42, dark);
                for k in 0..9 {
                    c.f.block(&mut c.m, (-4.9 + k as f32 * 1.02, s * 1.19), (0.12, 0.06), 1.75, 2.35, y);
                }
            }
            c.lights(5.45, -5.4, 1.0, 0.85);
        }
        _ => {
            let red = plain(sf::PLAIN, hex(0xb4342a));
            c.wheels(&[-2.8, 2.6], 1.15, 0.5);
            c.hull(-4.4, 2.0, 1.22, 0.55, 2.3, (0.0, 0.0, 0.0), red, plain(sf::PLAIN, [0.55; 3]));
            c.hull(2.0, 4.4, 1.2, 0.55, 1.6, (0.0, 0.05, 0.02), red, red);
            c.hull(2.0, 4.35, 1.15, 1.6, 2.6, (0.0, 0.15, 0.06), glass, red);
            c.f.block(&mut c.m, (-1.2, 0.0), (6.0, 0.7), 2.35, 2.5, plain(sf::CORRUGATED, [0.82; 3]));
            for s in [-1.0, 1.0] {
                c.f.block(&mut c.m, (-1.2, s * 1.23), (6.2, 0.04), 1.15, 1.3, plain(sf::PLAIN, [0.92, 0.90, 0.82]));
            }
            c.f.block(
                &mut c.m,
                (3.0, 0.0),
                (0.3, 1.8),
                2.6,
                2.8,
                Look { mode: mode::FLAME, ..plain(sf::PLAIN, [1.0, 0.16, 0.12]) },
            );
            c.lights(4.35, -4.4, 1.15, 0.9);
        }
    }
    c.m
}
