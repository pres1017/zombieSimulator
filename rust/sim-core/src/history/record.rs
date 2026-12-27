//! Writing the past down while it happens: after every tick, what is different from the tick
//! before. It only looks: nothing in the engine reads what is here, and a run that is not recorded
//! is the same run (`tests/history.rs` holds it to that).
//!
//! What is kept is where people and the undead are, whom they are with and what state they are
//! in, each time it changes; who saw what the log tells of; who learned of whose death; and which
//! lines of the log are about whom. A day begins with everyone's place ([`Frame`]), so that no
//! question about it needs the days before.

use std::ops::Range;

use xxhash_rust::xxh3::Xxh3Default;

use super::kinds::{self, What};
use crate::state::generated::Sim;
use crate::tick::recovery;

const M_INSIDE: i8 = 0;
const M_ESCAPED: i8 = 3;
/// Somewhere outdoors on foot; -2 - v: in vehicle v.
pub const OUT: i32 = -1;
/// The side of a square people outdoors are noted in, m.
pub const CELL_M: f64 = 10.0;
/// The same for the undead, in the unit above.
const UNDEAD_CELL: i16 = 5;

/// How someone is, as bits.
pub mod state {
    pub const DEAD: u8 = 1;
    /// Out of the county.
    pub const GONE: u8 = 2;
    pub const INFECTED: u8 = 4;
    /// Knows that they were bitten.
    pub const KNOWS_BITTEN: u8 = 8;
    /// Knows that something is wrong.
    pub const AWARE: u8 = 16;
    /// On the way of an ordinary day: to work, to school, home.
    pub const ROUND: u8 = 32;
    pub const ISOLATED: u8 = 64;
    /// Knows of the outbreak and lives ordinary days again.
    pub const RECOVERED: u8 = 128;
}
/// How a building is, as bits.
pub mod house {
    pub const POWER: u8 = 1;
    pub const BREACHED: u8 = 2;
    pub const GENERATOR: u8 = 4;
}

/// Where someone is from tick `t` on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Row {
    pub t: i32,
    pub who: i32,
    /// A building, [`OUT`], or -2 - the vehicle.
    pub at: i32,
    /// In [`CELL_M`]; 0 indoors.
    pub x: i16,
    pub y: i16,
    pub s: u8,
    /// What they were doing (`decide::action_name`); 0 for the undead.
    pub act: u8,
}

impl Row {
    /// As it is kept from tick to tick: what alone makes no new row left out. A frame made from
    /// the state is then the frame the rows lead up to, and a run carried on from a save goes on
    /// writing the same history.
    pub(crate) fn settled(self) -> Row {
        Row { t: 0, s: self.s & !state::ROUND, act: 0, ..self }
    }
}

/// Where everyone is at one moment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub people: Vec<Row>,
    pub group: Vec<i32>,
    pub undead: Vec<Row>,
    /// Who each of the undead was, or -1.
    pub was: Vec<i32>,
    pub houses: Vec<u8>,
}

/// A line of the log and someone or something it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ref {
    pub what: What,
    pub id: u32,
    /// Counted from the day's first line.
    pub line: u32,
}

/// Someone who was there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Witness {
    pub line: u32,
    pub who: i32,
    /// In the same room or in the street with them; otherwise somewhere on the same floor.
    pub saw: bool,
}

/// How someone knows of a death.
pub const WAS_THERE: i32 = -2;
pub const FOUND_OUT: i32 = -1;

/// `who` knows from tick `t` that `dead` is; `by`: from whom, or one of the above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Learned {
    pub t: i32,
    pub who: i32,
    pub dead: i32,
    pub by: i32,
}

/// What was noted of one day, or of a part of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Day {
    /// The ticks it covers.
    pub from: i64,
    pub to: i64,
    /// How things stood at the start of `from`.
    pub start: Frame,
    pub people: Vec<Row>,
    pub undead: Vec<Row>,
    /// (tick, person, group or -1)
    pub group: Vec<[i32; 3]>,
    /// (tick, one of the undead, who they were)
    pub risen: Vec<[i32; 3]>,
    /// (tick, building, how it is)
    pub houses: Vec<[i32; 3]>,
    pub learned: Vec<Learned>,
    pub seen: Vec<Witness>,
    pub refs: Vec<Ref>,
}

impl Day {
    /// Nearly a name for what is in it (the start follows from the days before and is left out).
    pub(crate) fn sum(&self, sum: &mut Xxh3Default) {
        let mut put = |v: i64| sum.update(&v.to_le_bytes());
        [self.from, self.to].into_iter().for_each(&mut put);
        for r in self.people.iter().chain(&self.undead) {
            put(i64::from(r.t) << 32 | i64::from(r.who as u32));
            put(i64::from(r.at));
            put(i64::from(r.x) << 32 | i64::from(r.y) << 16 | i64::from(r.s) << 8 | i64::from(r.act));
        }
        self.group.iter().chain(&self.risen).chain(&self.houses).flatten().for_each(|&v| put(i64::from(v)));
        self.learned.iter().flat_map(|x| [x.t, x.who, x.dead, x.by]).for_each(|v| put(i64::from(v)));
        self.seen.iter().for_each(|x| put(i64::from(x.line) << 32 | i64::from(x.who) << 1 | i64::from(x.saw)));
    }
}

impl Frame {
    /// Everyone as they are now.
    pub fn of(s: &Sim) -> Frame {
        let undead_n = s.Z.n as usize;
        Frame {
            people: (0..s.H.n as usize).map(|p| person(s, p, 0).settled()).collect(),
            group: s.H.group.data.clone(),
            undead: (0..undead_n).map(|z| undead(s, z, 0)).collect(),
            was: s.Z.person.data[..undead_n].to_vec(),
            houses: (0..s.b_breached.data.len()).map(|b| house_of(s, b)).collect(),
        }
    }

    /// Bring it up to the end of what `d` says.
    fn apply(&mut self, d: &Day) {
        for r in &d.risen {
            let z = r[1] as usize;
            if self.undead.len() <= z {
                let none = |k: usize| Row { who: k as i32, at: OUT, s: state::DEAD, ..Row::default() };
                self.undead.extend((self.undead.len()..=z).map(none));
                self.was.resize(z + 1, -1);
            }
            self.was[z] = r[2];
        }
        d.people.iter().for_each(|r| self.people[r.who as usize] = r.settled());
        d.undead.iter().for_each(|r| self.undead[r.who as usize] = r.settled());
        d.group.iter().for_each(|r| self.group[r[1] as usize] = r[2]);
        d.houses.iter().for_each(|r| self.houses[r[1] as usize] = r[2] as u8);
    }
}

fn cell(x: f32) -> i16 {
    (f64::from(x) / CELL_M).floor() as i16
}

/// Where someone is: a building, [`OUT`], or -2 - their vehicle.
pub(crate) fn at_of(s: &Sim, p: usize) -> i32 {
    match (s.H.veh.data[p], s.H.b.data[p]) {
        (v, _) if v >= 0 => -2 - v,
        (_, b) if b >= 0 => b,
        _ => OUT,
    }
}

/// How someone is, as the bits of [`state`].
pub(crate) fn bits_of(s: &Sim, p: usize) -> u8 {
    let h = &s.H;
    let flags = [
        (state::DEAD, !h.alive.data[p]),
        (state::GONE, h.mode.data[p] == M_ESCAPED),
        (state::INFECTED, h.infected.data[p]),
        (state::KNOWS_BITTEN, h.infected.data[p] && h.knows_bitten.data[p]),
        (state::AWARE, h.aware.data[p]),
        (state::ROUND, h.moving.data[p] && s.actions.commute.data[p]),
        (state::ISOLATED, s.actions.isolated.data[p]),
        (state::RECOVERED, h.aware.data[p] && recovery::life(s, p) == recovery::ORDINARY),
    ];
    flags.iter().fold(0, |a, f| if f.1 { a | f.0 } else { a })
}

fn person(s: &Sim, p: usize, t: i32) -> Row {
    let h = &s.H;
    let at = at_of(s, p);
    let act = h.action.data[p].max(0) as u8;
    let (x, y) = if at >= 0 { (0, 0) } else { (cell(h.x.data[p]), cell(h.y.data[p])) };
    Row { t, who: p as i32, at, x, y, s: bits_of(s, p), act }
}

fn undead(s: &Sim, z: usize, t: i32) -> Row {
    let v = &s.Z;
    let s = if v.alive.data[z] { 0 } else { state::DEAD };
    let mid = |c: i16| c.div_euclid(UNDEAD_CELL) * UNDEAD_CELL + UNDEAD_CELL / 2;
    let (at, x, y) = match v.b.data[z] {
        b if b >= 0 => (b, 0, 0),
        _ => (OUT, mid(cell(v.x.data[z])), mid(cell(v.y.data[z]))),
    };
    Row { t, who: z as i32, at, x, y, s, act: 0 }
}

pub fn house_of(s: &Sim, b: usize) -> u8 {
    u8::from(s.util.b_power.data[b]) * house::POWER
        + u8::from(s.b_breached.data[b]) * house::BREACHED
        + u8::from(s.b_gen_on.data[b]) * house::GENERATOR
}

/// The square kilometer something happened in, on a county `width` m wide.
pub fn square(x: f64, y: f64, width: f64) -> u32 {
    let per_row = (width / 1000.0).ceil() as u32 + 1;
    (y.max(0.0) / 1000.0) as u32 * per_row + ((x.max(0.0) / 1000.0) as u32).min(per_row - 1)
}

/// The history not yet written, held by the run while it is played.
#[derive(Debug, Clone)]
pub struct Recorder {
    now: Frame,
    /// Lines of the log looked at so far, counted from the start of the run, and up to the last
    /// save.
    lines: i64,
    saved_lines: i64,
    day: Day,
}

impl Recorder {
    /// Start writing down from here, between two ticks. `log`: the lines not saved yet (the
    /// first of a run are there before its first tick).
    pub fn new(s: &Sim, log: &[String]) -> Recorder {
        let now = Frame::of(s);
        let mut day = Day { from: s.tick, to: s.tick, start: now.clone(), ..Day::default() };
        log.iter().enumerate().for_each(|(k, l)| refs(l, k as u32, s.world.width, &mut day.refs));
        Recorder { now, lines: s.log.n, saved_lines: s.log.n - log.len() as i64, day }
    }

    /// The ticks recorded and not yet written.
    pub fn span(&self) -> Range<i64> {
        self.day.from..self.day.to
    }

    /// After a tick: what changed in it. `log`: the lines still held by the run.
    pub(crate) fn after_tick(&mut self, s: &Sim, log: &[String]) {
        let t = s.tick - 1; // the tick it happened in, as its lines say
        let ti = t as i32;
        let d = &mut self.day;
        for p in 0..self.now.people.len() {
            let r = person(s, p, ti);
            let old = &mut self.now.people[p];
            // (on foot or driving, every tick shows how far they have come)
            if r.settled() != *old {
                *old = r.settled();
                d.people.push(r);
            }
            let g = s.H.group.data[p];
            if g != self.now.group[p] {
                self.now.group[p] = g;
                d.group.push([ti, p as i32, g]);
            }
        }
        for z in 0..s.Z.n as usize {
            let r = undead(s, z, ti);
            if z == self.now.undead.len() {
                let was = s.Z.person.data[z];
                self.now.undead.push(r.settled());
                self.now.was.push(was);
                d.risen.push([ti, z as i32, was]);
                d.undead.push(r);
                continue;
            }
            let old = &mut self.now.undead[z];
            if r.settled() != *old {
                *old = r.settled();
                d.undead.push(r);
            }
        }
        for (b, old) in self.now.houses.iter_mut().enumerate() {
            let h = house_of(s, b);
            if h != *old {
                *old = h;
                d.houses.push([ti, b as i32, i32::from(h)]);
            }
        }
        let new = (s.log.n - self.lines) as usize;
        for (k, l) in log[log.len() - new..].iter().enumerate() {
            refs(l, (self.lines + k as i64 - self.saved_lines) as u32, s.world.width, &mut d.refs);
        }
        self.lines = s.log.n;
        d.to = s.tick;
    }

    /// `who` has learned that `dead` is.
    pub(crate) fn learned(&mut self, t: i64, who: i64, dead: usize, by: i32) {
        self.day.learned.push(Learned { t: t as i32, who: who as i32, dead: dead as i32, by });
    }

    /// Who was there when what the line just logged tells of happened: where person `p` is (or
    /// was, if it killed them), those awake on the same floor, or near them outdoors.
    pub(crate) fn seen(&mut self, s: &Sim, p: usize, not: &[i64]) {
        let h = &s.H;
        let line = (s.log.n - 1 - self.saved_lines) as u32;
        let (b, fl, x, y) = (h.b.data[p], h.floor.data[p], h.x.data[p], h.y.data[p]);
        let room = s.interiors.h.data.get(p).copied().unwrap_or(-1);
        for q in 0..h.n as usize {
            if h.b.data[q] != b || q == p || !h.alive.data[q] || h.asleep.data[q] || h.mode.data[q] == M_ESCAPED {
                continue;
            }
            let saw = if b >= 0 {
                if h.mode.data[q] != M_INSIDE || h.floor.data[q] != fl {
                    continue;
                }
                let k = s.interiors.h.data.get(q).copied().unwrap_or(-1);
                k == room || k < 0 || room < 0
            } else {
                if (h.x.data[q] - x).hypot(h.y.data[q] - y) > 80.0 {
                    continue;
                }
                true
            };
            if !not.contains(&(q as i64)) {
                self.day.seen.push(Witness { line, who: q as i32, saw });
            }
        }
    }

    /// What is held, a day at a time (day = tick / `per_day`). `lines`: which lines of the log
    /// each day has, counted from the last save.
    pub fn days(&self, per_day: i64, lines: &[(i64, Range<u32>)]) -> Vec<(i64, Day)> {
        let d = &self.day;
        let mut out = vec![];
        let mut start = d.start.clone();
        let mut from = d.from;
        while from < d.to {
            let day = from.div_euclid(per_day);
            let to = d.to.min((day + 1) * per_day);
            let (a, z) = (from as i32, to as i32);
            let its = lines.iter().find(|l| l.0 == day).map_or(0..0, |l| l.1.clone());
            let of = |v: &[[i32; 3]]| v.iter().filter(|r| (a..z).contains(&r[0])).copied().collect::<Vec<_>>();
            let rows = |v: &[Row]| v[v.partition_point(|r| r.t < a)..v.partition_point(|r| r.t < z)].to_vec();
            let part = Day {
                from,
                to,
                people: rows(&d.people),
                undead: rows(&d.undead),
                group: of(&d.group),
                risen: of(&d.risen),
                houses: of(&d.houses),
                learned: d.learned.iter().filter(|r| (a..z).contains(&r.t)).copied().collect(),
                seen: d
                    .seen
                    .iter()
                    .filter(|w| its.contains(&w.line))
                    .map(|w| Witness { line: w.line - its.start, ..*w })
                    .collect(),
                refs: d
                    .refs
                    .iter()
                    .filter(|r| its.contains(&r.line))
                    .map(|r| Ref { line: r.line - its.start, ..*r })
                    .collect(),
                start: if to < d.to { start.clone() } else { std::mem::take(&mut start) },
            };
            if to < d.to {
                start.apply(&part);
            }
            out.push((day, part));
            from = to;
        }
        out
    }

    /// It is written: begin again from here.
    pub(crate) fn written(&mut self) {
        let t = self.day.to;
        self.saved_lines = self.lines;
        self.day = Day { from: t, to: t, start: self.now.clone(), ..Day::default() };
    }
}

/// Everything a line is about.
fn refs(line: &str, n: u32, width: f64, out: &mut Vec<Ref>) {
    let mut kind = "";
    let (mut x, mut y, mut housed) = (None, None, false);
    let first = out.len();
    for (key, v) in kinds::fields(line) {
        match key {
            "k" => kind = v.trim_matches('"'),
            "x" => x = v.parse::<f64>().ok(),
            "y" => y = v.parse::<f64>().ok(),
            _ => {}
        }
        let Some(Some(what)) = kinds::role(kind, key) else { continue };
        if what == What::Building && !kinds::happened_there(kind, key) {
            continue;
        }
        for id in kinds::numbers(v).filter(|&i| i >= 0) {
            housed |= what == What::Building;
            let r = Ref { what, id: id as u32, line: n };
            if !out[first..].contains(&r) {
                out.push(r);
            }
        }
    }
    if let (Some(x), Some(y), false) = (x, y, housed) {
        out.push(Ref { what: What::Square, id: square(x, y, width), line: n });
    }
}
