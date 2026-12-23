//! Playing a recorded run back.

use std::sync::Arc;

use super::{centre, Event, Figure, Lens, Scope, Told, Update, Weight, World, NOT_NOTED};
use crate::history::kinds::weight;
use crate::history::record::{Frame, Row, CELL_M};
use crate::history::{Cursor, Facts, History, View, What};
use crate::save::error::Result;

/// A moment of the past, to look at.
struct Then<'a> {
    tick: i64,
    f: &'a Frame,
    facts: &'a Facts,
}

impl Then<'_> {
    fn figure(&self, r: &Row) -> Figure {
        let (x, y) = match usize::try_from(r.at) {
            Ok(b) => self.place(b),
            _ => ((f32::from(r.x) + 0.5) * CELL_M as f32, (f32::from(r.y) + 0.5) * CELL_M as f32),
        };
        Figure { who: r.who, at: r.at, x, y, s: r.s, act: NOT_NOTED, floor: NOT_NOTED, room: NOT_NOTED.into() }
    }
}

impl World for Then<'_> {
    fn tick(&self) -> i64 {
        self.tick
    }
    fn people(&self) -> usize {
        self.f.people.len()
    }
    fn person(&self, p: usize) -> Figure {
        self.figure(&self.f.people[p])
    }
    fn undead(&self) -> usize {
        self.f.undead.len()
    }
    fn one_of_undead(&self, z: usize) -> Figure {
        self.figure(&self.f.undead[z])
    }
    fn was(&self, z: usize) -> i32 {
        self.f.was[z]
    }
    fn houses(&self) -> usize {
        self.f.houses.len()
    }
    fn place(&self, b: usize) -> (f32, f32) {
        (self.facts.b_x[b], self.facts.b_y[b])
    }
    fn house(&self, b: usize) -> (u8, i32, i32) {
        (self.f.houses[b], -1, -1)
    }
}

/// What to look for in the past.
#[derive(Debug, Clone, Default)]
pub struct Find {
    /// About this person, building, group, ...; None: anything.
    pub about: Option<(What, i64)>,
    /// Of one of these kinds; empty: of any.
    pub kinds: Vec<String>,
    /// From this weight up.
    pub weight: Option<Weight>,
}

impl Find {
    fn takes(&self, kind: &str) -> bool {
        self.weight.is_none_or(|w| weight(kind) >= w) && (self.kinds.is_empty() || self.kinds.iter().any(|k| k == kind))
    }
}

/// A recorded run being watched: a place in it, a lens on it, and a speed.
pub struct Player {
    at: Cursor,
    lens: Lens,
    told: Told,
    /// Nothing after this is shown or found: how far the player's own run has got, or how far
    /// they have watched, if the end is to stay a surprise.
    limit: i64,
    /// Ticks to a second of watching; below zero, backward.
    pub speed: f64,
    /// Ticks due and not yet played.
    owed: f64,
}

impl Player {
    /// At the start of the run, standing still.
    pub fn new(h: Arc<History>, lens: Lens) -> Result<Player> {
        let limit = h.end();
        Ok(Player { at: Cursor::new(h, 0)?, lens, told: Told::default(), limit, speed: 0.0, owed: 0.0 })
    }

    pub fn tick(&self) -> i64 {
        self.at.tick()
    }

    pub fn history(&self) -> &Arc<History> {
        self.at.history()
    }

    /// Every question there is to ask about the past, as of the moment being shown.
    pub fn view(&self) -> View<'_> {
        self.history().at(self.tick())
    }

    pub fn lens(&self) -> &Lens {
        &self.lens
    }

    pub fn limit(&self) -> i64 {
        self.limit
    }

    /// Show nothing after tick `t`. Whoever is past it is taken back there.
    pub fn stop_at(&mut self, t: i64) -> Result<()> {
        self.limit = t.clamp(0, self.history().end());
        if self.tick() > self.limit {
            self.go(self.limit)?;
            self.told = Told::default();
        }
        Ok(())
    }

    /// The same run has been played on since: go on with what there is now, from where we are.
    /// Who was let see everything is let see the rest.
    pub fn renew(&mut self, h: Arc<History>) -> Result<()> {
        if self.limit == self.history().end() {
            self.limit = h.end();
        }
        self.at.renew(h)
    }

    /// Look at something else, or in another way.
    pub fn turn(&mut self, lens: Lens) -> Result<Update> {
        self.lens = lens;
        self.seek(self.tick())
    }

    /// Jump to the start of tick `t`: everything in sight there.
    pub fn seek(&mut self, t: i64) -> Result<Update> {
        self.go(t)?;
        self.owed = 0.0;
        self.told = Told::default();
        Ok(self.look(vec![]))
    }

    /// `n` ticks on, or back: what is different, and what happened on the way there (on the way
    /// back, nothing does).
    pub fn step(&mut self, n: i64) -> Result<Update> {
        let from = self.tick();
        let to = from.saturating_add(n).clamp(0, self.limit);
        let events = if n > 0 { self.happen(from, to)? } else { vec![] };
        self.at.go(to)?;
        Ok(self.look(events))
    }

    /// What the lens shows from `from`, where we are, to `to`. Going along with someone it is, for
    /// each event, where they were then: as a run in play is watched, whatever the step.
    fn happen(&mut self, from: i64, to: i64) -> Result<Vec<Event>> {
        let Some(w) = self.lens.events else { return Ok(vec![]) };
        let h = self.history().clone();
        let place = |b: usize| Some((*h.facts.b_x.get(b)?, *h.facts.b_y.get(b)?));
        let mut at = match self.lens.scope {
            Scope::Area(a) => Some(a),
            _ => None,
        };
        let goes_along = matches!(self.lens.scope, Scope::Around(..));
        let mut then = None;
        let mut shown = vec![];
        for e in h.at(to).since(from, |k| weight(k) >= w)? {
            // (events come in the order of their ticks: one way through them)
            if goes_along && then != Some(after(&e)) {
                then = Some(after(&e));
                self.at.go(after(&e))?;
                at = self.then().and_then(|w| centre(&w, &self.lens.scope));
            }
            if self.lens.shows(&e, at, place) {
                shown.push(e);
            }
        }
        Ok(shown)
    }

    /// `seconds` of watching at the speed set: an update when it is time for one ([`Lens::every`]).
    /// At the end (or back at the start) there is no more, and the speed is 0.
    pub fn play(&mut self, seconds: f64) -> Result<Option<Update>> {
        self.owed += seconds * self.speed;
        let every = self.lens.every.max(1);
        let n = ((self.owed / every as f64).trunc() as i64).saturating_mul(every);
        if n == 0 {
            return Ok(None);
        }
        self.owed -= n as f64;
        let from = self.tick();
        let u = self.step(n)?;
        if self.tick() != from.saturating_add(n) {
            (self.speed, self.owed) = (0.0, 0.0);
        }
        Ok((self.tick() != from).then_some(u))
    }

    /// The next thing to happen after this moment (or, `back`, the last before it) that is what is
    /// looked for. It is there to be seen one tick after its own: `seek(e.t + 1)`.
    pub fn find(&self, what: &Find, back: bool) -> Result<Option<Event>> {
        let h = self.history();
        let (now, per_day) = (self.tick(), h.facts.per_day.max(1));
        if let Some(of) = what.about {
            let (v, from) = if back { (h.at(now), 0) } else { (h.at(self.limit), now) };
            let mut all = v.about_any(&[of], from)?;
            all.retain(|e| what.takes(&e.kind));
            return Ok(if back { all.pop() } else { all.into_iter().find(|e| after(e) > now) });
        }
        let mut t = now;
        while if back { t > 0 } else { t < self.limit } {
            let to = if back { t - per_day } else { t + per_day }.clamp(0, self.limit);
            let mut all = h.at(t.max(to)).since(t.min(to), |k| what.takes(k))?;
            if !all.is_empty() {
                return Ok(Some(if back { all.pop().unwrap() } else { all.swap_remove(0) }));
            }
            t = to;
        }
        Ok(None)
    }

    fn go(&mut self, t: i64) -> Result<()> {
        self.at.go(t.clamp(0, self.limit))
    }

    fn then(&self) -> Option<Then<'_>> {
        Some(Then { tick: self.tick(), f: self.at.frame()?, facts: &self.history().facts })
    }

    fn look(&mut self, events: Vec<Event>) -> Update {
        let mut told = std::mem::take(&mut self.told);
        let Some(w) = self.then() else {
            // (and what was told of before says nothing of what comes after the gap)
            return Update { tick: self.tick(), whole: true, blank: true, events, ..Update::default() };
        };
        let u = told.look(&w, &self.lens);
        self.told = told;
        Update { events, ..u }
    }
}

/// The moment an event is first there to be seen: the end of its tick (the lines of midnight carry
/// the tick that begins).
fn after(e: &Event) -> i64 {
    e.t + i64::from(!matches!(e.kind.as_str(), "day" | "understanding" | "outcome"))
}

/// How everyone fared from tick `from` to `to`, counted every `every` ticks and at the end. What
/// was not noted is not in it.
pub fn population(h: &Arc<History>, from: i64, to: i64, every: i64) -> Result<Vec<super::Census>> {
    let to = to.min(h.end());
    let none = Lens { people: false, undead: false, houses: false, events: None, ..Lens::default() };
    let mut p = Player::new(h.clone(), none)?;
    let mut out = vec![];
    let mut t = from.max(0);
    while t <= to {
        let u = p.seek(t)?;
        out.extend((!u.blank).then_some(u.census));
        t = if t < to { t.saturating_add(every.max(1)).min(to) } else { to + 1 };
    }
    Ok(out)
}
