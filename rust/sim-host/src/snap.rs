//! How everyone stands after a tick, copied out for the screen: whole, so that any may be left
//! out, and in plain columns, so that a copy costs next to nothing.

use sim_core::history::record::state;
use sim_core::history::View;
use sim_core::observe::{Census, Figure, Lens, Observer, Update, CRAWLS};
use sim_core::save::error::SaveError;
use std::sync::Arc;

use sim_core::tick::blows::Clash;
use sim_core::tick::{Heard, Run};

use crate::map::Map;
use crate::marks::{Marks, Noter};

/// People or the undead, by number.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Figures {
    pub x: Vec<f32>,
    pub y: Vec<f32>,
    /// A building, -1 outdoors, or -2 - the vehicle.
    pub at: Vec<i32>,
    /// `sim_core::history::record::state` and `observe::CRAWLS`.
    pub s: Vec<u8>,
    /// What each is doing (`decide::action_name`; for the undead how they are).
    pub act: Vec<i8>,
    /// The floor they are on, and which of its rooms they are in (`sim_core::tick::rooms`), or -1.
    /// Whoever died indoors keeps the room they died in.
    pub floor: Vec<i8>,
    pub room: Vec<i16>,
}

impl Figures {
    fn put(&mut self, f: &Figure) {
        let k = f.who as usize;
        if k >= self.x.len() {
            self.x.resize(k + 1, 0.0);
            self.y.resize(k + 1, 0.0);
            self.at.resize(k + 1, -1);
            self.s.resize(k + 1, state::DEAD);
            self.act.resize(k + 1, 0);
            self.floor.resize(k + 1, 0);
            self.room.resize(k + 1, -1);
        }
        if f.room >= 0 || f.s & state::DEAD == 0 || f.at != self.at[k] {
            self.room[k] = f.room;
        }
        (self.act[k], self.floor[k]) = (f.act, f.floor);
        (self.x[k], self.y[k], self.at[k], self.s[k]) = (f.x, f.y, f.at, f.s);
    }

    fn copy(&mut self, o: &Figures) {
        self.x.clone_from(&o.x);
        self.y.clone_from(&o.y);
        self.at.clone_from(&o.at);
        self.s.clone_from(&o.s);
        self.act.clone_from(&o.act);
        self.floor.clone_from(&o.floor);
        self.room.clone_from(&o.room);
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cars {
    pub x: Vec<f32>,
    pub y: Vec<f32>,
    /// 0 parked, 1 moving, 2 stuck, 3 off the road, 4 abandoned.
    pub s: Vec<i8>,
    /// 0 a car, 1 a pickup, 2 a truck.
    pub kind: Vec<i8>,
    /// The building it is parked at, or -1.
    pub b: Vec<i32>,
}

/// The state of the county at the start of `tick`.
#[derive(Debug, Clone, Default)]
pub struct Snap {
    pub tick: i64,
    /// Minutes since midnight of day 0.
    pub minute: f64,
    pub census: Census,
    pub people: Figures,
    pub asleep: Vec<bool>,
    /// `s` has DEAD for those that are no more.
    pub undead: Figures,
    /// Whom each of the undead was, or -1.
    pub was: Vec<i32>,
    /// As what each of them got up: 0 one of the many, 1 a brute, 2 a howler, 3 a lurker, 4 a runner.
    pub variant: Vec<i8>,
    /// The tick each of them was put down in; [`i32::MIN`]: it was not, or nobody knows any more when.
    pub fell: Vec<i32>,
    pub cars: Cars,
    /// Four bytes a building: how it is (`record::house`, [`DARK`]), the living, the undead in it, the
    /// undead at its doors (255: that many or more).
    pub houses: Vec<u8>,
    /// How much is left on the shelves of each shop: 255 as on an ordinary day. In other buildings
    /// whether there is anything to eat.
    pub stock: Vec<u8>,
    /// How far each building is boarded up: 0 as it was built, 255 all that can be done.
    pub boards: Vec<u8>,
    /// How each town fares: 0 ordinary life, 1 the outbreak is known, 2 recovering.
    pub towns: Vec<u8>,
    /// What happened up to now that left something behind.
    pub marks: Marks,
    /// The fights of the tick that ended with this, blow by blow. None in a run that was just opened.
    pub clashes: Arc<Vec<Clash>>,
    /// The undead whom a noise of those fights turned within the tick, by number, with the one each goes
    /// after and the share of the tick at which it set off.
    pub startled: Vec<Heard>,
    /// Those it turned that had walked already and go after it in the next tick, likewise.
    pub turned: Vec<Heard>,
}

impl Snap {
    /// One of the undead is no more: where they were put down is where they lie.
    fn lies(&mut self, run: &Run, z: usize) {
        let s = &run.sim().Z;
        self.fell.resize(self.fell.len().max(z + 1), i32::MIN);
        if self.fell[z] == i32::MIN {
            // (the tick just worked out, as the log and the past have it)
            self.fell[z] = (run.sim().tick - 1) as i32;
        }
        self.undead.put(&Figure {
            who: z as i32,
            at: s.b.data[z].max(-1),
            x: s.x.data[z],
            y: s.y.data[z],
            s: state::DEAD | if s.crawl.data[z] { CRAWLS } else { 0 },
            act: s.state.data[z],
            floor: s.floor.data[z],
            room: run.sim().interiors.z.data.get(z).copied().unwrap_or(-1),
        });
    }
}

/// So many times as strong as it was built a building gets by being boarded up (`tick::ongoing`).
const STRONGEST: f32 = 2.5;
/// No light in it by night: whoever is there hides, or keeps it dark, or all of them sleep. As the
/// engine reckons what the undead can see of it (`emit.rs`).
pub const DARK: u8 = 64;

/// The buildings with people in them that show no light by night.
fn dark(run: &Run) -> Vec<usize> {
    use sim_core::tick::decide::{A_BUNKER, A_FREEZE, A_HIDE};
    let s = run.sim();
    let h = &s.H;
    // (0: nobody there; 1: somebody asleep; 2: somebody up; 3: somebody hides)
    let mut how = vec![0u8; s.world.b.x.data.len()];
    for i in 0..h.n as usize {
        let Ok(b) = usize::try_from(h.b.data[i]) else { continue };
        if h.alive.data[i] && h.mode.data[i] == 0 {
            let one = match () {
                _ if [A_HIDE, A_BUNKER, A_FREEZE].contains(&h.action.data[i]) => 3,
                _ if h.asleep.data[i] => 1,
                _ => 2,
            };
            how[b] = how[b].max(one);
        }
    }
    for (_, g) in &s.social.groups.0 {
        if let Some(k) = usize::try_from(g.base_b).ok().and_then(|b| how.get_mut(b)).filter(|k| g.quiet && **k > 0) {
            *k = 3;
        }
    }
    how.iter().enumerate().filter(|(_, k)| **k == 1 || **k == 3).map(|(b, _)| b).collect()
}

fn share(left: f64, full: f64) -> u8 {
    (left / full.max(1e-6) * 255.0).clamp(0.0, 255.0) as u8
}

/// Follows a run and keeps its state as a [`Snap`] has it.
pub struct Eyes {
    observer: Observer,
    now: Snap,
    noter: Noter,
}

impl Eyes {
    pub fn new(run: &Run, map: &Map) -> Eyes {
        let lens = Lens { events: Some(sim_core::observe::Weight::Life), ..Lens::default() };
        let mut e = Eyes { observer: Observer::new(run, lens), now: Snap::default(), noter: Noter::default() };
        e.now.houses = vec![0; map.houses.len() * 4];
        e.now.towns = vec![0; map.towns.len()];
        e.look(run);
        e
    }

    /// What happened before one began to look, from the past that was kept.
    pub fn recall(&mut self, past: View, run: &Run) -> Result<(), SaveError> {
        self.noter.recall(past, run)?;
        // (those who lay there already)
        self.now.fell.fill(i32::MIN);
        for (z, t) in past.undead_fell()? {
            if let Some(f) = self.now.fell.get_mut(z as usize) {
                *f = t as i32;
            }
        }
        self.now.marks.clone_from(&self.noter.marks);
        Ok(())
    }

    /// After every tick, before the run is saved. What happened in it is in the answer.
    pub fn look(&mut self, run: &Run) -> Update {
        self.observer.note(run);
        let u = self.observer.look(run);
        let s = run.sim();
        let n = &mut self.now;
        (n.tick, n.minute, n.census) = (u.tick, run.minute(), u.census);
        for f in &u.people {
            n.people.put(f);
        }
        for f in &u.undead {
            n.undead.put(f);
        }
        for &z in &u.undead_left {
            n.lies(run, z as usize);
        }
        // (also whoever got up and was put down in the same tick, whom nobody told of; and, of a run that
        // was saved, all who lay there then)
        for z in (n.was.len()..s.Z.n as usize).filter(|&z| !s.Z.alive.data[z]) {
            n.lies(run, z);
        }
        let some = |k: i32| k.clamp(0, 255) as u8;
        for h in &u.houses {
            let b = h.b as usize * 4;
            n.houses[b..b + 4].copy_from_slice(&[h.s, some(h.living), some(h.undead), some(h.pressing)]);
        }
        n.houses.iter_mut().step_by(4).for_each(|h| *h &= !DARK);
        // (work done is strength gained: what is nailed up goes with it, and comes off when it is beaten down)
        let boards = |(hp, built): (&f32, &f32)| ((hp / built - 1.0) / (STRONGEST - 1.0) * 255.0) as u8;
        n.boards.clear();
        n.boards.extend(s.b_hp.data.iter().zip(&s.world.b.hp.data).map(boards));
        for b in dark(run) {
            n.houses[b * 4] |= DARK;
        }
        n.asleep.clone_from(&s.H.asleep.data);
        n.stock.clear();
        n.stock.extend(s.world.b.food.data.iter().map(|&f| if f > 1.0 { 255 } else { 0 }));
        let shelves = &s.supplies;
        for (&b, &full) in shelves.shops.data.iter().zip(&shelves.shelf_food.data) {
            n.stock[b as usize] = share(s.world.b.food.data[b as usize].into(), full);
        }
        for (&b, &full) in shelves.pharm.data.iter().zip(&shelves.shelf_chronic.data) {
            n.stock[b as usize] = share(s.world.b.chronic.data[b as usize].into(), full);
        }
        let z = &s.Z;
        n.variant.extend_from_slice(&z.kind.data[n.variant.len().min(z.n as usize)..z.n as usize]);
        n.was.extend_from_slice(&z.person.data[n.was.len().min(z.n as usize)..z.n as usize]);
        let v = &s.V;
        n.cars.x.clone_from(&v.x.data);
        n.cars.y.clone_from(&v.y.data);
        n.cars.s.clone_from(&v.state.data);
        n.cars.b.clone_from(&v.b.data);
        if n.cars.kind.len() != v.kind.data.len() {
            n.cars.kind.clone_from(&v.kind.data);
        }
        self.moods(run);
        self.noter.note(run);
        self.now.marks.clone_from(&self.noter.marks);
        if !(run.clashes().is_empty() && self.now.clashes.is_empty()) {
            self.now.clashes = Arc::new(run.clashes().to_vec());
        }
        self.now.startled.clear();
        self.now.startled.extend_from_slice(run.startled());
        self.now.startled.sort_unstable_by_key(|h| h.z);
        self.now.turned.clear();
        self.now.turned.extend_from_slice(run.turned());
        self.now.turned.sort_unstable_by_key(|h| h.z);
        u
    }

    /// What most of those at home in each town make of things.
    fn moods(&mut self, run: &Run) {
        let s = run.sim();
        let mut of = vec![[0u32; 3]; self.now.towns.len()];
        for (p, &how) in self.now.people.s.iter().enumerate() {
            if how & (state::DEAD | state::GONE) != 0 {
                continue;
            }
            let Ok(home) = usize::try_from(s.H.home.data[p]) else { continue };
            let Some(t) = usize::try_from(s.world.b.town.data[home]).ok().and_then(|t| of.get_mut(t)) else {
                continue;
            };
            let how = match () {
                _ if how & state::RECOVERED != 0 => 2,
                _ if how & state::AWARE != 0 => 1,
                _ => 0,
            };
            t[how] += 1;
        }
        for (t, n) in self.now.towns.iter_mut().zip(of) {
            // (the first who know do not make it an outbreak for a town)
            *t = match n {
                [_, known, back] if back > known => 2,
                [calm, known, _] if known * 4 > calm => 1,
                _ => 0,
            };
        }
    }

    /// A copy for the screen, into an old one if there is one to spare.
    pub fn copy(&self, into: Option<Snap>) -> Snap {
        let mut c = into.unwrap_or_default();
        let n = &self.now;
        (c.tick, c.minute, c.census) = (n.tick, n.minute, n.census);
        c.people.copy(&n.people);
        c.undead.copy(&n.undead);
        c.was.clone_from(&n.was);
        c.variant.clone_from(&n.variant);
        c.fell.clone_from(&n.fell);
        c.cars.x.clone_from(&n.cars.x);
        c.cars.y.clone_from(&n.cars.y);
        c.cars.s.clone_from(&n.cars.s);
        c.cars.b.clone_from(&n.cars.b);
        c.cars.kind.clone_from(&n.cars.kind);
        c.houses.clone_from(&n.houses);
        c.stock.clone_from(&n.stock);
        c.boards.clone_from(&n.boards);
        c.asleep.clone_from(&n.asleep);
        c.towns.clone_from(&n.towns);
        c.marks.clone_from(&n.marks);
        c.clashes.clone_from(&n.clashes);
        c.startled.clone_from(&n.startled);
        c.turned.clone_from(&n.turned);
        c
    }
}

/// What the player may see of how someone is: a bite only once they know of it themselves.
pub fn shown(s: u8, dev: bool) -> u8 {
    if dev || s & state::KNOWS_BITTEN != 0 {
        s
    } else {
        s & !state::INFECTED
    }
}

pub fn crawls(s: u8) -> bool {
    s & CRAWLS != 0
}
