//! The fights of a tick as they are shown: who fires, swings, lunges and falls, in the order in which
//! the engine settled it (`sim_core::tick::blows`).
//!
//! From the engine: who takes part, who does what to whom in which round, with what, and what comes of
//! it. Made up here: when within the five minutes it is, how long a round takes, how near they stand and
//! which way they face. Where only a building is known nobody is drawn in the street for it.
//!
//! A tick that has fights in view is shown in two parts. While they fight, everybody who takes part is
//! as they were before ([`Fights::during`]). When most of the tick has gone by the rest of it comes:
//! who is dead is dead, and the marks on the ground are there. At a slow pace each blow is seen. Where
//! ticks are too short for that, a fight is told by what decided it ([`Reel::brief`]), and at the
//! fastest by what it leaves behind.

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;
use std::sync::Arc;

use sim_core::history::record::state;
use sim_core::tick::blows::{Arm, Blow, Came, Clash, Deed, How};

use super::gait::{dist, mix, turn, Beat, Mover, P};
use super::mesh::dice;
use crate::snap::Snap;

/// Up to this share of a tick they fight; then what came of it is there.
pub const ENDS: f32 = 0.70;
/// So much of a tick a fight takes at most.
const MOST: f32 = 0.42;
/// Ticks shorter than this, s, show only what is left behind.
const SHORT: f32 = 0.3;
/// s of a close round: as it is, and in brief.
const ROUND: [f32; 2] = [2.2, 1.4];
/// s until they are upon each other.
const LEAD: f32 = 1.3;
/// So long before it, s, whoever comes from farther off can be on the way.
const EARLY: f32 = 5.0;
/// How fast the undead come then, m/s of the same time.
const COMES: f32 = 4.5;

/// How near one has to be to strike, and where one stands then, m.
const REACH: f32 = 1.2;
const ARM: f32 = 0.9;

/// What is around those who fight: whether one can step from a place straight to another, and the way on
/// foot, around what stands there.
pub struct Ground<'a> {
    pub free: &'a dyn Fn(P, P) -> bool,
    pub way: &'a dyn Fn(P, P) -> Vec<P>,
    /// How near one can get to somebody, m: who sits in a car is not to be touched.
    pub near: &'a dyn Fn(Who) -> f32,
}

/// Whether one of the undead, and the number.
pub type Who = (bool, u32);

/// What somebody does, and how far they are with it is seen in the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Doing {
    /// Upright, facing them.
    Ready,
    Aim(Arm),
    Fire(Arm),
    Load,
    Guard,
    Swing,
    Stab,
    Pull,
    /// Held by one of them, or keeping one off.
    Held,
    Hurt,
    Cower,
    Fall,
    Lunge,
    /// Before somebody, between one lunge and the next.
    Claws,
    Grab,
    Jolt,
    Drop,
    /// On the ground: dead, or put down.
    Down,
    Crawl,
    /// On the way over there.
    Goes,
}

#[derive(Debug, Clone, Copy)]
struct Act {
    from: f32,
    to: f32,
    what: Doing,
    toward: Option<Who>,
}

#[derive(Debug, Clone, Copy)]
struct Goal {
    from: f32,
    to: f32,
    at: P,
}

/// Something that is seen for a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cue {
    /// A shot by the first at the second.
    Flash(Arm),
    /// The second was hit so that it shows.
    Blood,
}

#[derive(Debug, Clone, Copy)]
pub struct Moment {
    at: f32,
    pub cue: Cue,
    pub by: Who,
    pub of: Who,
    /// The building it is fired from, if they are not seen in there, and the floor.
    pub from: Option<(u32, i8)>,
}

/// Everything about one of those who take part.
#[derive(Debug, Default)]
struct Part {
    acts: Vec<Act>,
    goals: Vec<Goal>,
    /// From when on they lie there, or crawl.
    down: Option<f32>,
    crawls: Option<f32>,
    /// What they do between one thing and the next.
    rest: Option<Doing>,
}

/// A group of fights that belong together, worked out.
#[derive(Default)]
struct Reel {
    parts: HashMap<Who, Part>,
    moments: Vec<Moment>,
}

/// Fights that somebody takes part in one after the other.
struct Bout {
    /// The fights, and when each begins, s as they take when nobody is in a hurry.
    clashes: Vec<(usize, f32)>,
    long: f32,
    /// Only what decides it is shown.
    brief: bool,
    /// From when to when it is on the screen, as shares of the tick.
    span: (f32, f32),
    reel: Option<Reel>,
}

#[derive(Default)]
pub struct Fights {
    clashes: Arc<Vec<Clash>>,
    bouts: Vec<Bout>,
    of: HashMap<Who, usize>,
    /// The world while they fight, once it is needed.
    during: Option<Arc<Snap>>,
    over: bool,
    lasts: f32,
    /// Another picture has just taken these over, and has nobody in their place yet.
    pub handed: bool,
    /// Where everybody who takes part is seen, and what they do.
    at: HashMap<Who, P>,
    shown: HashMap<Who, (Doing, f32)>,
    /// Where one saw them fall: there they lie.
    pub fell: HashMap<Who, P>,
}

/// The blows that are shown: all, or those that something came of and the first of whoever else did
/// anything.
fn told(c: &Clash, brief: bool) -> Vec<Blow> {
    if !brief {
        return c.blows.clone();
    }
    let counts = |b: &Blow| b.came > Came::Stopped || b.deed == Deed::Break;
    let mut did: HashSet<(bool, u32)> =
        c.blows.iter().filter(|b| counts(b)).map(|b| (b.deed == Deed::Lunge, b.by)).collect();
    c.blows.iter().filter(|b| counts(b) || did.insert((b.deed == Deed::Lunge, b.by))).copied().collect()
}

/// The rounds in which something is shown, in order.
fn rounds(blows: &[Blow]) -> Vec<u8> {
    let mut r: Vec<u8> = blows.iter().filter(|b| b.deed != Deed::Break).map(|b| b.round).collect();
    r.sort_unstable();
    r.dedup();
    r
}

/// Of whoever fires most, how many times.
fn volley(blows: &[Blow]) -> usize {
    let mut n: HashMap<u32, usize> = HashMap::new();
    blows.iter().filter(|b| b.deed == Deed::Shot).for_each(|b| *n.entry(b.by).or_default() += 1);
    n.into_values().max().unwrap_or(0)
}

/// s from one shot of somebody to the next.
fn gap(shots: usize) -> f32 {
    (7.0 / shots.max(1) as f32).clamp(0.34, 1.1)
}

/// s that a fight takes.
fn long(c: &Clash, brief: bool) -> f32 {
    let b = told(c, brief);
    let n = volley(&b);
    match c.how {
        How::Close => LEAD + rounds(&b).len().max(1) as f32 * ROUND[usize::from(brief)] + 0.5,
        _ if n == 0 => 0.0,
        _ => 1.1 + n as f32 * gap(n),
    }
}

/// Everybody in a fight.
fn all(c: &Clash) -> impl Iterator<Item = Who> + '_ {
    c.people.iter().map(|p| (false, p.id)).chain(c.undead.iter().map(|p| (true, p.id)))
}

impl Bout {
    fn new(clashes: &[Clash], own: &[usize], lasts: f32) -> Bout {
        let lay = |brief: bool| {
            // whoever was in one before has to be done with it; what comes from windows is all at once
            let mut free: HashMap<Who, f32> = HashMap::new();
            let mut end: f32 = 0.0;
            let mut out = vec![];
            for &k in own {
                let c = &clashes[k];
                let from_window = matches!(c.how, How::Window | How::Watch);
                let t =
                    if from_window { 0.0 } else { all(c).filter_map(|w| free.get(&w)).copied().fold(0.0, f32::max) };
                let l = long(c, brief);
                out.push((k, t));
                if l > 0.0 {
                    all(c).for_each(|w| {
                        let f = free.entry(w).or_default();
                        *f = f.max(t + l);
                    });
                    end = end.max(t + l);
                }
            }
            (out, end)
        };
        let room = MOST * lasts;
        let (mut clashes_, mut end) = lay(false);
        let brief = end > 1.7 * room;
        if brief {
            (clashes_, end) = lay(true);
        }
        let till = ENDS - 0.01 - 0.04 * dice(own[0] as u32, 401);
        let span = (till - end.min(room) / lasts, till);
        Bout { clashes: clashes_, long: end.max(0.1), brief, span, reel: None }
    }

    /// How far it is, s as it takes when nobody is in a hurry; below 0 before it.
    fn now(&self, share: f32) -> f32 {
        (share - self.span.0) / (self.span.1 - self.span.0).max(1e-6) * self.long
    }

    /// How much faster than that it goes.
    fn quick(&self, lasts: f32) -> f32 {
        self.long / ((self.span.1 - self.span.0) * lasts).max(1e-3)
    }
}

impl Fights {
    /// There is a newer snapshot. `next`: it comes right after the last one.
    pub fn news(&mut self, now: &Snap, next: bool) {
        self.bouts.clear();
        self.of.clear();
        self.at.clear();
        self.shown.clear();
        (self.during, self.over, self.lasts) = (None, false, 0.0);
        self.clashes = if next { now.clashes.clone() } else { Arc::default() };
        if self.fell.len() > 4_000 {
            self.fell.clear();
        }
    }

    pub fn forget(&mut self) {
        *self = Fights::default();
    }

    fn share(b: Beat) -> f32 {
        (b.time - b.came) / b.lasts.max(1e-3)
    }

    /// Fights that share somebody go together.
    fn group(&mut self, lasts: f32) {
        let all_ = self.clashes.clone();
        let mut own: Vec<Vec<usize>> = vec![];
        for (k, c) in all_.iter().enumerate() {
            if long(c, false) == 0.0 {
                continue;
            }
            let mut to: Vec<usize> = all(c).filter_map(|w| self.of.get(&w).copied()).collect();
            to.sort_unstable();
            to.dedup();
            let g = to.first().copied().unwrap_or_else(|| {
                own.push(vec![]);
                own.len() - 1
            });
            for &o in to.iter().skip(1) {
                let more = std::mem::take(&mut own[o]);
                more.iter().flat_map(|&k| all(&all_[k])).for_each(|w| {
                    self.of.insert(w, g);
                });
                own[g].extend(more);
            }
            own[g].push(k);
            own[g].sort_unstable();
            all(c).for_each(|w| {
                self.of.insert(w, g);
            });
        }
        // (a group that went into another is empty, and nobody belongs to it)
        self.bouts = own
            .iter()
            .map(|o| match o.is_empty() {
                true => Bout { clashes: vec![], long: 0.1, brief: false, span: (0.0, 0.1), reel: None },
                false => Bout::new(&all_, o, lasts),
            })
            .collect();
        self.lasts = lasts;
    }

    /// The two snapshots between which the picture is: the last and this tick; or, where there is a fight
    /// `near`, what it is like while they fight. The third: that has changed since the last frame.
    pub fn scene(
        &mut self,
        now: &Arc<Snap>,
        prev: &Arc<Snap>,
        beat: Beat,
        near: impl Fn(&Clash) -> bool,
    ) -> (Arc<Snap>, Arc<Snap>, bool) {
        if self.clashes.is_empty() || beat.lasts < SHORT && self.during.is_none() {
            return (now.clone(), prev.clone(), false);
        }
        if Fights::share(beat) >= ENDS {
            let Some(d) = &self.during else { return (now.clone(), prev.clone(), false) };
            self.shown.clear();
            return (now.clone(), d.clone(), !std::mem::replace(&mut self.over, true));
        }
        let mut new = false;
        if self.during.is_none() && self.clashes.iter().any(near) {
            self.during = Some(Arc::new(while_they_fight(now, prev, &self.clashes)));
            self.group(beat.lasts);
            new = true;
        }
        match &self.during {
            Some(d) => (d.clone(), prev.clone(), new),
            None => (now.clone(), prev.clone(), false),
        }
    }

    /// Ticks take longer now, or less long. What has begun goes on as it was laid out.
    fn repace(&mut self, beat: Beat) {
        if self.lasts == beat.lasts || self.during.is_none() {
            return;
        }
        let share = Fights::share(beat);
        for b in self.bouts.iter_mut().filter(|b| b.span.0 > share && !b.clashes.is_empty()) {
            let own: Vec<usize> = b.clashes.iter().map(|c| c.0).collect();
            let mut new = Bout::new(&self.clashes, &own, beat.lasts);
            if new.span.0 < share {
                new.span.0 = share;
            }
            *b = new;
        }
        self.lasts = beat.lasts;
    }

    /// When somebody has to be where they fight: those who come across open ground are on their way while
    /// they are fired at.
    pub fn due(&self, who: Who, beat: Beat) -> Option<f32> {
        let b = &self.bouts[*self.of.get(&who).filter(|_| !self.over)?];
        let mut to = b.span.0;
        if who.0 {
            let mut own = b.clashes.iter().filter(|c| all(&self.clashes[c.0]).any(|w| w == who));
            let first = own.next()?;
            if self.clashes[first.0].how == How::Approach {
                let end = first.1 + long(&self.clashes[first.0], b.brief);
                to += (b.span.1 - b.span.0) * end / b.long;
            }
        }
        Some(beat.came + to * beat.lasts)
    }

    /// Works out the fights that begin. `near`: whether one is in view or soon will be; `spot`: where somebody stands, if they are to be seen at all;
    /// `free`: whether one can step from a place to another.
    pub fn begin(
        &mut self,
        beat: Beat,
        near: &dyn Fn(&Clash) -> bool,
        spot: &dyn Fn(Who) -> Option<P>,
        ground: &Ground,
    ) {
        if self.during.is_none() || self.over {
            return;
        }
        self.repace(beat);
        let share = Fights::share(beat);
        let clashes = self.clashes.clone();
        for b in self.bouts.iter_mut().filter(|b| b.reel.is_none() && b.now(share) >= -EARLY && !b.clashes.is_empty()) {
            if !b.clashes.iter().any(|c| near(&clashes[c.0])) {
                continue; // (it is asked again)
            }
            let mut at: HashMap<Who, P> = HashMap::new();
            for w in b.clashes.iter().flat_map(|c| all(&clashes[c.0])) {
                if let Some(p) = spot(w) {
                    at.insert(w, p);
                }
            }
            if at.is_empty() {
                continue;
            }
            self.at.extend(at.iter().map(|(w, p)| (*w, *p)));
            let mut r = Reel::default();
            for &(k, from) in &b.clashes {
                r.lay(&clashes[k], from, b.brief, &mut at, ground);
            }
            for p in r.parts.values_mut() {
                p.acts.sort_by(|a, b| a.from.total_cmp(&b.from));
                p.goals.sort_by(|a, b| a.from.total_cmp(&b.from));
            }
            r.moments.sort_by(|a, b| a.at.total_cmp(&b.at));
            b.reel = Some(r);
        }
    }

    /// The same for everybody who fights in a building.
    pub fn due_in(&self, b: i32, beat: Beat) -> HashMap<Who, f32> {
        let here = self.clashes.iter().filter(|c| c.b == b && self.during.is_some());
        here.flat_map(all).filter_map(|w| Some((w, self.due(w, beat)?))).collect()
    }

    /// Whether somebody is in a fight whose outcome is not to be told yet: it comes later in this tick.
    pub fn undecided(&self, who: Who) -> bool {
        self.during.is_some() && !self.over && self.of.contains_key(&who)
    }

    /// Whether somebody comes into view for a fight, from wherever they are.
    pub fn calls(&self, who: Who) -> bool {
        self.busy(who) && self.at.contains_key(&who)
    }

    /// Whether somebody is in a fight that goes on, so that they do nothing of their own.
    pub fn busy(&self, who: Who) -> bool {
        !self.over && self.of.get(&who).is_some_and(|b| self.bouts[*b].reel.is_some())
    }

    /// Moves one of those who fight, and settles what they are seen to do.
    pub fn go(&mut self, m: &mut Mover, who: Who, crawler: bool, corpse: f32, beat: Beat, dt: f32) {
        let was = self.shown.remove(&who);
        let Some(&k) = self.of.get(&who).filter(|_| !self.over) else { return };
        let b = &self.bouts[k];
        let Some(p) = b.reel.as_ref().and_then(|r| r.parts.get(&who)) else { return };
        let (t, by) = (b.now(Fights::share(beat)), dt * b.quick(beat.lasts));
        let down = p.down.is_some_and(|d| t >= d);
        let act = p.acts.iter().rev().find(|a| a.from <= t && t < a.to);
        // (in another look they are where they were in the last)
        if self.handed && self.due(who, beat).is_some_and(|d| d <= beat.time) {
            m.trip = None;
            m.at = self.at.get(&who).copied().unwrap_or(m.at);
        }
        let mut walks = 0.0;
        if let Some(g) = p.goals.iter().rev().find(|g| g.from <= t && !down) {
            m.trip = None;
            let share = if t >= g.to { 1.0 } else { (by / (g.to - t + by).max(1e-3)).clamp(0.0, 1.0) };
            // (in a hurry, but not from one place to another)
            let share = share.min(900.0 * dt / dist(m.at, g.at).max(1e-3));
            let to = mix(m.at, g.at, share);
            walks = dist(m.at, to);
            m.at = to;
            m.walked += walks;
        } else if m.trip.as_ref().is_some_and(|t| t.stroll) {
            m.trip = None;
        }
        // (one that is hit does not go on for that moment)
        if let (Some(trip), Some(Act { what: Doing::Jolt | Doing::Drop, .. })) = (&mut m.trip, act) {
            (trip.t0, trip.t1) = (trip.t0 + dt, trip.t1 + dt);
        }
        if down || act.is_some_and(|a| matches!(a.what, Doing::Fall | Doing::Drop)) && p.down.is_some() {
            m.trip = None;
        }
        m.home = m.at;
        m.rest = beat.time + 2.0 + 6.0 * dice(m.id, 402);
        self.at.insert(who, m.at);
        let moving = walks > 0.25 * dt.max(1e-3) || m.trip.is_some();
        let (what, far) = match act {
            _ if down => (Doing::Down, 1.0),
            Some(a) => (a.what, ((t - a.from) / (a.to - a.from).max(1e-3)).clamp(0.0, 1.0)),
            _ if p.crawls.is_some_and(|c| t >= c) => (Doing::Crawl, 0.0),
            None if moving => (Doing::Goes, 0.0),
            None if t < 0.0 => (Doing::Ready, 0.0),
            None => (p.rest.unwrap_or(Doing::Ready), 0.0),
        };
        let what = if crawler && !down { Doing::Crawl } else { what };
        // (while it stands still they do what they did)
        self.shown.insert(who, was.filter(|_| dt <= 0.0).unwrap_or((what, far)));
        if down {
            m.heading = corpse;
            self.fell.insert(who, m.at);
            return;
        }
        // whom they have to do with: now, next, or whoever it was last
        let other = act.and_then(|a| a.toward).or_else(|| {
            let next = p.acts.iter().find(|a| a.from > t && a.toward.is_some());
            next.or_else(|| p.acts.iter().rev().find(|a| a.toward.is_some())).and_then(|a| a.toward)
        });
        if let Some(q) = other.and_then(|o| self.at.get(&o)).filter(|q| dist(**q, m.at) > 0.05 && m.trip.is_none()) {
            let to = (q.1 - m.at.1).atan2(q.0 - m.at.0);
            let most = 9.0 * b.quick(beat.lasts).clamp(0.7, 6.0) * dt;
            m.heading += turn(m.heading, to).clamp(-most, most);
        }
    }

    /// What somebody is seen to do, and how far they are with it (0 to 1).
    pub fn doing(&self, who: Who) -> Option<(Doing, f32)> {
        self.shown.get(&who).copied()
    }

    /// Where somebody who takes part was last seen.
    pub fn seen(&self, who: Who) -> Option<P> {
        self.at.get(&who).copied()
    }

    /// What is seen right now, with how long ago it was, s.
    pub fn moments(&self, beat: Beat, for_: f32) -> impl Iterator<Item = (Moment, f32)> + '_ {
        let share = Fights::share(beat);
        self.bouts.iter().filter(|_| self.during.is_some()).flat_map(move |b| {
            let (t, quick) = (b.now(share), b.quick(beat.lasts));
            let all = b.reel.iter().flat_map(|r| r.moments.iter());
            all.filter_map(move |m| Some((*m, (t - m.at) / quick)).filter(|x| (0.0..for_).contains(&x.1)))
        })
    }
}

impl Reel {
    fn act(&mut self, who: Who, from: f32, to: f32, what: Doing, toward: Option<Who>) {
        self.parts.entry(who).or_default().acts.push(Act { from, to, what, toward });
    }

    fn goal(&mut self, who: Who, from: f32, to: f32, at: P) {
        self.parts.entry(who).or_default().goals.push(Goal { from, to, at });
    }

    /// On foot from one place to another.
    fn walk(&mut self, who: Who, (from, to): (f32, f32), way: &[P]) {
        let long: f32 = way.windows(2).map(|w| dist(w[0], w[1])).sum();
        let mut t = from;
        for w in way.windows(2) {
            let end = t + (to - from) * dist(w[0], w[1]) / long.max(1e-3);
            self.goal(who, t, end, w[1]);
            t = end;
        }
    }

    fn rest(&mut self, who: Who, what: Doing) {
        self.parts.entry(who).or_default().rest = Some(what);
    }

    /// What a blow does to one of the undead.
    fn struck(&mut self, z: u32, by: u32, t: f32, came: Came) {
        let (who, o) = ((true, z), Some((false, by)));
        match came {
            Came::Stopped => self.act(who, t, t + 0.25, Doing::Jolt, o),
            Came::Hit => self.act(who, t, t + 0.35, Doing::Jolt, o),
            Came::Staggered => self.act(who, t, t + 0.65, Doing::Jolt, o),
            Came::Crippled => {
                self.act(who, t, t + 0.5, Doing::Drop, o);
                let c = &mut self.parts.entry(who).or_default().crawls;
                *c = Some(c.map_or(t + 0.5, |c| c.min(t + 0.5)));
            }
            Came::Down => {
                self.act(who, t, t + 0.5, Doing::Drop, o);
                self.parts.entry(who).or_default().down = Some(t + 0.5);
            }
            _ => {}
        }
        if came >= Came::Hit {
            self.moments.push(Moment { at: t, cue: Cue::Blood, by: (false, by), of: who, from: None });
        }
    }

    fn shot(&mut self, b: &Blow, t: f32, from: Option<(u32, i8)>) {
        let (who, at) = ((false, b.by), (true, b.at));
        self.act(who, t, t + 0.18, Doing::Fire(b.arm), Some(at));
        self.moments.push(Moment { at: t, cue: Cue::Flash(b.arm), by: who, of: at, from });
        self.struck(b.at, b.by, t + 0.04, b.came);
    }

    fn lay(&mut self, c: &Clash, from: f32, brief: bool, at: &mut HashMap<Who, P>, ground: &Ground) {
        let blows = told(c, brief);
        match c.how {
            How::Close => self.close(c, &blows, from, brief, at, ground),
            _ => self.fire(c, &blows, from, at),
        }
    }

    fn fire(&mut self, c: &Clash, blows: &[Blow], from: f32, at: &HashMap<Who, P>) {
        let g = gap(volley(blows));
        let mut nth: HashMap<u32, usize> = HashMap::new();
        let end = from + long(c, false).max(1.0);
        let house = u32::try_from(c.b).ok().filter(|_| c.people.iter().all(|p| !at.contains_key(&(false, p.id))));
        for b in blows.iter().filter(|b| b.deed == Deed::Shot) {
            let k = nth.entry(b.by).or_default();
            let t = from + 0.6 + 0.4 * g.min(0.6) * dice(b.by, 403) + *k as f32 * g;
            if *k == 0 {
                self.act((false, b.by), from + 0.2 * dice(b.by, 404), end, Doing::Aim(b.arm), Some((true, b.at)));
                self.rest((false, b.by), Doing::Aim(b.arm));
            } else {
                // (from one to the next)
                self.act((false, b.by), t - 0.6 * g, t, Doing::Aim(b.arm), Some((true, b.at)));
            }
            *k += 1;
            self.shot(b, t, house.map(|h| (h, c.floor)));
        }
        for p in c.people.iter().filter(|p| !nth.contains_key(&p.id)) {
            self.parts.entry((false, p.id)).or_default();
        }
    }

    fn close(&mut self, c: &Clash, blows: &[Blow], from: f32, brief: bool, at: &mut HashMap<Who, P>, ground: &Ground) {
        let free = ground.free;
        let round = ROUND[usize::from(brief)];
        let people: Vec<u32> = c.people.iter().map(|p| p.id).filter(|&p| at.contains_key(&(false, p))).collect();
        if people.is_empty() {
            return;
        }
        // each of the undead goes to the one it is after, or who is after it, or the nearest
        let mut stands: HashMap<u32, (u32, P)> = HashMap::new();
        let mut round_: HashMap<u32, usize> = HashMap::new();
        for z in c.undead.iter().map(|z| z.id) {
            let Some(&spot) = at.get(&(true, z)) else { continue };
            let after = blows.iter().find(|b| b.deed == Deed::Lunge && b.by == z).map(|b| b.at);
            let by = blows.iter().find(|b| b.deed != Deed::Lunge && b.at == z).map(|b| b.by);
            let near = |p: &u32| dist(at[&(false, *p)], spot);
            let p = after
                .or(by)
                .filter(|p| people.contains(p))
                .or_else(|| people.iter().copied().min_by(|a, b| near(a).total_cmp(&near(b))))
                .expect("somebody");
            let to = at[&(false, p)];
            let n = round_.entry(p).or_default();
            let base = if dist(to, spot) > 0.4 { (spot.1 - to.1).atan2(spot.0 - to.0) } else { TAU * dice(z, 405) };
            let r = (ground.near)((false, p));
            let mut best = mix(to, spot, (0.6 * r / dist(to, spot).max(0.6 * r)).min(1.0));
            for k in 0..8 {
                let a = base + [0.0, 0.75, -0.75, 1.5, -1.5, 2.3, -2.3, 3.1][(*n + k) % 8];
                let q = (to.0 + r * a.cos(), to.1 + r * a.sin());
                if free(to, q) && stands.values().all(|s| dist(s.1, q) > 0.5) {
                    best = q;
                    break;
                }
            }
            *n += 1;
            stands.insert(z, (p, best));
            let way = (ground.way)(spot, best);
            let far: f32 = way.windows(2).map(|w| dist(w[0], w[1])).sum();
            // (across open ground while they are fired at)
            let takes = (far / COMES).clamp(LEAD - 0.3 * dice(z, 406), EARLY + LEAD);
            self.walk((true, z), (from + LEAD - takes, from + LEAD), &way);
            self.rest((true, z), Doing::Claws);
            self.act((true, z), from + LEAD - 0.01, from + LEAD, Doing::Lunge, Some((false, p)));
        }
        // whoever strikes at one of them goes there first
        let mut taken: Vec<P> = people.iter().map(|p| at[&(false, *p)]).collect();
        for (n, &p) in people.iter().enumerate() {
            let first = blows.iter().find(|b| b.by == p && b.deed == Deed::Swing && stands.contains_key(&b.at));
            let (own, Some(b)) = (at[&(false, p)], first) else { continue };
            let z = stands[&b.at].1;
            taken[n] = (f32::MAX, 0.0);
            if let Some(q) = beside(own, z, &taken, free) {
                self.walk((false, p), (from + 0.25 * dice(p, 411), from + LEAD), &(ground.way)(own, q));
                at.insert((false, p), q);
                taken[n] = q;
            } else {
                taken[n] = own;
            }
        }
        let after: HashSet<u32> = blows.iter().filter(|b| b.deed == Deed::Lunge).map(|b| b.at).collect();
        for &p in &people {
            let who = (false, p);
            let arm = blows.iter().find(|b| b.by == p && matches!(b.deed, Deed::Shot | Deed::Swing)).map(|b| b.arm);
            let near = |z: &u32| dist(stands[z].1, at[&who]);
            let first = blows.iter().find(|b| b.by == p && b.deed != Deed::Lunge && stands.contains_key(&b.at));
            let first = first
                .map(|b| b.at)
                .or_else(|| stands.keys().copied().min_by(|a, b| near(a).total_cmp(&near(b)).then(a.cmp(b))));
            let what = match arm {
                Some(a) if a.gun() => Doing::Aim(a),
                Some(Arm::Hands | Arm::Knife) => Doing::Ready,
                Some(_) => Doing::Guard,
                None if blows.iter().any(|b| b.by == p && b.deed == Deed::Break) => Doing::Cower,
                None if after.contains(&p) => Doing::Held,
                // (nobody goes for them, and they do nothing)
                None if dice(p, 412) < 0.5 => Doing::Cower,
                None => Doing::Ready,
            };
            self.rest(who, what);
            self.act(who, from + 0.3 * dice(p, 407), from + LEAD, what, first.map(|z| (true, z)));
        }
        let end = from + long(c, brief);
        for (n, r) in rounds(blows).into_iter().enumerate() {
            let t = from + LEAD + n as f32 * round;
            let of: Vec<&Blow> = blows.iter().filter(|b| b.round == r).collect();
            let mut did: HashMap<u32, usize> = HashMap::new();
            // ---- the living
            for b in of.iter().filter(|b| matches!(b.deed, Deed::Shot | Deed::Swing | Deed::Reload)) {
                let who = (false, b.by);
                let Some(&own) = at.get(&who) else { continue };
                let many = of.iter().filter(|o| o.by == b.by && o.deed == b.deed).count();
                let k = did.entry(b.by).or_default();
                let s = t + round * (0.10 + 0.40 * (*k as f32 + 0.5) / many as f32) + 0.15 * dice(b.by ^ n as u32, 408);
                *k += 1;
                match b.deed {
                    Deed::Reload => self.act(who, t, t + 0.5 * round, Doing::Load, None),
                    Deed::Shot => self.shot(b, s, None),
                    _ => {
                        // (within reach of it)
                        if let Some(&(_, z)) = stands.get(&b.at) {
                            let others: Vec<P> =
                                people.iter().filter(|o| **o != b.by).map(|o| at[&(false, *o)]).collect();
                            if let Some(q) = beside(own, z, &others, free) {
                                self.walk(who, (s - 0.9, s - 0.3), &(ground.way)(own, q));
                                at.insert(who, q);
                            }
                        }
                        let what = if matches!(b.arm, Arm::Hands | Arm::Knife) { Doing::Stab } else { Doing::Swing };
                        self.act(who, s - 0.45, s + 0.45, what, Some((true, b.at)));
                        self.struck(b.at, b.by, s, b.came);
                    }
                }
                if let (Came::Staggered, Some(s_)) = (b.came, stands.get_mut(&b.at)) {
                    let own = at[&who];
                    // (a step back)
                    let far = dist(own, s_.1).max(0.1);
                    let q = mix(own, s_.1, (far + 0.35) / far);
                    if far < 2.2 && free(s_.1, q) {
                        self.goal((true, b.at), s, s + 0.3, q);
                        s_.1 = q;
                    }
                }
            }
            // ---- the dead
            for b in of.iter().filter(|b| matches!(b.deed, Deed::Lunge | Deed::Pull)) {
                let z = if b.deed == Deed::Lunge { b.by } else { b.at };
                let p = if b.deed == Deed::Lunge { b.at } else { b.of };
                let (Some(&own), Some(&(_, st))) = (at.get(&(false, p)), stands.get(&z)) else { continue };
                let s = t + round * (0.58 + 0.16 * dice(z ^ n as u32, 409));
                let far = dist(own, st).max(0.05);
                let near = (ground.near)((false, p));
                let dir = ((st.0 - own.0) / far, (st.1 - own.1) / far);
                let off = |d: f32| (own.0 + dir.0 * d, own.1 + dir.1 * d);
                if b.deed == Deed::Pull {
                    let who = (false, b.by);
                    let Some(&h) = at.get(&who) else { continue };
                    let q = (st.0 - dir.1 * 0.8, st.1 + dir.0 * 0.8);
                    if dist(h, q) > 0.6 && free(h, q) {
                        self.goal(who, s - 0.35, s, q);
                        at.insert(who, q);
                    }
                    self.act((true, z), s - 0.25, s + 0.1, Doing::Lunge, Some((false, p)));
                    self.act(who, s, s + 0.5, Doing::Pull, Some((true, z)));
                    self.act((true, z), s + 0.1, s + 0.6, Doing::Jolt, Some((false, p)));
                    if free(own, off(near + 0.8)) {
                        self.goal((true, z), s + 0.1, s + 0.5, off(near + 0.8));
                        stands.insert(z, (p, off(near + 0.8)));
                    }
                    continue;
                }
                self.goal((true, z), s - 0.3, s, off(near - 0.45));
                self.act((true, z), s - 0.3, s + 0.1, Doing::Lunge, Some((false, p)));
                if b.came == Came::Nothing {
                    self.act((false, p), s - 0.05, s + 0.25, Doing::Held, Some((true, z)));
                    self.goal((true, z), s + 0.1, s + 0.5, off(near + 0.2));
                    stands.insert(z, (p, off(near + 0.2)));
                    continue;
                }
                let till = (t + round).max(s + 0.8);
                self.act((true, z), s, till, Doing::Grab, Some((false, p)));
                self.moments.push(Moment { at: s + 0.2, cue: Cue::Blood, by: (true, z), of: (false, p), from: None });
                if b.came == Came::Killed {
                    self.act((false, p), s, s + 0.4, Doing::Held, Some((true, z)));
                    self.act((false, p), s + 0.4, s + 0.9, Doing::Fall, Some((true, z)));
                    self.parts.entry((false, p)).or_default().down = Some(s + 0.9);
                } else {
                    self.act((false, p), s, s + 0.7, Doing::Held, Some((true, z)));
                    self.act((false, p), s + 0.7, end.max(s + 1.5), Doing::Hurt, Some((true, z)));
                    let back = off(-1.5);
                    if free(own, back) {
                        self.goal((false, p), s + 0.7, s + 1.1, back);
                        at.insert((false, p), back);
                    }
                    self.rest((false, p), Doing::Hurt);
                }
            }
        }
        for (z, (_, p)) in stands {
            at.insert((true, z), p);
        }
    }
}

/// Where somebody has to go to strike at what is at `z`; none if they are near enough, or cannot get there.
fn beside(own: P, z: P, taken: &[P], free: &dyn Fn(P, P) -> bool) -> Option<P> {
    let far = dist(own, z);
    if far <= REACH {
        return None;
    }
    let base = (own.1 - z.1).atan2(own.0 - z.0);
    [0.0, 0.7, -0.7, 1.4, -1.4, 2.1, -2.1, 2.8].iter().find_map(|a| {
        let a = base + a;
        let q = (z.0 + ARM * a.cos(), z.1 + ARM * a.sin());
        (free(z, q) && taken.iter().all(|t| dist(*t, q) > 0.5)).then_some(q)
    })
}

/// The world as it is while they fight: whoever takes part is where that is, and as they were before.
fn while_they_fight(now: &Snap, prev: &Snap, clashes: &[Clash]) -> Snap {
    let mut s = now.clone();
    let mut done: HashSet<Who> = HashSet::new();
    for c in clashes {
        for (undead, all) in [(false, &c.people), (true, &c.undead)] {
            let (f, was) = if undead { (&mut s.undead, &prev.undead) } else { (&mut s.people, &prev.people) };
            for p in all {
                let k = p.id as usize;
                // (in a car they stay in it)
                if k >= f.x.len() || f.at[k] < -1 || !done.insert((undead, p.id)) {
                    continue;
                }
                let gone = state::DEAD | state::GONE;
                f.s[k] = was.s.get(k).copied().filter(|s| s & gone == 0).unwrap_or(f.s[k] & !gone);
                // (they may have gone in or out since; those who are fired at from a house are before it)
                let b = if undead && c.how != How::Close { -1 } else { c.b };
                (f.x[k], f.y[k], f.at[k]) = (p.x, p.y, b);
                if b >= 0 {
                    f.floor[k] = c.floor;
                }
            }
        }
    }
    s
}
