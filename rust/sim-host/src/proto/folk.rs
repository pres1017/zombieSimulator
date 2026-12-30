//! How each person looks, by who they are: the same in every frame, on every phone, and after they
//! have died and got up again.

use sim_core::state::generated::Sim;

use super::mesh::{dice, hex, pick, Rgb};

/// Colors by number: a person carries four of these.
pub const PALETTE: [u32; 56] = [
    // 0: skin
    0xf0c8a0, 0xe4b48c, 0xd49c74, 0xb87e58, 0x92603f, 0x6e462e, 0x4e3224, 0xf4d4b4, // 8: hair
    0x2a2120, 0x4a3226, 0x6e4a30, 0x9a6e3e, 0xc8a05c, 0x8a4426, 0x9c9a96, 0xd8d6d0,
    // 16: what is worn above
    0xa84436, 0x5a7490, 0x7a8a5c, 0xd0b888, 0xc89a3c, 0x7c5a78, 0xd8d4c8, 0x4a4e58, 0x9c6e4c, 0x4c7a74, 0xb8705c,
    0x8898a4, 0x6a4038, 0xc8c0a0, 0x3e5a48, 0xb48a90, // 32: below
    0x44587a, 0x34405a, 0x5a5248, 0x8a7a5e, 0x2e2e34, 0x6e6e70, 0x4e5a48, 0x7a5a44,
    // 40: at work: scrubs, a white coat, khaki, navy, turnout gear, an apron, hi-vis, overalls
    0x3e8e8a, 0xe8e8e4, 0xa8946a, 0x2c3a56, 0xb09858, 0xe4e0d4, 0xd8a030, 0x50688c, // 48: spare
    0x808080, 0x808080, 0x808080, 0x808080, 0x808080, 0x808080, 0x808080, 0x808080,
];

pub fn palette() -> Vec<Rgb> {
    PALETTE.iter().map(|&c| hex(c)).collect()
}

/// Which body, and which colors ([`PALETTE`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Folk {
    /// 0 a man, 1 a woman, 2 a child.
    pub body: u8,
    pub skin: u8,
    pub hair: u8,
    pub top: u8,
    pub bottom: u8,
    /// To a grown-up's size.
    pub size: f32,
    /// Which figure of `godot/proto/art/people_pack.py` they are from close by (Phase 5).
    pub model: u8,
}

impl Folk {
    /// `family`: the household they were in when it began (whoever takes a child in later does not
    /// change what they look like).
    pub fn of(s: &Sim, p: usize, family: i32) -> Folk {
        let h = &s.H;
        let (age, id) = (h.age.data[p], p as u32);
        Folk::from(id, age, h.male.data[p], h.job.data[p], family as u32)
    }

    pub fn from(id: u32, age: i16, male: bool, job: i8, family: u32) -> Folk {
        // a family has much the same skin and hair
        let skin = match dice(family, 71) {
            r if r < 0.44 => pick(&[0u8, 1, 7], id, 72),
            r if r < 0.74 => pick(&[2, 3, 2], id, 72),
            _ => pick(&[4, 5, 6], id, 72),
        };
        let hair = match () {
            _ if age > 68 => 15,
            _ if age > 54 => 14,
            _ if (2..7).contains(&skin) => pick(&[8, 8, 9], id, 73),
            _ => pick(&[8, 9, 10, 11, 12, 13, 10], family * 3 + id % 2, 73),
        };
        let usual = (16 + (dice(id, 74) * 16.0) as u8).min(31);
        let legs = pick(&[32u8, 32, 33, 34, 35, 36, 37, 38, 39], id, 75);
        let (top, bottom) = match job {
            3 | 19 => (40, 40),
            4 | 14 => (41, 33),
            5 => (42, 43),
            7 => (usual, 47),
            10 | 11 => (47, 47),
            15 => (46, 34),
            17 => (45, 36),
            18 => (44, 44),
            _ => (usual, legs),
        };
        let size = match age {
            0..=2 => 0.62,
            3..=5 => 0.78,
            6..=9 => 0.98,
            10..=12 => 1.18,
            13..=15 => 0.92,
            _ => 0.95 + 0.10 * dice(id, 76),
        };
        // (a jacket is rather an older man's, a skirt a grown woman's)
        let own = dice(id, 79);
        let model = match (age, male) {
            (..13, true) => 6,
            (..13, false) => 7,
            (45.., _) => [1, 4][usize::from(!male)] + if own < 0.6 { 0 } else { 1 - 2 * ((own * 50.0) as u8 % 2) },
            (_, _) => {
                3 * u8::from(!male)
                    + if own < 0.42 {
                        0
                    } else if own < 0.62 {
                        1
                    } else {
                        2
                    }
            }
        };
        Folk { body: if age < 13 { 2 } else { u8::from(!male) }, skin, hair, top, bottom, size, model }
    }

    /// Someone the county does not know: one of the undead that walked in from outside.
    pub fn stranger(id: u32) -> Folk {
        Folk::from(id ^ 0x5555, 18 + (dice(id, 77) * 60.0) as i16, dice(id, 78) < 0.5, 0, id)
    }
}
