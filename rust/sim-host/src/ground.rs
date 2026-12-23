//! The parts of the map that stand still, cut into squares: a buffer of instances for each, made
//! once and kept by the graphics card.

use std::collections::BTreeMap;

use crate::map::{class, Map};

/// Transform (8, as Godot's 2D MultiMesh has it) and four numbers for the shader.
pub const STRIDE: usize = 12;
/// How large a square is, m: of the big roads, of the others, of buildings.
const BIG: f32 = 16_000.0;
const SMALL: f32 = 4_000.0;
const HOUSES: f32 = 2_000.0;

/// How wide a road of each kind is drawn, m.
const WIDTH: [f32; 5] = [22.0, 13.0, 8.0, 7.5, 4.0];

pub struct Tile {
    pub buffer: Vec<f32>,
    /// How far what is drawn may reach from its middle, m.
    reach: f32,
}

impl Tile {
    pub fn count(&self) -> usize {
        self.buffer.len() / STRIDE
    }

    /// All of it, as on the screen (south is down): left, top, right, bottom.
    pub fn bounds(&self) -> [f32; 4] {
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for i in self.buffer.chunks(STRIDE) {
            let (x, y, r) = (i[3], i[7], self.reach);
            b = [b[0].min(x - r), b[1].min(y - r), b[2].max(x + r), b[3].max(y + r)];
        }
        b
    }
}

fn cut(all: impl Iterator<Item = ((f32, f32), [f32; STRIDE])>, size: f32, reach: f32) -> Vec<Tile> {
    let mut by: BTreeMap<(i32, i32), Vec<f32>> = BTreeMap::new();
    for ((x, y), one) in all {
        by.entry(((x / size) as i32, (y / size) as i32)).or_default().extend_from_slice(&one);
    }
    by.into_values().map(|buffer| Tile { buffer, reach }).collect()
}

/// The roads of some kinds, each stretch a square to be drawn as long and as wide as it is. For
/// the shader: half the length, half the width (m), the kind.
pub fn roads(map: &Map, big: bool) -> Vec<Tile> {
    let some = map.roads.iter().filter(|r| (r.1 <= 1) == big);
    let one = |&([x1, y1, x2, y2], kind): &([f32; 4], u8)| {
        let (dx, dy) = (x2 - x1, y1 - y2); // (south is down on a screen)
        let l = dx.hypot(dy).max(0.1);
        let (c, s) = (dx / l, dy / l);
        let (at, w) = (((x1 + x2) / 2.0, (y1 + y2) / 2.0), WIDTH[usize::from(kind.min(4))]);
        (at, [c, -s, 0.0, at.0, s, c, 0.0, -at.1, l / 2.0, w / 2.0, kind.into(), 0.0])
    };
    // (a road is drawn wider than it is from far away)
    let reach = map.roads.iter().map(|r| (r.0[2] - r.0[0]).hypot(r.0[3] - r.0[1]) / 2.0).fold(0.0, f32::max) + 200.0;
    cut(some.map(one), if big { BIG } else { SMALL }, reach)
}

/// The buildings. For the shader: which one, its width and depth (m), what it is ([`class`]).
pub fn houses(map: &Map) -> Vec<Tile> {
    let one = |(k, h): (usize, &crate::map::House)| {
        let (s, c) = (-h.angle).sin_cos();
        ((h.x, h.y), [c, -s, 0.0, h.x, s, c, 0.0, -h.y, k as f32, h.w, h.d, f32::from(class(h.kind) as u8)])
    };
    cut(map.houses.iter().enumerate().map(one), HOUSES, 150.0)
}
