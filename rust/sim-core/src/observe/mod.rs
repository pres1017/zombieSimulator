//! Watching a run (Phase 3 D3, docs/engine-phase3-d.md): what an app, a viewer or a tool needs to
//! show it, whether it is being played or was played long ago.
//!
//! - [`live`]: beside a run in play;
//! - [`play`]: a recorded run played back, at any speed, forward and back;
//! - [`session`]: the same playback asked for and answered in JSON, for whoever is not Rust.
//!
//! Both tell the same thing in the same words: an [`Update`], first everything there is to see
//! through a [`Lens`], then what is different. Whoever draws it need not know which it is.
//!
//! Nothing here can change a run: what watches one is only ever given `&Run`, and the engine reads
//! nothing of what is noted for them (`tests/observe.rs` holds it to that).

pub mod live;
pub mod play;
pub mod session;

use std::collections::BTreeSet;

pub use crate::history::kinds::{weight, Weight};
use crate::history::record::{state, OUT};
pub use crate::history::view::{Area, Event};
use crate::history::What;
pub use live::{fright, Observer};
pub use play::Player;
pub use session::Session;

/// A value the past does not say: what someone is doing, their floor, their room.
pub const NOT_NOTED: i8 = -1;
/// In a [`Figure`]'s `s`, of the undead: it crawls.
pub const CRAWLS: u8 = 128;

/// One person, or one of the undead, as there is to be seen of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Figure {
    pub who: i32,
    /// A building, [`OUT`], or -2 - the vehicle.
    pub at: i32,
    /// m; in a run played back to the middle of a square ([`crate::history::record::CELL_M`], and
    /// five times that for the undead), or the building's place.
    pub x: f32,
    pub y: f32,
    /// How they are: the bits of [`state`], and [`CRAWLS`].
    pub s: u8,
    /// What someone is doing (`decide::action_name`), or how one of the undead is; live only.
    pub act: i8,
    /// Live only.
    pub floor: i8,
    pub room: i16,
}

impl Figure {
    fn is(&self, bit: u8) -> bool {
        self.s & bit != 0
    }

    /// To be met with in the county, on their feet or not.
    pub fn here(&self) -> bool {
        !self.is(state::GONE)
    }

    fn moved(&self, was: &Figure, grain: f32) -> bool {
        (self.at, self.s, self.act, self.floor, self.room) != (was.at, was.s, was.act, was.floor, was.room)
            || (self.x - was.x).abs() > grain
            || (self.y - was.y).abs() > grain
    }
}

/// A building.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct House {
    pub b: i32,
    /// The bits of [`crate::history::record::house`].
    pub s: u8,
    /// The living and the undead in it.
    pub living: i32,
    pub undead: i32,
    /// The undead at its doors, and what its doors still hold; live only, else -1.
    pub pressing: i32,
    pub hp: i32,
}

/// Everyone, counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Census {
    pub tick: i64,
    /// Alive in the county, and not infected.
    pub healthy: i64,
    pub infected: i64,
    /// Out of the county, whatever became of them there.
    pub gone: i64,
    pub dead: i64,
    pub undead: i64,
    /// Of the dead, those who are among the undead now: the others lie still.
    pub risen: i64,
    /// Of the living in the county: who knows that something is wrong, is outdoors on foot, is in
    /// a vehicle.
    pub aware: i64,
    pub on_foot: i64,
    pub driving: i64,
}

/// A loud noise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sound {
    pub t: i64,
    pub x: f32,
    pub y: f32,
    /// How far it carries, m.
    pub range: f32,
    /// Which of the configuration's `sound` it is, in their order.
    pub kind: i32,
}

/// A corner someone turned on their way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    pub t: i64,
    pub who: i32,
    pub x: f32,
    pub y: f32,
}

/// Which part of the world to look at.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Scope {
    #[default]
    All,
    Area(Area),
    /// These people, wherever they are, and what they became.
    People(BTreeSet<i32>),
    /// Everything this near to someone, going along with them (and with what they became), m.
    Around(i32, f64),
}

/// What to look at, and how closely. None of it is anything to the run.
#[derive(Debug, Clone, PartialEq)]
pub struct Lens {
    /// Ticks from one update to the next.
    pub every: i64,
    pub scope: Scope,
    /// Whose place has changed by no more than this need not be told of, m.
    pub grain: f32,
    pub people: bool,
    pub undead: bool,
    pub houses: bool,
    /// What happened, from this weight up.
    pub events: Option<Weight>,
    /// Sounds heard at least this far away; live only.
    pub sounds: Option<f32>,
    /// The corners people turned between two updates; live only.
    pub corners: bool,
}

impl Default for Lens {
    fn default() -> Lens {
        Lens {
            every: 1,
            scope: Scope::All,
            grain: 0.0,
            people: true,
            undead: true,
            houses: true,
            events: Some(Weight::Life),
            sounds: None,
            corners: false,
        }
    }
}

/// How the world looks at the start of a tick, or what is different since the last look.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Update {
    pub tick: i64,
    /// Everything in sight; otherwise only what has changed.
    pub whole: bool,
    /// Nobody's place was noted at this moment, or it cannot be read: there is only what happened.
    pub blank: bool,
    /// Of the whole county, whatever the lens is on.
    pub census: Census,
    pub people: Vec<Figure>,
    /// Out of the lens now, though still somewhere.
    pub people_left: Vec<i32>,
    pub undead: Vec<Figure>,
    /// Out of the lens, or no more.
    pub undead_left: Vec<i32>,
    pub houses: Vec<House>,
    pub houses_left: Vec<i32>,
    /// Since the last update; none after a jump or a step back.
    pub events: Vec<Event>,
    /// Lines written while nobody looked, and gone from the run since.
    pub missed: u64,
    pub sounds: Vec<Sound>,
    pub corners: Vec<Corner>,
}

/// What there is to look at: a run, or a moment of the past.
trait World {
    fn tick(&self) -> i64;
    fn people(&self) -> usize;
    fn person(&self, p: usize) -> Figure;
    fn undead(&self) -> usize;
    fn one_of_undead(&self, z: usize) -> Figure;
    /// Whom one of the undead was, or -1.
    fn was(&self, z: usize) -> i32;
    fn houses(&self) -> usize;
    fn place(&self, b: usize) -> (f32, f32);
    /// What is not to be seen from the figures: its bits, the pressing, and what its doors hold.
    fn house(&self, b: usize) -> (u8, i32, i32);
}

const NOBODY: i32 = -1;

/// What was last told of whom: the one memory behind every update, live or not.
#[derive(Default)]
struct Told {
    people: Vec<Figure>,
    undead: Vec<Figure>,
    houses: Vec<House>,
    begun: bool,
}

fn unseen(who: i32) -> Figure {
    Figure { who: NOBODY - who, at: OUT, x: 0.0, y: 0.0, s: 0, act: 0, floor: 0, room: 0 }
}

/// Bring what was told up to what is, and say what is different.
fn differ(told: &mut Vec<Figure>, now: impl Iterator<Item = (Figure, bool)>, grain: f32) -> (Vec<Figure>, Vec<i32>) {
    let (mut new, mut left) = (vec![], vec![]);
    let mut n = 0;
    for (k, (f, seen)) in now.enumerate() {
        n = k + 1;
        if k == told.len() {
            told.push(unseen(k as i32));
        }
        let was = &mut told[k];
        let knew = was.who >= 0;
        if seen && (!knew || f.moved(was, grain)) {
            *was = f;
            new.push(f);
        } else if knew && !seen {
            *was = unseen(k as i32);
            left.push(k as i32);
        }
    }
    // (gone back to before they rose)
    left.extend(told.drain(n..).filter(|f| f.who >= 0).map(|f| f.who));
    (new, left)
}

impl Told {
    /// Look through the lens. Nothing told so far: everything in it.
    fn look(&mut self, w: &impl World, lens: &Lens) -> Update {
        let whole = !std::mem::replace(&mut self.begun, true);
        let mut c = Census { tick: w.tick(), ..Census::default() };
        let area = centre(w, &lens.scope);
        let near = |x: f32, y: f32| area.is_none_or(|a| (f64::from(x) - a.x).hypot(f64::from(y) - a.y) <= a.r);
        let theirs = |p: i32| match &lens.scope {
            Scope::People(of) => of.contains(&p),
            _ => true,
        };
        let mut inside = vec![[0i32; 2]; if lens.houses { w.houses() } else { 0 }];
        let mut enter = |f: &Figure, k: usize| {
            if let Some(n) = usize::try_from(f.at).ok().and_then(|b| inside.get_mut(b)) {
                n[k] += 1;
            }
        };
        let people = (0..w.people()).map(|p| {
            let f = w.person(p);
            c.count(&f);
            if !f.is(state::DEAD | state::GONE) {
                enter(&f, 0);
            }
            (f, theirs(f.who) && (area.is_none() || f.here() && near(f.x, f.y)))
        });
        let mut out = Update { tick: w.tick(), whole, ..Update::default() };
        if lens.people {
            (out.people, out.people_left) = differ(&mut self.people, people, lens.grain);
        } else {
            people.for_each(drop);
        }
        let undead = (0..w.undead()).map(|z| {
            let f = w.one_of_undead(z);
            let up = !f.is(state::DEAD);
            if up {
                c.undead += 1;
                c.risen += i64::from(w.was(z) >= 0);
                enter(&f, 1);
            }
            (f, up && theirs(w.was(z)) && near(f.x, f.y))
        });
        if lens.undead {
            (out.undead, out.undead_left) = differ(&mut self.undead, undead, lens.grain);
        } else {
            undead.for_each(drop);
        }
        out.census = c;
        for (b, n) in inside.iter().enumerate() {
            let (x, y) = w.place(b);
            let (s, pressing, hp) = w.house(b);
            let h = House { b: b as i32, s, living: n[0], undead: n[1], pressing, hp };
            // (who looks at people has no use for the houses they are not in)
            let seen = near(x, y) && !matches!(lens.scope, Scope::People(_));
            if b == self.houses.len() {
                self.houses.push(House { b: NOBODY, ..h });
            }
            if seen && self.houses[b] != h {
                self.houses[b] = h;
                out.houses.push(h);
            } else if !seen && self.houses[b].b != NOBODY {
                self.houses[b].b = NOBODY; // to be told of again when it is back in sight
                out.houses_left.push(b as i32);
            }
        }
        out
    }
}

impl Census {
    fn count(&mut self, f: &Figure) {
        match () {
            _ if f.is(state::GONE) => self.gone += 1,
            _ if f.is(state::DEAD) => self.dead += 1,
            _ => {
                *if f.is(state::INFECTED) { &mut self.infected } else { &mut self.healthy } += 1;
                self.aware += i64::from(f.is(state::AWARE));
                self.on_foot += i64::from(f.at == OUT);
                self.driving += i64::from(f.at < OUT);
            }
        }
    }
}

/// The part of the county a lens is on; None: all of it, or it goes by who they are.
fn centre(w: &impl World, scope: &Scope) -> Option<Area> {
    match *scope {
        Scope::All | Scope::People(_) => None,
        Scope::Area(a) => Some(a),
        Scope::Around(p, r) => {
            let Some(k) = usize::try_from(p).ok().filter(|&p| p < w.people()) else {
                return Some(Area { x: 0.0, y: 0.0, r: -1.0 }); // near nobody is nowhere
            };
            let mut f = w.person(k);
            if f.is(state::DEAD) {
                // (the last of them, as they rise only once)
                let up = (0..w.undead()).rev().find(|&z| w.was(z) == p).map(|z| w.one_of_undead(z));
                f = up.unwrap_or(f);
            }
            Some(Area { x: f64::from(f.x), y: f64::from(f.y), r })
        }
    }
}

impl Lens {
    /// Is an update due at this tick?
    pub fn due(&self, tick: i64) -> bool {
        tick % self.every.max(1) == 0
    }

    /// Is a line of the log one to tell of? `at`: where the lens is now ([`centre`]); `places`:
    /// where each building is.
    fn shows(&self, e: &Event, at: Option<Area>, place: impl Fn(usize) -> Option<(f32, f32)>) -> bool {
        if self.events.is_none_or(|w| weight(&e.kind) < w) {
            return false;
        }
        match &self.scope {
            Scope::All => true,
            Scope::People(of) => e.names(&of.iter().map(|&p| (What::Person, i64::from(p))).collect::<Vec<_>>()),
            Scope::Around(p, _) if e.names(&[(What::Person, i64::from(*p))]) => true,
            Scope::Around(..) | Scope::Area(_) => {
                let xy = match (e.says["x"].as_f64(), e.says["y"].as_f64()) {
                    (Some(x), Some(y)) => Some((x, y)),
                    _ => e.says["bld"].as_u64().and_then(|b| place(b as usize)).map(|p| (p.0.into(), p.1.into())),
                };
                // what is said of no place is said to everyone
                match (at, xy) {
                    (Some(a), Some((x, y))) => (x - a.x).hypot(y - a.y) <= a.r,
                    _ => weight(&e.kind) == Weight::County,
                }
            }
        }
    }
}
