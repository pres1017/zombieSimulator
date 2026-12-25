//! Triangles for the screen: quads and boxes with what the prototype's shader wants to know.
//!
//! x is east, y up, z south (north is -z), m from the mesh's own origin. A corner carries: where it
//! is, which way it faces, its color, where on its surface it lies (`uv`, m), where in its wall
//! (`bay`: window bays across, storeys up), and four numbers (`what`): the surface, the opening,
//! the building, and how the opening is meant ([`mode`]).

pub type V3 = [f32; 3];
pub type Rgb = [f32; 3];

/// Rows of `surfaces.png`.
pub mod surface {
    pub const SIDING: f32 = 0.0;
    pub const BRICK: f32 = 1.0;
    pub const STUCCO: f32 = 2.0;
    pub const CORRUGATED: f32 = 3.0;
    pub const STONE: f32 = 4.0;
    pub const BOARDS: f32 = 5.0;
    pub const SHINGLE: f32 = 6.0;
    pub const SEAMED: f32 = 7.0;
    pub const TAR: f32 = 8.0;
    pub const GRASS: f32 = 9.0;
    pub const ASPHALT: f32 = 11.0;
    pub const SLABS: f32 = 12.0;
    pub const DIRT: f32 = 13.0;
    pub const CROP: f32 = 14.0;
    pub const FLOORBOARDS: f32 = 16.0;
    pub const CHECKS: f32 = 17.0;
    pub const TILES: f32 = 18.0;
    pub const CARPET: f32 = 19.0;
    pub const VINYL: f32 = 20.0;
    pub const PLASTER: f32 = 21.0;
    pub const PLAIN: f32 = 22.0;
    pub const CHAR: f32 = 23.0;
    pub const CLOTH: f32 = 26.0;
    pub const SHELF: f32 = 27.0;
}

/// How an opening is meant.
pub mod mode {
    pub const NONE: f32 = 0.0;
    /// One in every bay, though a few are left out; lit, boarded or broken as the building is.
    pub const WINDOWS: f32 = 1.0;
    /// The one here, whole.
    pub const ONE: f32 = 2.0;
    /// The one here, and nothing where it is clear (a fence, a sign cut out).
    pub const CUT: f32 = 3.0;
    /// Shines by itself when there is power.
    pub const GLOW: f32 = 4.0;
    /// On a vehicle: takes the paint it is given.
    pub const PAINT: f32 = 5.0;
    /// Shines whatever happens (a lantern, a flame).
    pub const FLAME: f32 = 6.0;
    /// Drawn only once the building has been left to itself for long.
    pub const WILD: f32 = 7.0;
}

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub pos: Vec<V3>,
    pub nrm: Vec<V3>,
    pub col: Vec<[f32; 4]>,
    pub uv: Vec<[f32; 2]>,
    pub bay: Vec<[f32; 2]>,
    pub what: Vec<[f32; 4]>,
    pub idx: Vec<i32>,
}

/// How a face looks.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub surface: f32,
    pub col: Rgb,
    pub opening: f32,
    pub mode: f32,
}

pub fn plain(surface: f32, col: Rgb) -> Look {
    Look { surface, col, opening: 0.0, mode: mode::NONE }
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn len(a: V3) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// Always the same number from 0 to 1 for something, and another for each `salt`.
pub fn dice(id: u32, salt: u32) -> f32 {
    let mut h = id.wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65535.0
}

pub fn pick<T: Copy>(all: &[T], id: u32, salt: u32) -> T {
    all[((dice(id, salt) * all.len() as f32) as usize).min(all.len() - 1)]
}

pub fn shade(c: Rgb, k: f32) -> Rgb {
    c.map(|v| (v * k).min(1.0))
}

pub fn hex(c: u32) -> Rgb {
    [16, 8, 0].map(|s| ((c >> s) & 255) as f32 / 255.0)
}

impl Mesh {
    pub fn is_empty(&self) -> bool {
        self.idx.is_empty()
    }

    /// Four corners, round the face in either direction. `uv` and `bay` go with each. It faces the
    /// side of `out`.
    pub fn face(&mut self, p: [V3; 4], uv: [[f32; 2]; 4], bay: [[f32; 2]; 4], out: V3, l: Look, id: f32) {
        let mut n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        if len(n) < 1e-9 {
            n = cross(sub(p[2], p[0]), sub(p[3], p[0]));
        }
        let k = len(n).max(1e-9);
        n = n.map(|v| v / k);
        let away = n[0] * out[0] + n[1] * out[1] + n[2] * out[2] >= 0.0;
        if !away {
            n = n.map(|v| -v);
        }
        let at = self.pos.len() as i32;
        for j in 0..4 {
            self.pos.push(p[j]);
            self.nrm.push(n);
            self.col.push([l.col[0], l.col[1], l.col[2], 1.0]);
            self.uv.push(uv[j]);
            self.bay.push(bay[j]);
            self.what.push([l.surface, l.opening, id, l.mode]);
        }
        // (Godot's front faces go round clockwise)
        self.idx.extend(if away { [0, 2, 1, 0, 3, 2] } else { [0, 1, 2, 0, 2, 3] }.map(|j| at + j));
    }

    /// A dark band on the ground along something that stands there, from `p` to `q` and out to the right of
    /// that way: `how` dark at it, and nothing `out` m away. Bands about a block meet at its corners.
    pub fn band(&mut self, f: &Frame, p: (f32, f32), q: (f32, f32), out: f32, h: f32, how: f32) {
        let l = (q.0 - p.0).hypot(q.1 - p.1).max(1e-3);
        let (u, v) = ((q.0 - p.0) / l, (q.1 - p.1) / l);
        let c = [p, q, (q.0 + (v + u) * out, q.1 + (v - u) * out), (p.0 + (v - u) * out, p.1 - (u + v) * out)];
        f.sheet(self, c, h, plain(surface::PLAIN, [0.0; 3]));
        let n = self.col.len();
        for (k, a) in [how, how, 0.0, 0.0].into_iter().enumerate() {
            self.col[n - 4 + k][3] = a;
        }
    }

    /// The same all round a block, and `under` dark beneath it.
    pub fn footed(&mut self, f: &Frame, at: (f32, f32), size: (f32, f32), out: f32, h: f32, how: f32) {
        let (a0, a1, b0, b1) = (at.0 - size.0 / 2.0, at.0 + size.0 / 2.0, at.1 - size.1 / 2.0, at.1 + size.1 / 2.0);
        let c = [(a0, b0), (a1, b0), (a1, b1), (a0, b1)];
        for k in 0..4 {
            self.band(f, c[k], c[(k + 1) % 4], out, h, how);
        }
    }

    /// A vehicle nobody in the county drives, standing for good at `f`: painted `paint`, its lights out.
    pub fn stand(&mut self, o: &Mesh, f: &Frame, paint: Rgb) {
        let k = self.pos.len() as i32;
        let (s, c) = f.angle.sin_cos();
        let turned = |p: &V3| [p[0] * c + p[2] * s, p[1], p[2] * c - p[0] * s];
        self.pos.extend(o.pos.iter().map(turned).map(|p| [p[0] + f.x, p[1], p[2] - f.y]));
        self.nrm.extend(o.nrm.iter().map(turned));
        self.col.extend(o.col.iter().zip(&o.what).map(|(c, w)| match w[3] {
            mode::PAINT => [c[0] * paint[0], c[1] * paint[1], c[2] * paint[2], 1.0],
            mode::GLOW | mode::FLAME => [c[0] * 0.6, c[1] * 0.6, c[2] * 0.6, 1.0],
            _ => *c,
        }));
        self.uv.extend_from_slice(&o.uv);
        self.bay.extend_from_slice(&o.bay);
        self.what.extend(o.what.iter().map(|w| [w[0], 0.0, -1.0, mode::NONE]));
        self.idx.extend(o.idx.iter().map(|i| i + k));
    }

    /// As many again, with everything moved.
    pub fn add(&mut self, o: &Mesh, at: V3) {
        let k = self.pos.len() as i32;
        self.pos.extend(o.pos.iter().map(|p| [p[0] + at[0], p[1] + at[1], p[2] + at[2]]));
        self.nrm.extend_from_slice(&o.nrm);
        self.col.extend_from_slice(&o.col);
        self.uv.extend_from_slice(&o.uv);
        self.bay.extend_from_slice(&o.bay);
        self.what.extend_from_slice(&o.what);
        self.idx.extend(o.idx.iter().map(|i| i + k));
    }
}

/// A place and a heading to build at: `a` along the front, `b` away from it, `h` up.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    /// m, from the mesh's origin: east and north.
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    /// The building, for the shader; -1 for none.
    pub id: f32,
}

const UP: V3 = [0.0, 1.0, 0.0];
const WHOLE: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

impl Frame {
    pub fn at(&self, a: f32, b: f32, h: f32) -> V3 {
        let (s, c) = self.angle.sin_cos();
        [self.x + a * c - b * s, h, -(self.y + a * s + b * c)]
    }

    /// The same, turned and moved within itself.
    pub fn within(&self, a: f32, b: f32, turn: f32) -> Frame {
        let p = self.at(a, b, 0.0);
        Frame { x: p[0], y: -p[2], angle: self.angle + turn, id: self.id }
    }

    fn dir(&self, a: f32, b: f32) -> V3 {
        let (s, c) = self.angle.sin_cos();
        [a * c - b * s, 0.0, -(a * s + b * c)]
    }

    /// An upright wall from (a0, b0) to (a1, b1), `h0` to `h1`, facing the right of that way, with
    /// so many bays across and storeys up.
    #[allow(clippy::too_many_arguments)]
    pub fn wall(&self, m: &mut Mesh, p: (f32, f32), q: (f32, f32), h0: f32, h1: f32, bays: (f32, f32), l: Look) {
        let w = (q.0 - p.0).hypot(q.1 - p.1);
        let c = [self.at(p.0, p.1, h0), self.at(q.0, q.1, h0), self.at(q.0, q.1, h1), self.at(p.0, p.1, h1)];
        let uv = [[0.0, -h0], [w, -h0], [w, -h1], [0.0, -h1]];
        let bay = [[0.0, 0.0], [bays.0, 0.0], [bays.0, bays.1], [0.0, bays.1]];
        m.face(c, uv, bay, self.dir(q.1 - p.1, p.0 - q.0), l, self.id);
    }

    /// Flat, `h` up, from (a0, b0) to (a1, b1).
    pub fn flat(&self, m: &mut Mesh, p: (f32, f32), q: (f32, f32), h: f32, l: Look) {
        let c = [(p.0, p.1), (q.0, p.1), (q.0, q.1), (p.0, q.1)];
        m.face(c.map(|c| self.at(c.0, c.1, h)), c.map(|c| [c.0, c.1]), WHOLE, UP, l, self.id);
    }

    /// Flat, `h` up, between any four corners.
    pub fn sheet(&self, m: &mut Mesh, c: [(f32, f32); 4], h: f32, l: Look) {
        m.face(c.map(|c| self.at(c.0, c.1, h)), c.map(|c| [c.0, c.1]), WHOLE, UP, l, self.id);
    }

    /// Any four corners (a, b, h), facing up or towards `out`.
    pub fn slab(&self, m: &mut Mesh, c: [V3; 4], out: Option<(f32, f32)>, l: Look) {
        let p = c.map(|c| self.at(c[0], c[1], c[2]));
        let (w, h) = (len(sub(p[1], p[0])).max(len(sub(p[2], p[3]))), len(sub(p[2], p[1])).max(len(sub(p[3], p[0]))));
        let uv = [[0.0, h], [w, h], [w, 0.0], [0.0, 0.0]];
        let out = out.map_or(UP, |o| self.dir(o.0, o.1));
        m.face(p, uv, WHOLE, out, l, self.id);
    }

    /// A gable's triangle from (a0, b0) to (a1, b1), its point `h1` up over the middle.
    pub fn gable(&self, m: &mut Mesh, p: (f32, f32), q: (f32, f32), h0: f32, h1: f32, l: Look) {
        let w = (q.0 - p.0).hypot(q.1 - p.1);
        let mid = ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
        let c = [self.at(p.0, p.1, h0), self.at(q.0, q.1, h0), self.at(mid.0, mid.1, h1), self.at(mid.0, mid.1, h1)];
        let uv = [[0.0, -h0], [w, -h0], [w / 2.0, -h1], [w / 2.0, -h1]];
        m.face(c, uv, [[0.0; 2]; 4], self.dir(q.1 - p.1, p.0 - q.0), l, self.id);
    }

    /// A box standing on `h0`: its middle, how wide, deep and high. No bottom.
    #[allow(clippy::too_many_arguments)]
    pub fn block(&self, m: &mut Mesh, at: (f32, f32), size: (f32, f32), h0: f32, h1: f32, l: Look) {
        let (a0, a1, b0, b1) = (at.0 - size.0 / 2.0, at.0 + size.0 / 2.0, at.1 - size.1 / 2.0, at.1 + size.1 / 2.0);
        let side = Look { opening: 0.0, ..l };
        let one = (1.0, 1.0);
        self.wall(m, (a0, b0), (a1, b0), h0, h1, one, side);
        self.wall(m, (a1, b0), (a1, b1), h0, h1, one, side);
        self.wall(m, (a1, b1), (a0, b1), h0, h1, one, side);
        self.wall(m, (a0, b1), (a0, b0), h0, h1, one, side);
        self.flat(m, (a0, b0), (a1, b1), h1, Look { col: shade(l.col, 1.06), ..side });
    }
}
