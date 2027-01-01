//! What each fight of a tick looked like, blow by blow, for whoever draws it.
//!
//! The log tells of a fight in sum. Here is the same fight in the order in which it was settled: who
//! fired or swung at whom in which round, and what came of it. It is written down as the dice fall and
//! decides nothing. It is kept until the next tick begins, in no save and in no digest: a run that is
//! opened again has its fights in the log, and those to come here. Every tick writes it, looked at or
//! not, so that nobody who looks changes what a tick does.
//!
//! What the engine does not know is not here: how far apart they stood, when within the five minutes it
//! was, and which way anybody faced.

use super::Run;

/// How they met.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// The undead come across open ground, and whoever has a gun fires at them.
    Approach,
    /// Hand to hand, or at arm's length: four rounds, and more while somebody is held.
    Close,
    /// Fire from a window at those before the house and in the street.
    Window,
    /// A shelter's lookout takes aim.
    Watch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deed {
    /// A person fires at one of the undead.
    Shot,
    /// A person strikes at one of the undead.
    Swing,
    /// A person has to load again, and does nothing else in this round.
    Reload,
    /// A person pulls one of the undead off somebody beside them (`of`).
    Pull,
    /// A person loses their nerve at the sight of a brute.
    Break,
    /// Somebody held tries to get loose.
    Struggle,
    /// One of the undead goes for a person. If it lands, it has hold of them.
    Lunge,
    /// One that has hold of a person bites, scratches or kills them.
    Bite,
    /// One feeds on somebody who has gone down.
    Feed,
}

impl Deed {
    /// Whether it is the undead who do it.
    pub fn of_the_undead(self) -> bool {
        matches!(self, Deed::Lunge | Deed::Bite | Deed::Feed)
    }
}

/// What came of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Came {
    /// Nothing: a miss, or they were kept off.
    Nothing,
    /// It has hold of them.
    Held,
    /// It landed, and did not get through.
    Stopped,
    Hit,
    /// It landed and holds them up for this round.
    Staggered,
    /// They cannot walk any more.
    Crippled,
    /// Put down for good.
    Down,
    Scratched,
    Bitten,
    /// Bitten before, and hurt worse.
    Torn,
    /// Bitten, and out from the pain of it: they lie there, alive.
    Felled,
    Killed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arm {
    Hands,
    Knife,
    Bat,
    Pipe,
    Axe,
    Machete,
    Handgun,
    Rifle,
    Shotgun,
    Carbine,
}

impl Arm {
    pub(crate) fn of(name: &str) -> Arm {
        match name {
            "knife" => Arm::Knife,
            "bat" => Arm::Bat,
            "pipe" => Arm::Pipe,
            "axe" => Arm::Axe,
            "machete" => Arm::Machete,
            "handgun" => Arm::Handgun,
            "rifle" => Arm::Rifle,
            "shotgun" => Arm::Shotgun,
            "carbine" => Arm::Carbine,
            _ => Arm::Hands,
        }
    }

    pub fn gun(self) -> bool {
        matches!(self, Arm::Handgun | Arm::Rifle | Arm::Shotgun | Arm::Carbine)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blow {
    /// 0 to 3 in a close fight, and from 4 on (to 15 at most) only for those still held and whoever helps
    /// them, until nobody is; else 0.
    pub round: u8,
    pub deed: Deed,
    pub came: Came,
    pub arm: Arm,
    /// Who does it: a person, but one of the undead for [`Deed::Lunge`], [`Deed::Bite`] and [`Deed::Feed`].
    pub by: u32,
    /// At whom: one of the undead, but a person for those. Nobody: `u32::MAX`.
    pub at: u32,
    /// Off whom ([`Deed::Pull`]); else `u32::MAX`.
    pub of: u32,
}

/// One who takes part, and where the engine had them then.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Clash {
    pub how: How,
    /// The building the people are in and its floor, or -1 in the open.
    pub b: i32,
    pub floor: i8,
    pub people: Vec<Part>,
    pub undead: Vec<Part>,
    pub blows: Vec<Blow>,
    /// Blows that nothing came of and that are not here, because there were too many.
    pub more: u32,
}

/// Once there are so many blows of a fight, those that nothing came of are left out, but for the ones that are needed to
/// see why things went as they did ([`Clash::note`]); those that something came of always are kept.
const EMPTY: usize = 160;
/// So many fights of a tick are kept, and so many blows of all of them.
const CLASHES: usize = 2_000;
const BLOWS: usize = 40_000;

impl Clash {
    /// Writes a blow down, if it is to be kept. However many there are: somebody held who struggles in vain (at most once
    /// in a round), and the first shot of whoever fires (some turn towards it).
    pub fn note(&mut self, b: Blow) -> bool {
        let needed = || match b.deed {
            Deed::Struggle => true,
            Deed::Shot => !self.blows.iter().any(|o| o.deed == Deed::Shot && o.by == b.by),
            _ => false,
        };
        let keep = b.came != Came::Nothing || self.blows.len() < EMPTY || needed();
        if keep {
            self.blows.push(b);
        } else {
            self.more += 1;
        }
        keep
    }
}

/// The fights of one tick.
#[derive(Debug, Default)]
pub(crate) struct Book {
    pub clashes: Vec<Clash>,
    blows: usize,
}

/// The place of a fight in the book, if there was room for it.
pub(crate) type Page = Option<usize>;

impl Book {
    pub fn clear(&mut self) {
        self.clashes.clear();
        self.blows = 0;
    }
}

impl Run {
    /// The fights of the last tick, in the order in which they were settled. None after a run was opened.
    pub fn clashes(&self) -> &[Clash] {
        &self.book.clashes
    }

    pub(crate) fn clash(&mut self, how: How, b: i32, people: &[usize], undead: &[usize]) -> Page {
        if self.book.clashes.len() >= CLASHES || self.book.blows >= BLOWS {
            return None;
        }
        let s = &self.snap.sim;
        let floor = people.first().filter(|_| b >= 0).map_or(0, |&i| s.H.floor.data[i]);
        let part = |k: usize, x: &[f32], y: &[f32]| Part { id: k as u32, x: x[k], y: y[k] };
        let c = Clash {
            how,
            b,
            floor,
            people: people.iter().map(|&i| part(i, &s.H.x.data, &s.H.y.data)).collect(),
            undead: undead.iter().map(|&z| part(z, &s.Z.x.data, &s.Z.y.data)).collect(),
            blows: vec![],
            more: 0,
        };
        self.book.clashes.push(c);
        Some(self.book.clashes.len() - 1)
    }

    pub(crate) fn blow(&mut self, page: Page, b: Blow) {
        let Some(c) = page.and_then(|p| self.book.clashes.get_mut(p)) else { return };
        if c.note(b) {
            self.book.blows += 1;
        }
    }
}

/// A person does something to one of the undead.
pub(crate) fn act(round: usize, deed: Deed, came: Came, arm: Arm, by: usize, at: usize) -> Blow {
    Blow { round: round as u8, deed, came, arm, by: by as u32, at: at as u32, of: u32::MAX }
}

pub(crate) const NOBODY: usize = u32::MAX as usize;
