//! The refined treatment of the close-range experiment: what makes a yard somebody's. Shrubs along the
//! front, a shade tree, hedges, a shed, a kitchen garden, and what people leave lying about. All of it was
//! there before the outbreak, and none of it is known to the engine.

use std::f32::consts::TAU;

use super::super::mesh::shade;
use super::*;

type P = (f32, f32);

const TRUNKS: [u32; 7] = [0, 1, 2, 20, 23, 22, 21];

/// Which of the refined plants (`art/plants_fine.py`) grows where the first sheet has `which`.
pub(super) fn kinds(which: u32, id: u32) -> u32 {
    match which {
        0..=2 => pick(&TRUNKS, id, 43),
        3 => pick(&[3, 30, 23, 3], id, 43),
        _ => which,
    }
}

impl Maker<'_> {
    /// Whether something of about `r` m has room at a place in the frame of building `k`.
    pub(super) fn vacant(&self, k: u32, f: &Frame, at: P, r: f32, taken: &[(P, f32)]) -> bool {
        let p = f.at(at.0, at.1, 0.0);
        let (x, y) = (p[0] + self.c.x, self.c.y - p[2]);
        self.land.house_at(x, y, r + 0.3).is_none()
            && taken.iter().all(|(q, s)| (q.0 - at.0).hypot(q.1 - at.1) > r + s)
            && !self.paved(x, y, (r + 0.4) * 2.0)
            && self
                .land
                .road(self.map, x, y, 24.0)
                .is_none_or(|o| o.2 > WIDTH[usize::from(self.map.roads[o.0 as usize].1.min(4))] / 2.0 + 2.8 + r)
            && self.nearest(x, y, k)
    }

    /// Whether no other building is nearer than this one: beyond the middle it is a neighbor's yard.
    fn nearest(&self, x: f32, y: f32, k: u32) -> bool {
        let off = |j: u32| {
            let l = &self.land.lots[j as usize];
            let (u, v) = l.inward(x, y);
            (u.abs() - l.w / 2.0).max(0.0).hypot((v.abs() - l.d / 2.0).max(0.0))
        };
        let own = off(k);
        self.land.stands_by(x, y, own + 1.0).into_iter().all(|j| j == k || off(j) >= own)
    }

    fn sprout(&mut self, f: &Frame, at: P, which: u32, high: f32, id: u32) {
        let p = f.at(at.0, at.1, 0.0);
        self.plant(p[0] + self.c.x, self.c.y - p[2], which, high, id);
    }

    /// Trees somebody planted: before the house, and behind it.
    pub(super) fn shade_trees(&mut self, k: u32, f: &Frame, a: f32, b: f32, town: bool, gap: f32) {
        let front = (gap - 3.5).clamp(4.0, 9.0);
        let tries: [(u32, P); 4] = [
            (820, (a * 0.55 + 3.0, -b - front)),
            (822, (-a * 0.55 - 3.0, -b - front)),
            (824, (a * 0.4, b + 8.5)),
            (826, (-a - 6.5, b + 4.0)),
        ];
        for (n, at) in tries {
            if dice(k, n) > if town { 0.42 } else { 0.55 } {
                continue;
            }
            let at = (at.0 + 3.0 * (dice(k, n + 1) - 0.5), at.1 + 2.0 * (dice(k, n + 20) - 0.5));
            if self.vacant(k, f, at, 2.4, &[]) {
                let id = k.wrapping_mul(977) ^ n;
                let small = dice(id, 44) < 0.35;
                let which = if small { pick(&[6, 30, 3, 21], id, 45) } else { pick(&TRUNKS, id, 45) };
                self.sprout(f, at, which, if small { 5.0 + 2.0 * dice(id, 46) } else { 8.5 + 4.5 * dice(id, 46) }, id);
            }
        }
    }

    pub(super) fn lived_in(&mut self, k: u32, f: &Frame, a: f32, b: f32, town: bool, gap: f32) {
        let mut taken: Vec<(P, f32)> = vec![];
        let id = |n: u32| k.wrapping_mul(1_009) ^ n;
        let door = build::front_door(self.map.houses[k as usize].kind, a * 2.0, k);
        // along the front, on both sides of the door
        if dice(k, 840) < 0.72 {
            let which = pick(&[8, 9, 10, 11, 25], k, 841);
            let mut x = -a + 0.9;
            let mut n = 0;
            while x < a - 0.6 {
                let at = (x, -b - 1.0 - 0.3 * dice(id(n), 842));
                if (x - door).abs() > 1.7 && dice(id(n), 843) < 0.8 && self.vacant(k, f, at, 0.2, &[]) {
                    let other = if dice(id(n), 844) < 0.2 { 11 } else { which };
                    self.sprout(f, at, other, 2.6 + 1.5 * dice(id(n), 845), id(n));
                }
                x += 1.25 + 0.7 * dice(id(n), 846);
                n += 1;
            }
        }
        if town && dice(k, 850) < 0.30 {
            // a hedge along one side, or along the sidewalk
            let s = if dice(k, 851) < 0.5 { 1.0 } else { -1.0 };
            let y = -b - (gap - 3.2).clamp(3.0, 9.0);
            let (p, q) = if dice(k, 852) < 0.45 {
                ((-a - 3.0, y), (a + 3.0, y))
            } else {
                ((s * (a + 4.8), y), (s * (a + 4.8), b + 3.0))
            };
            let l = (q.0 - p.0).hypot(q.1 - p.1);
            let steps = (l / 0.85) as u32;
            for j in 0..steps {
                let t = (j as f32 + 0.5) / steps as f32;
                let at = (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
                // (it keeps clear of the way to the door)
                if (at.0 - door).abs() > 1.6 && self.vacant(k, f, at, 0.3, &[]) {
                    self.sprout(f, at, 9, 4.0 + 0.5 * dice(id(j), 853), id(j + 60));
                }
            }
        }
        if dice(k, 860) < if town { 0.42 } else { 0.62 } {
            let s = if dice(k, 861) < 0.5 { 1.0 } else { -1.0 };
            let at = (s * (a * 0.7 + 1.5 * dice(k, 862)), b + 5.5 + 3.5 * dice(k, 863));
            if self.vacant(k, f, at, 2.1, &taken) {
                taken.push((at, 2.4));
                self.shed(k, f, at);
            }
        }
        if dice(k, 865) < if town { 0.24 } else { 0.48 } {
            let at = ((dice(k, 866) - 0.5) * a * 1.6, b + 5.0 + 2.5 * dice(k, 867));
            if self.vacant(k, f, at, 2.6, &taken) {
                taken.push((at, 2.8));
                self.garden(k, f, at);
            }
        }
        // what stands or lies about: by the wall, and out in the grass
        let by_wall: [P; 5] =
            [(a + 0.7, b * 0.5), (-a - 0.7, b * 0.2), (a * 0.5, b + 0.7), (-a * 0.35, b + 0.7), (a + 0.7, -b * 0.35)];
        for (n, at) in by_wall.into_iter().enumerate() {
            let n = n as u32;
            if dice(id(n), 870) < 0.46 && self.vacant(k, f, at, 0.25, &taken) {
                taken.push((at, 0.9));
                self.by_the_wall(id(n), f, at);
            }
        }
        for n in 0..5u32 {
            let own = id(n + 30);
            if dice(own, 880) > 0.40 {
                continue;
            }
            let back = dice(own, 881) < 0.7;
            let at = (
                (dice(own, 882) - 0.5) * (a * 2.0 + 5.0),
                if back { b + 2.0 + 7.0 * dice(own, 883) } else { -b - 2.6 - 3.5 * dice(own, 883) },
            );
            if self.vacant(k, f, at, 0.9, &taken) {
                taken.push((at, 1.2));
                self.in_the_grass(own, f, at, back);
            }
        }
    }

    /// A garden shed with its door towards the house.
    fn shed(&mut self, k: u32, f: &Frame, at: P) {
        let g = f.within(at.0, at.1, 0.22 * (dice(k, 890) - 0.5) + if dice(k, 891) < 0.5 { 0.0 } else { 1.571 });
        let (w, d) = (2.3 + 0.9 * dice(k, 892), 2.0 + 0.5 * dice(k, 893));
        let look = match dice(k, 894) {
            r if r < 0.45 => {
                plain(sf::BOARDS, pick(&[[0.52, 0.44, 0.36], [0.56, 0.36, 0.30], [0.62, 0.60, 0.54]], k, 895))
            }
            r if r < 0.75 => plain(sf::CORRUGATED, pick(&[[0.62, 0.64, 0.62], [0.46, 0.54, 0.50]], k, 895)),
            _ => plain(sf::SIDING, [0.74, 0.72, 0.66]),
        };
        let roof = plain(sf::SEAMED, pick(&[[0.50, 0.48, 0.45], [0.44, 0.34, 0.30], [0.40, 0.46, 0.46]], k, 896));
        let (hw, hd, h, up) = (w / 2.0, d / 2.0, 1.95, 0.6);
        let s = &mut self.c.solid;
        for (p, q) in [((-hw, -hd), (hw, -hd)), ((hw, -hd), (hw, hd)), ((hw, hd), (-hw, hd)), ((-hw, hd), (-hw, -hd))] {
            g.wall(s, p, q, 0.0, h, (1.0, 1.0), look);
        }
        for t in [-1.0, 1.0] {
            let e = hd + 0.2;
            let lo = h - up * 0.2 / hd;
            g.slab(
                s,
                [[-hw - 0.2, e * t, lo], [hw + 0.2, e * t, lo], [hw + 0.2, 0.0, h + up], [-hw - 0.2, 0.0, h + up]],
                None,
                roof,
            );
            let (p, q) = if t > 0.0 { ((hw, -hd), (hw, hd)) } else { ((-hw, hd), (-hw, -hd)) };
            g.gable(s, p, q, h, h + up, look);
        }
        g.wall(
            s,
            (-0.5, -hd - 0.03),
            (0.5, -hd - 0.03),
            0.05,
            1.75,
            (1.0, 1.0),
            plain(sf::BOARDS, shade(look.col, 0.66)),
        );
        self.c.dark.footed(&g, (0.0, 0.0), (w, d), 0.8, layer::LINE, 0.44);
    }

    /// Two or three beds with something in them.
    fn garden(&mut self, k: u32, f: &Frame, at: P) {
        let turn = 0.16 * (dice(k, 900) - 0.5);
        let n = 2 + u32::from(dice(k, 901) < 0.5);
        let boxed = dice(k, 902) < 0.5;
        let earth = plain(sf::DIRT, [0.42, 0.33, 0.25]);
        for j in 0..n {
            let y = (j as f32 - (n - 1) as f32 / 2.0) * 1.5;
            let g = f.within(at.0, at.1, turn).within(0.0, y, 0.0);
            let l = 3.9 - 0.4 * dice(k, 903 + j);
            if boxed {
                g.block(&mut self.c.solid, (0.0, 0.0), (l, 0.95), 0.0, 0.26, plain(sf::BOARDS, [0.50, 0.41, 0.32]));
                g.flat(&mut self.c.solid, (-l / 2.0 + 0.07, -0.41), (l / 2.0 - 0.07, 0.41), 0.27, earth);
                self.c.dark.footed(&g, (0.0, 0.0), (l, 0.95), 0.45, layer::LINE, 0.36);
            } else {
                g.flat(&mut self.c.ground, (-l / 2.0, -0.5), (l / 2.0, 0.5), layer::WALK, earth);
            }
            let which = pick(&[26, 27, 28, 26], k * 7 + j, 906);
            for i in 0..3u32 {
                // (a third of the picture's width each, close together)
                let p = g.at((i as f32 - 1.0) * l * 0.28, 0.0, 0.0);
                let id = k.wrapping_mul(31) ^ (j * 8 + i);
                let high = if which == 26 { 1.5 } else { 2.0 } + 0.3 * dice(id, 907);
                self.plant(p[0] + self.c.x, self.c.y - p[2], which, high, id);
            }
        }
    }

    fn by_the_wall(&mut self, id: u32, f: &Frame, at: P) {
        let g = f.within(at.0, at.1, 0.5 * (dice(id, 910) - 0.5));
        let s = &mut self.c.solid;
        let mut foot = (0.7, 0.7);
        match dice(id, 911) {
            r if r < 0.30 => {
                // bins, one with its lid askew
                for (j, x) in [-0.36, 0.40].into_iter().enumerate() {
                    let c = pick(&[[0.24, 0.30, 0.26], [0.30, 0.32, 0.36], [0.26, 0.34, 0.44]], id + j as u32, 912);
                    let g = g.within(x, 0.1 * dice(id, 913), 0.4 * (dice(id + j as u32, 914) - 0.5));
                    g.block(s, (0.0, 0.0), (0.56, 0.60), 0.0, 0.98, plain(sf::PLAIN, c));
                    g.block(s, (0.03, 0.0), (0.62, 0.66), 0.98, 1.05, plain(sf::PLAIN, shade(c, 0.82)));
                }
                foot = (1.4, 0.7);
            }
            r if r < 0.52 => {
                // firewood
                for (j, h) in [(0, 0.0), (1, 0.26), (2, 0.50)] {
                    let l = 1.7 - 0.24 * j as f32;
                    let c = shade([0.48, 0.36, 0.26], 0.85 + 0.3 * dice(id + j, 915));
                    g.block(s, (0.1 * dice(id + j, 916), 0.0), (l, 0.46), h, h + 0.27, plain(sf::CORRUGATED, c));
                }
                foot = (1.7, 0.5);
            }
            r if r < 0.70 => {
                // tubs with something in them
                for (j, x) in [-0.35f32, 0.3].into_iter().enumerate() {
                    g.block(s, (x, 0.0), (0.42, 0.42), 0.0, 0.36, plain(sf::PLAIN, [0.58, 0.36, 0.26]));
                    let p = g.at(x, 0.0, 0.0);
                    let own = id + j as u32;
                    let (tone, turn) = (0.9 + 0.2 * dice(own, 41), f32::from(u8::from(dice(own, 42) < 0.5)));
                    self.c.plants.extend([p[0], 0.33, p[2], 1.9, 25.0, tone, turn, 0.0]);
                }
                foot = (1.1, 0.42);
            }
            r if r < 0.84 => {
                // a wheelbarrow leant on the wall, and a ladder's length of boards
                let red = plain(sf::PLAIN, [0.46, 0.28, 0.22]);
                g.slab(s, [[-0.35, -0.3, 0.1], [0.35, -0.3, 0.1], [0.30, 0.25, 0.95], [-0.30, 0.25, 0.95]], None, red);
                g.block(s, (0.95, 0.1), (0.9, 0.16), 0.0, 0.14, plain(sf::BOARDS, [0.60, 0.50, 0.38]));
                foot = (0.9, 0.6);
            }
            _ => {
                // a barrel under the gutter
                g.block(s, (0.0, 0.0), (0.62, 0.62), 0.0, 0.92, plain(sf::BOARDS, [0.36, 0.40, 0.42]));
                g.block(s, (0.0, 0.0), (0.54, 0.54), 0.92, 0.93, plain(sf::PLAIN, [0.14, 0.18, 0.20]));
            }
        }
        self.c.dark.footed(&g, (0.0, 0.0), foot, 0.5, layer::LINE, 0.40);
    }

    fn in_the_grass(&mut self, id: u32, f: &Frame, at: P, back: bool) {
        let g = f.within(at.0, at.1, TAU * dice(id, 920));
        let s = &mut self.c.solid;
        let foot = match dice(id, 921) {
            r if r < 0.28 => {
                // two chairs that look at each other, more or less
                let c = pick(&[[0.72, 0.70, 0.64], [0.44, 0.52, 0.46], [0.58, 0.40, 0.32]], id, 922);
                for (x, turn) in [(-0.75, 1.3), (0.75, -1.7 + dice(id, 923))] {
                    let g = g.within(x, 0.2 * dice(id, 924), turn);
                    g.block(s, (0.0, 0.0), (0.56, 0.5), 0.22, 0.38, plain(sf::BOARDS, c));
                    g.slab(
                        s,
                        [[-0.28, 0.24, 0.3], [0.28, 0.24, 0.3], [0.28, 0.42, 0.95], [-0.28, 0.42, 0.95]],
                        None,
                        plain(sf::BOARDS, c),
                    );
                    g.slab(
                        s,
                        [[-0.28, 0.24, 0.3], [0.28, 0.24, 0.3], [0.28, 0.42, 0.95], [-0.28, 0.42, 0.95]],
                        Some((0.0, 1.0)),
                        plain(sf::BOARDS, shade(c, 0.8)),
                    );
                }
                (1.9, 0.6)
            }
            r if r < 0.46 && back => {
                // a tractor tire with sand, or only a tire
                let dark = plain(sf::PLAIN, [0.17, 0.17, 0.18]);
                for (x, y, w, d) in
                    [(0.0, -0.55, 0.9, 0.28), (0.0, 0.55, 0.9, 0.28), (-0.55, 0.0, 0.28, 0.9), (0.55, 0.0, 0.28, 0.9)]
                {
                    g.block(s, (x, y), (w, d), 0.0, 0.26, dark);
                }
                g.flat(s, (-0.45, -0.45), (0.45, 0.45), 0.12, plain(sf::DIRT, [0.74, 0.64, 0.46]));
                (1.3, 1.3)
            }
            r if r < 0.62 && back => {
                // a fire pit with logs about it
                for j in 0..7 {
                    let t = j as f32 * 0.9;
                    let c = shade([0.52, 0.50, 0.47], 0.75 + 0.4 * dice(id + j, 925));
                    g.within(t.cos() * 0.55, t.sin() * 0.55, t).block(
                        s,
                        (0.0, 0.0),
                        (0.24, 0.32),
                        0.0,
                        0.2,
                        plain(sf::STONE, c),
                    );
                }
                g.flat(s, (-0.42, -0.42), (0.42, 0.42), 0.05, plain(sf::CHAR, [0.5; 3]));
                for t in [0.4f32, 2.6] {
                    let c = plain(sf::BOARDS, [0.42, 0.33, 0.26]);
                    g.within(t.cos() * 1.5, t.sin() * 1.5, t + 1.57).block(s, (0.0, 0.0), (1.2, 0.3), 0.0, 0.3, c);
                }
                (1.0, 1.0)
            }
            r if r < 0.82 => {
                // a ball, a bucket, something of plastic
                for j in 0..3 {
                    let c = pick(
                        &[[0.66, 0.30, 0.24], [0.30, 0.44, 0.60], [0.74, 0.62, 0.30], [0.42, 0.54, 0.38]],
                        id + j,
                        926,
                    );
                    let (x, y) = (1.6 * (dice(id + j, 927) - 0.5), 1.4 * (dice(id + j, 928) - 0.5));
                    let z = 0.16 + 0.16 * dice(id + j, 929);
                    g.within(x, y, x * 3.0).block(s, (0.0, 0.0), (z, z * 1.2), 0.0, z, plain(sf::PLAIN, c));
                }
                return;
            }
            _ => {
                // flowers with stones about them
                let g = g.within(0.0, 0.0, 0.0);
                for j in 0..8 {
                    let t = j as f32 * 0.785;
                    let c = shade([0.60, 0.57, 0.52], 0.8 + 0.3 * dice(id + j, 930));
                    g.within(t.cos() * 0.8, t.sin() * 0.55, t).block(
                        s,
                        (0.0, 0.0),
                        (0.2, 0.26),
                        0.0,
                        0.13,
                        plain(sf::STONE, c),
                    );
                }
                g.flat(
                    &mut self.c.ground,
                    (-0.75, -0.5),
                    (0.75, 0.5),
                    layer::YARD,
                    plain(sf::DIRT, [0.44, 0.35, 0.27]),
                );
                for j in 0..3u32 {
                    let p = g.at(0.42 * (j as f32 - 1.0), 0.2 * (dice(id + j, 931) - 0.5), 0.0);
                    self.plant(p[0] + self.c.x, self.c.y - p[2], pick(&[14, 31, 10, 25], id + j, 932), 1.7, id + j);
                }
                return;
            }
        };
        self.c.dark.footed(&g, (0.0, 0.0), foot, 0.45, layer::LINE, 0.34);
    }
}
