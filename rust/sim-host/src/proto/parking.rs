//! The ground a building uses to the front: what of it is paved, the drive and the walk, and where
//! each vehicle may stand. Worked out from the roads and buildings around, with the same answer for
//! whoever paints it, parks on it or plants beside it.

use super::chunk::WIDTH;
use super::land::{deep, trades, Land, Lot};
use super::mesh::dice;
use crate::map::{class, Class, Map};

type P = (f32, f32);

/// A marked place, m: across, and from its front to its back.
pub const ACROSS: f32 = 2.9;
pub const LONG: f32 = 5.7;
/// Between the front wall and the first row, for whoever walks there.
const PAVEMENT: f32 = 2.3;
/// To turn in and out of a place.
const AISLE: f32 = 5.9;
/// As far from the wall as paving goes.
const MOST: f32 = 26.0;
const STEP: f32 = 0.25;
/// Two rows of places with an aisle between them, and one with it before it.
const TWO_ROWS: f32 = LONG * 2.0 + AISLE;
const ONE_ROW: f32 = LONG + AISLE;
/// From a building's walls as far as a place to park may lie, m.
const ABOUT: f32 = 58.0;
/// The squares by which room for one is found, m.
const PATCH: f32 = 2.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paving {
    Lot,
    /// Where the lot or drive goes over the sidewalk to the road.
    Mouth,
    Yard,
    Drive,
    Walk,
    /// A place to park beside or behind a building, for those the front has no room for.
    Field,
}

/// How far from its lower edge the middle of the aisle lies in a place to park so deep.
pub fn aisle_at(deep: f32) -> f32 {
    if deep > TWO_ROWS - 1.0 {
        deep / 2.0
    } else {
        AISLE / 2.0
    }
}

/// A strip away from the front, in the building's frame: from `x0` to `x1`, and from `y0` out to
/// `end0` on the one side and `end1` on the other (which are less: the front looks to -y).
#[derive(Debug, Clone, Copy)]
pub struct Strip {
    pub paving: Paving,
    pub x: P,
    pub y0: f32,
    pub end: P,
}

/// A place for one vehicle, in the building's frame, nose or tail to the front.
#[derive(Debug, Clone, Copy)]
pub struct Stall {
    pub at: P,
    /// With lines on both sides.
    pub marked: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Grounds {
    pub strips: Vec<Strip>,
    pub stalls: Vec<Stall>,
    /// Vehicles that belong to the place and that nobody in the county drives: which, where, how turned.
    pub standing: Vec<(usize, P, f32)>,
}

impl Grounds {
    /// Whether a place in the building's frame is on any of it, or nearer to it than `slack` m.
    pub fn holds(&self, (u, v): P, slack: f32) -> bool {
        self.strips.iter().any(|s| {
            let t = ((u - s.x.0) / (s.x.1 - s.x.0)).clamp(0.0, 1.0);
            let end = s.end.0 + (s.end.1 - s.end.0) * t;
            u > s.x.0 - slack && u < s.x.1 + slack && v < s.y0 + slack && v > end - slack
        }) || self.standing.iter().any(|s| (s.1 .0 - u).hypot(s.1 .1 - v) < 4.0 + slack)
    }

    /// Whether a vehicle in one of the places would stand over it.
    pub fn stall_at(&self, (u, v): P, slack: f32) -> bool {
        let over = |s: &Stall| (s.at.0 - u).abs() < 1.15 + slack && (s.at.1 - v).abs() < LONG / 2.0 + slack;
        self.stalls.iter().any(over) || self.standing.iter().any(|s| (s.1 .0 - u).hypot(s.1 .1 - v) < 3.2 + slack)
    }
}

/// What is around one building.
struct Around<'a> {
    land: &'a Land,
    map: &'a Map,
    lot: Lot,
    roads: Vec<u32>,
    lots: Vec<Lot>,
    /// From the pavement of a road to where the lots begin.
    verge: f32,
}

fn off(l: &Lot, (x, y): P) -> f32 {
    let (u, v) = l.inward(x, y);
    (u.abs() - l.w / 2.0).max(0.0).hypot((v.abs() - l.d / 2.0).max(0.0))
}

impl Around<'_> {
    /// How far it is to the nearest road's pavement; less than 0 on it.
    fn road(&self, p: P) -> f32 {
        let p = self.lot.outward(p);
        let far = |&k: &u32| {
            let (r, kind) = &self.map.roads[k as usize];
            let (dx, dy) = (r[2] - r[0], r[3] - r[1]);
            let t = (((p.0 - r[0]) * dx + (p.1 - r[1]) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
            (r[0] + dx * t - p.0).hypot(r[1] + dy * t - p.1) - WIDTH[usize::from((*kind).min(4))] / 2.0
        };
        self.roads.iter().map(far).fold(f32::MAX, f32::min)
    }

    /// How much nearer a place is to this building than to any other, m, or how far it is from being
    /// too near to that one's wall if that is less. More than 0: it belongs to this one.
    /// Up to `slack` m nearer to another will do.
    fn own(&self, p: P, slack: f32) -> f32 {
        let q = self.lot.outward(p);
        let mine = off(&self.lot, q) - slack;
        self.lots.iter().map(|l| off(l, q)).map(|o| (o - mine).min(o - 1.1)).fold(f32::MAX, f32::min)
    }

    /// How far out from `y` one can go at `x`, at most `most` m, staying on own ground, off the roads.
    fn out(&self, x: f32, y: f32, most: f32) -> f32 {
        let mut far = 0.0;
        while far < most {
            let p = (x, y - far - STEP);
            let (road, own) = (self.road(p) - self.verge, self.own(p, 0.0));
            if road <= 0.0 || own <= 0.0 {
                break;
            }
            // (nothing can come nearer faster than one goes: so far there is room for certain)
            far += STEP.max(road.min(own / 2.0));
        }
        far.min(most)
    }

    /// Straight out from (x, y) to the pavement of a road, if there is nothing before it.
    fn to_road(&self, x: f32, y: f32, most: f32, slack: f32) -> Option<f32> {
        let mut far = 0.0;
        while far < most {
            let p = (x, y - far);
            let road = self.road(p);
            if road < 0.1 {
                return Some(y - far - 0.2);
            }
            let own = self.own(p, slack);
            if own <= 0.0 {
                return None;
            }
            far += STEP.max(road.min(own / 2.0));
        }
        None
    }

    /// Whether something `size` across and long can stand there: off the roads, clear of every wall.
    fn room(&self, at: P, turn: f32, size: P) -> bool {
        let (x, y) = self.lot.outward(at);
        let it = Lot { x, y, w: size.0, d: size.1, angle: self.lot.angle + turn, ..self.lot };
        deep(&it, &self.lot).is_none()
            && self.lots.iter().all(|l| deep(&it, l).is_none())
            && self.roads.iter().all(|&k| self.land.on_road(self.map, &it, k).is_none())
    }
}

impl Land {
    pub fn grounds(&self, map: &Map, k: u32) -> Grounds {
        self.lanes.wide.get(&k).map_or_else(|| self.laid_out(map, k, None), |g| Grounds::clone(g))
    }

    /// The buildings whose grounds may reach a place within `r` m.
    pub fn grounds_by(&self, x: f32, y: f32, r: f32) -> Vec<u32> {
        let mut all = self.stands_by(x, y, r);
        let wide = self.lanes.wide_by((x, y), r);
        if !wide.is_empty() {
            all.extend(wide);
            all.sort_unstable();
            all.dedup();
        }
        all
    }

    /// What is before a building; and with how many live in it, also where else their cars stand.
    pub(super) fn laid_out(&self, map: &Map, k: u32, lives: Option<u32>) -> Grounds {
        let (kind, lot) = (map.houses[k as usize].kind, self.lots[k as usize]);
        let mut g = Grounds::default();
        let home = matches!(class(kind), Class::Home | Class::Farm) && kind != 23;
        let work = class(kind) == Class::Work;
        if !home && !trades(kind) && !work || matches!(kind, 22 | 24) {
            return g;
        }
        let near = lot.w.max(lot.d) / 2.0;
        let r = near + if home { 75.0 } else { MOST + 12.0 };
        let town = self.town(lot.x, lot.y);
        let about = |r: f32| Around {
            land: self,
            map,
            lot,
            roads: self.roads_by(lot.x, lot.y, r),
            lots: self
                .stands_by(lot.x, lot.y, r)
                .into_iter()
                .filter(|&j| j != k)
                .map(|j| self.lots[j as usize])
                .collect(),
            verge: if town { 2.4 } else { 1.4 },
        };
        let around = about(r);
        if home {
            home_grounds(&around, k, town, &mut g);
        } else {
            lot_grounds(&around, k, kind, &mut g);
        }
        let Some(lives) = lives else { return g };
        // about how many cars come here: those of who lives here, or by how large it is
        let come = match kind {
            1 | 20 => lives as f32 * 0.6,
            0 | 2 | 3 | 5 => 0.0,
            _ if lot.w * lot.d > 280.0 => (lot.w * lot.d / 22.0).min(180.0),
            _ => 0.0,
        };
        let more = come.ceil() as usize;
        if more > g.stalls.len() + 4 {
            fields(&about(near * 1.5 + ABOUT + 20.0), more - g.stalls.len(), &mut g);
        }
        g
    }
}

/// Room to park beside and behind a building, on its own ground: as few and as large as there is
/// room for, the nearest first, until `more` have a place.
fn fields(o: &Around, mut more: usize, g: &mut Grounds) {
    let (a, b) = (o.lot.w / 2.0 + ABOUT, o.lot.d / 2.0 + ABOUT);
    let (nx, ny) = ((a * 2.0 / PATCH) as usize, (b * 2.0 / PATCH) as usize);
    let at = |i: usize, j: usize| (-a + (i as f32 + 0.5) * PATCH, -b + (j as f32 + 0.5) * PATCH);
    let gap = |(u, v): P| (u.abs() - o.lot.w / 2.0).max(0.0).hypot((v.abs() - o.lot.d / 2.0).max(0.0));
    let mut taken: Vec<bool> = (0..nx * ny)
        .map(|k| {
            let p = at(k % nx, k / nx);
            gap(p) < 1.8
                || g.stall_at(p, 1.5)
                || o.road(p) < o.verge + PATCH / 2.0
                || o.own(p, 0.0) < PATCH / 2.0
                || o.land.wet(o.map, o.lot.outward(p))
        })
        .collect();
    for _ in 0..5 {
        // how many are taken to the southwest of each
        let mut sum = vec![0u32; (nx + 1) * (ny + 1)];
        for j in 0..ny {
            let mut row = 0;
            for i in 0..nx {
                row += u32::from(taken[j * nx + i]);
                sum[(j + 1) * (nx + 1) + i + 1] = sum[j * (nx + 1) + i + 1] + row;
            }
        }
        let free = |i: usize, j: usize, w: usize, h: usize| {
            let s = |i: usize, j: usize| sum[j * (nx + 1) + i];
            s(i + w, j + h) + s(i, j) == s(i + w, j) + s(i, j + h)
        };
        let mut found = None;
        let most = more.div_ceil(2).clamp(4, 22);
        let sizes = [most, most * 3 / 4, most / 2, most / 3, 5, 4].into_iter().filter(|n| *n >= 4);
        for (n, deep) in sizes.flat_map(|n| [(n, TWO_ROWS), (n, ONE_ROW)]) {
            let (w, h) = ((n as f32 * ACROSS / PATCH).ceil() as usize, (deep / PATCH).ceil() as usize);
            if w >= nx || h >= ny {
                continue;
            }
            let spots = (0..ny - h).flat_map(|j| (0..nx - w).map(move |i| (i, j))).filter(|&(i, j)| free(i, j, w, h));
            let far = |&(i, j): &(usize, usize)| {
                let (p, q) = (at(i, j), at(i + w - 1, j + h - 1));
                let mid = ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
                gap((mid.0.clamp(-o.lot.w / 2.0, o.lot.w / 2.0).clamp(p.0, q.0), 0.0f32.clamp(p.1, q.1)))
                    + 0.1 * mid.0.hypot(mid.1)
            };
            if let Some(s) = spots.min_by(|p, q| far(p).total_cmp(&far(q))) {
                found = Some((s, w, h, n, deep));
                break;
            }
        }
        let Some(((i, j), w, h, n, deep)) = found else { return };
        let (p, q) = (at(i, j), at(i + w - 1, j + h - 1));
        let (mx, my) = ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
        let (x0, y0) = (mx - n as f32 * ACROSS / 2.0, my + deep / 2.0);
        g.strips.push(Strip {
            paving: Paving::Field,
            x: (x0, x0 + n as f32 * ACROSS),
            y0,
            end: (y0 - deep, y0 - deep),
        });
        let rows = [y0 - LONG / 2.0, y0 - deep + LONG / 2.0];
        for y in rows.into_iter().take(if deep == TWO_ROWS { 2 } else { 1 }) {
            let row = (0..n).map(|k| Stall { at: (x0 + (k as f32 + 0.5) * ACROSS, y), marked: true });
            g.stalls.extend(row);
            more = more.saturating_sub(n);
        }
        if more < 4 {
            return;
        }
        // (a strip of green between two of them)
        for (b, a) in (j.saturating_sub(1)..(j + h + 1).min(ny))
            .flat_map(|b| (i.saturating_sub(1)..(i + w + 1).min(nx)).map(move |a| (b, a)))
        {
            taken[b * nx + a] = true;
        }
    }
}

/// A drive beside the house to the road, on the side with room for it, and a walk to the door.
fn home_grounds(o: &Around, k: u32, town: bool, g: &mut Grounds) {
    let (a, b) = (o.lot.w / 2.0, o.lot.d / 2.0);
    let first = if dice(k, 21) < 0.5 { -1.0 } else { 1.0 };
    let in_reach = o.lot.far < 75.0;
    for side in [first, -first] {
        let x = side * (a + 2.0);
        let (x0, x1, y0) = (x - 1.4, x + 1.4, b * 0.2);
        let to = |x: f32| o.to_road(x, y0, 75.0, 1.0).filter(|_| in_reach);
        let mut stalls = vec![];
        let (paving, end) = match (to(x0), to(x), to(x1)) {
            (Some(p), Some(_), Some(q)) => (Paving::Drive, (p, q)),
            // far from any road: a patch of bare ground by the house
            _ if o.lot.far > 30.0 => {
                let end = y0 - [x0, x, x1].map(|x| o.out(x, y0, b * 1.2 + 6.0)).into_iter().fold(f32::MAX, f32::min);
                (Paving::Yard, (end, end))
            }
            _ => continue,
        };
        for j in 0..3 {
            let y = y0 - LONG / 2.0 - 0.1 - j as f32 * (LONG + 0.2);
            if y - LONG / 2.0 < end.0.max(end.1) || !o.room((x, y), 0.0, (2.3, LONG)) {
                break;
            }
            stalls.push(Stall { at: (x, y), marked: false });
        }
        if stalls.is_empty() {
            continue;
        }
        g.strips.push(Strip { paving, x: (x0, x1), y0, end });
        // (room for another beside it, where there is any)
        let x = x + side * 2.7;
        if stalls.len() < 3
            && o.room((x, stalls[0].at.1), 0.0, (2.5, LONG))
            && o.own((x + side * 1.4, y0 - LONG), 0.0) > 0.0
        {
            stalls.push(Stall { at: (x, stalls[0].at.1), marked: false });
            let end = y0 - LONG - 0.2;
            g.strips.push(Strip { paving, x: (x - 1.35, x + 1.35), y0, end: (end, end) });
        }
        g.stalls = stalls;
        break;
    }
    if town && in_reach && o.lot.far < 32.0 {
        let x = (dice(k, 9) - 0.5) * o.lot.w * 0.4;
        if let (Some(p), Some(q)) = (o.to_road(x - 0.6, -b, 40.0, 1.0), o.to_road(x + 0.6, -b, 40.0, 1.0)) {
            g.strips.push(Strip { paving: Paving::Walk, x: (x - 0.6, x + 0.6), y0: -b, end: (p, q) });
        }
    }
}

/// Paving before a shop, church or school, or the yard before a works, as far as there is ground; rows
/// of places where whole ones fit, with room to get in and out.
fn lot_grounds(o: &Around, k: u32, kind: i8, g: &mut Grounds) {
    let (a, b) = (o.lot.w / 2.0, o.lot.d / 2.0);
    let work = !trades(kind);
    let wide = a + if matches!(kind, 4..=7 | 18) { 3.0 } else { 6.0 };
    let n = (wide * 2.0 / ACROSS).floor().max(1.0) as usize;
    let edge = |j: usize| (j as f32 - n as f32 / 2.0) * ACROSS;
    let far: Vec<f32> = (0..=2 * n).map(|j| o.out(edge(0) + j as f32 * ACROSS / 2.0, -b, MOST)).collect();
    // how far out each column goes, on its two sides
    let columns: Vec<P> = (0..n)
        .map(|j| {
            let (p, m, q) = (far[2 * j], far[2 * j + 1], far[2 * j + 2]);
            let even = (p - q).abs() < 3.5 && m >= p.min(q) - STEP;
            if even {
                (p, q)
            } else {
                (p.min(q).min(m), p.min(q).min(m))
            }
        })
        .collect();
    let paving = if work { Paving::Yard } else { Paving::Lot };
    for (j, c) in columns.iter().enumerate().filter(|(_, c)| c.0.min(c.1) > 1.0) {
        g.strips.push(Strip { paving, x: (edge(j), edge(j + 1)), y0: -b, end: (-b - c.0, -b - c.1) });
    }
    // the way in from the road
    let reach = |j: &usize| {
        let c = columns[*j];
        let y = -b - c.0.min(c.1) + 0.3;
        let (p, q) = (o.to_road(edge(*j), y, 12.0, 6.0)?, o.to_road(edge(j + 1), y, 12.0, 6.0)?);
        (c.0.min(c.1) > 5.0 && (p - q).abs() < 5.0).then_some((*j, y, p, q))
    };
    let mut middle: Vec<usize> = (0..n).collect();
    middle.sort_by_key(|&j| (2 * j).abs_diff(n + n / 2));
    let mouth = middle.iter().find_map(reach);
    if let Some((j, y0, p, q)) = mouth {
        g.strips.push(Strip { paving: Paving::Mouth, x: (edge(j), edge(j + 1)), y0, end: (p, q) });
        for i in [j + 1, j.wrapping_sub(1)].into_iter().filter(|&i| i < n).filter_map(|i| reach(&i)).take(1) {
            g.strips.push(Strip { paving: Paving::Mouth, x: (edge(i.0), edge(i.0 + 1)), y0: i.1, end: (i.2, i.3) });
        }
    }
    let roof = o.land.canopy(o.map, k).map(|p| (p, if kind == 17 { (11.0, 6.5) } else { (o.lot.w, 5.0) }));
    let under = |at: P, half: P| {
        roof.is_some_and(|(p, s)| (p.0 - at.0).abs() < s.0 / 2.0 + half.0 && (p.1 - at.1).abs() < s.1 / 2.0 + half.1)
    };
    // on paving from end to end, whatever way it is turned
    let paved = |at: P, half: P| {
        (0..n).filter(|&j| edge(j + 1) > at.0 - half.0 && edge(j) < at.0 + half.0).all(|j| {
            let c = columns[j];
            c.0.min(c.1) >= -b - at.1 + half.1
        }) && at.0.abs() + half.0 <= wide
    };
    let turned = std::f32::consts::FRAC_PI_2;
    let own: Vec<(usize, P, f32)> = match kind {
        8 => (0..2).map(|j| (5, (a * 0.3 - j as f32 * 8.0, -b - 12.0), 0.0)).collect(),
        16 => vec![(7, (0.0, -b - 7.0), turned)],
        10 => {
            let n = ((a / 7.0) as i32).clamp(1, 5);
            (0..n).map(|j| (6, (a * 0.5 + 3.0 + j as f32 * 4.2, b + 12.0), turned)).collect()
        }
        _ => vec![],
    };
    for (which, at, turn) in own {
        let (long, across) = if which == 5 { (6.6, 2.8) } else { (11.4, 3.0) };
        let half = if turn == 0.0 { (long / 2.0, across / 2.0) } else { (across / 2.0, long / 2.0) };
        let behind = at.1 > 0.0;
        if !under(at, half)
            && (behind || paved(at, half))
            && o.room(at, 0.0, (half.0 * 2.0, half.1 * 2.0))
            && (!behind
                || o.own((at.0 + half.0, at.1 + half.1), 0.0) > 0.0 && o.own((at.0 - half.0, at.1 + half.1), 0.0) > 0.0)
        {
            g.standing.push((which, at, turn));
        }
    }
    let gate = mouth.map(|m| (edge(m.0) - 1.0, edge(m.0 + 1) + 1.0));
    for (row, y) in [PAVEMENT + LONG / 2.0, PAVEMENT + LONG * 1.5 + AISLE].into_iter().enumerate() {
        for j in 0..n {
            let at = (edge(j) + ACROSS / 2.0, -b - y);
            let half = (ACROSS / 2.0 - 0.05, LONG / 2.0);
            // (the first row needs the aisle too, and the second leaves the way in open)
            let turns = if row == 0 { half.1 + 3.0 } else { half.1 };
            let blocks =
                |s: &(usize, P, f32)| (s.1 .0 - at.0).abs() < half.0 + 4.0 && (s.1 .1 - at.1).abs() < half.1 + 6.0;
            if paved(at, (half.0, turns))
                && !under(at, half)
                && !(row == 1 && gate.is_some_and(|g| at.0 > g.0 && at.0 < g.1))
                && !g.standing.iter().any(blocks)
                && o.room(at, 0.0, (half.0 * 2.0, LONG))
            {
                g.stalls.push(Stall { at, marked: !work });
            }
        }
    }
}
