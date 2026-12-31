//! What the outbreak has left on the ground, drawn: each thing from a line of the run's log
//! ([`crate::marks`]), at the place that line names, for as long as nothing takes it away.
//!
//! The log says where somebody was bitten, not which way the blood fell. So the place, the time and the
//! cause are the engine's; how a stain lies, which bag was dropped and that a car's door stands open are
//! made up here, always the same for the same line. Rain, and people who come back, wash and tidy, and a
//! stain is left. Nothing here comes of the calendar alone: only yards grow over with time, and
//! only those of homes that have lost everybody who lived there.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use sim_core::history::facts::building_kind;
use sim_core::history::record::house;

use super::build;
use super::chunk::WIDTH;
use super::gait::{dist, P};
use super::land::{Land, Lot};
use super::live::{Eye, Live, FLOATS};
use super::mesh::{dice, pick, Rgb};
use super::plan::{Plan, Storey};
use crate::map::Map;
use crate::marks::{self, Mark, Marks, What};
use crate::snap::Snap;

/// Rows of `marks.png` (`godot/proto/art/marks.py`).
pub mod pic {
    pub const POOL: [u8; 3] = [0, 1, 2];
    pub const THROWN: u8 = 3;
    pub const SPATTER: [u8; 2] = [4, 5];
    pub const DROPS: u8 = 6;
    pub const DRAGGED: u8 = 7;
    pub const FEET: u8 = 8;
    pub const GLASS: u8 = 9;
    pub const CASES: u8 = 10;
    pub const PAPER: u8 = 11;
    pub const GROCERIES: u8 = 12;
    pub const SKID: u8 = 13;
    pub const TRODDEN: u8 = 14;
    pub const ASH: u8 = 15;
    pub const STAIN: u8 = 16;
    pub const LEAVES: u8 = 17;
}

/// Things that stand or lie about (`models::THINGS`).
pub mod thing {
    pub const DOOR: usize = 0;
    pub const SUITCASE: usize = 1;
    pub const BOX: usize = 2;
    pub const CART: usize = 3;
    pub const BARRIER: usize = 4;
    pub const CONE: usize = 5;
    pub const SIGN: usize = 6;
    pub const TRASH: usize = 7;
    pub const CHAIR: usize = 8;
    pub const SANDBAGS: usize = 9;
    pub const CHIMNEY: usize = 10;
    pub const BIN: usize = 11;
    pub const DOORWAY: usize = 12;
    pub const SEARCHED: usize = 13;
    pub const BIKE: usize = 14;
    pub const ALL: usize = 15;
}

/// Bits that a building's state gets beside the engine's (`Live::states`).
pub const BESIEGED: u8 = 32;
pub const GIVEN_UP: u8 = 64;
pub const BURNT: u8 = 128;

/// m along the squares by which marks are found.
const CELL: f32 = 48.0;
/// From so many pixels to the meter on the ground shows them.
pub const SHOWN_FROM: f32 = 0.35;
/// The most drawn at once: of what lies about, with long grass and leaves, and with what is in rooms.
const MOST: usize = 2600;
const MOST_GRASS: usize = 3000;
pub const MOST_DECALS: usize = 3200;
/// Of each kind of thing.
pub const MOST_THINGS: usize = 400;
pub const MOST_WEEDS: usize = 1500;
pub const MOST_PUFFS: usize = 420;
/// So much work goes into making marks ready in one frame: a building broken into is 12, all else 1.
const AT_ONCE: i32 = 250;
/// Ticks in a day.
const DAY: f32 = 288.0;
/// So long after everybody who lived there was lost a yard is as wild as it gets, days.
const WILD: f32 = 16.0;

const FRESH: Rgb = [0.52, 0.035, 0.03];
const DRY: Rgb = [0.37, 0.05, 0.04];
const OLD: Rgb = [0.27, 0.085, 0.065];
/// Of the undead: it has not flowed for a while.
const DEAD: Rgb = [0.17, 0.075, 0.065];
/// Of the bins at the houses, and of children's bicycles.
const BINS: [Rgb; 3] = [[0.24, 0.46, 0.30], [0.26, 0.38, 0.58], [0.46, 0.44, 0.41]];
const BIKES: [Rgb; 4] = [[0.74, 0.22, 0.18], [0.22, 0.42, 0.66], [0.80, 0.62, 0.20], [0.68, 0.36, 0.56]];
const MUD: Rgb = [0.34, 0.27, 0.19];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Blood,
    /// Of the undead.
    Ichor,
    Mud,
    /// Glass, paper: people clear it away, the rain does not.
    Litter,
    /// Neither rain nor broom takes it.
    Scorch,
}

#[derive(Debug, Clone, Copy)]
struct Scar {
    /// Which of the marks it is of.
    of: u32,
    t: i32,
    kind: Kind,
    pic: u8,
    at: P,
    angle: f32,
    size: f32,
    /// Drawn only while none of the undead is in this building any more, or -1.
    left: i32,
}

#[derive(Debug, Clone, Copy)]
struct Prop {
    of: u32,
    t: i32,
    what: usize,
    at: P,
    angle: f32,
    col: Rgb,
    /// Belongs to a roadblock: overturned when that falls, taken away when the outbreak is over.
    post: bool,
}

#[derive(Default)]
struct Cell {
    /// Marks that nothing has been made of yet.
    new: Vec<(u32, Mark)>,
    scars: Vec<Scar>,
    props: Vec<Prop>,
}

/// Where somebody cleaned up, and how far around.
#[derive(Debug, Clone, Copy)]
struct Clean {
    of: u32,
    t: i32,
    at: P,
    r: f32,
}

#[derive(Debug, Clone, Copy, Default)]
struct Home {
    lived: u16,
    lost: u16,
    /// When the last of them was, or when somebody came back.
    since: i32,
}

/// What of all this is in view, as buffers for the graphics card.
#[derive(Default)]
pub struct Drawn {
    pub decals: Vec<f32>,
    pub weeds: Vec<f32>,
    pub puffs: Vec<f32>,
    pub things: [Vec<f32>; thing::ALL],
    pub left_out: usize,
    /// Marks in view that are yet to be made ready, in the frames that follow.
    pub waiting: usize,
    /// Of each building with a wild yard: which of its places for weeds are free, one bit each.
    soil: HashMap<u32, u64>,
}

pub struct Scars {
    map: Arc<Map>,
    land: Arc<Land>,
    row: Marks,
    read: usize,
    cells: HashMap<(i32, i32), Cell>,
    clean: HashMap<(i32, i32), Vec<Clean>>,
    /// Of whole towns.
    wide: Vec<Clean>,
    storms: Vec<(u32, i32)>,
    overrun: Vec<(u32, P)>,
    over: Option<u32>,
    rooms: HashMap<u32, Vec<(u32, Mark)>>,
    homes: Vec<Home>,
    besieged: HashMap<u32, u32>,
    /// Those who live there left in a hurry, by which mark and when, and have not come back to stay.
    fled: HashMap<u32, (u32, i32)>,
    broken: HashMap<u32, u32>,
    /// On fire (1) or burnt down (2).
    burnt: HashMap<u32, u16>,
    lost: Vec<(u32, P)>,
    /// Who is no more or has left, and since when; and who died where the log says.
    gone: HashMap<i32, i32>,
    fell: HashSet<i32>,
    pub drawn: Drawn,
}

fn cell(p: P) -> (i32, i32) {
    ((p.0 / CELL).floor() as i32, (p.1 / CELL).floor() as i32)
}

fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    let k = k.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}

/// A number for each mark that no other run or place has: what is made up about it follows from it.
fn salt(m: &Mark) -> u32 {
    (m.t as u32).wrapping_mul(2_654_435_761)
        ^ (m.who as u32).wrapping_mul(97)
        ^ m.x.to_bits()
        ^ m.y.to_bits().rotate_left(7)
}

impl Scars {
    pub fn new(map: Arc<Map>, land: Arc<Land>) -> Scars {
        let mut homes = vec![Home::default(); map.houses.len()];
        for h in &map.homes {
            if let Some(h) = usize::try_from(*h).ok().and_then(|h| homes.get_mut(h)) {
                h.lived += 1;
            }
        }
        Scars {
            map,
            land,
            row: Marks::default(),
            read: 0,
            cells: HashMap::new(),
            clean: HashMap::new(),
            wide: vec![],
            storms: vec![],
            overrun: vec![],
            over: None,
            rooms: HashMap::new(),
            homes,
            besieged: HashMap::new(),
            fled: HashMap::new(),
            broken: HashMap::new(),
            burnt: HashMap::new(),
            lost: vec![],
            gone: HashMap::new(),
            fell: HashSet::new(),
            drawn: Drawn::default(),
        }
    }

    /// The marks of a newer snapshot, or of another run altogether.
    pub fn take(&mut self, m: &Marks) {
        if !m.same(&self.row) || m.len() < self.read {
            *self = Scars::new(self.map.clone(), self.land.clone());
        }
        self.row = m.clone();
        for (k, m) in m.since(self.read).into_iter().enumerate() {
            self.sort((self.read + k) as u32, m);
        }
        self.read = m.len();
    }

    /// When it last rained, of the first `upto` marks.
    pub fn storm(&self, upto: u32) -> Option<i32> {
        self.storms.iter().rev().find(|s| s.0 < upto).map(|s| s.1)
    }

    pub fn bytes(&self) -> usize {
        let cell = |c: &Cell| {
            c.new.capacity() * size_of::<(u32, Mark)>()
                + c.scars.capacity() * size_of::<Scar>()
                + c.props.capacity() * size_of::<Prop>()
        };
        self.cells.values().map(cell).sum::<usize>()
            + self.rooms.values().map(|v| v.capacity() * size_of::<(u32, Mark)>()).sum::<usize>()
            + self.row.len() * size_of::<Mark>()
            + self.lost.capacity() * size_of::<(u32, P)>()
            + self.homes.len() * size_of::<Home>()
    }

    fn sort(&mut self, k: u32, m: Mark) {
        let b = u32::try_from(m.b).ok().filter(|b| (*b as usize) < self.map.houses.len());
        let lot = b.map(|b| self.land.lots[b as usize]);
        // (whoever is lost is lost to where they lived, and once: the log tells of who died of a bite
        // twice, as a death and as somebody who turned)
        let died = matches!(m.what, What::Died | What::Turned | What::Perished);
        let first = m.who < 0 || !self.gone.contains_key(&m.who);
        if (died || m.what == What::Left) && first {
            self.gone.insert(m.who, m.t);
            let home = usize::try_from(m.who).ok().and_then(|p| self.map.homes.get(p)).copied().unwrap_or(-1);
            if let Some(h) = usize::try_from(home).ok().and_then(|h| self.homes.get_mut(h)) {
                h.lost += 1;
                h.since = m.t;
            }
        }
        if died && (m.who < 0 || self.fell.insert(m.who)) {
            self.lost.push((k, (m.x, m.y)));
        }
        let at = lot.map_or((m.x, m.y), |l| (l.x, l.y));
        match m.what {
            // (no blood: nothing says that any was shed)
            What::Perished | What::Left => return,
            What::Storm => return self.storms.push((k, m.t)),
            What::AllClear => return self.over = self.over.or(Some(k)),
            What::Overrun => self.overrun.push((k, (m.x, m.y))),
            What::CameBack => {
                let r = lot.map_or(30.0, |l| l.w.max(l.d) / 2.0 + 20.0);
                self.cleaned(Clean { of: k, t: m.t, at, r });
                if let Some(h) = b.and_then(|b| self.homes.get_mut(b as usize)) {
                    h.since = m.t;
                }
            }
            What::Cleared => {
                let near =
                    self.map.towns.iter().map(|t| (dist((t.x, t.y), (m.x, m.y)), t.r)).filter(|t| t.0 < t.1 + 300.0);
                let r = near.min_by(|a, b| a.0.total_cmp(&b.0)).map_or(150.0, |t| t.1);
                self.wide.push(Clean { of: k, t: m.t, at: (m.x, m.y), r });
            }
            _ => {}
        }
        if let Some(b) = b {
            match m.what {
                What::Besieged => _ = self.besieged.entry(b).or_insert(k),
                What::Breached => {
                    self.broken.entry(b).or_insert(k);
                    self.besieged.entry(b).or_insert(k);
                }
                What::Burnt => _ = self.burnt.insert(b, m.n),
                // (in and out again within a day: it was packed for once)
                What::Fled if self.fled.get(&b).is_some_and(|f| m.t - f.1 < DAY as i32) => return,
                What::Fled => _ = self.fled.insert(b, (k, m.t)),
                What::CameBack => _ = self.fled.remove(&b),
                _ => {}
            }
            // (what happened in a room is seen in that room)
            if matches!(
                m.what,
                What::Bitten | What::Died | What::Turned | What::Rose | What::Fought | What::Shots | What::Fled
            ) {
                self.rooms.entry(b).or_default().push((k, m));
                if !matches!(m.what, What::Rose | What::Fled) {
                    return;
                }
            }
        }
        self.cells.entry(cell(at)).or_default().new.push((k, m));
    }

    fn cleaned(&mut self, c: Clean) {
        let (a, b) = (cell((c.at.0 - c.r, c.at.1 - c.r)), cell((c.at.0 + c.r, c.at.1 + c.r)));
        for i in a.0..=b.0 {
            for j in a.1..=b.1 {
                self.clean.entry((i, j)).or_default().push(c);
            }
        }
    }

    /// When a place was last cleaned, if anybody did up to the `upto`th mark.
    fn tidied(&self, p: P, upto: u32) -> Option<i32> {
        let near = self.clean.get(&cell(p)).into_iter().flatten().chain(&self.wide);
        near.filter(|c| c.of < upto && dist(c.at, p) < c.r).map(|c| c.t).max()
    }

    /// Whether one of the dead has been taken away from where they lay: somebody has tidied up there
    /// since they died. What happens there afterwards brings nobody back. The same out of doors and in
    /// (a building is tidied as a whole).
    pub fn taken(&self, now: &Snap, undead: bool, id: u32, p: P, upto: usize) -> bool {
        let died = if undead { now.fell.get(id as usize) } else { self.gone.get(&(id as i32)) };
        // (if nobody knows any more when, it was before all that is known)
        self.tidied(p, upto as u32).is_some_and(|c| c > died.copied().unwrap_or(i32::MIN))
    }

    /// What shows from outside of how a building has fared, for the shader; and how many of its windows
    /// were broken (0 to 255).
    pub fn wear(&self, b: usize, h: &[u8; 4], now: i32) -> (u8, u8) {
        let id = b as u32;
        let mut bits = if self.besieged.contains_key(&id) { BESIEGED } else { 0 };
        if self.wild(b, h, now) > 0.25 {
            bits |= GIVEN_UP;
        }
        if self.burnt.contains_key(&id) {
            bits |= BURNT;
        }
        // (of those that were broken in and are whole again some panes are still out)
        let hurt = match () {
            _ if h[0] & house::BREACHED != 0 => 200,
            _ if self.broken.contains_key(&id) => 60,
            _ => 0,
        };
        (bits, hurt)
    }

    /// Whether a light was left on: those who lived there went in a hurry, nobody has come back, and it is one of
    /// the houses where nobody thought of the switch. (It burns for as long as there is power.)
    pub fn left_on(&self, b: usize, upto: usize) -> bool {
        self.fled.get(&(b as u32)).is_some_and(|f| (f.0 as usize) < upto && dice(b as u32, 130) < 0.3)
    }

    /// How far the yard has grown over, 0 to 1: of homes that have lost all who lived there or that were left in
    /// a hurry, and where nobody else is.
    fn wild(&self, b: usize, h: &[u8; 4], now: i32) -> f32 {
        self.empty(b, h, now).map_or(0.0, |days| (days / WILD).clamp(0.0, 1.0))
    }

    /// For how many days nobody has kept a home: since all who lived there were lost, or left in a hurry and did
    /// not come back to stay. None if somebody lives there or is in it.
    fn empty(&self, b: usize, h: &[u8; 4], now: i32) -> Option<f32> {
        let home = &self.homes[b];
        if home.lived == 0 || h[1] > 0 {
            return None;
        }
        let lost = (home.lost >= home.lived).then_some(home.since);
        let left = self.fled.get(&(b as u32)).map(|f| f.1);
        let since = lost.into_iter().chain(left).min()?;
        Some((now - since).max(0) as f32 / DAY)
    }

    /// How a place fares by its homes, within some 130 m of it (in the country farther): 1 if every one of them is
    /// lived in, 0 if all stand empty. Of a town that was taken back never quite 1. None where nobody ever lived.
    pub fn life(&self, now: &Snap, at: P, upto: usize) -> Option<f32> {
        let count = |r: f32| {
            let (mut all, mut empty) = (0, 0);
            for b in self.map.houses_in(at.0 - r, at.1 - r, r * 2.0) {
                let (b, k) = (b as usize, b as usize * 4);
                let l = &self.land.lots[b];
                if self.homes[b].lived > 0 && dist((l.x, l.y), at) < r {
                    let h: [u8; 4] = now.houses.get(k..k + 4).and_then(|h| h.try_into().ok()).unwrap_or_default();
                    all += 1;
                    empty += i32::from(self.empty(b, &h, now.tick as i32).is_some());
                }
            }
            (all, empty)
        };
        let (all, empty) = Some(count(130.0)).filter(|n| n.0 > 3).unwrap_or_else(|| count(420.0));
        if all == 0 {
            return None;
        }
        let life = 1.0 - empty as f32 / all as f32;
        let back = self.wide.iter().any(|c| (c.of as usize) < upto && dist(c.at, at) < c.r + 60.0);
        Some(if back { life * 0.7 } else { life })
    }

    /// What says of a home from the street whether anybody keeps it: a bin and a child's bicycle where they belong,
    /// or lying there; a front door that nobody shut. And on the walls of a town that was taken back, the mark of
    /// those who searched it, which stays.
    fn kept(&self, out: &mut Drawn, b: usize, now: &Snap, h: &[u8; 4], e: Eye, upto: u32) {
        let (l, id, kind) = (&self.land.lots[b], b as u32, self.map.houses[b].kind);
        let front = -l.d / 2.0;
        let door = build::front_door(kind, l.w, id);
        let whole = self.land.cuts.get(b).is_none_or(|c| {
            let far = |c: P, x: f32| c.0 <= 0.0 || c.1 <= 0.0 || l.w / 2.0 - x > c.0;
            far(c[0], -door) && far(c[1], door)
        });
        // (searched: once, however long ago, if the building stood in a town when that was taken back)
        let town = self.wide.iter().any(|c| c.of < upto && dist(c.at, (l.x, l.y)) < c.r);
        if town && whole && kind != 23 && dice(id, 141) < 0.75 {
            let side = if door > 0.0 { -1.35 } else { 1.35 };
            put_thing(out, thing::SEARCHED, l.outward((door + side, front - 0.07)), 0.0, l.angle, [1.0; 3], false);
        }
        if kind != 0 || self.homes[b].lived == 0 {
            return;
        }
        let empty = self.empty(b, h, now.tick as i32);
        let free = |p: P| self.land.house_at(p.0, p.1, 0.4).is_none();
        if self.land.town(l.x, l.y) && dice(id, 142) < 0.72 {
            let side = if door > 0.0 { -1.0 } else { 1.0 };
            let p = l.outward((side * (l.w / 2.0 - 0.7), front - 0.75));
            let down = empty.is_some_and(|d| d > 0.4 + 5.0 * dice(id, 143));
            if free(p) {
                let turn = if down { (dice(id, 144) - 0.5) * 2.6 } else { (dice(id, 144) - 0.5) * 0.2 };
                put_thing(out, thing::BIN, p, 0.0, l.angle + turn, pick(&BINS, id, 145), down);
                if down && e.ppm > 3.0 {
                    // (something has been at it, or the wind)
                    for j in 0..2 {
                        let q = l.outward((
                            side * (l.w / 2.0 - 0.7) + 2.4 * (dice(id, 146 + j) - 0.5),
                            front - 1.9 - 1.8 * dice(id, 148 + j),
                        ));
                        let what = if j == 0 { pic::GROCERIES } else { pic::PAPER };
                        put_decal(&mut out.decals, what, q, 0.0, dice(id, 150 + j) * TAU, 2.2, [1.0; 3], 1.0, 0.0);
                    }
                }
            }
        }
        if dice(id, 152) < 0.2 && l.far > 8.0 {
            let p = l.outward((door + 2.6 * if door > 0.0 { -1.0 } else { 1.0 }, front - 3.0 - 1.5 * dice(id, 153)));
            if free(p) {
                let down = empty.is_some();
                put_thing(out, thing::BIKE, p, 0.0, dice(id, 154) * TAU, pick(&BIKES, id, 155), down);
            }
        }
        let fled = self.fled.get(&id).is_some_and(|f| f.0 < upto);
        if fled && empty.is_some() && whole && dice(id, 156) < 0.4 {
            let p = l.outward((door, front - 0.06));
            put_thing(out, thing::DOORWAY, p, 0.0, l.angle, [0.62, 0.52, 0.42], false);
        }
        if empty.is_some_and(|d| d > 0.5) && l.far < 24.0 && e.ppm > 2.0 {
            // and what blows about in a street that nobody sweeps
            let away = (l.road.0 - l.x, l.road.1 - l.y);
            for j in 0..3 {
                let (a, b) = (0.72 + 0.4 * dice(id, 170 + j), (dice(id, 173 + j) - 0.5) * 16.0 / l.far.max(1.0));
                let p = (l.x + away.0 * a - away.1 * b, l.y + away.1 * a + away.0 * b);
                if free(p) {
                    let what = if j == 0 { pic::GROCERIES } else { pic::PAPER };
                    put_decal(&mut out.decals, what, p, 0.0, dice(id, 176 + j) * TAU, 2.0, [1.0; 3], 1.0, 0.0);
                }
            }
        }
        if let Some(days) = empty.filter(|d| *d > 1.0 && e.ppm > 2.0) {
            // leaves that nobody rakes, on the walk and before the steps
            for j in 0..3 {
                let p = l.outward((door + 5.0 * (dice(id, 157 + j) - 0.5), front - 1.6 - 5.0 * dice(id, 160 + j)));
                let there = (days / 6.0).min(1.0) * 0.9;
                if free(p) {
                    put_decal(&mut out.decals, pic::LEAVES, p, 0.0, dice(id, 163 + j) * TAU, 3.0, [1.0; 3], there, 0.0);
                }
            }
        }
    }

    // --- what a mark looks like -------------------------------------------------------------------

    fn make(&self, c: &mut Cell, k: u32, m: &Mark, live: &Live) {
        let id = salt(m);
        let lot = u32::try_from(m.b).ok().and_then(|b| self.land.lots.get(b as usize));
        let n = f32::from(m.n);
        let scars = &mut c.scars;
        let mut scar = |kind: Kind, pic: u8, at: P, angle: f32, size: f32| {
            scars.push(Scar { of: k, t: m.t, kind, pic, at, angle, size, left: -1 });
        };
        let round = |s: u32| dice(id, s) * TAU;
        let about = |s: u32, r: f32| {
            let (a, d) = (dice(id, s) * TAU, r * dice(id, s + 1).sqrt());
            (a.cos() * d, a.sin() * d)
        };
        let off = |p: P, d: P| (p.0 + d.0, p.1 + d.1);
        // where whoever it is about is drawn, or lies
        let stood = || live.lying(m.x, m.y, m.who as u32);
        // (blood and casings only where the run tells of an injury, a death or shots: a crowd at a wall, a
        // broken window, a roadblock that gave way or a shelter that was lost tell of none by themselves)
        match m.what {
            What::Bitten => {
                let p = off(stood(), about(1, 1.2));
                scar(Kind::Blood, pick(&pic::SPATTER, id, 3), p, round(4), 1.7 + 0.8 * dice(id, 5));
                let a = round(6);
                scar(Kind::Blood, pick(&pic::POOL, id, 7), off(p, about(8, 0.5)), round(9), 1.0 + 0.5 * dice(id, 10));
                scar(Kind::Blood, pic::DROPS, off(p, (a.cos() * 1.8, a.sin() * 1.8)), a, 3.0);
            }
            What::Died => {
                let p = stood();
                scar(Kind::Blood, pick(&pic::POOL, id, 3), p, round(4), 2.4 + 1.0 * dice(id, 5));
                scar(Kind::Blood, pick(&pic::POOL, id, 9), off(p, about(10, 1.1)), round(12), 1.2 + 0.6 * dice(id, 13));
                scar(Kind::Blood, pic::THROWN, off(p, about(6, 0.8)), round(8), 2.1);
            }
            What::Turned => scar(Kind::Blood, pick(&pic::POOL, id, 3), stood(), round(4), 1.9 + 0.7 * dice(id, 5)),
            What::Rose => match lot {
                None => {
                    // (they got up out of what they lay in)
                    let (p, a) = (stood(), round(4));
                    scar(Kind::Blood, pick(&pic::POOL, id, 6), p, round(7), 1.8);
                    scar(Kind::Blood, pic::DRAGGED, off(p, (a.cos() * 1.3, a.sin() * 1.3)), a, 2.3);
                    scar(Kind::Blood, pic::FEET, off(p, (a.cos() * 4.0, a.sin() * 4.0)), a + 0.2, 3.4);
                }
                Some(l) => {
                    let p = l.outward((0.0, -l.d / 2.0 - 2.2));
                    let a = l.angle - PI / 2.0 + 0.5 * (dice(id, 4) - 0.5);
                    scars.push(Scar {
                        of: k,
                        t: m.t,
                        kind: Kind::Blood,
                        pic: pic::FEET,
                        at: p,
                        angle: a,
                        size: 3.8,
                        left: m.b,
                    });
                }
            },
            What::Fought => {
                for j in 0..(1.0 + n / 2.0).min(4.0) as u32 {
                    let p = off((m.x, m.y), about(10 + j * 2, 3.5 + n * 0.3));
                    if self.land.house_at(p.0, p.1, 0.2).is_none() {
                        let pic = if dice(id, 30 + j) < 0.5 { pic::SPATTER[1] } else { pic::THROWN };
                        scar(Kind::Ichor, pic, p, round(20 + j), 1.8 + dice(id, 25 + j));
                    }
                }
            }
            What::Shots => {
                for j in 0..(1.0 + n / 12.0).min(3.0) as u32 {
                    scar(Kind::Litter, pic::CASES, off((m.x, m.y), about(40 + j * 2, 2.5)), round(48 + j), 2.0);
                }
            }
            What::Breached | What::Besieged => {
                let Some(l) = lot else { return };
                if m.what == What::Breached {
                    let at = live.broken_at(m.b as u32).unwrap_or((0.0, -l.d / 2.0 - 0.9));
                    scar(Kind::Litter, pic::GLASS, l.outward(at), l.angle, 2.6);
                }
                // where they stood and pushed the ground is torn up, all along the walls
                let size = 3.8;
                let sides =
                    [(l.w, -l.d / 2.0, 0.0), (l.d, l.w / 2.0, 1.0), (l.w, l.d / 2.0, 0.0), (l.d, -l.w / 2.0, 1.0)];
                for (s, (long, away, up)) in sides.into_iter().enumerate() {
                    let share = (n / 14.0).min(1.0) * if s == 0 { 1.0 } else { 0.6 };
                    let many = (long / 3.2).ceil().min(9.0) as u32;
                    for j in 0..many {
                        let i = 60 + s as u32 * 16 + j;
                        if dice(id, i) > share {
                            continue;
                        }
                        let along = ((j as f32 + 0.5) / many as f32 - 0.5) * long;
                        let away = away + away.signum() * (1.3 + dice(id, i + 100));
                        let p = l.outward(if up == 0.0 { (along, away) } else { (away, along) });
                        scar(Kind::Mud, pic::TRODDEN, p, round(i + 200), size);
                    }
                }
            }
            // (whose car it is and where it stands is the snapshot's: see `about_car`)
            What::LeftCar | What::Crashed => {}
            What::Emptied => {
                let Some(l) = lot else { return };
                let front = -l.d / 2.0;
                for j in 0..5 {
                    let p = l.outward(((dice(id, 10 + j) - 0.5) * l.w * 0.9, front - 1.5 - 6.5 * dice(id, 20 + j)));
                    let what = if j % 2 == 0 { pic::GROCERIES } else { pic::PAPER };
                    scar(Kind::Litter, what, p, round(30 + j), 1.9 + 0.5 * dice(id, 40 + j));
                }
                for j in 0..3 {
                    let p = l.outward(((dice(id, 50 + j) - 0.5) * l.w * 0.8, front - 2.5 - 7.0 * dice(id, 55 + j)));
                    let (what, col) = if j < 2 { (thing::CART, [1.0; 3]) } else { (thing::BOX, [0.90, 0.80, 0.62]) };
                    c.props.push(Prop { of: k, t: m.t, what, at: p, angle: round(60 + j), col, post: false });
                }
            }
            What::Roadblock | What::Guard => {
                let Some((r, at, _)) = self.land.road(&self.map, m.x, m.y, 60.0) else { return };
                let (r, kind) = self.map.roads[r as usize];
                let (way, half) = ((r[3] - r[1]).atan2(r[2] - r[0]), WIDTH[usize::from(kind.min(4))] / 2.0);
                let (s, cs) = way.sin_cos();
                let mut put = |what: usize, along: f32, across: f32, turn: f32| {
                    let at = (at.0 + cs * along - s * across, at.1 + s * along + cs * across);
                    c.props.push(Prop { of: k, t: m.t, what, at, angle: way + turn, col: [1.0; 3], post: true });
                };
                let lanes = (half * 2.0 / 2.6).ceil() as i32;
                for j in 0..lanes {
                    let across = (j as f32 + 0.5) / lanes as f32 * 2.0 * half - half;
                    put(thing::BARRIER, 0.4 * dice(id, 70 + j as u32), across, PI / 2.0);
                    put(thing::CONE, 5.5, across, 0.0);
                    put(thing::CONE, -5.5, across, 0.0);
                }
                if m.what == What::Guard {
                    for j in [-1.0, 1.0] {
                        put(thing::SANDBAGS, 2.4 * j, half + 1.6, 0.0);
                        put(thing::SANDBAGS, 2.4 * j, -half - 1.6, 0.0);
                    }
                }
            }
            What::Overrun => {
                // (that they came through, not that anybody shot or was hurt)
                for j in 0..7 {
                    scar(Kind::Mud, pic::TRODDEN, off((m.x, m.y), about(10 + j * 2, 7.0)), round(40 + j), 3.8);
                }
            }
            What::Shelter | What::ShelterFell => {
                let Some(l) = lot else { return };
                let front = -l.d / 2.0;
                if m.what == What::Shelter {
                    for (what, a, b) in [
                        (thing::SIGN, 2.6, 2.2),
                        (thing::CONE, -2.0, 4.6),
                        (thing::CONE, 0.0, 5.2),
                        (thing::CONE, 2.0, 5.6),
                    ] {
                        let at = l.outward((a, front - b));
                        c.props.push(Prop { of: k, t: m.t, what, at, angle: l.angle, col: [1.0; 3], post: false });
                    }
                    return;
                }
                for j in 0..8 {
                    let p = l.outward(((dice(id, 10 + j) - 0.5) * 9.0, front - 1.0 - 11.0 * dice(id, 20 + j)));
                    let (kind, what, size) =
                        if j % 3 == 2 { (Kind::Litter, pic::PAPER, 2.6) } else { (Kind::Mud, pic::TRODDEN, 3.6) };
                    scar(kind, what, p, l.angle - PI / 2.0 + 0.8 * (dice(id, 40 + j) - 0.5), size);
                }
                for j in 0..4 {
                    let p = l.outward(((dice(id, 50 + j) - 0.5) * 10.0, front - 2.0 - 9.0 * dice(id, 55 + j)));
                    let col = pick(&LUGGAGE, id, 65 + j);
                    c.props.push(Prop {
                        of: k,
                        t: m.t,
                        what: thing::SUITCASE,
                        at: p,
                        angle: round(60 + j),
                        col,
                        post: false,
                    });
                }
            }
            What::CameBack => {
                // the bags at the curb, where there was something to clear away
                let Some(l) = lot.filter(|_| self.broken.contains_key(&(m.b as u32))) else { return };
                for j in 0..2 + (dice(id, 1) * 3.0) as u32 {
                    let p = l.outward((l.w * 0.32 + 0.75 * (j % 3) as f32, -l.d / 2.0 - 3.6 - 0.7 * (j / 3) as f32));
                    if self.land.house_at(p.0, p.1, 0.3).is_none() {
                        c.props.push(Prop {
                            of: k,
                            t: m.t,
                            what: thing::TRASH,
                            at: p,
                            angle: round(10 + j),
                            col: [1.0; 3],
                            post: false,
                        });
                    }
                }
            }
            What::Burnt => {
                let Some(l) = lot else { return };
                for j in 0..12 {
                    let a = j as f32 / 12.0 * TAU;
                    let p = l.outward((a.cos() * (l.w / 2.0 + 1.4), a.sin() * (l.d / 2.0 + 1.4)));
                    scar(Kind::Scorch, pic::ASH, p, round(j), 5.0);
                }
            }
            What::Fled => {
                // what did not go in, or fell on the way to the car: by the front, and no more than they carried
                let Some(l) = lot else { return };
                let front = -l.d / 2.0;
                let mut put = |what: usize, s: u32, far: f32, col: Rgb| {
                    let p = l.outward(((dice(id, s) - 0.5) * l.w.min(7.0), front - 1.4 - far * dice(id, s + 1)));
                    if self.land.house_at(p.0, p.1, 0.3).is_none() {
                        c.props.push(Prop { of: k, t: m.t, what, at: p, angle: round(s + 2), col, post: false });
                    }
                };
                let bags = (n * 0.6 * dice(id, 100)).round() as u32;
                for j in 0..bags.min(3) {
                    put(thing::SUITCASE, 101 + j * 4, 5.0, pick(&LUGGAGE, id, 113 + j));
                }
                if dice(id, 117) < 0.45 {
                    put(thing::BOX, 118, 4.0, [0.90, 0.80, 0.62]);
                }
                if dice(id, 122) < 0.4 {
                    let p = l.outward(((dice(id, 123) - 0.5) * 5.0, front - 1.6 - 3.0 * dice(id, 124)));
                    let what = if dice(id, 125) < 0.5 { pic::GROCERIES } else { pic::PAPER };
                    c.scars.push(Scar {
                        of: k,
                        t: m.t,
                        kind: Kind::Litter,
                        pic: what,
                        at: p,
                        angle: round(126),
                        size: 1.9,
                        left: -1,
                    });
                }
            }
            What::Storm | What::Cleared | What::Perished | What::Left | What::AllClear => {}
        }
    }

    // --- what of it is in view --------------------------------------------------------------------

    /// Fills [`Scars::drawn`]. `upto`: marks from there on have not been seen to happen yet.
    pub fn frame(&mut self, now: &Snap, e: Eye, upto: usize, live: &Live) {
        self.drawn.decals.clear();
        self.drawn.weeds.clear();
        self.drawn.puffs.clear();
        self.drawn.things.iter_mut().for_each(Vec::clear);
        (self.drawn.left_out, self.drawn.waiting) = (0, 0);
        if e.ppm < SHOWN_FROM {
            return;
        }
        let upto = upto as u32;
        let t = now.tick as i32;
        let (a, b) = (cell((e.x0 - 6.0, e.y0 - 6.0)), cell((e.x1 + 6.0, e.y1 + 6.0)));
        let keys: Vec<(i32, i32)> = (a.0..=b.0).flat_map(|i| (a.1..=b.1).map(move |j| (i, j))).collect();
        let mut out = std::mem::take(&mut self.drawn);
        let mut all: Vec<&Scar> = vec![];
        // (a town seen for the first time takes a few frames)
        let mut work = AT_ONCE;
        for k in &keys {
            if work <= 0 {
                break;
            }
            if self.cells.get(k).is_some_and(|c| !c.new.is_empty()) {
                let mut c = self.cells.remove(k).unwrap_or_default();
                let mut now = 0;
                while now < c.new.len() && work > 0 {
                    work -= if c.new[now].1.what == What::Breached { 12 } else { 1 };
                    now += 1;
                }
                for (n, m) in c.new.drain(..now).collect::<Vec<_>>() {
                    self.make(&mut c, n, &m, live);
                }
                self.cells.insert(*k, c);
            }
        }
        out.waiting = keys.iter().filter_map(|k| self.cells.get(k)).map(|c| c.new.len()).sum();
        let over = self.over.is_some_and(|o| o < upto);
        for c in keys.iter().filter_map(|k| self.cells.get(k)) {
            all.extend(c.scars.iter().filter(|s| s.of < upto && e.sees(s.at.0, s.at.1, s.size)));
            for p in c.props.iter().filter(|p| p.of < upto && e.sees(p.at.0, p.at.1, 3.0)) {
                if p.post && over
                    || !p.post && p.what != thing::TRASH && self.tidied(p.at, upto).is_some_and(|c| c > p.t)
                {
                    continue;
                }
                let fell = p.post && self.overrun.iter().any(|o| o.0 < upto && dist(o.1, p.at) < 60.0);
                put_thing(&mut out, p.what, p.at, 0.0, p.angle, p.col, fell);
            }
        }
        // (too many for one view: some of each place, always the same ones)
        let keep = MOST as f32 / all.len().max(1) as f32;
        for (k, s) in all.into_iter().enumerate() {
            let full = out.decals.len() >= MOST * FLOATS;
            if full || keep < 1.0 && dice(s.of.wrapping_mul(31).wrapping_add(k as u32), 7) > keep {
                out.left_out += 1;
                continue;
            }
            if s.left >= 0 && now.houses.get(s.left as usize * 4 + 2).is_none_or(|n| *n > 0) {
                continue;
            }
            self.scar(&mut out, s, t, e, upto);
        }
        for v in self.map.houses_in(e.x0 - 20.0, e.y0 - 20.0, (e.x1 - e.x0).max(e.y1 - e.y0) + 40.0) {
            self.about_house(&mut out, v as usize, now, e, live.inside.building() == Some(v), upto);
        }
        self.drawn = out;
    }

    fn scar(&self, out: &mut Drawn, s: &Scar, now: i32, e: Eye, upto: u32) {
        let tidied = self.tidied(s.at, upto).is_some_and(|c| c > s.t);
        let rains = self.storms.iter().filter(|r| r.0 < upto && r.1 > s.t).count() as i32;
        let (mut pic, mut size) = (s.pic, s.size);
        let (col, mut there) = match s.kind {
            Kind::Blood | Kind::Ichor => (blood(s.kind, now - s.t), (0.92 * 0.66_f32.powi(rains)).max(0.34)),
            Kind::Mud => (MUD, 0.62 * 0.8_f32.powi(rains)),
            Kind::Litter => ([1.0; 3], 1.0),
            Kind::Scorch => ([0.13, 0.115, 0.11], 0.95),
        };
        if tidied {
            match s.kind {
                // what was scrubbed off is still to be seen, if one knows where
                Kind::Blood | Kind::Ichor if pic <= 2 || pic::SPATTER.contains(&pic) => {
                    (pic, there) = (pic::STAIN, if pic <= 2 { 0.85 } else { 0.7 });
                }
                Kind::Scorch => {}
                _ => return,
            }
        }
        let wet = if s.kind == Kind::Blood && !tidied { (1.0 - (now - s.t) as f32 / 60.0).max(0.0) } else { 0.0 };
        // (from farther off a pool is still a spot)
        if pic <= 2 {
            size = size.max(3.2 / e.ppm);
        } else if size * e.ppm < 1.5 {
            return;
        }
        put_decal(&mut out.decals, pic, s.at, 0.0, s.angle, size, col, there, wet);
    }

    /// Weeds, smoke and flames.
    fn about_house(&self, out: &mut Drawn, b: usize, now: &Snap, e: Eye, open: bool, upto: u32) {
        let l = &self.land.lots[b];
        if !e.sees(l.x, l.y, 24.0) {
            return;
        }
        let id = b as u32;
        let h: [u8; 4] = now.houses[b * 4..b * 4 + 4].try_into().unwrap_or_default();
        if e.ppm > 1.6 {
            self.kept(out, b, now, &h, e, upto);
        }
        let wild = self.wild(b, &h, now.tick as i32);
        if wild > 0.08 && e.ppm > 1.6 {
            let round = 2.0 * (l.w + l.d);
            let place = |j: u32| {
                let (u, v) = (dice(id, 500 + j) - 0.5, dice(id, 540 + j));
                let away = 0.4 + 5.5 * v * v;
                l.outward(match j % 4 {
                    0 | 2 => (u * l.w, -l.d / 2.0 - away),
                    1 => (l.w / 2.0 + away, u * l.d),
                    _ => (u * l.w, l.d / 2.0 + away),
                })
            };
            let soil = *out.soil.entry(id).or_insert_with(|| {
                let free = |p: P| {
                    let half = |k: u32| WIDTH[usize::from(self.map.roads[k as usize].1.min(4))] / 2.0;
                    self.land.house_at(p.0, p.1, 0.3).is_none()
                        && self.land.road(&self.map, p.0, p.1, 10.0).is_none_or(|r| r.2 > half(r.0) + 2.8)
                };
                (0..44).filter(|&j| free(place(j))).fold(0, |a, j| a | 1 << j)
            });
            for j in (0..((round / 1.5 * wild) as u32).min(44)).filter(|j| soil & 1 << j != 0) {
                if out.weeds.len() / FLOATS >= MOST_WEEDS {
                    break;
                }
                let p = place(j);
                let small = j % 7 == 3;
                // (now and then a bush that sowed itself, all else grass)
                let which = if small {
                    pick(&[8.0, 9.0], id, 580 + j)
                } else {
                    pick(&[16.0, 19.0, 17.0, 19.0, 18.0], id, 580 + j)
                };
                let high = if small {
                    2.0 + 2.4 * wild * dice(id, 620 + j)
                } else {
                    1.8 + 2.4 * wild * (0.3 + dice(id, 620 + j))
                };
                let turn = f32::from(u8::from(dice(id, 660 + j) < 0.5));
                #[rustfmt::skip]
                out.weeds.extend_from_slice(&[
                    high, 0.0, 0.0, p.0, 0.0, high, 0.0, 0.0, 0.0, 0.0, high, -p.1,
                    1.0, 1.0, 1.0, 1.0, which, 0.80 + 0.2 * dice(id, 700 + j), turn, 0.0,
                ]);
                let room = out.decals.len() < MOST_GRASS * FLOATS;
                if j % 3 == 0 && room {
                    // (long grass between them)
                    let (turn, c) = (dice(id, 780 + j) * TAU, [0.40, 0.40, 0.17]);
                    put_decal(&mut out.decals, pic::TRODDEN, p, 0.0, turn, 5.5, c, 0.55 * wild, 0.0);
                }
                if j % 5 == 0 && room {
                    put_decal(
                        &mut out.decals,
                        pic::LEAVES,
                        p,
                        0.0,
                        dice(id, 740 + j) * TAU,
                        3.4,
                        [1.0; 3],
                        0.9 * wild,
                        0.0,
                    );
                }
            }
        }
        let high = build::top(&self.map.houses[b], self.map.floors[b]);
        let burning = self.burnt.get(&id).copied().unwrap_or(0) == 1;
        if burning {
            let n = ((l.w * l.d / 9.0) as u32).clamp(12, 48);
            for j in 0..n {
                let p = l.outward(((dice(id, 800 + j) - 0.5) * l.w, (dice(id, 840 + j) - 0.5) * l.d));
                let y =
                    if j % 3 == 0 { 0.8 + 1.4 * dice(id, 880 + j) } else { high * (0.55 + 0.4 * dice(id, 880 + j)) };
                put_puff(&mut out.puffs, p, y, 1.0, dice(id, 920 + j), 1.0, 2.8 + 2.4 * dice(id, 960 + j));
            }
        }
        if (burning || self.burnt.contains_key(&id)) && e.ppm > 0.5 {
            let strong = if burning { 1.0 } else { 0.32 };
            for j in 0..if burning { 34 } else { 8 } {
                let p = l.outward(((dice(id, 1000 + j) - 0.5) * l.w * 0.7, (dice(id, 1040 + j) - 0.5) * l.d * 0.7));
                put_puff(
                    &mut out.puffs,
                    p,
                    high * 0.8,
                    2.0,
                    j as f32 / 34.0 + 0.01,
                    strong,
                    3.4 + 2.6 * dice(id, 1080 + j),
                );
            }
        }
        // in the country people with a stove are found by its smoke: so says the engine
        if self.map.stoves[b] && !open && e.ppm > 1.6 {
            let at = l.outward((l.w * 0.27, l.d * 0.06));
            put_thing(out, thing::CHIMNEY, at, high - 1.1, l.angle, [1.0; 3], false);
            let day = (6.0..20.0).contains(&e.hour);
            if h[1] > 0 && day && out.puffs.len() / FLOATS < MOST_PUFFS {
                for j in 0..9 {
                    put_puff(&mut out.puffs, at, high + 0.5, 0.0, (j as f32 + dice(id, 90)) / 9.0, 0.8, 1.5);
                }
            }
        }
    }

    pub fn burns(&self, b: usize) -> bool {
        self.burnt.get(&(b as u32)) == Some(&1)
    }

    /// Homes on fire near a place: they light what is about them.
    pub fn fires(&self) -> impl Iterator<Item = &Lot> + '_ {
        self.burnt.iter().filter(|x| *x.1 == 1).map(|x| &self.land.lots[*x.0 as usize])
    }

    /// Where people were lost, for looking from far away.
    pub fn losses(&self, upto: usize) -> impl Iterator<Item = P> + '_ {
        self.lost.iter().take_while(move |l| (l.0 as usize) < upto).map(|l| l.1)
    }

    /// About a car that stands where it was left: a door open, and what its people did not carry on with.
    #[allow(clippy::too_many_arguments)]
    pub fn about_car(
        out: &mut Drawn,
        id: u32,
        model: usize,
        at: P,
        angle: f32,
        paint: Rgb,
        wrecked: bool,
        close: bool,
    ) {
        let (s, c) = angle.sin_cos();
        let by = |a: f32, b: f32| (at.0 + a * c - b * s, at.1 + a * s + b * c);
        let (long, wide) = super::models::SIZE[model.min(4)];
        if wrecked {
            put_decal(&mut out.decals, pic::SKID, by(-long * 0.9, 0.0), 0.0, angle, 5.0, [0.10; 3], 0.8, 0.0);
            put_decal(&mut out.decals, pic::GLASS, by(long * 0.55, 0.3), 0.0, angle, 2.6, [1.0; 3], 1.0, 0.0);
            put_decal(
                &mut out.decals,
                pic::POOL[1],
                by(long * 0.35, 0.0),
                0.0,
                angle,
                2.4,
                [0.07, 0.07, 0.09],
                0.8,
                0.0,
            );
        }
        if !close || model == 3 {
            return;
        }
        let side = if dice(id, 71) < 0.6 { 1.0 } else { -1.0 };
        // (hinged before the driver, on the left; or on the other side)
        put_thing(out, thing::DOOR, by(0.75, side * (wide / 2.0 - 0.02)), 0.0, angle + PI - side * 1.05, paint, false);
        if dice(id, 72) < 0.55 {
            let p = by(-long * 0.5 - 0.9 * dice(id, 73) - 0.4, (dice(id, 74) - 0.5) * 1.8);
            put_thing(out, thing::SUITCASE, p, 0.0, dice(id, 75) * TAU, pick(&LUGGAGE, id, 76), dice(id, 77) < 0.5);
        }
        if dice(id, 78) < 0.4 {
            let p = by((dice(id, 79) - 0.5) * 2.0, -side * (wide / 2.0 + 0.9));
            put_thing(out, thing::BOX, p, 0.0, dice(id, 80) * TAU, [0.90, 0.80, 0.62], false);
        }
        if dice(id, 81) < 0.45 {
            let what = if dice(id, 82) < 0.5 { pic::GROCERIES } else { pic::PAPER };
            put_decal(
                &mut out.decals,
                what,
                by(0.2, side * (wide / 2.0 + 1.6)),
                0.0,
                dice(id, 83) * TAU,
                1.9,
                [1.0; 3],
                1.0,
                0.0,
            );
        }
    }

    /// What happened on the open floor of a building. `lie`: those who lie there, by number, and where.
    pub fn indoors(&self, out: &mut Drawn, p: &Plan, floor: usize, now: &Snap, upto: usize, lie: &[(u32, P)]) {
        let Some(all) = self.rooms.get(&p.b) else { return };
        let s: &Storey = &p.storeys[floor];
        let t = now.tick as i32;
        let high = p.level(floor) + 0.012;
        let home = (p.lot.x, p.lot.y);
        for (_, m) in all.iter().rev().take(160).filter(|x| (x.0 as usize) < upto) {
            let id = salt(m);
            // (the floor is as the log has it; if it does not say, that of somebody who died there is known, and
            // else it is where such a room is)
            let on = match m.what {
                _ if m.floor >= 0 => p.floor(m.floor),
                // (`Fought` about somebody: they were put down as they got up)
                What::Died | What::Turned | What::Rose | What::Fought if m.who >= 0 => {
                    usize::try_from(m.who).ok().and_then(|w| now.people.floor.get(w)).map_or(0, |f| p.floor(*f))
                }
                _ => {
                    let has = |s: &Storey| s.rooms.iter().any(|r| marks::room(&r.name) == m.room);
                    p.storeys.iter().position(has).unwrap_or(0)
                }
            };
            if on != floor {
                continue;
            }
            let named = s.rooms.iter().position(|r| marks::room(&r.name) == m.room);
            if m.what == What::Fled {
                if floor == 0 {
                    self.packed(out, p, s, m, high, upto);
                }
                continue;
            }
            let was = || {
                let r = usize::try_from(m.who).ok().and_then(|w| now.people.room.get(w)).copied().unwrap_or(-1);
                usize::try_from(r).ok().filter(|r| *r < s.rooms.len())
            };
            let hub = || s.rooms.iter().position(|r| r.is(sim_core::tick::rooms::HUB)).unwrap_or(0);
            let r = &s.rooms[named.or_else(was).unwrap_or_else(hub)];
            let n = r.spots.len();
            if n == 0 {
                continue;
            }
            let who = m.who as u32;
            // as `Indoors::lay_out` puts whoever lies there
            let bed = r.spots[n - 1 - ((dice(who, 270) * n as f32) as usize).min(n - 1)];
            let lies = lie.iter().find(|l| l.0 == who).map(|l| l.1);
            let spot = match m.what {
                What::Died | What::Turned | What::Rose => lies.unwrap_or_else(|| p.lot.outward(bed)),
                _ => p.lot.outward(r.spots[((dice(id, 2) * n as f32) as usize).min(n - 1)]),
            };
            let (pic, size, kind) = match m.what {
                What::Died => (pick(&pic::POOL, id, 3), 2.1, Kind::Blood),
                What::Turned => (pick(&pic::POOL, id, 3), 1.7, Kind::Blood),
                What::Rose => (pic::DRAGGED, 2.4, Kind::Blood),
                What::Bitten => (pick(&pic::SPATTER, id, 3), 1.5, Kind::Blood),
                What::Shots => (pic::CASES, 1.4, Kind::Litter),
                _ => (pick(&pic::SPATTER, id, 3), 1.7, Kind::Ichor),
            };
            let tidied = self.tidied(home, upto as u32).is_some_and(|c| c > m.t);
            if tidied && !matches!(m.what, What::Died | What::Turned) {
                continue;
            }
            let (pic, there) = if tidied { (pic::STAIN, 0.4) } else { (pic, 0.95) };
            let col = if kind == Kind::Litter { [1.0; 3] } else { blood(kind, t - m.t) };
            let wet = if kind == Kind::Blood && !tidied { (1.0 - (t - m.t) as f32 / 40.0).max(0.0) } else { 0.0 };
            let mut angle = dice(id, 4) * TAU;
            let mut at = spot;
            if m.what == What::Rose {
                // towards the way out of the room
                let door = s
                    .doors
                    .iter()
                    .filter(|d| s.rooms.get(d.from).is_some_and(|x| x.name == r.name))
                    .map(|d| p.lot.outward(d.at));
                if let Some(d) = door.min_by(|a, b| dist(*a, spot).total_cmp(&dist(*b, spot))) {
                    angle = (d.1 - spot.1).atan2(d.0 - spot.0);
                }
                at = (spot.0 + angle.cos() * 1.1, spot.1 + angle.sin() * 1.1);
            }
            put_decal(&mut out.decals, pic, at, high, angle, size, col, there, wet);
            if m.what == What::Died && !tidied && n > 3 && dice(id, 90) < 0.6 {
                let q = p.lot.outward(r.spots[((dice(id, 91) * n as f32) as usize).min(n - 1)]);
                put_thing(out, thing::CHAIR, q, high, dice(id, 92) * TAU, [1.0; 3], true);
            }
        }
    }

    /// A home somebody left in a hurry: a bag that was not taken, things on the floor, a chair knocked over.
    fn packed(&self, out: &mut Drawn, p: &Plan, s: &Storey, m: &Mark, high: f32, upto: usize) {
        let id = salt(m);
        if self.tidied((p.lot.x, p.lot.y), upto as u32).is_some_and(|c| c > m.t) {
            return;
        }
        for (r, room) in s.rooms.iter().enumerate().filter(|r| r.1.spots.len() > 3) {
            let own = id ^ (r as u32 + 1).wrapping_mul(7919);
            let spot = |k: u32| {
                let n = room.spots.len();
                p.lot.outward(room.spots[((dice(own, k) * n as f32) as usize).min(n - 1)])
            };
            if dice(own, 131) < 0.45 {
                let what = if room.name == "kitchen" { pic::GROCERIES } else { pic::PAPER };
                let angle = dice(own, 132) * TAU;
                put_decal(&mut out.decals, what, spot(133), high, angle, 1.4, [1.0; 3], 0.9, 0.0);
            }
            match dice(own, 134) {
                q if q < 0.35 => {
                    let col = pick(&LUGGAGE, own, 135);
                    put_thing(out, thing::SUITCASE, spot(136), high, dice(own, 137) * TAU, col, dice(own, 138) < 0.5);
                }
                q if q < 0.50 => {
                    put_thing(out, thing::BOX, spot(136), high, dice(own, 137) * TAU, [0.90, 0.80, 0.62], false);
                }
                q if q < 0.68 => put_thing(out, thing::CHAIR, spot(136), high, dice(own, 137) * TAU, [1.0; 3], true),
                _ => {}
            }
        }
    }

    /// What kind of place that is, if there is one there that people know by its name.
    pub fn landmark(&self, p: P) -> &'static str {
        let far = |b: &u32| dist((self.land.lots[*b as usize].x, self.land.lots[*b as usize].y), p);
        let near = self.map.houses_in(p.0 - 45.0, p.1 - 45.0, 90.0).into_iter();
        let near = near.filter(|b| !matches!(self.map.houses[*b as usize].kind, 0..=3 | 22..=24) && far(b) < 45.0);
        near.min_by(|a, b| far(a).total_cmp(&far(b)))
            .map_or("", |b| building_kind(i64::from(self.map.houses[b as usize].kind)))
    }

    /// The places where most happened, worst first and apart from each other: where, how many were lost
    /// there, how many buildings were broken into.
    pub fn worst(&self, n: usize) -> Vec<(P, usize, usize)> {
        let near = 90.0;
        let key = |p: P| ((p.0 / near).floor() as i32, (p.1 / near).floor() as i32);
        let mut all: HashMap<(i32, i32), (f32, f32, usize, usize)> = HashMap::new();
        for (_, p) in &self.lost {
            let c = all.entry(key(*p)).or_default();
            (c.0, c.1, c.2) = (c.0 + p.0, c.1 + p.1, c.2 + 1);
        }
        for b in self.broken.keys() {
            let l = &self.land.lots[*b as usize];
            if let Some(c) = all.get_mut(&key((l.x, l.y))) {
                c.3 += 1;
            }
        }
        let mut all: Vec<_> = all.into_values().map(|c| ((c.0 / c.2 as f32, c.1 / c.2 as f32), c.2, c.3)).collect();
        all.sort_by(|a, b| (b.1 + 2 * b.2).cmp(&(a.1 + 2 * a.2)).then(a.0 .0.total_cmp(&b.0 .0)));
        let mut out: Vec<(P, usize, usize)> = vec![];
        for c in all {
            if out.len() < n && out.iter().all(|o| dist(o.0, c.0) > 260.0) {
                out.push(c);
            }
        }
        out
    }
}

const LUGGAGE: [Rgb; 5] =
    [[0.48, 0.20, 0.16], [0.20, 0.28, 0.42], [0.42, 0.34, 0.22], [0.24, 0.36, 0.28], [0.22, 0.21, 0.24]];

/// The color of blood `age` ticks old: red, then dark, then brown.
fn blood(kind: Kind, age: i32) -> Rgb {
    if kind == Kind::Ichor {
        return DEAD;
    }
    let days = age.max(0) as f32 / DAY;
    if days < 1.0 {
        mix(FRESH, DRY, days)
    } else {
        mix(DRY, OLD, (days - 1.0) / 5.0)
    }
}

/// `there`: how much of the ground it covers; `wet`: how much it shines.
#[allow(clippy::too_many_arguments)]
fn put_decal(to: &mut Vec<f32>, pic: u8, at: P, high: f32, angle: f32, size: f32, c: Rgb, there: f32, wet: f32) {
    if to.len() >= MOST_DECALS * FLOATS {
        return;
    }
    Live::put(to, at, angle, size, [c[0], c[1], c[2], there], [f32::from(pic), wet, 0.0, 0.0]);
    let k = to.len() - FLOATS + 7;
    to[k] = high;
}

/// `how`: 0 thin smoke from a chimney, 1 a flame, 2 the smoke of a fire.
pub(super) fn put_puff(to: &mut Vec<f32>, at: P, high: f32, how: f32, phase: f32, strong: f32, size: f32) {
    if to.len() >= MOST_PUFFS * FLOATS {
        return;
    }
    Live::put(to, at, 0.0, 1.0, [1.0; 4], [how, phase, strong, size]);
    let k = to.len() - FLOATS + 7;
    to[k] = high;
}

/// One of [`thing`], upright or on its side.
fn put_thing(out: &mut Drawn, what: usize, at: P, high: f32, angle: f32, col: Rgb, fell: bool) {
    let to = &mut out.things[what];
    if to.len() >= MOST_THINGS * FLOATS {
        out.left_out += 1;
        return;
    }
    let (s, c) = angle.sin_cos();
    let m = if fell {
        // (over on its back: what was up points north of where it faced)
        [c, s, 0.0, at.0, 0.0, 0.0, -1.0, high + 0.22, -s, c, 0.0, -at.1]
    } else {
        [c, 0.0, s, at.0, 0.0, 1.0, 0.0, high, -s, 0.0, c, -at.1]
    };
    to.extend_from_slice(&m);
    to.extend_from_slice(&[1.0, 1.0, 1.0, 1.0, col[0], col[1], col[2], 2.0]);
}
