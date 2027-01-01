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

use std::collections::{BTreeMap, HashMap, HashSet};
use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};

use sim_core::history::record::state;
use sim_core::tick::blows::{self, Arm, Blow, Came, Clash, Deed, How};
use sim_core::tick::Heard;

use super::gait::{dist, mix, turn, Beat, Mover, P};
use super::mesh::dice;
use super::walls::{along as go_along, Walls};
use crate::snap::Snap;

/// Up to this share of a tick they fight; then what came of it is there.
pub const ENDS: f32 = 0.94;
/// So much of a tick a fight takes at most.
const MOST: f32 = 0.42;
/// Ticks shorter than this, s, show only what is left behind.
const SHORT: f32 = 0.3;
/// Those who go for the same one do so one after the other, from this share of a round on and for so much of it.
const WAVE: (f32, f32) = (0.3, 0.62);
/// For so much of a round, one after the other, where there are several: some are at them while others reel, and they do not
/// all come and go together.
const APART_BY: f32 = 0.7;
/// How fast, m/s, one comes nearer that is to lunge soon, and up to where it does, m.
const CREEPS: (f32, f32) = (0.6, 1.2);
/// One that is kept off goes back so far, m, by the way that it came: from bare hands, and from a gun held across. And how
/// fast it does, m/s, and how fast it was at them, so that a longer way takes longer.
const SHOVED: (f32, f32) = (0.35, 0.7);
const REELS: f32 = 2.0;
const RUSHES: f32 = 2.7;
/// Nobody steps back to where one of the undead is nearer than this, m.
const CLEAR: f32 = 1.25;
/// So much later than the first of them, s, the last of those who come for somebody are there.
const STRAGGLES: f32 = 0.5;
/// s of a close round: as it is, and in brief.
const ROUND: [f32; 2] = [2.2, 1.4];
/// From this round on there are only those still held, and whoever helps them: so much of the time is enough for that.
const HELD_FROM: u8 = 4;
const HELD_TAKES: f32 = 0.68;
/// s until they are upon each other.
const LEAD: f32 = 1.3;
/// So long before it, s, whoever comes from farther off can be on the way.
const EARLY: f32 = 5.0;
/// How fast the undead come then, m/s of the same time.
const COMES: f32 = 4.5;

/// How far off those are fired at who come for somebody with a gun, m, if there is room; the engine fights "close"
/// up to 30 m, and knows nothing of anybody being held.
const OFF: [f32; 4] = [4.4, 3.4, 2.5, 1.7];
/// How near they get between one lunge and the next, m, and how long the last rush takes, s.
const NEARER: f32 = 2.5;
const RUSH: f32 = 0.75;
/// s for which a lunge that has landed is seen, before what comes of it.
const LANDS: f32 = 0.18;
/// Whoever has farther to go to a fight in a house than this lets them, m/s, is late for it.
const HASTE: f32 = 6.0;
/// From one they fight to the next: how fast at most, m/s of the same time, and how long the others wait for that.
const ACROSS: f32 = 6.0;
const WAITS: f32 = 6.0;
/// Farther than this from where they have to be, m, they go on as they came until the fight begins.
const OWN_WAY: f32 = 8.0;
/// No faster than this to where they have to be, m/s.
const HURRY: f32 = 60.0;
/// Whoever is not where they have to be so long after they set out for it leaves whatever way they were on, s.
const LATE: f32 = 0.15;
/// A step back of whoever has kept one off, and how far they give way in all, m.
const BACK: f32 = 1.0;
const GIVES: f32 = 4.0;
/// s that one takes to fall: as it is, and in brief, where all goes faster.
const FALLS: [f32; 2] = [0.75, 1.3];

/// How near one has to be to strike, and where one stands then, m.
const REACH: f32 = 1.0;
/// Of the twelve sides from which one can come at somebody, how many are to be open.
const ROOM: usize = 9;
/// s at least from one thing that is done to somebody to the next.
const AFTER: f32 = 0.12;
const ARM: f32 = 0.85;
/// How much nearer than arm's length one of the undead is that has hold of somebody, m: their bodies touch.
const UPON: f32 = 0.52;
/// How long somebody takes to go down over backwards, s; how far they come to lie from where they stood, m; and how
/// long it is seen at least that they are fed on, before anything else comes of it, s.
const TOPPLES: (f32, f32, f32) = (0.9, 0.55, 1.6);
/// Where they kneel who feed on somebody: along the body, towards the head, and to the side of it, m.
const KNEELS: [(f32, f32); 10] = [
    (0.28, 0.56),
    (0.28, -0.56),
    (-0.35, 0.52),
    (-0.35, -0.52),
    (1.12, 0.0),
    (0.80, 0.62),
    (0.80, -0.62),
    (-0.95, 0.10),
    (-0.86, 0.62),
    (-0.86, -0.62),
];
/// Whoever pulls one of the undead off somebody: how long they are at it, how far it is dragged away from them, and
/// how far they back out of its reach, s and m.
const PULLS: (f32, f32, f32) = (0.8, 1.3, 0.7);
/// How far apart the undead stand who have come for somebody, m, and how much rather one stands beside another than
/// behind it, for each m farther back. Where one looks from only tells between places that are about as good, m.
const ABREAST: f32 = 0.55;
const BEHIND: f32 = 0.6;
const LOOKS: f32 = 0.08;
/// Other places to either side, as an angle from where they were.
const TURNS: [f32; 12] = [0.0, 0.5, -0.5, 1.0, -1.0, 1.5, -1.5, 2.0, -2.0, 2.5, -2.5, 3.1];
/// Those who have no part in it keep so far from the undead, m, if there is room.
const SHUNS: f32 = 3.5;
/// Whoever stands so near before another as one looks at them hides most of them, m.
const HIDES: f32 = 2.2;

/// How much farther off those are who find no room at arm's length, and reach in between the others, m; how far apart
/// two are who have hold of the same one, and whoever crawls from anybody, m; and how near the head of one that crawls is.
const RANKS: [f32; 3] = [0.0, 0.14, 0.28];
const APART: (f32, f32) = (0.46, 0.62);
const PRONE: f32 = 0.42;
/// How long the others who came for somebody take to see that they are down, s: at least, and up to so much more.
const DAWNS: (f32, f32) = (0.35, 1.1);
/// The steps back of whoever is hurt and has got loose for good, s and m.
const LOOSE: (f32, f32) = (0.95, 1.5);
/// From the back up onto the feet, s.
const RISES: f32 = 2.6;
/// How far those who wrestle sway to and fro, m, and what an attempt to get loose moves them, m.
const SWAYS: f32 = 0.07;
const HEAVES: f32 = 0.17;
/// Of every so many s that somebody is held they push for this share.
const STRAINS: (f32, f32) = (1.5, 0.36);

type Window<'a> = dyn Fn(P, P, &[P]) -> Option<P> + 'a;

/// What is around those who fight: whether one can step from a place straight to another, and the way on
/// foot, around what stands there.
pub struct Ground<'a> {
    pub free: &'a dyn Fn(P, P) -> bool,
    pub way: &'a dyn Fn(P, P) -> Vec<P>,
    /// How near one can get to somebody, m: who sits in a car is not to be touched.
    pub near: &'a dyn Fn(Who) -> f32,
    /// Whether somebody who is not to be seen yet will be, in the house that is open.
    pub comes: &'a dyn Fn(Who) -> bool,
    /// Where to stand at a window of the house that somebody is in, to see a place outside, and not where
    /// others stand.
    pub window: &'a Window<'a>,
    /// Everybody there, whether in a fight or not, and whether they only stand about.
    pub about: &'a dyn Fn() -> Vec<(Who, P, bool)>,
    /// Whether one of the undead crawls.
    pub crawls: &'a dyn Fn(u32) -> bool,
    /// Which way on the ground is towards whoever looks at it.
    pub front: P,
}

/// How much later than reckoned a shot can come that nobody has looked at yet, as a share of the tick (of 134 in an
/// outbreak, 131 came within 0.01 and the last 0.037 later).
const UNSEEN: f32 = 0.04;

/// Open ground with nobody else about.
const OPEN: Ground = Ground {
    free: &|_, _| true,
    way: &|a, b| vec![a, b],
    near: &|_| 1.0,
    comes: &|_| false,
    window: &|_, _, _| None,
    about: &Vec::new,
    crawls: &|_| false,
    front: (0.0, 1.0),
};

impl Ground<'_> {
    /// Whether somebody at `o` stands before what is at `z`, as it is looked at.
    fn hides(&self, o: P, z: P) -> bool {
        let (before, aside) = along(o, z, self.front);
        (0.0..HIDES).contains(&before) && aside < 0.7
    }

    /// How badly one sees what happens at `z` when somebody at `own` fires at it: whether others are in the way of
    /// the shot, or anybody stands before it.
    fn crowded(&self, own: P, z: P, others: &[P]) -> i32 {
        let far = dist(own, z).max(0.1);
        let aim = ((z.0 - own.0) / far, (z.1 - own.1) / far);
        let of = |o: &P| {
            let (shot, wide) = along(*o, own, aim);
            let hit = (0.2..far + 0.6).contains(&shot) && wide < 0.45;
            3 * i32::from(hit) + 2 * i32::from(dist(*o, z) < 0.8) + 2 * i32::from(self.hides(*o, z))
        };
        others.iter().map(of).sum::<i32>() + 2 * i32::from(self.hides(own, z))
    }
}

/// How far `o` is from `from` in a direction, and how far beside it.
fn along(o: P, from: P, d: P) -> (f32, f32) {
    let v = (o.0 - from.0, o.1 - from.1);
    (v.0 * d.0 + v.1 * d.1, (v.0 * d.1 - v.1 * d.0).abs())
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
    /// The hands up before one of them.
    Ward,
    /// Keeping one off, with the hands or with the gun held across.
    Shove(Arm),
    /// A step back with the gun up.
    Back(Arm),
    /// Held by one of them.
    Held,
    /// Held, and with all their weight against it.
    Strain,
    /// Loose, and backwards out of reach on their own feet.
    Backs,
    /// Out, on their back, while they are fed on; and up again, if that ended in time.
    Writhe,
    Rise,
    /// Snatched away from the teeth or the nails.
    Wince,
    /// A hand on what was bitten.
    Nurse,
    /// It is over: the gun is down, and they look about.
    Lower(Arm),
    Cower,
    Fall,
    Lunge,
    /// Before somebody, between one lunge and the next.
    Claws,
    Grab,
    /// On its knees over somebody who has gone down.
    Feed,
    Jolt,
    Drop,
    /// The legs are gone from under it.
    Trip,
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
    /// The second was hit so that it shows; for good.
    Blood(bool),
    /// A shot at the second went past.
    Dust,
    /// A shot, a stroke, a lunge or a pull at the second, and what came of it. (To be told by; it is the
    /// figures, the flash and the blood that show it.)
    Blow(Deed, Came),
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
    /// The way from where they get to in this tick to where they stand in the fight, when they set out for it, and when
    /// they are there.
    joins: Option<(Vec<P>, f32, f32)>,
    /// From when on they lie there, or crawl.
    down: Option<f32>,
    crawls: Option<f32>,
    /// What they do between one thing and the next.
    rest: Option<Doing>,
    /// When they threw themselves against whoever holds them, and which way.
    heaves: Vec<(f32, P)>,
}

/// A group of fights that belong together, worked out.
#[derive(Default)]
struct Reel {
    parts: HashMap<Who, Part>,
    moments: Vec<Moment>,
    /// When each of them last did something, and when something was last done to them.
    did: HashMap<Who, f32>,
    had: HashMap<Who, f32>,
    /// s that one takes to fall.
    falls: f32,
    /// The fight that is being worked out, and who fires when.
    of: usize,
    shots: Vec<Shot>,
    /// How far it is already when it is worked out, s, if somebody looks.
    since: Option<f32>,
}

/// Whoever made a noise no farther than this from where a fight has them made it there, m.
const SAME_PLACE: f32 = 10.0;

/// Whoever is this far from where they fought when the tick ends has gone off since, m.
const AWAY: f32 = 40.0;

/// Fights that somebody takes part in one after the other.
struct Bout {
    /// The fights, when each begins and how long it takes, s when nobody is in a hurry.
    clashes: Vec<(usize, f32, f32)>,
    long: f32,
    /// Only what decides it is shown.
    brief: bool,
    /// From when to when it is on the screen, as shares of the tick.
    span: (f32, f32),
    reel: Option<Reel>,
    /// How far it was when the pace last changed, and how fast it went before.
    paced: (f32, f32),
    /// It could not begin yet, for want of somebody, up to this share of the tick.
    waited: Option<f32>,
    /// Whether it is known where those stand who are not seen yet from the last tick.
    met: bool,
    /// What it is like where nobody looks, for when each shot is heard elsewhere.
    unseen: OnceLock<(Vec<Shot>, f32)>,
}

/// The fight in which somebody fires, who that is, and when for the first time.
type Shot = (usize, u32, f32);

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
    /// Where they were who fought in the last tick.
    last: HashMap<Who, P>,
    /// What is left of the way of those who are going to some place in it.
    ways: HashMap<Who, (P, Vec<P>)>,
    /// Those who come to a fight on one way with where they were going, and until when.
    /// The second: straight there from where they were in the house, so that they are where they are to be all the while.
    on_way: HashMap<Who, (f32, bool)>,
    /// How far those who wrestle are drawn from where they stand, m, and turned, rad.
    sways: HashMap<Who, (P, f32)>,
    /// Those who were seen to get up again in this tick, since when, and s that it takes: they finish that when the fight
    /// is over, and stay on their feet until the next tick.
    risen: HashMap<u32, (f32, f32)>,
    /// Where one saw them fall: there they lie.
    pub fell: HashMap<Who, P>,
}

/// The blows that are shown: all, or those that something came of, what somebody held tries in vain, the first shot of
/// whoever fires (there are those who heard it), and the first of whoever else did anything.
fn told(c: &Clash, brief: bool) -> Vec<Blow> {
    if !brief {
        return c.blows.clone();
    }
    let counts =
        |b: &Blow| b.came > Came::Stopped || b.came == Came::Held || matches!(b.deed, Deed::Break | Deed::Struggle);
    let mut did: HashSet<(bool, u32)> =
        c.blows.iter().filter(|b| counts(b)).map(|b| (b.deed.of_the_undead(), b.by)).collect();
    let mut fired: HashSet<u32> = HashSet::new();
    let mut first = |b: &Blow| b.deed == Deed::Shot && fired.insert(b.by);
    let own = c.blows.iter().filter(|b| first(b) | counts(b) || did.insert((b.deed.of_the_undead(), b.by)));
    own.copied().collect()
}

/// The rounds in which something is shown, in order.
fn rounds(blows: &[Blow]) -> Vec<u8> {
    let mut r: Vec<u8> = blows.iter().filter(|b| b.deed != Deed::Break).map(|b| b.round).collect();
    r.sort_unstable();
    r.dedup();
    r
}

/// s that a round takes.
fn takes(round: u8, brief: bool) -> f32 {
    ROUND[usize::from(brief)] * if round < HELD_FROM { 1.0 } else { HELD_TAKES }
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
        How::Close => LEAD + rounds(&b).into_iter().map(|r| takes(r, brief)).sum::<f32>().max(takes(0, brief)) + 0.5,
        _ if n == 0 => 0.0,
        _ => 1.1 + n as f32 * gap(n),
    }
}

/// What comes from windows is all at once, whatever goes on before the house.
fn from_window(c: &Clash) -> bool {
    matches!(c.how, How::Window | How::Watch)
}

/// Whether anything comes of what one of the undead does, or is done to it.
fn lands(c: &Clash, z: u32) -> bool {
    let of = |b: &&Blow| if b.deed.of_the_undead() { b.by == z } else { b.at == z };
    c.blows.iter().filter(of).any(|b| b.came != Came::Nothing)
}

/// Whom one of the undead is after in a fight, or who is after it, if it is on record.
fn after(blows: &[Blow], z: u32) -> Option<u32> {
    let lunges = blows.iter().find(|b| b.deed == Deed::Lunge && b.by == z).map(|b| b.at);
    lunges.or_else(|| blows.iter().find(|b| !b.deed.of_the_undead() && b.at == z).map(|b| b.by))
}

/// Whoever goes to one of the undead to strike it that is after somebody else: which one.
fn helps(blows: &[Blow], p: u32) -> Option<u32> {
    let z = blows.iter().find(|b| b.deed == Deed::Swing && b.by == p).map(|b| b.at)?;
    after(blows, z).is_some_and(|o| o != p).then_some(z)
}

/// Everybody who has to do with a blow.
fn parties(b: &Blow) -> impl Iterator<Item = Who> {
    let undead = b.deed.of_the_undead();
    [(undead, b.by), (!undead, b.at), (false, b.of)].into_iter().filter(|w| w.1 != u32::MAX)
}

/// Everybody in a fight.
fn all(c: &Clash) -> impl Iterator<Item = Who> + '_ {
    c.people.iter().map(|p| (false, p.id)).chain(c.undead.iter().map(|p| (true, p.id)))
}

/// Until when those of the fights before are busy with them, s.
#[derive(Default)]
struct Busy {
    all: HashMap<Who, f32>,
    by_hand: HashMap<Who, f32>,
}

impl Busy {
    /// When a fight can begin: whoever was in one before has to be done with it. But hand to hand the people do not wait
    /// for one of the undead that is still at somebody else: it joins them when it can ([`Reel::close`]). What comes
    /// from windows is all at once, but for those who were fought hand to hand before.
    fn until(&self, c: &Clash) -> f32 {
        let before = if from_window(c) { &self.by_hand } else { &self.all };
        let own = all(c).filter(|w| !w.0 || c.how != How::Close);
        own.filter_map(|w| before.get(&w)).copied().fold(0.0, f32::max)
    }

    fn with(&mut self, c: &Clash, end: f32) {
        for w in all(c) {
            let f = self.all.entry(w).or_default();
            *f = f.max(end);
            if !from_window(c) {
                self.by_hand.insert(w, *f);
            }
        }
    }
}

/// (see [`Bout::paced`]) Always as fast as now.
const SAME: (f32, f32) = (f32::MIN, 1.0);

impl Bout {
    fn new(clashes: &[Clash], own: &[usize], lasts: f32) -> Bout {
        let lay = |brief: bool| {
            let mut busy = Busy::default();
            let mut end: f32 = 0.0;
            let mut out = vec![];
            for &k in own {
                let c = &clashes[k];
                let (t, l) = (busy.until(c), long(c, brief));
                out.push((k, t, l));
                if l > 0.0 {
                    // (those who come to it later are about as long at it from then on)
                    let late = c.undead.iter().filter(|z| c.how == How::Close && lands(c, z.id));
                    let late = late.filter_map(|z| busy.all.get(&(true, z.id))).copied().fold(t, f32::max);
                    busy.with(c, late + l);
                    end = end.max(late + l);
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
        // (and a moment for those who are left)
        let till = ENDS - 0.03 - 0.04 * dice(own[0] as u32, 401);
        let span = (till - end.min(room) / lasts, till);
        Bout {
            clashes: clashes_,
            long: end.max(0.1),
            brief,
            span,
            reel: None,
            paced: SAME,
            waited: None,
            met: false,
            unseen: OnceLock::new(),
        }
    }

    /// Works all of its fights out. Gives back when each begins and how long it takes then, and how long all do.
    /// `since`: how far it is by now, s.
    fn lay(
        &self,
        clashes: &[Clash],
        at: &mut HashMap<Who, P>,
        ground: &Ground,
        since: Option<f32>,
    ) -> (Reel, Vec<(usize, f32, f32)>, f32) {
        let (mut r, mut own, mut long) = (Reel { since, ..Reel::default() }, self.clashes.clone(), self.long);
        // (where many go for the same one it takes longer than was thought, and what follows comes later)
        let mut busy = Busy::default();
        for (k, from, lasts) in &mut own {
            let c = &clashes[*k];
            *from = busy.until(c);
            r.of = *k;
            let end = r.lay(c, *from, self.brief, at, ground).max(*from + *lasts);
            if *lasts > 0.0 {
                busy.with(c, end);
            }
            *lasts = end - *from;
            long = long.max(end);
        }
        (r, own, long)
    }

    /// When somebody first fires in one of its fights, as a share of the tick: as it is seen, or, if nobody looks, as
    /// it would be.
    fn fires(&self, clashes: &[Clash], k: usize, by: u32) -> Option<f32> {
        let first = |shots: &[Shot], long: f32| {
            let own = shots.iter().filter(|s| s.0 == k && s.1 == by).map(|s| s.2 / long);
            own.min_by(f32::total_cmp)
        };
        let seen = self.reel.as_ref().and_then(|r| first(&r.shots, self.long));
        // (in a house that is closed nothing is seen of it)
        let far = seen.or_else(|| {
            let (shots, long) = self.unseen.get_or_init(|| {
                let part = |undead| move |p: &blows::Part| ((undead, p.id), (p.x, p.y));
                let own = self.clashes.iter().map(|c| &clashes[c.0]);
                let all = own.flat_map(|c| c.people.iter().map(part(false)).chain(c.undead.iter().map(part(true))));
                let (r, _, long) = self.lay(clashes, &mut all.collect(), &OPEN, None);
                (r.shots, long)
            });
            first(shots, *long)
        })?;
        // (one that has to wait for somebody comes later by that)
        let from = self.waited.map_or(self.span.0, |w| self.span.0.max(w));
        let share = from + (self.span.1 - from) * far;
        // (as somebody sees it, there are walls and yards on the way: it can come a little later than without them)
        Some(if seen.is_some() { share } else { (share + UNSEEN).min(self.span.1.max(share)) })
    }

    /// How far it is, s as it takes when nobody is in a hurry; below 0 before it.
    fn now(&self, share: f32) -> f32 {
        (share - self.span.0) / (self.span.1 - self.span.0).max(1e-6) * self.long
    }

    /// How long ago something was that came at `at`, s on the screen; below 0 if it is still to come.
    fn ago(&self, at: f32, share: f32, lasts: f32) -> f32 {
        let (t, quick, (since, before)) = (self.now(share), self.quick(lasts), self.paced);
        if at >= since {
            return (t - at) / quick;
        }
        (t - since) / quick + (since - at) / before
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
        self.last = if next { std::mem::take(&mut self.at) } else { HashMap::new() };
        self.at.clear();
        self.shown.clear();
        self.on_way.clear();
        self.ways.clear();
        self.risen.clear();
        (self.during, self.over, self.lasts) = (None, false, 0.0);
        self.clashes = if next { now.clashes.clone() } else { Arc::default() };
        if self.sways.len() > 200 {
            self.sways.clear();
        }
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
                true => Bout {
                    clashes: vec![],
                    long: 0.1,
                    brief: false,
                    span: (0.0, 0.1),
                    reel: None,
                    paced: SAME,
                    waited: None,
                    met: false,
                    unseen: OnceLock::new(),
                },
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
        // (when each is due there is settled before any of it is in view: whoever is followed on the way to one, or
        // looked at, goes there at one pace, and does not run the last of it when the fight comes into view)
        if self.lasts == 0.0 {
            self.group(beat.lasts);
        }
        if self.during.is_none() && self.clashes.iter().any(near) {
            self.during = Some(Arc::new(while_they_fight(now, prev, &self.clashes)));
            new = true;
        }
        match &self.during {
            Some(d) => (d.clone(), prev.clone(), new),
            None => (now.clone(), prev.clone(), false),
        }
    }

    /// Ticks take longer now, or less long. What has begun goes on as it was laid out.
    fn repace(&mut self, beat: Beat) {
        if self.lasts == beat.lasts || self.lasts == 0.0 {
            return;
        }
        let share = Fights::share(beat);
        for b in self.bouts.iter_mut().filter(|b| !b.clashes.is_empty()) {
            if b.span.0 <= share {
                b.paced = (b.now(share), b.quick(self.lasts));
                continue;
            }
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
                to += (b.span.1 - b.span.0) * (first.1 + first.2) / b.long;
            }
        }
        Some(beat.came + to * beat.lasts)
    }

    /// The people that one of the undead has to do with in the first of its fights of this tick, out of doors.
    pub fn foes(&self, z: u32) -> impl Iterator<Item = u32> + '_ {
        let b = self.of.get(&(true, z)).filter(|_| !self.over).map(|b| &self.bouts[*b]);
        let own = b.into_iter().flat_map(|b| b.clashes.iter()).map(|c| &self.clashes[c.0]);
        let first = own.into_iter().find(move |c| all(c).any(|w| w == (true, z)));
        first.filter(|c| c.b < 0).into_iter().flat_map(|c| c.people.iter().map(|p| p.id))
    }

    /// Whether somebody is at their fight of this tick by now, or has been.
    pub fn has_come(&self, who: Who, beat: Beat) -> bool {
        self.during.is_some()
            && self.of.contains_key(&who)
            && (self.over || self.due(who, beat).is_some_and(|due| due < beat.time))
    }

    /// The shares of the tick at which the noise falls that one of the undead goes after: when whoever made it begins to
    /// fight there, and when their gun first flashes, if it was a shot. Nothing if that is in none of the fights.
    pub fn noise(&self, of: &Heard) -> Option<(f32, Option<f32>)> {
        let mut first: Option<((bool, bool), f32, &Bout, usize)> = None;
        for b in &self.bouts {
            for (k, from, _) in &b.clashes {
                let c = &self.clashes[*k];
                let Some(p) = c.people.iter().find(|p| i64::from(p.id) == i64::from(of.by)) else { continue };
                let fires = c.blows.iter().any(|b| b.deed == Deed::Shot && b.by == p.id);
                let share = b.span.0 + (b.span.1 - b.span.0) * from / b.long;
                // (somebody can be in several: the one of that kind, and in that place)
                let other = (of.gun && !fires, dist((p.x, p.y), (of.x, of.y)) > SAME_PLACE);
                if first.is_none_or(|o| (other, share) < (o.0, o.1)) {
                    first = Some((other, share, b, *k));
                }
            }
        }
        let (_, begins, b, k) = first?;
        let fires = u32::try_from(of.by).ok().filter(|_| of.gun).and_then(|by| b.fires(&self.clashes, k, by));
        Some((begins, fires))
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
        if self.over {
            return;
        }
        self.repace(beat);
        if self.during.is_none() {
            return;
        }
        let share = Fights::share(beat);
        let clashes = self.clashes.clone();
        for (k, b) in self.bouts.iter_mut().enumerate() {
            if b.reel.is_some() || b.clashes.is_empty() || b.met && b.now(share) < -EARLY {
                continue;
            }
            if !b.clashes.iter().any(|c| near(&clashes[c.0])) {
                continue; // (it is asked again)
            }
            if !b.met {
                // (who is at arm's length from the first moment that one looks does not stand about either)
                b.met = true;
                for w in b.clashes.iter().flat_map(|c| all(&clashes[c.0])) {
                    if let (false, Some(p)) = (self.last.contains_key(&w), spot(w)) {
                        self.last.insert(w, p);
                    }
                }
                if b.now(share) < -EARLY {
                    continue;
                }
            }
            let mut at: HashMap<Who, P> = HashMap::new();
            let mut missing = vec![];
            for w in b.clashes.iter().flat_map(|c| all(&clashes[c.0])) {
                match spot(w) {
                    Some(p) => _ = at.insert(w, p),
                    None => missing.extend((ground.comes)(w).then_some(w)),
                }
            }
            if at.is_empty() {
                continue;
            }
            // (it begins when all of them have come in, if that is not too late; for whoever kills there it waits
            // longer, or somebody falls and nobody has done it)
            let blows = || b.clashes.iter().flat_map(|c| &clashes[c.0].blows).filter(|b| b.came == Came::Killed);
            let kills = missing.iter().any(|w| blows().any(|b| w == &(b.deed.of_the_undead(), b.by)));
            if !missing.is_empty() && b.now(share) < if kills { 0.8 } else { 0.5 } * b.long {
                b.waited = Some(share);
                continue;
            }
            if b.waited.take().is_some() {
                // (from its beginning, at the pace of now: nothing of it was seen at the one before)
                (b.span.0, b.paced) = (b.span.0.max(share), SAME);
            }
            self.at.extend(at.iter().map(|(w, p)| (*w, *p)));
            let (mut r, own, long) = b.lay(&clashes, &mut at, ground, Some(b.now(share)));
            (b.clashes, b.long) = (own, long);
            for p in r.parts.values_mut() {
                p.acts.sort_by(|a, b| a.from.total_cmp(&b.from));
                p.goals.sort_by(|a, b| a.from.total_cmp(&b.from));
            }
            r.moments.sort_by(|a, b| a.at.total_cmp(&b.at));
            for w in r.parts.keys() {
                self.of.entry(*w).or_insert(k);
            }
            b.reel = Some(r);
        }
    }

    /// The same for everybody who fights in a building.
    pub fn due_in(&self, b: i32, beat: Beat) -> HashMap<Who, f32> {
        let here = self.clashes.iter().filter(|c| c.b == b && self.during.is_some());
        here.flat_map(all).filter_map(|w| Some((w, self.due(w, beat)?))).collect()
    }

    /// Whom each of the undead goes for in the first of its fights in a building.
    pub fn after_in(&self, b: i32) -> HashMap<u32, u32> {
        let (mut of, mut by): (HashMap<u32, u32>, HashMap<u32, u32>) = Default::default();
        for c in self.clashes.iter().filter(|c| c.b == b && c.how == How::Close && self.during.is_some()) {
            by.clear();
            let (mut own, mut strikes): (HashMap<u32, u32>, HashMap<u32, u32>) = Default::default();
            for b in &c.blows {
                if b.deed == Deed::Swing {
                    strikes.entry(b.by).or_insert(b.at);
                }
                match b.deed {
                    Deed::Lunge => _ = own.entry(b.by).or_insert(b.at),
                    d if !d.of_the_undead() => _ = by.entry(b.at).or_insert(b.by),
                    _ => {}
                }
            }
            for z in &c.undead {
                if let Some(p) = own.get(&z.id).or_else(|| by.get(&z.id)) {
                    // (one who goes to help somebody else is there by then)
                    let meets = strikes.get(p).and_then(|o| own.get(o)).unwrap_or(p);
                    of.entry(z.id).or_insert(*meets);
                }
            }
        }
        of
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

    /// Whether two are in the same fight, as long as it goes on.
    pub fn against(&self, a: Who, b: Who) -> bool {
        self.busy(a) && self.of.get(&a) == self.of.get(&b)
    }

    /// Moves one of those who fight, and settles what they are seen to do.
    #[allow(clippy::too_many_arguments)]
    pub fn go(
        &mut self,
        m: &mut Mover,
        who: Who,
        crawler: bool,
        corpse: (f32, bool),
        beat: Beat,
        dt: f32,
        walls: Walls,
    ) {
        let was = self.shown.remove(&who);
        self.moves(m, who, crawler, corpse, beat, dt, walls, was);
        self.sway(m.at, who, beat, dt, walls);
    }

    /// How those who have hold of each other shift their weight. Only the picture of them moves: where they stand is as
    /// it was.
    fn sway(&mut self, at: P, who: Who, beat: Beat, dt: f32, walls: Walls) {
        let to = self.wrestles(who, beat).filter(|(q, _)| walls.free(at, (at.0 + q.0, at.1 + q.1)));
        if to.is_none() && !self.sways.contains_key(&who) {
            return;
        }
        let (to, now) = (to.unwrap_or_default(), self.sways.entry(who).or_default());
        let share = 1.0 - (-9.0 * dt).exp();
        *now = (mix(now.0, to.0, share), now.1 + (to.1 - now.1) * share);
        if to == ((0.0, 0.0), 0.0) && now.0 .0.hypot(now.0 .1) + now.1.abs() < 0.004 {
            self.sways.remove(&who);
        }
    }

    /// Where the weight of somebody who wrestles is now: whoever has hold of a person goes along with them, a little later.
    fn wrestles(&self, who: Who, beat: Beat) -> Option<(P, f32)> {
        let what = self.shown.get(&who)?.0;
        let b = &self.bouts[*self.of.get(&who)?];
        let t = b.now(Fights::share(beat));
        let part = |w: &Who| b.reel.as_ref().and_then(|r| r.parts.get(w));
        let (of, late, share) = match what {
            Doing::Held | Doing::Strain | Doing::Shove(Arm::Hands) | Doing::Ward => (who, 0.0, 1.0),
            Doing::Grab => {
                let has = part(&who)?.acts.iter().rev().find(|a| a.from <= t && a.what == Doing::Grab)?;
                (has.toward?, 0.12, 0.85)
            }
            _ => return None,
        };
        let own = beat.time - late;
        let wave = |every: f32, salt: u32| (TAU * (own / every + dice(of.1, salt))).sin();
        let mut q = (SWAYS * wave(1.9, 421), SWAYS * wave(1.4, 422));
        for (at, way) in part(&of).into_iter().flat_map(|p| &p.heaves) {
            // (against it with a start, and dragged back)
            let gone = t - late - at;
            let far = match gone {
                g if (0.0..0.22).contains(&g) => g / 0.22,
                g if (0.22..0.85).contains(&g) => 1.0 - (g - 0.22) / 0.63,
                _ => 0.0,
            };
            q = (q.0 + HEAVES * far * way.0, q.1 + HEAVES * far * way.1);
        }
        let turns = if who.0 { 0.0 } else { 0.22 * wave(1.6, 423) };
        Some(((share * q.0, share * q.1), turns))
    }

    /// How far from where they stand somebody is drawn, m, and turned how far, rad.
    pub fn swayed(&self, who: Who) -> (P, f32) {
        self.sways.get(&who).copied().unwrap_or_default()
    }

    #[allow(clippy::too_many_arguments)]
    fn moves(
        &mut self,
        m: &mut Mover,
        who: Who,
        crawler: bool,
        corpse: (f32, bool),
        beat: Beat,
        dt: f32,
        walls: Walls,
        was: Option<(Doing, f32)>,
    ) {
        let Some(&k) = self.of.get(&who).filter(|_| !self.over) else { return };
        let joins = self.bouts[k].reel.as_mut().and_then(|r| r.parts.get_mut(&who)?.joins.take());
        let b = &self.bouts[k];
        // (who is still at arm's length from the last tick does not stand about until it goes on)
        if b.reel.is_none() && m.trip.is_none() && !m.moving {
            let own = self.last.get(&who).is_some_and(|p| dist(*p, m.at) < 1.0);
            let foes =
                b.clashes.iter().map(|c| &self.clashes[c.0]).filter(|c| own && all(c).any(|w| w == who)).flat_map(all);
            let foes = foes.filter(|w| w.0 != who.0).filter_map(|w| self.last.get(&w)).map(|q| (dist(*q, m.at), *q));
            if let Some((_, q)) = foes.filter(|f| (0.05..1.6).contains(&f.0)).min_by(|a, b| a.0.total_cmp(&b.0)) {
                m.heading += turn(m.heading, (q.1 - m.at.1).atan2(q.0 - m.at.0)).clamp(-6.0 * dt, 6.0 * dt);
                m.rest = m.rest.max(beat.time + 1.0);
                self.shown.insert(
                    who,
                    (
                        if !who.0 {
                            Doing::Ward
                        } else if crawler {
                            Doing::Crawl
                        } else {
                            Doing::Claws
                        },
                        0.0,
                    ),
                );
            }
        }
        // (at one pace all the way to where they stand in the fight, not in a rush for the last of it)
        if let Some((way, from, until)) =
            joins.filter(|_| m.trip.as_ref().is_some_and(|t| !t.stroll && !t.hidden && !t.vanishes))
        {
            let end = way[way.len() - 1];
            // (in a house they turn to whom they have to do with where they are, and do not first go where they were going)
            let within = who.0 && walls.within(m.at).is_some() && walls.within(end).is_some();
            let mut all = if within { vec![m.at] } else { m.rest_of_way() };
            let sets_out = beat.came + beat.lasts * (b.span.0 + from / b.long * (b.span.1 - b.span.0));
            // (where they are on their way to can have changed since this was worked out: then around the walls from there)
            let end = all[all.len() - 1];
            let way = if within || dist(end, way[0]) > 0.5 { walls.way(end, way[way.len() - 1]) } else { way };
            all.extend(way.into_iter().skip(1));
            m.go_by(all, beat.time);
            if let Some(t) = &mut m.trip {
                let there = beat.came + beat.lasts * (b.span.0 + until / b.long * (b.span.1 - b.span.0));
                // (nor faster than anybody goes)
                let least = in_haste(t.track.long(), beat.lasts).max(0.2);
                // (who stands there still sets out when it is time)
                let waits = within && !m.moving && sets_out > beat.time;
                let t0 = if waits { sets_out.min(there - least).max(beat.time) } else { beat.time };
                (t.t0, t.t1) = (t0, there.max(t0 + least));
            }
            self.on_way.insert(who, (until, within));
        }
        let Some(p) = b.reel.as_ref().and_then(|r| r.parts.get(&who)) else { return };
        let (t, by) = (b.now(Fights::share(beat)), dt * b.quick(beat.lasts));
        let down = p.down.is_some_and(|d| t >= d);
        // (whoever goes down goes on doing so, whatever else hits them)
        let now = || p.acts.iter().rev().filter(|a| a.from <= t && t < a.to);
        let act = now().find(|a| matches!(a.what, Doing::Drop | Doing::Trip)).or_else(|| now().next());
        // (in another look they are where they were in the last)
        if self.handed && self.due(who, beat).is_some_and(|d| d <= beat.time) {
            m.trip = None;
            m.at = self.at.get(&who).copied().unwrap_or(m.at);
        }
        let mut walks = 0.0;
        let goal = p.goals.iter().rev().find(|g| g.from <= t && !down);
        // (who is still on the way out of the house, or in, goes on with that first)
        // (and whoever comes from far off keeps to their own pace until they have to be there)
        let far = |g: &Goal| dist(m.at, g.at) > OWN_WAY && self.due(who, beat).is_some_and(|d| beat.time < d);
        let (on_way, straight) = match self.on_way.get(&who).filter(|o| m.trip.is_some() && t < o.0) {
            Some(o) => (true, o.1),
            None => (false, false),
        };
        // (once it has begun, though, nobody is kept from it by the last steps through a door)
        let late = |g: &Goal| !straight && t > g.from + LATE && dist(m.at, g.at) > REACH;
        let goal = goal.filter(|g| m.trip.is_none() || !on_way && walls.same_side(m.at, g.at) && !far(g) || late(g));
        if let Some(g) = goal {
            // (one who leaves their way for it has had their step of this moment on that)
            let dt = if m.moving && m.trip.take().is_some_and(|t| !t.stroll) { 0.0 } else { dt };
            m.trip = None;
            let share = if t >= g.to { 1.0 } else { (by / (g.to - t + by).max(1e-3)).clamp(0.0, 1.0) };
            // (in a hurry, but not from one place to another, nor through a wall)
            // (on one way all the time: asked for anew at each step, it leads back and forth in a narrow door)
            let kept = self.ways.remove(&who).filter(|w| w.0 == g.at && dist(w.1[0], m.at) < 1e-3);
            let way = kept.map_or_else(|| walls.route(m.at, g.at), |w| w.1);
            let rest = go_along(&way, share, (HURRY * by).min(fastest(beat.lasts) * dt));
            let to = rest[0];
            if rest.len() > 1 {
                self.ways.insert(who, (g.at, rest));
            }
            walks = dist(m.at, to);
            m.at = to;
            m.walked += walks;
        } else if m.trip.as_ref().is_some_and(|t| t.stroll) {
            m.trip = None;
        }
        // (one that is hit does not go on for that moment)
        if let (Some(trip), Some(Act { what: Doing::Jolt | Doing::Drop | Doing::Trip, .. })) = (&mut m.trip, act) {
            (trip.t0, trip.t1) = (trip.t0 + dt, trip.t1 + dt);
        }
        if down || act.is_some_and(|a| matches!(a.what, Doing::Fall | Doing::Drop)) && p.down.is_some() {
            m.trip = None;
        }
        m.home = m.at;
        m.rest = beat.time + 2.0 + 6.0 * dice(m.id, 402);
        self.at.insert(who, m.at);
        // (nor does anybody strike at what has not come within reach yet)
        let of = |a: &Act| a.toward.and_then(|o| self.at.get(&o)).map_or(0.0, |q| dist(*q, m.at));
        let act = act.filter(|a| !matches!(a.what, Doing::Swing | Doing::Stab) || of(a) < 3.0);
        // (one that is about as fast as that does not change from one to the other at every step)
        let least = if was.is_some_and(|w| w.0 == Doing::Goes) { 0.18 } else { 0.4 };
        let moving = walks > least * dt.max(1e-3) || m.trip.is_some();
        // (what is left of it afterwards is not there before: no hand on a wound that nobody has yet, nor on its knees
        // over somebody who stands)
        let had = |of: fn(&Doing) -> bool| p.acts.iter().any(|a| a.from <= t && of(&a.what));
        let rest = match p.rest {
            Some(Doing::Nurse) if !had(|d| matches!(d, Doing::Wince | Doing::Nurse | Doing::Writhe)) => {
                Some(Doing::Ward)
            }
            Some(Doing::Feed) if !had(|d| *d == Doing::Feed) => Some(Doing::Claws),
            // (nor do they take aim before their own fight begins)
            Some(Doing::Aim(_)) if !had(|d| matches!(d, Doing::Aim(_) | Doing::Fire(_))) => None,
            rest => rest,
        };
        // (it can be one of several that go on one after the other)
        let begins = p.acts.first().filter(|_| !who.0).map_or(0.0, |a| a.from.max(0.0));
        let (what, far) = match act {
            _ if down => (Doing::Down, 1.0),
            Some(a) => (a.what, ((t - a.from) / (a.to - a.from).max(1e-3)).clamp(0.0, 1.0)),
            None if moving => (Doing::Goes, 0.0),
            None if t < begins || t < 0.0 => {
                // (at arm's length already, whichever of them it is, they do not wait for it with their hands down)
                let foe = |w: &Who| w.0 != who.0 && self.of.get(w) == Some(&k);
                let near = self.at.iter().any(|(w, q)| dist(*q, m.at) < 1.6 && foe(w));
                match rest {
                    Some(rest @ (Doing::Claws | Doing::Guard)) if near => (rest, 0.0),
                    _ if near && !who.0 => (Doing::Ward, 0.0),
                    _ => (Doing::Ready, 0.0),
                }
            }
            None => (rest.unwrap_or(Doing::Ready), 0.0),
        };
        // (nobody who is held only waits for what comes next: they push, give, and push again)
        let (what, far) = match what {
            Doing::Held => {
                let own = (t / STRAINS.0 + dice(who.1, 424)).rem_euclid(1.0) / STRAINS.1;
                if own < 1.0 {
                    (Doing::Strain, own)
                } else {
                    (what, far)
                }
            }
            _ => (what, far),
        };
        // (and does not get up again to lunge or to reel)
        let lies = crawler || p.crawls.is_some_and(|c| t >= c);
        let what = if lies && !down { Doing::Crawl } else { what };
        if what == Doing::Rise {
            self.risen.entry(who.1).or_insert((beat.time, RISES / b.quick(beat.lasts).max(1e-3)));
        }
        // (while it stands still they do what they did)
        self.shown.insert(who, was.filter(|_| dt <= 0.0).unwrap_or((what, far)));
        // (who falls over backwards has the head behind them: seen from there they lie as they will)
        let lies_so = if corpse.1 { corpse.0 + std::f32::consts::PI } else { corpse.0 };
        if down {
            m.heading = lies_so;
            self.fell.insert(who, m.at);
            return;
        }
        // (and turns to that on the way down)
        if let Some(a) = act.filter(|a| matches!(a.what, Doing::Fall | Doing::Drop | Doing::Writhe)) {
            let left = ((a.to - t) / b.quick(beat.lasts)).max(0.0);
            let share = if a.what == Doing::Writhe { 1.0 } else { dt / (left + dt).max(1e-3) };
            m.heading += turn(m.heading, lies_so) * share;
            return;
        }
        // whom they have to do with: now, next, or whoever it was last
        let other = act.and_then(|a| a.toward).or_else(|| {
            let next = p.acts.iter().find(|a| a.from > t && a.toward.is_some());
            next.or_else(|| p.acts.iter().rev().find(|a| a.toward.is_some())).and_then(|a| a.toward)
        });
        if let Some(q) = other.and_then(|o| self.at.get(&o)).filter(|q| dist(**q, m.at) > 0.05 && m.trip.is_none()) {
            let mut to = (q.1 - m.at.1).atan2(q.0 - m.at.0);
            if matches!(what, Doing::Lower(_)) {
                // (to one side, to the other)
                let gone = b.ago(act.map_or(t, |a| a.from), Fights::share(beat), beat.lasts);
                to += 1.1 * (gone * 1.7 + TAU * dice(m.id, 413)).sin();
            }
            // (still on their knees they do not spin round)
            let most = if what == Doing::Rise { 2.0 } else { 9.0 } * b.quick(beat.lasts).clamp(0.7, 6.0) * dt;
            m.heading += turn(m.heading, to).clamp(-most, most);
        }
    }

    /// What somebody is seen to do, and how far they are with it (0 to 1).
    pub fn doing(&self, who: Who) -> Option<(Doing, f32)> {
        self.shown.get(&who).copied()
    }

    /// What one of the living does, once the fight is over, who was last seen to get up from under them.
    pub fn gets_up(&self, p: u32, time: f32) -> Option<(Doing, f32)> {
        let (since, takes) = self.risen.get(&p).filter(|_| self.over)?;
        let far = (time - since) / takes;
        Some(if far < 1.0 { (Doing::Rise, far.max(0.0)) } else { (Doing::Nurse, 0.0) })
    }

    /// Whether one has seen them go down.
    pub fn down(&self, who: Who) -> bool {
        self.doing(who).is_some_and(|d| d.0 == Doing::Down)
    }

    /// Where somebody who takes part was last seen.
    pub fn seen(&self, who: Who) -> Option<P> {
        self.at.get(&who).copied()
    }

    /// What is seen right now, with how long ago it was, s.
    pub fn moments(&self, beat: Beat, for_: f32) -> impl Iterator<Item = (Moment, f32)> + '_ {
        let share = Fights::share(beat);
        self.bouts.iter().filter(|_| self.during.is_some()).flat_map(move |b| {
            let all = b.reel.iter().flat_map(|r| r.moments.iter());
            all.filter_map(move |m| Some((*m, b.ago(m.at, share, beat.lasts))).filter(|x| (0.0..for_).contains(&x.1)))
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

    /// The same for whoever may still be on the way there: one way with what is left of that.
    fn join(&mut self, who: Who, span: (f32, f32), way: Vec<P>) {
        // (to the first of their fights: from there they go on to the next in it)
        let first = self.parts.get(&who).is_none_or(|p| p.acts.is_empty() && p.goals.is_empty());
        self.walk(who, span, &way);
        if first {
            self.parts.entry(who).or_default().joins = Some((way, span.0, span.1));
        }
    }

    /// When somebody does something to another that was to be at `t`: the engine tells one thing after
    /// the other, and so it is seen, for whoever does it (`rest` s from one to the next) and whoever it is
    /// done to.
    fn turn(&mut self, by: Who, of: Who, t: f32, rest: f32) -> f32 {
        let did = self.did.get(&by).map_or(t, |d| d + rest);
        let had = self.had.get(&of).map_or(t, |h| h + AFTER);
        let t = t.max(did).max(had);
        self.did.insert(by, t);
        self.had.insert(of, t);
        t
    }

    /// From when on somebody is free to go elsewhere: done with whatever they were at before `end`.
    fn done(&self, who: Who, end: f32) -> f32 {
        let Some(p) = self.parts.get(&who) else { return f32::MIN };
        let acts = p.acts.iter().map(|a| a.to).filter(|t| *t < end);
        acts.chain(p.goals.iter().map(|g| g.to)).fold(f32::MIN, f32::max)
    }

    fn rest(&mut self, who: Who, what: Doing) {
        self.parts.entry(who).or_default().rest = Some(what);
    }

    /// What a blow does to one of the undead.
    fn struck(&mut self, z: u32, by: u32, t: f32, came: Came) {
        let (who, o) = ((true, z), Some((false, by)));
        match came {
            Came::Stopped => self.act(who, t, t + 0.35, Doing::Jolt, o),
            Came::Hit => self.act(who, t, t + 0.45, Doing::Jolt, o),
            Came::Staggered => self.act(who, t, t + 0.8, Doing::Jolt, o),
            Came::Crippled => {
                self.act(who, t, t + 0.5, Doing::Trip, o);
                let c = &mut self.parts.entry(who).or_default().crawls;
                *c = Some(c.map_or(t + 0.5, |c| c.min(t + 0.5)));
            }
            Came::Down => {
                self.act(who, t, t + self.falls, Doing::Drop, o);
                self.parts.entry(who).or_default().down = Some(t + self.falls);
            }
            _ => {}
        }
        if came >= Came::Hit {
            let cue = Cue::Blood(came == Came::Down);
            self.moments.push(Moment { at: t, cue, by: (false, by), of: who, from: None });
        }
    }

    fn blow(&mut self, b: &Blow, t: f32) {
        let undead = b.deed.of_the_undead();
        let (by, of) = ((undead, b.by), (!undead, b.at));
        self.moments.push(Moment { at: t, cue: Cue::Blow(b.deed, b.came), by, of, from: None });
    }

    fn shot(&mut self, b: &Blow, t: f32, from: Option<(u32, i8)>) {
        let (who, at) = ((false, b.by), (true, b.at));
        self.act(who, t, t + 0.18, Doing::Fire(b.arm), Some(at));
        self.blow(b, t);
        self.moments.push(Moment { at: t, cue: Cue::Flash(b.arm), by: who, of: at, from });
        self.shots.push((self.of, b.by, t));
        self.struck(b.at, b.by, t + 0.04, b.came);
        if b.came == Came::Nothing {
            self.moments.push(Moment { at: t + 0.04, cue: Cue::Dust, by: who, of: at, from: None });
        }
    }

    /// Works a fight out that begins at `from`. Gives back when it is over.
    fn lay(&mut self, c: &Clash, from: f32, brief: bool, at: &mut HashMap<Who, P>, ground: &Ground) -> f32 {
        let blows = told(c, brief);
        self.falls = FALLS[usize::from(brief)];
        match c.how {
            How::Close => self.close(c, &blows, from, brief, at, ground),
            _ => self.fire(c, &blows, from, at, ground),
        }
    }

    fn fire(&mut self, c: &Clash, blows: &[Blow], from: f32, at: &mut HashMap<Who, P>, ground: &Ground) -> f32 {
        let g = gap(volley(blows));
        let mut nth: HashMap<u32, usize> = HashMap::new();
        let end = from + long(c, false).max(1.0);
        let mut last = from;
        let house = u32::try_from(c.b).ok().filter(|_| c.people.iter().all(|p| !at.contains_key(&(false, p.id))));
        // those who are seen in the house go to a window from where they see the first they fire at
        let mut taken: Vec<P> = vec![];
        for p in c.people.iter().filter(|_| from_window(c)).map(|p| p.id) {
            let first = blows.iter().find(|b| b.deed == Deed::Shot && b.by == p);
            let (Some(b), Some(&own)) = (first, at.get(&(false, p))) else { continue };
            let Some(q) = at.get(&(true, b.at)).and_then(|z| (ground.window)(own, *z, &taken)) else { continue };
            let way = (ground.way)(own, q);
            let far: f32 = way.windows(2).map(|w| dist(w[0], w[1])).sum();
            self.walk((false, p), (from - (far / COMES).min(EARLY), from + 0.4), &way);
            at.insert((false, p), q);
            taken.push(q);
        }
        for b in blows.iter().filter(|b| b.deed == Deed::Shot) {
            let k = nth.entry(b.by).or_default();
            let t = from + 0.6 + 0.4 * g.min(0.6) * dice(b.by, 403) + *k as f32 * g;
            let t = self.turn((false, b.by), (true, b.at), t, g);
            last = last.max(t + 0.5);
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
        last
    }

    /// Those in the room who have no part in it back away from the undead, their eyes on them, to where they neither
    /// hide what goes on nor are in the way of it, if there is such a place.
    fn give_way(
        &mut self,
        from: f32,
        others: &mut [(Who, P, bool)],
        stands: &HashMap<u32, (u32, P)>,
        at: &HashMap<Who, P>,
        ground: &Ground,
    ) {
        let mut fights: Vec<(u32, P, P)> = stands.iter().map(|(z, s)| (*z, at[&(false, s.0)], s.1)).collect();
        fights.sort_by_key(|f| f.0);
        let bad = |q: P| {
            let hides = |p: &P| i32::from(dist(*p, q) < 1.5) + i32::from(ground.hides(q, *p) || ground.hides(*p, q));
            fights.iter().map(|f| ground.crowded(f.1, f.2, &[q]) - ground.crowded(f.1, f.2, &[])).sum::<i32>()
                + at.values().map(hides).sum::<i32>()
        };
        // (those who are most in the way first)
        let mut order: Vec<usize> = (0..others.len()).filter(|&i| !others[i].0 .0 && others[i].2).collect();
        order.sort_by_key(|&i| (-bad(others[i].1), others[i].0));
        for i in order {
            let (who, own, _) = others[i];
            let near = fights.iter().min_by(|a, b| dist(a.2, own).total_cmp(&dist(b.2, own)));
            let Some(&(z, _, spot)) = near.filter(|f| dist(f.2, own) < SHUNS) else { continue };
            let base = (own.1 - spot.1).atan2(own.0 - spot.0);
            let room = |q: P| others.iter().enumerate().all(|(k, o)| k == i || dist(o.1, q) > 0.6);
            let places = [2.2, 3.2, 1.4, 0.8].into_iter().flat_map(|r| TURNS[..9].iter().map(move |a| (r, base + a)));
            let to = places
                .map(|(r, a)| (own.0 + r * a.cos(), own.1 + r * a.sin()))
                .filter(|q| dist(*q, spot) > dist(own, spot) && (ground.free)(own, *q) && room(*q))
                .min_by_key(|q| bad(*q))
                .filter(|q| bad(*q) <= bad(own));
            let from = from + 0.2 + 0.4 * dice(who.1, 417);
            if let Some(q) = to {
                self.join(who, (from, from + LEAD), (ground.way)(own, q));
                others[i].1 = q;
            }
            self.act(who, from + LEAD, from + LEAD + 0.1, Doing::Ready, Some((true, z)));
            self.rest(who, if dice(who.1, 418) < 0.4 { Doing::Ward } else { Doing::Ready });
        }
    }

    fn close(
        &mut self,
        c: &Clash,
        blows: &[Blow],
        from: f32,
        brief: bool,
        at: &mut HashMap<Who, P>,
        ground: &Ground,
    ) -> f32 {
        let free = ground.free;
        let people: Vec<u32> = c.people.iter().map(|p| p.id).filter(|&p| at.contains_key(&(false, p))).collect();
        if people.is_empty() {
            return from;
        }
        // whichever of the undead comes from another fight is first done with that, and then needs the time to get here.
        // Nobody waits for it: it joins them when it is there (but if there is no other, it all begins with it)
        let mut late: HashMap<u32, (f32, f32)> = HashMap::new();
        let mut first = f32::MAX;
        for z in c.undead.iter().map(|z| z.id) {
            let Some(&own) = at.get(&(true, z)) else { continue };
            let near = people.iter().map(|p| dist(at[&(false, *p)], own)).fold(f32::MAX, f32::min);
            let free = self.parts.contains_key(&(true, z)).then(|| self.quits(z));
            let there = free.map_or(from + LEAD, |f| f.max(from) + (near / COMES).clamp(0.3, EARLY + LEAD));
            if let Some(f) = free.filter(|_| there > from + LEAD) {
                late.insert(z, (f, there));
            }
            first = first.min(there);
        }
        let from = if first < f32::MAX { from.max(first - LEAD) } else { from };
        late.retain(|_, l| l.1 > from + LEAD + 1e-3);
        let lead = LEAD;
        for &p in &people {
            // (what was left of an earlier fight is over)
            [Doing::Ward, Doing::Nurse].into_iter().for_each(|d| self.cut((false, p), d, from));
        }
        // (those with a gun are not waited for at arm's length)
        let gun = |p: u32| blows.iter().find(|b| b.by == p && b.deed == Deed::Shot).map(|b| b.arm);
        // whoever they go for gets up from the table and out from between the furniture, to where there is room
        for &p in people.iter().filter(|p| blows.iter().any(|b| b.deed == Deed::Lunge && b.at == **p)) {
            let (who, own) = ((false, p), at[&(false, p)]);
            let taken = |q: P| people.iter().any(|o| *o != p && dist(at[&(false, *o)], q) < 0.8);
            // (not away from one that is upon them already)
            if gun(p).is_some()
                && c.undead.iter().any(|z| at.get(&(true, z.id)).is_some_and(|q| dist(*q, own) < NEARER))
            {
                continue;
            }
            let Some(q) = roomier(own, free, &taken) else { continue };
            self.join(who, (from, from + (0.7 * lead).min(1.6)), (ground.way)(own, q));
            at.insert(who, q);
        }
        // each of the undead goes to the one it is after, or who is after it, or the nearest
        let mut stands: HashMap<u32, (u32, P)> = HashMap::new();
        let mut others: Vec<(Who, P, bool)> = (ground.about)();
        others.retain(|o| !at.contains_key(&o.0) && !self.parts.contains_key(&o.0));
        let about: Vec<P> = others.iter().map(|o| o.1).collect();
        // (whoever goes across the room to help somebody is met there: so first those who are not after one of them,
        // then whoever helps, and then the others)
        let help: HashMap<u32, u32> = people.iter().filter_map(|p| Some((*p, helps(blows, *p)?))).collect();
        let mut taken: Vec<P> = people.iter().map(|p| at[&(false, *p)]).collect();
        let mut gone: HashSet<u32> = HashSet::new();
        for turn in 0..2 {
            for z in c.undead.iter().map(|z| z.id) {
                let Some(&spot) = at.get(&(true, z)) else { continue };
                if stands.contains_key(&z) || turn == 0 && after(blows, z).is_some_and(|p| help.contains_key(&p)) {
                    continue;
                }
                let near = |p: &u32| dist(at[&(false, *p)], spot);
                let p = after(blows, z)
                    .filter(|p| people.contains(p))
                    .or_else(|| people.iter().copied().min_by(|a, b| near(a).total_cmp(&near(b))))
                    .expect("somebody");
                let to = at[&(false, p)];
                let r = (ground.near)((false, p));
                let armed = gun(p).is_some() && r < 1.5;
                // (the way there, around whatever is between: it comes from where that leads to them)
                let way = (ground.way)(spot, to);
                let last = if way.len() > 2 { way[way.len() - 2] } else { spot };
                let near = dist(to, last).max(UPON);
                let clear = |q: P| free(to, q) && stands.values().all(|s| dist(s.1, q) > 0.5);
                // (nobody makes room for a shot, nor for anything else: one that is close to them already stays as near as it is)
                let stays = way.len() <= 2 && near < if armed { OFF[2] } else { r } && clear(spot);
                // (as far off as there is room, if they are fired at)
                let off = OFF.iter().copied().filter(|o| armed && *o <= near).chain([r.min(near)]);
                let mut others = about.clone();
                others.extend(people.iter().filter(|o| **o != p).map(|o| at[&(false, *o)]));
                let taken: Vec<P> = stands.values().map(|s| s.1).collect();
                let place = |r: f32| comes_to(last, to, r, armed, &taken, &others, ground);
                let best = match stays {
                    true => spot,
                    false => off.clone().find_map(place).unwrap_or_else(|| {
                        // (no room but close to them, on their side of the wall)
                        let base = (last.1 - to.1).atan2(last.0 - to.0);
                        let near = TURNS
                            .iter()
                            .map(|a| (to.0 + 0.6 * r * (base + a).cos(), to.1 + 0.6 * r * (base + a).sin()));
                        near.into_iter().find(|q| free(to, *q)).unwrap_or(to)
                    }),
                };
                stands.insert(z, (p, best));
                let way = if stays { vec![spot, spot] } else { (ground.way)(spot, best) };
                let far: f32 = way.windows(2).map(|w| dist(w[0], w[1])).sum();
                // (across open ground while they are fired at)
                let takes = (far / COMES).clamp(LEAD - 0.3 * dice(z, 406), EARLY + LEAD);
                let (takes, there) = match late.get_mut(&z) {
                    Some((free, there)) => {
                        *there = there.max(*free + (far / COMES).clamp(0.3, EARLY + LEAD));
                        ((*there - *free).min(takes), *there)
                    }
                    None => {
                        // (those with whom it does not begin need not all be there at the same moment)
                        let first = blows.iter().find(|b| parties(b).any(|w| w == (true, z)));
                        let there = from
                            + lead
                            + match first {
                                // (each about when its turn comes, and does not stand before them until then)
                                Some(b) if b.round == 0 && b.deed == Deed::Lunge => {
                                    let with =
                                        blows.iter().filter(|o| o.round == 0 && o.deed == b.deed && o.at == b.at);
                                    let nth = with.clone().position(|o| o.by == z).unwrap_or(0);
                                    let turn = match with.count() {
                                        1 => 0.58,
                                        all => WAVE.0 + WAVE.1 * nth as f32 / all as f32,
                                    };
                                    let rush = if armed { RUSH } else { 0.3 };
                                    (turn * ROUND[usize::from(brief)] - rush).max(0.0)
                                }
                                Some(b) if b.round == 0 => 0.0,
                                _ => STRAGGLES * dice(z, 428),
                            };
                        // (nor is one waited for that has only just come in, at the other end of the house: it does not race)
                        let since = self.since.filter(|s| c.b >= 0 && s + far / HASTE > from + lead + STRAGGLES);
                        if let Some(s) = since {
                            let there = s + far / HASTE;
                            late.insert(z, (s, there));
                            (there - s, there)
                        } else {
                            (takes.min(there - self.quits(z)).max(0.2), there)
                        }
                    }
                };
                // (it lets go of whoever it was at)
                [Doing::Feed, Doing::Grab, Doing::Claws]
                    .into_iter()
                    .for_each(|d| self.cut((true, z), d, there - takes));
                self.join((true, z), (there - takes, there), way);
                self.rest((true, z), Doing::Claws);
                self.act((true, z), there - 0.01, there, Doing::Lunge, Some((false, p)));
                // (one that comes late for a gun does not stop there until the next round begins)
                if late.contains_key(&z) && armed {
                    self.comes_on(z, (there, there + 0.55 * ROUND[usize::from(brief)]), &mut stands, at, ground);
                }
            }
            // whoever strikes at one of them goes there first
            for (n, &p) in people.iter().enumerate() {
                if gone.contains(&p) || turn == 0 && help.get(&p).is_none_or(|z| !stands.contains_key(z)) {
                    continue;
                }
                gone.insert(p);
                let own = at[&(false, p)];
                // (and so does whoever fires from afar and pulls one of them off somebody later: they are not to
                // have their hands on it from where they stood)
                let far = |b: &Blow| dist(own, stands[&b.at].1) > OWN_WAY;
                let first = blows.iter().filter(|b| b.by == p && stands.contains_key(&b.at));
                // (but not before they have fired, if that is what they do first: they do so from where they stand)
                let fires = |b: &&Blow| dist(own, stands[&b.at].1) > OWN_WAY && b.deed == Deed::Shot;
                if first.clone().next().is_some_and(|b| fires(&b)) {
                    continue;
                }
                let first = first.clone().find(|b| b.deed == Deed::Swing).or_else(|| {
                    let mut pulls = first.filter(|b| b.deed == Deed::Pull);
                    pulls.find(|b| far(b))
                });
                let Some(b) = first else { continue };
                let z = stands[&b.at].1;
                taken[n] = (f32::MAX, 0.0);
                if let Some(q) = beside(own, z, &taken, free) {
                    let way = (ground.way)(own, q);
                    let least = if b.deed == Deed::Pull { LEAD } else { LEAD - 0.25 * dice(p, 411) };
                    let far: f32 = way.windows(2).map(|w| dist(w[0], w[1])).sum();
                    let takes = (far / COMES).clamp(least, EARLY + LEAD);
                    self.join((false, p), (from + lead - takes, from + lead), way);
                    at.insert((false, p), q);
                    taken[n] = q;
                } else {
                    taken[n] = own;
                }
            }
        }
        self.give_way(from, &mut others, &stands, at, ground);
        let after: HashSet<u32> = blows.iter().filter(|b| b.deed == Deed::Lunge).map(|b| b.at).collect();
        for &p in &people {
            let who = (false, p);
            let arm = blows.iter().find(|b| b.by == p && matches!(b.deed, Deed::Shot | Deed::Swing)).map(|b| b.arm);
            let near = |z: &u32| dist(stands[z].1, at[&who]);
            let first = blows.iter().find(|b| b.by == p && !b.deed.of_the_undead() && stands.contains_key(&b.at));
            let first = first
                .map(|b| b.at)
                .or_else(|| stands.keys().copied().min_by(|a, b| near(a).total_cmp(&near(b)).then(a.cmp(b))));
            let what = match arm {
                Some(a) if a.gun() => Doing::Aim(a),
                Some(Arm::Hands | Arm::Knife) => Doing::Ready,
                Some(_) => Doing::Guard,
                None if blows.iter().any(|b| b.by == p && b.deed == Deed::Break) => Doing::Cower,
                None if after.contains(&p) => Doing::Ward,
                // (nobody goes for them, and they do nothing)
                None if dice(p, 412) < 0.5 => Doing::Cower,
                None => Doing::Ready,
            };
            self.rest(who, what);
            self.act(who, from + 0.3 * dice(p, 407), from + lead, what, first.map(|z| (true, z)));
        }
        let end = from + lead - LEAD + long(c, brief);
        let mut next = from + lead;
        let (mut hurt, mut down): (HashSet<u32>, HashSet<u32>) = Default::default();
        // whom each of the undead has hold of
        let mut held: BTreeMap<u32, u32> = BTreeMap::new();
        // who lies there and is fed on, by whom, and from where on; and who is dead of it
        let mut felled: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        let mut dead: HashSet<u32> = HashSet::new();
        // when the last of them was knocked off somebody who lies there
        let mut loose: BTreeMap<u32, f32> = BTreeMap::new();
        // when the last grip on somebody on their feet was broken, by which of them, and whether they were pulled away
        let mut freed: BTreeMap<u32, (f32, u32, bool)> = BTreeMap::new();
        // from when on those can go on who have waited for a late one, and whoever has to do with them; and the end of all
        let mut after_it: HashMap<Who, f32> = late.iter().map(|(z, l)| ((true, *z), l.1)).collect();
        let mut fin = next;
        let first: HashMap<u32, P> = people.iter().map(|p| (*p, at[&(false, *p)])).collect();
        // (the first shot of each, by its place among the blows)
        let mut opened: HashSet<u32> = HashSet::new();
        let opens: HashSet<usize> =
            (0..blows.len()).filter(|&k| blows[k].deed == Deed::Shot && opened.insert(blows[k].by)).collect();
        for (n, r) in rounds(blows).into_iter().enumerate() {
            let round = takes(r, brief);
            let t0 = next;
            next += round;
            let waits = after_it.clone();
            let since = |w: Who| waits.get(&w).copied().unwrap_or(t0);
            let from_when = |b: &Blow| parties(b).map(since).fold(t0, f32::max);
            // (what came of nothing before a late one was there is left out: nobody strikes at the air. But the first
            // shot of somebody is always seen, as there are those who turn to it: like one that hits, once it is there)
            let there = |(k, b): &(usize, &Blow)| {
                let Some(l) = late.get(&if b.deed.of_the_undead() { b.by } else { b.at }) else { return true };
                let person = (false, if b.deed.of_the_undead() { b.at } else { b.by });
                b.came != Came::Nothing || opens.contains(k) || l.1 < since(person).max(t0) + 0.5 * round
            };
            let mut of: Vec<&Blow> =
                blows.iter().enumerate().filter(|b| b.1.round == r).filter(there).map(|b| b.1).collect();
            // (whoever does not wait goes on)
            of.sort_by_key(|b| from_when(b) > t0);
            let mut did: HashMap<u32, usize> = HashMap::new();
            // (when each of the living last fired or struck in it)
            let mut struck: HashMap<u32, f32> = HashMap::new();
            // (how many go for each of them in this round, and how many have)
            let mut lunges: HashMap<u32, (usize, usize)> = HashMap::new();
            let comes_at =
                |b: &&&Blow| b.deed == Deed::Lunge && stands.contains_key(&b.by) && at.contains_key(&(false, b.at));
            of.iter().filter(comes_at).for_each(|b| lunges.entry(b.at).or_default().0 += 1);
            // (whoever has to wait for a late one is not left in peace until then: those who are there already go for them
            // one by one over all that time. Until when, and how many do, and have)
            let mut meanwhile: HashMap<u32, (f32, usize, usize)> = HashMap::new();
            for b in of.iter().filter(|b| from_when(b) > t0 + round) {
                for w in parties(b).filter(|w| !w.0) {
                    let m = meanwhile.entry(w.1).or_insert((f32::MAX, 0, 0));
                    m.0 = m.0.min(from_when(b));
                }
            }
            for b in of.iter().filter(comes_at).filter(|b| from_when(b) <= t0) {
                meanwhile.entry(b.at).and_modify(|m| m.1 += 1);
            }
            // (those who come for a gun are never still)
            let comes = |z: &u32| late.get(z).is_some_and(|l| l.1 > t0);
            let mut on: Vec<u32> = stands
                .iter()
                .filter(|(z, s)| gun(s.0).is_some() && !down.contains(*z) && !comes(z))
                .map(|s| *s.0)
                .collect();
            on.sort_unstable();
            for z in on {
                // (on from where it comes to, if it is still on its way there)
                let there = self.parts.get(&(true, z)).and_then(|p| p.goals.last()).map_or(t0, |g| g.to.max(t0));
                self.comes_on(z, (there, t0.max(there - 0.3) + 0.55 * round), &mut stands, at, ground);
            }
            // (each in turn as the engine has them)
            let mut backed: HashSet<u32> = HashSet::new();
            for &b in &of {
                let t = from_when(b);
                let over_time = meanwhile.get(&b.at).copied().filter(|_| b.deed == Deed::Lunge && t <= t0);
                // (only those who have to do with it wait until it is over)
                macro_rules! until {
                    ($t:expr) => {{
                        let over: f32 = $t;
                        fin = fin.max(over);
                        if t > t0 || over_time.is_some() {
                            for w in parties(b) {
                                let a = after_it.entry(w).or_insert(over);
                                *a = a.max(over);
                            }
                        } else {
                            next = next.max(over);
                        }
                    }};
                }
                // ---- the living
                if matches!(b.deed, Deed::Shot | Deed::Swing | Deed::Reload) {
                    let who = (false, b.by);
                    let Some(&own) = at.get(&who) else { continue };
                    let many = of.iter().filter(|o| o.by == b.by && o.deed == b.deed).count();
                    let k = did.entry(b.by).or_default();
                    let s =
                        t + round * (0.10 + 0.40 * (*k as f32 + 0.5) / many as f32) + 0.15 * dice(b.by ^ n as u32, 408);
                    *k += 1;
                    // (and whoever goes to one of them to strike it needs the time to get there)
                    let far =
                        stands.get(&b.at).filter(|_| b.deed == Deed::Swing).map_or(0.0, |z| dist(own, z.1) - REACH);
                    let free_ = if far > 3.0 { self.done(who, end) } else { f32::MIN };
                    let s = if far > 3.0 { s.max(free_ + (far / ACROSS).min(WAITS) + 0.3) } else { s };
                    let s = if b.deed == Deed::Reload { s } else { self.turn(who, (true, b.at), s, 0.3) };
                    if b.deed != Deed::Reload {
                        struck.insert(b.by, s);
                    }
                    until!(s + 0.5 * round);
                    if b.came == Came::Down {
                        // (one has the time to see it)
                        down.insert(b.at);
                        until!(s + self.falls + 0.35);
                    }
                    match b.deed {
                        Deed::Reload => self.act(who, t, t + 0.5 * round, Doing::Load, None),
                        Deed::Shot => {
                            // (nor does one that is after them stand there to be shot at)
                            let lunges = blows.iter().any(|o| o.deed == Deed::Lunge && o.by == b.at && o.at == b.by);
                            if lunges && stands.contains_key(&b.at) && !held.contains_key(&b.at) {
                                if let Some(q) = self.creeps(b.at, b.by, s, at, &stands, free) {
                                    stands.insert(b.at, (b.by, q));
                                }
                            }
                            self.shot(b, s, None);
                        }
                        _ => {
                            // (within reach of it)
                            if let Some(&(_, z)) = stands.get(&b.at) {
                                let others: Vec<P> =
                                    people.iter().filter(|o| **o != b.by).map(|o| at[&(false, *o)]).collect();
                                if let Some(q) = beside(own, z, &others, free) {
                                    let from = if far > 3.0 {
                                        (s - 0.3 - far / COMES).max(free_).min(s - 0.9)
                                    } else {
                                        s - 0.9
                                    };
                                    self.walk(who, (from, s - 0.3), &(ground.way)(own, q));
                                    at.insert(who, q);
                                }
                            }
                            let what =
                                if matches!(b.arm, Arm::Hands | Arm::Knife) { Doing::Stab } else { Doing::Swing };
                            self.act(who, s - 0.45, s + 0.45, what, Some((true, b.at)));
                            self.blow(b, s);
                            self.struck(b.at, b.by, s, b.came);
                        }
                    }
                    // (knocked off whoever lies there it is no longer over them)
                    let lay = held.get(&b.at).copied().filter(|p| felled.contains_key(p) && !dead.contains(p));
                    if b.came >= Came::Staggered {
                        if let Some(p) = self.lets_go(&mut held, b.at, s) {
                            freed.insert(p, (s, b.at, false));
                        }
                    }
                    if let (Some(p), Came::Staggered) = (lay, b.came) {
                        felled.entry(p).or_default().retain(|z| *z != b.at);
                        // (also those who have hold of them and do not kneel)
                        if !held.values().any(|h| *h == p) {
                            loose.insert(p, s);
                        }
                        let (own, z) = (at[&(false, p)], stands[&b.at].1);
                        let far = dist(own, z).max(0.05);
                        let to = by(own, ((z.0 - own.0) / far, (z.1 - own.1) / far), far.max(1.25), free);
                        if dist(own, to) > far {
                            self.goal((true, b.at), s + 0.05, s + 0.6, to);
                            stands.insert(b.at, (p, to));
                        }
                    } else if let (Came::Staggered, Some(s_)) = (b.came, stands.get_mut(&b.at)) {
                        let own = at[&who];
                        // (a step back)
                        let far = dist(own, s_.1).max(0.1);
                        let q = mix(own, s_.1, (far + 0.35) / far);
                        if far < 2.2 && free(s_.1, q) {
                            self.goal((true, b.at), s, s + 0.3, q);
                            s_.1 = q;
                        }
                    }
                    continue;
                }
                // ---- those who struggle or help, and the dead
                if !b.deed.of_the_undead() && !matches!(b.deed, Deed::Pull | Deed::Struggle) {
                    continue;
                }
                let (z, p) = match b.deed {
                    Deed::Pull => (b.at, b.of),
                    Deed::Struggle => (b.at, b.by),
                    _ => (b.by, b.at),
                };
                let (Some(&own), Some(&(_, st))) = (at.get(&(false, p)), stands.get(&z)) else { continue };
                let mut s = t + round * (0.58 + 0.16 * dice(z ^ n as u32, 409));
                if let Some(l) = lunges.get_mut(&p).filter(|_| b.deed == Deed::Lunge) {
                    l.1 += 1;
                }
                if let Some((until, all, _)) = over_time {
                    let nth = meanwhile.get_mut(&p).map_or(0, |m| {
                        m.2 += 1;
                        m.2 - 1
                    });
                    s = t + round * WAVE.0 + (until - t - round) * nth as f32 / all.max(1) as f32;
                } else if let Some((all, had)) = lunges.get(&p).filter(|l| b.deed == Deed::Lunge && l.0 > 1) {
                    let had = had - 1;
                    // (one after the other, not all in the same moment)
                    s = t + round * (WAVE.0 + WAVE.1 * (had as f32 + 0.8 * dice(z ^ n as u32, 409)) / *all as f32);
                    // (also where the first of them was held up)
                    let before = self.had.get(&(false, p)).filter(|_| had > 0);
                    s = s.max(before.map_or(s, |h| h + APART_BY * round / *all as f32));
                }
                // (one that has far to go to them needs its time for it)
                let far = dist(own, st);
                let free_ = if held.contains_key(&z) { f32::MIN } else { self.done((true, z), end) };
                let s = match b.deed {
                    // (not before what was done to it in this round)
                    Deed::Lunge | Deed::Bite | Deed::Feed => {
                        let s = if far > NEARER + 1.0 { s.max(free_ + (far / ACROSS).min(WAITS)) } else { s };
                        // (what they did before it in this round has landed by then)
                        let own = struck.get(&p).filter(|_| b.deed == Deed::Lunge);
                        let s = own.map_or(s, |d| s.max(d + 0.4));
                        // (nor does it leave the way that it came by before its end)
                        let s = if b.deed == Deed::Lunge { s.max(free_ + rush(far)) } else { s };
                        let had = self.had.get(&(true, z)).map_or(s, |h| h + 0.3);
                        // (nor while it still reels from that)
                        let reels = self.parts.get(&(true, z)).map_or(f32::MIN, |p| {
                            let of = p.acts.iter().filter(|a| a.what == Doing::Jolt);
                            of.map(|a| a.to).fold(f32::MIN, f32::max)
                        });
                        let had = had.max(reels);
                        let s = self.turn((true, z), (false, p), s.max(had), 0.3);
                        if far > NEARER + 1.0 {
                            // (what is done to it after that is seen after that)
                            self.had.insert((true, z), s);
                        }
                        s
                    }
                    _ => {
                        let s = t + round * (0.15 + 0.25 * dice(b.by ^ n as u32, 415));
                        // (whoever comes from afar to help needs the time to get there)
                        let who = (false, b.by);
                        let far = at.get(&who).filter(|_| b.deed == Deed::Pull).map_or(0.0, |h| dist(*h, st));
                        let s = if far > OWN_WAY {
                            s.max(self.done(who, end) + (far / ACROSS).min(WAITS) + 0.6)
                        } else {
                            s
                        };
                        self.turn(who, (true, z), s, 0.3)
                    }
                };
                // (what comes to nothing is over sooner)
                let many = lunges.get(&p).is_some_and(|l| l.0 > 3);
                until!(
                    s + match b.came {
                        Came::Nothing if b.deed == Deed::Lunge =>
                            if many {
                                0.12
                            } else {
                                0.25
                            },
                        _ => 0.4,
                    } * round
                );
                self.blow(b, s);
                let far = dist(own, st).max(0.05);
                let near = (ground.near)((false, p));
                let dir = ((st.0 - own.0) / far, (st.1 - own.1) / far);
                let off = |d: f32| (own.0 + dir.0 * d, own.1 + dir.1 * d);
                if b.deed == Deed::Struggle {
                    let off_with = b.came >= Came::Staggered;
                    self.parts.entry((false, p)).or_default().heaves.push((s - 0.1, (-dir.0, -dir.1)));
                    if off_with && self.lets_go(&mut held, z, s).is_some() {
                        freed.insert(p, (s, z, false));
                    }
                    self.act((false, p), s - 0.1, s + 0.45, Doing::Shove(Arm::Hands), Some((true, z)));
                    if off_with {
                        self.act((true, z), s + 0.1, s + 0.6, Doing::Jolt, Some((false, p)));
                        let to = by(own, dir, near + 0.6, free);
                        self.goal((true, z), s + 0.1, s + 0.5, to);
                        stands.insert(z, (p, to));
                    }
                    continue;
                }
                if b.deed == Deed::Pull {
                    let who = (false, b.by);
                    let Some(&h) = at.get(&who) else { continue };
                    // (from the side on which one sees best who it is, and else the nearer one)
                    let bad = |q: P| {
                        let of = [(q, st), (st, q), (q, own), (own, q)];
                        of.iter().filter(|(a, b)| ground.hides(*a, *b)).count()
                    };
                    // (or from behind it, where a wall or a table is at both)
                    let sides = [(0.8, 0.0), (-0.8, 0.0), (0.55, 0.55), (-0.55, 0.55), (0.0, 0.8)]
                        .map(|(k, b)| (st.0 - dir.1 * k + dir.0 * b, st.1 + dir.0 * k + dir.1 * b));
                    // (from afar, around whatever is between)
                    let gets_there = |q: P| match dist(h, q) {
                        far if far > OWN_WAY || !free(h, q) && far > 0.6 => free(st, q) && (ground.way)(h, q).len() > 1,
                        _ => true,
                    };
                    let (beside, behind) = sides.split_at(2);
                    let at_it = |of: &[P]| of.iter().copied().filter(|q| gets_there(*q)).collect::<Vec<P>>();
                    let sides = Some(at_it(beside)).filter(|v| !v.is_empty()).unwrap_or_else(|| at_it(behind));
                    let q = sides
                        .into_iter()
                        .min_by(|a, b| bad(*a).cmp(&bad(*b)).then(dist(h, *a).total_cmp(&dist(h, *b))));
                    let q = q.unwrap_or(h);
                    if dist(h, q) > OWN_WAY || dist(h, q) > 0.6 && !free(h, q) {
                        let from = (s - dist(h, q) / COMES).max(self.done(who, s)).min(s - 0.6);
                        self.walk(who, (from, s), &(ground.way)(h, q));
                        at.insert(who, q);
                    } else if dist(h, q) > 0.6 {
                        let from = (s - 0.6).max(self.done(who, s)).min(s - 0.35);
                        self.goal(who, from, s, q);
                        at.insert(who, q);
                    }
                    self.act(who, s, s + PULLS.0, Doing::Pull, Some((true, z)));
                    if b.came < Came::Staggered {
                        continue; // (it holds on)
                    }
                    // (their hands are on it before it lets go, and then it reels away from the one it had)
                    let free_at = s + 0.3 * PULLS.0;
                    if self.lets_go(&mut held, z, free_at).is_some() {
                        freed.insert(p, (free_at, z, true));
                    }
                    if felled.contains_key(&p) && !held.values().any(|h| *h == p) {
                        loose.insert(p, free_at);
                    }
                    self.act((true, z), free_at, s + PULLS.0 + 0.2, Doing::Jolt, Some(who));
                    let to = by(own, dir, near + PULLS.1, free);
                    if dist(own, to) > far {
                        self.goal((true, z), free_at, s + PULLS.0, to);
                        stands.insert(z, (p, to));
                    }
                    let clear = |q: P| people.iter().all(|o| *o == p || dist(at[&(false, *o)], q) > 0.7);
                    let back = off(-PULLS.2);
                    if !held.values().any(|h| *h == p) && free(own, back) && clear(back) {
                        self.act((false, p), free_at, s + PULLS.0, Doing::Ward, Some((true, z)));
                        self.goal((false, p), free_at, s + PULLS.0, back);
                        at.insert((false, p), back);
                    }
                    // (what comes next for the three of them comes after that)
                    for w in [who, (false, p)] {
                        self.did.insert(w, s + PULLS.0 - 0.3);
                    }
                    self.had.insert((true, z), s + PULLS.0);
                    until!(s + PULLS.0 + 0.2);
                    continue;
                }
                // ---- on the ground: nobody holds them up any more, and those who have them kneel over them
                if felled.contains_key(&p) {
                    if b.came == Came::Nothing {
                        continue;
                    }
                    held.insert(z, p);
                    loose.remove(&p);
                    // (one that comes from farther off has been on its way for it)
                    let comes = (far > NEARER + 1.0).then_some(free_);
                    self.kneel(z, p, s, (0.0, comes), end, &mut felled, &mut stands, at, ground);
                    if b.deed == Deed::Feed {
                        let cue = Cue::Blood(b.came == Came::Killed);
                        self.moments.push(Moment { at: s + 0.2, cue, by: (true, z), of: (false, p), from: None });
                    }
                    if b.came == Came::Killed {
                        let over = s.max(self.parts[&(false, p)].acts.iter().fold(f32::MIN, |t, a| match a.what {
                            Doing::Fall => t.max(a.to),
                            _ => t,
                        })) + 0.4;
                        self.cut((false, p), Doing::Writhe, over);
                        self.parts.entry((false, p)).or_default().down = Some(over);
                        dead.insert(p);
                        until!(over + TOPPLES.2);
                    }
                    continue;
                }
                // (where a lunge in vain takes it)
                let mut lunged = st;
                if !held.contains_key(&z) {
                    let rush = rush(far);
                    let bites = blows
                        .iter()
                        .any(|o| o.by == z && o.at == p && o.round >= r && matches!(o.deed, Deed::Bite | Deed::Feed));
                    self.creeps(z, p, s - rush, at, &stands, free);
                    let to = match b.came {
                        Came::Nothing => reaches(z, own, st, near - UPON, &stands, &down, ground),
                        _ => grips(z, (p, own), dir, near - UPON, bites, &stands, &down, ground),
                    };
                    if b.came == Came::Nothing {
                        lunged = to;
                    }
                    if far > NEARER + 1.0 {
                        let from = (s - (far / COMES).max(RUSH)).max(free_).min(s - 0.3);
                        self.walk((true, z), (from, s), &(ground.way)(st, to));
                    } else {
                        self.goal((true, z), s - rush, s, to);
                    }
                    self.act((true, z), s - rush, s + LANDS, Doing::Lunge, Some((false, p)));
                    if b.came != Came::Nothing {
                        stands.insert(z, (p, to));
                    }
                }
                if b.came == Came::Held {
                    // it has them, until they get loose, somebody helps or it is over, however long that takes
                    held.insert(z, p);
                    freed.remove(&p);
                    self.act((true, z), s, f32::MAX, Doing::Grab, Some((false, p)));
                    self.act((false, p), s, f32::MAX, Doing::Held, Some((true, z)));
                    continue;
                }
                if b.came == Came::Nothing {
                    // (it did not get hold of them: they keep it off, and give way if they have a gun)
                    let arm = gun(p).filter(|_| near < 1.5);
                    // (not before what they do themselves has landed)
                    let from = self.did.get(&(false, p)).map_or(s - 0.2, |d| (s - 0.2).max(d + 0.2));
                    if from < s + 0.3 {
                        let what = Doing::Shove(arm.unwrap_or(Arm::Hands));
                        self.act((false, p), from, s + 0.3, what, Some((true, z)));
                    }
                    // (back by the way that it came, not to some other side of them, and no faster than one reels: how long
                    // that takes depends on how far it is)
                    let r = near + if arm.is_some() { SHOVED.1 } else { SHOVED.0 };
                    let taken = around(z, &stands, &down, ground);
                    let to = reels(lunged, own, r, st, &taken, free);
                    let back_at = s + LANDS + (dist(lunged, to) / REELS).max(0.32);
                    self.act((true, z), s + LANDS, back_at - 0.1, Doing::Jolt, Some((false, p)));
                    self.goal((true, z), s + LANDS, back_at, to);
                    stands.insert(z, (p, to));
                    let back = off(-BACK);
                    let clear = |q: P| people.iter().all(|o| *o == p || dist(at[&(false, *o)], q) > 0.7);
                    // (once the last that goes for them in this round has: the others would run past them)
                    let last = lunges.get(&p).is_none_or(|l| l.1 >= l.0);
                    let alone = |q: P| stands.iter().all(|s| down.contains(s.0) || dist(s.1 .1, q) > CLEAR);
                    if let Some(a) = arm.filter(|_| {
                        last && !held.values().any(|h| *h == p) && backed.insert(p) && dist(back, first[&p]) < GIVES
                    }) {
                        if free(own, back) && clear(back) && alone(back) {
                            self.goal((false, p), s + 0.25, s + 0.8, back);
                            self.act((false, p), s + 0.3, s + 0.8, Doing::Back(a), Some((true, z)));
                            at.insert((false, p), back);
                        }
                    }
                    if arm.is_some() {
                        // (and only then fire again)
                        let d = self.did.entry((false, p)).or_insert(s);
                        *d = d.max(s + 0.45);
                    }
                    continue;
                }
                let till = (t + round).max(s + 0.8);
                self.act((true, z), s, till, Doing::Grab, Some((false, p)));
                let cue = Cue::Blood(b.came == Came::Killed);
                self.moments.push(Moment { at: s + 0.2, cue, by: (true, z), of: (false, p), from: None });
                hurt.insert(p);
                if matches!(b.came, Came::Killed | Came::Felled) {
                    // over backwards, away from the one that has them
                    let falls = s + 0.45;
                    self.cut((false, p), Doing::Held, falls);
                    self.act((false, p), s, falls, Doing::Held, Some((true, z)));
                    self.act((false, p), falls, falls + TOPPLES.0, Doing::Fall, Some((true, z)));
                    let c = lies_at(p);
                    let q = (own.0 + TOPPLES.1 * c.0, own.1 + TOPPLES.1 * c.1);
                    if free(own, q) {
                        self.goal((false, p), falls + 0.25, falls + TOPPLES.0, q);
                        at.insert((false, p), q);
                    }
                    if b.came == Came::Killed {
                        self.parts.entry((false, p)).or_default().down = Some(falls + TOPPLES.0);
                        self.cut((true, z), Doing::Grab, falls);
                    } else {
                        self.act((false, p), falls + TOPPLES.0, f32::MAX, Doing::Writhe, Some((true, z)));
                        felled.insert(p, vec![]);
                        // (and whoever else came for them comes down upon them, too, unless it goes for somebody else)
                        let goes = |z: &u32| blows.iter().any(|o| o.round > r && o.by == *z && o.deed == Deed::Lunge);
                        let here = |z: &u32| late.get(z).is_none_or(|l| l.1 <= falls);
                        let mut all: Vec<u32> =
                            stands.iter().filter(|(z, s)| s.0 == p && !goes(z) && here(z)).map(|x| *x.0).collect();
                        all.retain(|z| !down.contains(z));
                        all.sort_by_key(|o| (*o != z, *o));
                        if all.first() != Some(&z) {
                            all.insert(0, z);
                        }
                        // (each in its own time, one after the other: but for the one that did it, and whichever has its
                        // teeth in them next)
                        let feeds = |o: u32| blows.iter().any(|b| b.round >= r && b.by == o && b.deed == Deed::Feed);
                        let mut late: Vec<u32> = all.iter().copied().filter(|o| *o != z && !feeds(*o)).collect();
                        late.sort_by(|a, b| dice(*a ^ p, 426).total_cmp(&dice(*b ^ p, 426)).then(a.cmp(b)));
                        for o in all {
                            let nth = late.iter().position(|l| *l == o);
                            let share = |n: usize| (n as f32 + 0.7 * dice(o ^ p, 427)) / late.len() as f32;
                            let dawns = nth.map_or(0.0, |n| DAWNS.0 + DAWNS.1 * share(n));
                            self.kneel(o, p, falls, (dawns, None), end, &mut felled, &mut stands, at, ground);
                        }
                    }
                    until!(falls + TOPPLES.0 + TOPPLES.2);
                } else {
                    // (it keeps its hold: only what is on record breaks that)
                    self.act((false, p), s, s + 0.5, Doing::Wince, Some((true, z)));
                }
            }
        }
        next = next.max(fin);
        for (&p, &(s, z, pulled)) in freed.iter().filter(|f| hurt.contains(f.0) && !felled.contains_key(f.0)) {
            if !dead.contains(&p) {
                self.clears_off(p, z, s, pulled, &people, &stands, &down, at, free);
            }
        }
        for (&z, &p) in &held {
            self.cut((true, z), Doing::Grab, next + 0.5);
            self.cut((false, p), Doing::Held, next + 0.5);
        }
        // whoever was dragged off in time comes to, and gets up
        for &p in felled.keys().filter(|p| !dead.contains(p)) {
            // (as soon as it is off them, but not before they have come to lie)
            let lies = self.parts[&(false, p)].acts.iter().filter(|a| a.what == Doing::Writhe).map(|a| a.from);
            let from = loose.get(&p).map_or(next, |s| s + 0.5).max(lies.fold(f32::MIN, f32::max) + 0.3);
            // (nor does any of those who only knelt beside the last that had them go on without them)
            if !held.values().any(|h| *h == p) {
                for z in felled[&p].iter().filter(|z| !down.contains(z)) {
                    self.cut((true, *z), Doing::Feed, loose.get(&p).copied().unwrap_or(from));
                    self.rest((true, *z), Doing::Claws);
                }
            }
            self.cut((false, p), Doing::Writhe, from);
            self.act((false, p), from, from + RISES, Doing::Rise, None);
            self.act((false, p), from + RISES, f32::MAX, Doing::Nurse, None);
            self.rest((false, p), Doing::Nurse);
        }
        // nothing is left that comes for them: they let the gun down and look about
        if c.undead.iter().all(|z| down.contains(&z.id)) {
            for (&p, a) in people.iter().filter(|p| !hurt.contains(p)).filter_map(|p| Some((p, gun(*p)?))) {
                let from = next + 0.2 + 0.3 * dice(p, 414);
                self.act((false, p), from, f32::MAX, Doing::Lower(a), None);
                self.rest((false, p), Doing::Lower(a));
            }
        }
        for (z, (_, p)) in stands {
            at.insert((true, z), p);
        }
        next + 0.5
    }

    /// Until one of the undead lunges, or is shot at, at `s`, it does not stand still: it comes nearer, slowly, as far as it
    /// has the time. Gives back to where.
    fn creeps(
        &mut self,
        z: u32,
        p: u32,
        s: f32,
        at: &HashMap<Who, P>,
        stands: &HashMap<u32, (u32, P)>,
        free: &dyn Fn(P, P) -> bool,
    ) -> Option<P> {
        let (own, was) = (at[&(false, p)], stands[&z].1);
        let part = self.parts.get(&(true, z))?;
        let reels = part.acts.iter().filter(|a| a.what == Doing::Jolt && a.from < s).map(|a| a.to);
        let from = part.goals.iter().map(|g| g.to).chain(reels).fold(f32::MIN, f32::max);
        let far = dist(own, was);
        let on = (CREEPS.0 * (s - from)).min(far - CREEPS.1);
        if from == f32::MIN || s - from < 0.25 || on < 0.05 {
            return None;
        }
        // (as far as the others leave room)
        let apart = |o: P, q: P| dist(o, q) > (APART.0 + 0.02).min(dist(o, was) - 1e-3);
        let room = |q: &P| free(was, *q) && stands.iter().all(|o| *o.0 == z || apart(o.1 .1, *q));
        let q = [1.0, 0.6, 0.3].into_iter().map(|k| mix(was, own, k * on / far)).find(room)?;
        self.goal((true, z), from, s, q);
        Some(q)
    }

    /// One of the undead that came for somebody with a gun goes on towards them, and is never still for long.
    fn comes_on(
        &mut self,
        z: u32,
        (from, to): (f32, f32),
        stands: &mut HashMap<u32, (u32, P)>,
        at: &HashMap<Who, P>,
        ground: &Ground,
    ) {
        let (p, was) = stands[&z];
        let own = at[&(false, p)];
        if dist(own, was) <= NEARER {
            return;
        }
        let taken: Vec<P> = stands.iter().filter(|s| *s.0 != z).map(|s| s.1 .1).collect();
        if let Some(q) = comes_to(was, own, NEARER, false, &taken, &[], ground).filter(|q| (ground.free)(was, *q)) {
            self.goal((true, z), from, to, q);
            stands.insert(z, (p, q));
        }
    }

    /// Whatever somebody is at of one kind ends at `t`.
    fn cut(&mut self, who: Who, what: Doing, t: f32) {
        let acts = self.parts.get_mut(&who).into_iter().flat_map(|p| p.acts.iter_mut());
        acts.filter(|a| a.what == what && a.to > t).for_each(|a| a.to = t.max(a.from));
    }

    /// One of the undead goes down over somebody who lies there, at `s`, beside those who already are: so much later, when
    /// it sees that they are down; or, if it comes from farther off, from when it can be on its way, to be there by then.
    #[allow(clippy::too_many_arguments)]
    fn kneel(
        &mut self,
        z: u32,
        p: u32,
        s: f32,
        (dawns, comes): (f32, Option<f32>),
        end: f32,
        felled: &mut BTreeMap<u32, Vec<u32>>,
        stands: &mut HashMap<u32, (u32, P)>,
        at: &HashMap<Who, P>,
        ground: &Ground,
    ) {
        let free = ground.free;
        let (who, own) = ((true, z), at[&(false, p)]);
        let fed = felled.entry(p).or_default();
        if fed.contains(&z) {
            return;
        }
        let c = lies_at(p);
        let was = stands[&z].1;
        let room = |q: &P| fed.iter().all(|o| dist(stands[o].1, *q) > 0.48) && free(own, *q);
        let places = KNEELS.iter().map(|(a, b)| (own.0 + a * c.0 - b * c.1, own.1 + a * c.1 + b * c.0));
        // (rather not before whoever lies there, as one looks at them)
        let bad = |q: &P| dist(was, *q) + if ground.hides(*q, own) { LOOKS } else { 0.0 };
        let place = places.filter(room).min_by(|a, b| bad(a).total_cmp(&bad(b)));
        self.cut(who, Doing::Grab, s + 0.3);
        if dawns > 0.0 {
            // (there is nobody between its hands any more)
            self.act(who, s + 0.3, s + 0.3 + dawns, Doing::Claws, Some((false, p)));
        }
        let s = s + dawns;
        // (no room: it stands over them, and reaches for them between the others)
        let Some(q) = place else {
            self.act(who, s + 0.3, end.max(s + 2.0), Doing::Claws, Some((false, p)));
            return;
        };
        fed.push(z);
        let there = if let Some(free) = comes {
            let from = (s - dist(was, q) / COMES).max(free).min(s - 0.3);
            self.walk(who, (from, s), &(ground.way)(was, q));
            s
        } else {
            let there = s + 0.3 + (dist(was, q) / COMES).max(0.6);
            self.goal(who, s + 0.3, there, q);
            there
        };
        self.act(who, there - 0.25, f32::MAX, Doing::Feed, Some((false, p)));
        self.rest(who, Doing::Feed);
        stands.insert(z, (p, q));
    }

    /// One of the undead has hold of somebody no more, at `s`; nor are they held, if it was the only one.
    /// Gives back who that is, then.
    fn lets_go(&mut self, held: &mut BTreeMap<u32, u32>, z: u32, s: f32) -> Option<u32> {
        let p = held.remove(&z)?;
        let mut until = |who: Who, what: Doing| {
            let acts = self.parts.get_mut(&who).into_iter().flat_map(|p| p.acts.iter_mut());
            acts.filter(|a| a.what == what && a.to > s).for_each(|a| a.to = s.max(a.from));
        };
        until((true, z), Doing::Grab);
        until((true, z), Doing::Feed);
        self.rest((true, z), Doing::Claws);
        if held.values().any(|h| *h == p) {
            return None;
        }
        self.cut((false, p), Doing::Held, s);
        if self.parts.get(&(false, p)).is_some_and(|p| p.acts.iter().any(|a| a.what == Doing::Wince && a.from < s)) {
            // (whoever is hurt has done with fighting: no more taking aim)
            self.act((false, p), s, f32::MAX, Doing::Ward, None);
        }
        Some(p)
    }

    /// Whoever was hurt and has got loose for good, at `s`, from `z` as the last of them: on their own feet out of its
    /// reach, if somebody has not pulled it away from them.
    #[allow(clippy::too_many_arguments)]
    fn clears_off(
        &mut self,
        p: u32,
        z: u32,
        s: f32,
        pulled: bool,
        people: &[u32],
        stands: &HashMap<u32, (u32, P)>,
        down: &HashSet<u32>,
        at: &mut HashMap<Who, P>,
        free: &dyn Fn(P, P) -> bool,
    ) {
        let (who, own, o) = ((false, p), at[&(false, p)], stands[&z].1);
        // (when all that is done to them is over)
        let had = self.had.get(&who).map_or(s, |h| h + 0.3);
        let from = (s + 0.45).max(had).max(self.done(who, f32::MAX));
        let mut end = from;
        if !pulled {
            let base = (own.1 - o.1).atan2(own.0 - o.0);
            let around: Vec<P> = stands.iter().filter(|o| !down.contains(o.0)).map(|o| o.1 .1).collect();
            let to = [LOOSE.1, 0.6 * LOOSE.1].into_iter().find_map(|far| {
                TURNS[..7].iter().map(|a| (own.0 + far * (base + a).cos(), own.1 + far * (base + a).sin())).find(|q| {
                    let clear = |o: &P| dist(*o, *q) > 0.7 && dist(*o, mix(own, *q, 0.5)) > 0.4;
                    let alone = |o: &u32| *o == p || dist(at[&(false, *o)], *q) > 0.7;
                    free(own, *q) && around.iter().all(clear) && people.iter().all(alone)
                })
            });
            if let Some(back) = to {
                end = from + LOOSE.0;
                self.act(who, from, end, Doing::Backs, Some((true, z)));
                self.goal(who, from, end, back);
                at.insert(who, back);
            }
        }
        self.act(who, end, f32::MAX, Doing::Nurse, Some((true, z)));
    }

    /// When one of the undead is done with whomever it was at in the fights before.
    fn quits(&self, z: u32) -> f32 {
        let who = (true, z);
        self.done(who, f32::MAX).max(self.did.get(&who).map_or(f32::MIN, |d| d + 0.6))
    }
}

/// Where somebody who is hemmed in (at a table, in a corner) has more room about them, a few steps off.
fn roomier(own: P, free: &dyn Fn(P, P) -> bool, taken: &dyn Fn(P) -> bool) -> Option<P> {
    let about =
        |o: P, r: f32| (0..12).map(move |k| TAU * k as f32 / 12.0).map(move |a| (o.0 + r * a.cos(), o.1 + r * a.sin()));
    let room = |o: P| about(o, 0.65).filter(|q| free(o, *q)).count();
    let has = if free(own, own) { room(own) } else { 0 };
    if has >= ROOM {
        return None;
    }
    let steps = [0.5, 1.0, 1.5, 2.0].into_iter().flat_map(|r| about(own, r).map(move |q| (r, q)));
    let places =
        steps.filter(|(_, q)| free(own, *q) && !taken(*q)).map(|(r, q)| (room(q).min(ROOM) as f32 - 1.5 * r, r, q));
    let (_, _, q) = places.max_by(|a, b| a.0.total_cmp(&b.0))?;
    (room(q) > has + 1).then_some(q)
}

/// Which way the head of somebody dead lies (as proto/live.rs lays them down).
fn lies_at(p: u32) -> P {
    let a = TAU * dice(p, 44);
    (a.cos(), a.sin())
}

/// How fast somebody late for a fight is shown to go at most, m/s, when a tick lasts `lasts` s: about half as far
/// in one as anybody goes.
pub fn fastest(lasts: f32) -> f32 {
    (750.0 / lasts).clamp(35.0, 700.0)
}

/// How fast one of the undead is shown to go at most in a house, m/s: if that is not enough it comes late.
pub fn hastens(lasts: f32) -> f32 {
    (300.0 / lasts).clamp(9.0, 300.0)
}

/// The least it takes somebody to go so far, s, with the start in it, so that they are no faster after that either.
pub fn in_haste(far: f32, lasts: f32) -> f32 {
    let rush = far / fastest(lasts);
    rush + (rush / 9.0).min(0.35)
}

/// How fast others on foot are shown to go at most, m/s: whoever has farther to go is still on the way when the next
/// tick comes.
pub fn brisk(lasts: f32) -> f32 {
    (500.0 / lasts).clamp(20.0, 700.0)
}

/// Where one of the undead has hold of somebody: at arm's length if there is room beside the others, and if not reaching in
/// between them, from where it does not hide whom they have. `bites`: it has to be near enough for its teeth.
#[allow(clippy::too_many_arguments)]
fn grips(
    z: u32,
    (p, own): (u32, P),
    dir: P,
    near: f32,
    bites: bool,
    stands: &HashMap<u32, (u32, P)>,
    down: &HashSet<u32>,
    ground: &Ground,
) -> P {
    let prone = (ground.crawls)(z);
    let base = dir.1.atan2(dir.0);
    let others: Vec<(P, bool)> = stands
        .iter()
        .filter(|(o, s)| **o != z && s.0 == p && !down.contains(*o))
        .map(|(o, s)| (s.1, (ground.crawls)(*o)))
        .collect();
    let mut best: Option<(f32, P)> = None;
    for (n, out) in RANKS.into_iter().enumerate() {
        for a in &TURNS {
            let far = near + out + if prone { PRONE } else { 0.0 };
            let q = (own.0 + far * (base + a).cos(), own.1 + far * (base + a).sin());
            if !(ground.free)(own, q) {
                continue;
            }
            let tight = |o: &(P, bool)| ((if prone || o.1 { APART.1 } else { APART.0 }) - dist(o.0, q)).max(0.0);
            let cost = 9.0 * others.iter().map(tight).sum::<f32>()
                + 0.35 * a.abs()
                + n as f32 * if bites { 1.5 } else { 0.3 }
                + if ground.hides(q, own) { LOOKS } else { 0.0 };
            if best.is_none_or(|b| cost < b.0) {
                best = Some((cost, q));
            }
        }
    }
    best.map_or(own, |b| b.1)
}

/// How long the last rush at somebody takes from so far off, s.
fn rush(far: f32) -> f32 {
    ((far - UPON) / RUSHES).clamp(0.3, RUSH)
}

/// Where the others stand, and how far one is to be from each of them, m: more where either of the two crawls. In the order
/// of their numbers.
fn around(z: u32, stands: &HashMap<u32, (u32, P)>, down: &HashSet<u32>, ground: &Ground) -> Vec<(P, f32)> {
    let prone = (ground.crawls)(z);
    let mut all: Vec<(u32, P)> =
        stands.iter().filter(|(o, _)| **o != z && !down.contains(*o)).map(|(o, s)| (*o, s.1)).collect();
    all.sort_by_key(|o| o.0);
    all.into_iter().map(|(o, p)| (p, if prone || (ground.crawls)(o) { APART.1 } else { APART.0 })).collect()
}

/// How near one of the undead at `st` gets to somebody who keeps it off: straight at them, past nobody and to no other side
/// of them. If others are in the way, as far as they leave room.
fn reaches(
    z: u32,
    own: P,
    st: P,
    near: f32,
    stands: &HashMap<u32, (u32, P)>,
    down: &HashSet<u32>,
    ground: &Ground,
) -> P {
    let far = dist(own, st);
    let base = (st.1 - own.1).atan2(st.0 - own.0);
    let near = near + if (ground.crawls)(z) { PRONE } else { 0.0 };
    let others = around(z, stands, down, ground);
    let tight = |q: P| others.iter().map(|(o, room)| (room - dist(*o, q)).max(0.0)).fold(0.0, f32::max);
    let mut best: Option<(f32, P)> = None;
    for out in [0.0, 0.14, 0.28, 0.45] {
        let r = near + out;
        if out > 0.0 && r > far {
            break;
        }
        for a in [0.0, 0.25, -0.25, 0.5, -0.5, 0.8, -0.8] {
            let q = (own.0 + r * f32::cos(base + a), own.1 + r * f32::sin(base + a));
            let cost =
                out + 0.6 * f32::abs(a) + 9.0 * (tight(q) + 0.5 * tight(mix(st, q, 0.35)).max(tight(mix(st, q, 0.7))));
            if best.is_none_or(|b| cost < b.0) && (ground.free)(own, q) {
                best = Some((cost, q));
            }
        }
    }
    best.map_or(st, |b| b.1)
}

/// Where one of the undead comes to stand that was kept off at `from` by somebody at `own`: about `r` m before them, on the
/// side where it is, and not in any of the others; if there is no room, where it was before (`st`).
fn reels(from: P, own: P, r: f32, st: P, taken: &[(P, f32)], free: &dyn Fn(P, P) -> bool) -> P {
    let base = (from.1 - own.1).atan2(from.0 - own.0);
    let clear = |q: &P| free(own, *q) && free(from, *q) && taken.iter().all(|t| dist(t.0, *q) > t.1);
    // (rather with nobody between them)
    let open = |q: &P| {
        let far = dist(own, *q).max(0.1);
        let d = ((q.0 - own.0) / far, (q.1 - own.1) / far);
        taken.iter().map(|t| along(t.0, own, d)).all(|(on, aside)| !(0.3..far).contains(&on) || aside > 0.35)
    };
    let places = || {
        [0.0, 0.2, -0.2, 0.4, 0.6, 0.8].into_iter().flat_map(move |k| {
            let of = move |a: f32| (own.0 + (r + k) * (base + a).cos(), own.1 + (r + k) * (base + a).sin());
            [0.0, 0.25, -0.25, 0.45, -0.45].map(of)
        })
    };
    places().find(|q| clear(q) && open(q)).or_else(|| places().find(clear)).unwrap_or(st)
}

/// Where one of the undead comes to that goes for somebody at `to` from `from`, `r` m before them: straight on its way if
/// there is room, else as little beside that as can be, or behind those who are there already. `others`: who is not to be
/// in the way of a shot at it, if it is `shot` at.
fn comes_to(from: P, to: P, r: f32, shot: bool, taken: &[P], others: &[P], ground: &Ground) -> Option<P> {
    let far = dist(from, to);
    let base = if far > 0.05 { (from.1 - to.1).atan2(from.0 - to.0) } else { 0.0 };
    let mut best: Option<(f32, P)> = None;
    for back in 0..4 {
        let r = r + back as f32 * ABREAST;
        // (not farther off than it is)
        if back > 0 && r > far {
            break;
        }
        let step = (ABREAST / r).min(0.6);
        let most = (std::f32::consts::PI / step) as i32;
        for k in (0..=2 * most).map(|k| if k % 2 == 0 { k / 2 } else { -(k + 1) / 2 }) {
            let a = base + k as f32 * step;
            let q = (to.0 + r * a.cos(), to.1 + r * a.sin());
            // (how much farther it is that way, and how far to the side)
            let around = (dist(from, q) + r - far).max(0.0) + 0.1 * r * (k as f32 * step).abs();
            let cost = around + back as f32 * ABREAST * BEHIND;
            if best.is_some_and(|b| cost >= b.0) {
                continue;
            }
            let hit = |o: &P| {
                let (on, aside) = along(*o, to, ((q.0 - to.0) / r, (q.1 - to.1) / r));
                (0.2..r + 0.6).contains(&on) && aside < 0.45
            };
            let cost = cost
                + if shot && others.iter().any(hit) { 0.8 } else { 0.0 }
                + if ground.hides(q, to) { LOOKS } else { 0.0 };
            if best.is_some_and(|b| cost >= b.0) || taken.iter().any(|t| dist(*t, q) < ABREAST - 0.05) {
                continue;
            }
            if others.iter().all(|o| dist(*o, q) > 0.45) && (ground.free)(to, q) {
                best = Some((cost, q));
            }
        }
    }
    best.map(|b| b.1)
}

/// So far from somebody in a direction, or beside it if there is a wall.
fn by(own: P, dir: P, far: f32, free: &dyn Fn(P, P) -> bool) -> P {
    let base = dir.1.atan2(dir.0);
    let all = TURNS.iter().map(|a| (own.0 + far * (base + a).cos(), own.1 + far * (base + a).sin()));
    all.into_iter().find(|q| free(own, *q)).unwrap_or(own)
}

/// Where somebody has to go to strike at what is at `z`; none if they are near enough, or cannot get there.
fn beside(own: P, z: P, taken: &[P], free: &dyn Fn(P, P) -> bool) -> Option<P> {
    let far = dist(own, z);
    if far <= REACH {
        return None;
    }
    let base = (own.1 - z.1).atan2(own.0 - z.0);
    // (where there is no room for one more they are closer together, before one of them strikes from across it)
    [0.5, 0.0].iter().find_map(|room| {
        [0.0, 0.7, -0.7, 1.4, -1.4, 2.1, -2.1, 2.8].iter().find_map(|a| {
            let a = base + a;
            let q = (z.0 + ARM * a.cos(), z.1 + ARM * a.sin());
            (free(z, q) && taken.iter().all(|t| dist(*t, q) >= *room)).then_some(q)
        })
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
                // (in a car they stay in it, but not in one that has taken them away from the fight since)
                if k >= f.x.len() || f.at[k] < -1 && dist((f.x[k], f.y[k]), (p.x, p.y)) < AWAY {
                    continue;
                }
                if !done.insert((undead, p.id)) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use sim_core::tick::blows::Part;

    fn part(id: u32, x: f32) -> Part {
        Part { id, x, y: 0.0 }
    }

    fn shot(by: u32, at: u32, came: Came) -> Blow {
        Blow { round: 0, deed: Deed::Shot, by, at, of: u32::MAX, arm: Arm::Rifle, came }
    }

    /// Two houses and a crowd before them fire at the same two of the undead.
    fn linked() -> Vec<Clash> {
        let clash = |how, b, people: &[u32], blows: Vec<Blow>| Clash {
            how,
            b,
            floor: 0,
            people: people.iter().map(|p| part(*p, *p as f32)).collect(),
            undead: vec![part(70, 20.0), part(71, 22.0)],
            more: 0,
            blows,
        };
        let mut first: Vec<Blow> = (0..6).flat_map(|p| [shot(p, 70, Came::Nothing), shot(p, 71, Came::Hit)]).collect();
        first.push(shot(0, 70, Came::Staggered));
        vec![
            clash(How::Window, 1, &[0, 1, 2, 3, 4, 5], first),
            clash(
                How::Watch,
                2,
                &[10, 11],
                vec![shot(11, 71, Came::Hit), shot(10, 71, Came::Down), shot(11, 70, Came::Hit)],
            ),
            clash(How::Approach, -1, &[20], vec![shot(20, 70, Came::Crippled), shot(20, 70, Came::Down)]),
        ]
    }

    /// Two people in the way of a shot in a room: they back off from the one that is fired at, and it can be seen.
    #[test]
    fn those_who_have_no_part_in_it_get_out_of_the_way() {
        let room = |p: P| p.0.abs() < 5.0 && p.1.abs() < 5.0;
        let ground = Ground {
            free: &|_, q| room(q),
            way: &|a, b| vec![a, b],
            near: &|_| 1.0,
            comes: &|_| false,
            window: &|_, _, _| None,
            about: &Vec::new,
            crawls: &|_| false,
            front: (0.0, -1.0),
        };
        let (own, z) = ((-3.0, 0.0), (0.0, 0.0));
        let at: HashMap<Who, P> = HashMap::from([((false, 1), own), ((true, 7), z)]);
        let stands = HashMap::from([(7, (1, z))]);
        // (one in the line of fire, one before it as it is seen, one far off, and one of the undead)
        let was =
            [((false, 2), (-1.0, 0.1)), ((false, 3), (0.2, -1.2)), ((false, 4), (4.5, 4.5)), ((true, 8), (0.9, 0.9))];
        let mut others = was.map(|(w, p)| (w, p, true));
        let mut r = Reel::default();
        r.give_way(0.0, &mut others, &stands, &at, &ground);
        for k in 0..2 {
            let q = others[k].1;
            assert!(ground.crowded(own, z, &[was[k].1]) > 0 && ground.crowded(own, z, &[q]) == 0, "{k} at {q:?}");
            assert!(room(q) && dist(q, z) > dist(was[k].1, z) && dist(q, was[k].1) < 3.3, "{k} at {q:?}");
            let p = &r.parts[&was[k].0];
            assert!(
                p.goals.last().is_some_and(|g| dist(g.at, q) < 1e-3)
                    && p.acts.iter().all(|a| a.toward == Some((true, 7)))
            );
        }
        assert!(others[2].1 == was[2].1 && others[3].1 == was[3].1 && r.parts.len() == 2);
    }

    #[test]
    fn those_who_fire_at_the_same_one_do_so_in_the_order_of_the_engine() {
        let clashes = linked();
        for lasts in [75.0, 25.0, 5.0, 1.0] {
            let mut f = Fights { clashes: Arc::new(clashes.clone()), lasts, ..Fights::default() };
            f.during = Some(Arc::default());
            f.group(lasts);
            let spot = |w: Who| Some((w.1 as f32, 0.0));
            let ground = Ground {
                free: &|_, _| true,
                way: &|a, b| vec![a, b],
                near: &|_| 1.0,
                comes: &|_| false,
                window: &|_, _, _| None,
                about: &Vec::new,
                crawls: &|_| false,
                front: (0.0, -1.0),
            };
            let beat = |time: f32| Beat { time, came: 0.0, lasts };
            let (mut seen, mut share) = (vec![], 0.0);
            while share < ENDS {
                f.begin(beat(share * lasts), &|_| true, &spot, &ground);
                let step = 1.0 / 30.0 / lasts;
                let mut new: Vec<_> = f.moments(beat(share * lasts), 1.0 / 30.0).collect();
                new.sort_by(|a, b| b.1.total_cmp(&a.1));
                seen.extend(new.into_iter().filter_map(|(m, _)| match m.cue {
                    Cue::Blow(Deed::Shot, came) => Some((m.by.1, m.of.1, came)),
                    _ => None,
                }));
                share += step;
            }
            let brief = f.bouts[0].brief;
            for z in [70, 71] {
                let of =
                    clashes.iter().flat_map(|c| told(c, brief)).filter(|b| b.at == z).map(|b| (b.by, b.at, b.came));
                let got: Vec<_> = seen.iter().copied().filter(|s| s.1 == z).collect();
                assert_eq!(got, of.collect::<Vec<_>>(), "at {z}, a tick of {lasts} s");
                assert_eq!(got.last().map(|s| s.2), Some(Came::Down));
            }
        }
    }

    fn deed(round: u8, deed: Deed, by: u32, at: u32, came: Came) -> Blow {
        Blow { round, deed, by, at, of: u32::MAX, arm: Arm::Hands, came }
    }

    /// Person 1 and so many of the undead (from 70 on) in the open, worked out.
    fn grapple(undead: u32, helper: bool, blows: Vec<Blow>) -> (Reel, HashMap<Who, P>) {
        let mut people = vec![part(1, 0.0)];
        people.extend(helper.then(|| part(2, -1.5)));
        let around = |k: u32| {
            let a = TAU * 0.7 * k as f32 / undead as f32;
            Part { id: 70 + k, x: 3.0 * a.cos(), y: 3.0 * a.sin() }
        };
        let c = Clash {
            how: How::Close,
            b: -1,
            floor: 0,
            people,
            undead: (0..undead).map(around).collect(),
            more: 0,
            blows,
        };
        let mut at: HashMap<Who, P> = c.people.iter().map(|p| ((false, p.id), (p.x, p.y))).collect();
        at.extend(c.undead.iter().map(|p| ((true, p.id), (p.x, p.y))));
        let mut r = Reel::default();
        r.lay(&c, 0.0, false, &mut at, &OPEN);
        (r, at)
    }

    impl Reel {
        fn when(&self, who: Who, what: Doing) -> Option<(f32, f32)> {
            let mut own = self.parts[&who].acts.iter().filter(|a| a.what == what && a.to > a.from);
            own.next_back().map(|a| (a.from, a.to))
        }
    }

    /// Held from the first round on, and bitten in three more, in which they struggle in vain.
    fn in_vain() -> Vec<Blow> {
        let more = |r| [deed(r, Deed::Struggle, 1, 70, Came::Nothing), deed(r, Deed::Bite, 70, 1, Came::Bitten)];
        [deed(0, Deed::Lunge, 70, 1, Came::Held)].into_iter().chain((1..4).flat_map(more)).collect()
    }

    /// At each moment between the two 70 has hold of person 1.
    fn has_hold(r: &Reel, from: f32, to: f32) {
        let mut t = from + 0.01;
        while t < to {
            let has = |a: &Act| a.from <= t && t < a.to && a.what == Doing::Grab;
            assert!(r.parts[&(true, 70)].acts.iter().any(has), "let go of at {t}, not at {to}");
            t += 0.05;
        }
    }

    #[test]
    fn whoever_is_held_is_held_until_they_get_loose_and_then_goes_back_on_foot() {
        let (r, at) = grapple(1, false, [in_vain(), vec![deed(4, Deed::Struggle, 1, 70, Came::Staggered)]].concat());
        let me = &r.parts[&(false, 1)];
        let (back, there) = r.when((false, 1), Doing::Backs).expect("steps back");
        let from = me.acts.iter().find(|a| a.what == Doing::Held).unwrap().from;
        let loose = r.moments.iter().find(|m| m.cue == Cue::Blow(Deed::Struggle, Came::Staggered)).unwrap().at;
        has_hold(&r, from, loose - 0.01);
        assert_eq!(me.heaves.len(), 4, "three attempts, and the one that frees them");
        // they do not move before they are loose, and at the pace of somebody who walks backwards
        assert!(back > loose && me.goals.iter().all(|g| g.from >= back - 1e-3), "{:?}", me.goals);
        assert!(there - back > 0.8 && (1.0..2.0).contains(&dist(at[&(false, 1)], (0.0, 0.0))));
        assert!(r.when((true, 70), Doing::Jolt).is_some_and(|j| j.0 < back));
    }

    /// Where no release is on record none is shown, whatever follows or does not.
    #[test]
    fn nobody_gets_loose_whom_nothing_has_freed() {
        let (r, at) = grapple(1, false, in_vain());
        let me = &r.parts[&(false, 1)];
        assert_eq!(me.heaves.len(), 3, "only the attempts that were made");
        assert!(me.goals.is_empty() && at[&(false, 1)] == (0.0, 0.0), "{:?}", me.goals);
        assert!(me.acts.iter().all(|a| !matches!(a.what, Doing::Backs | Doing::Nurse)));
        assert!(r.parts[&(true, 70)].acts.iter().all(|a| a.what != Doing::Jolt));
        let last = r.moments.iter().map(|m| m.at).fold(0.0, f32::max);
        has_hold(&r, me.acts.iter().find(|a| a.what == Doing::Held).unwrap().from, last);
        // (of two that have them one lets go: the other does not)
        let mut blows = in_vain();
        blows.insert(1, deed(0, Deed::Lunge, 71, 1, Came::Held));
        blows.push(deed(4, Deed::Struggle, 1, 71, Came::Staggered));
        blows.push(deed(4, Deed::Bite, 70, 1, Came::Torn));
        let (r, _) = grapple(2, false, blows);
        assert!(r.when((false, 1), Doing::Backs).is_none() && r.when((true, 71), Doing::Jolt).is_some());
        has_hold(&r, r.when((false, 1), Doing::Held).unwrap().0 + 0.1, r.moments.last().unwrap().at);
    }

    #[test]
    fn in_brief_too_one_sees_whoever_is_held_struggle_in_vain() {
        let mut blows = in_vain();
        blows.push(deed(4, Deed::Struggle, 1, 70, Came::Staggered));
        blows.extend([deed(5, Deed::Lunge, 71, 1, Came::Nothing), deed(6, Deed::Lunge, 71, 1, Came::Nothing)]);
        let c = Clash { how: How::Close, b: -1, floor: 0, people: vec![], undead: vec![], more: 0, blows };
        let n = |of: Deed, brief| told(&c, brief).iter().filter(|b| b.deed == of).count();
        assert_eq!((n(Deed::Struggle, true), n(Deed::Struggle, false)), (4, 4));
        // (one that comes to nothing again and again is seen once)
        assert_eq!((n(Deed::Lunge, true), n(Deed::Lunge, false)), (2, 3));
    }

    /// 70 is at somebody in one fight and then goes for person 1 in the next, where 71 is from the start.
    #[test]
    fn nobody_waits_for_one_that_is_still_at_somebody_else() {
        let clash = |people: &[(u32, f32)], undead: &[(u32, f32)], blows| Clash {
            how: How::Close,
            b: -1,
            floor: 0,
            people: people.iter().map(|p| part(p.0, p.1)).collect(),
            undead: undead.iter().map(|p| part(p.0, p.1)).collect(),
            more: 0,
            blows,
        };
        let swing = |r, by, at, came| Blow { arm: Arm::Rifle, ..deed(r, Deed::Shot, by, at, came) };
        let mut first = vec![deed(0, Deed::Lunge, 70, 9, Came::Held)];
        first.extend((1..5).map(|r| deed(r, Deed::Bite, 70, 9, if r < 4 { Came::Torn } else { Came::Killed })));
        let second = vec![
            swing(0, 2, 72, Came::Staggered),
            deed(0, Deed::Lunge, 70, 1, Came::Held),
            deed(0, Deed::Lunge, 71, 2, Came::Nothing),
            swing(1, 2, 72, Came::Down),
            deed(1, Deed::Struggle, 1, 70, Came::Staggered),
            swing(2, 2, 71, Came::Down),
        ];
        let clashes = vec![
            clash(&[(9, 20.0)], &[(70, 21.0)], first),
            clash(&[(1, 0.0), (2, -3.0)], &[(70, 21.0), (71, -5.0), (72, -6.0)], second),
        ];
        let b = Bout::new(&clashes, &[0, 1], 300.0);
        let mut at: HashMap<Who, P> = HashMap::new();
        for c in &clashes {
            at.extend(c.people.iter().map(|p| ((false, p.id), (p.x, p.y))));
            at.extend(c.undead.iter().map(|p| ((true, p.id), (p.x, p.y))));
        }
        let (r, own, _) = b.lay(&clashes, &mut at, &OPEN, None);
        let when = |by: Who, of: Who| {
            let m = r.moments.iter().filter(|m| matches!(m.cue, Cue::Blow(..)) && m.by == by && m.of == of);
            m.map(|m| m.at).collect::<Vec<f32>>()
        };
        assert_eq!(own[1].1, 0.0, "the second fight begins at once");
        let killed = when((true, 70), (false, 9))[4];
        let shots: Vec<f32> = [72, 71].iter().flat_map(|z| when((false, 2), (true, *z))).collect();
        assert!(shots.len() == 3 && shots.iter().all(|t| *t < killed), "{shots:?}, killed at {killed}");
        // (the one that is late does nothing in it before it is done with the other, and what follows from it is later)
        let (grab, loose) = (when((true, 70), (false, 1))[0], when((false, 1), (true, 70))[0]);
        assert!(killed < grab && grab < loose, "{killed} {grab} {loose}");
        assert!(r.parts[&(true, 70)].goals.iter().all(|g| g.from <= killed || g.from >= killed + 0.5));
    }

    /// In a crowd there are more blows that come to nothing than are kept. Whoever is held is seen to struggle in vain all
    /// the same, in every round, from the record of the fight to the picture of it; and so is the first shot of another.
    #[test]
    fn in_a_crowd_too_one_sees_whoever_is_held_struggle_in_vain() {
        let crowd = 60;
        let around = |k: u32| {
            let a = TAU * k as f32 / crowd as f32;
            Part { id: 70 + k, x: 4.0 * a.cos(), y: 4.0 * a.sin() }
        };
        let mut c = Clash {
            how: How::Close,
            b: -1,
            floor: 0,
            people: vec![part(1, 0.0), part(2, 2.0)],
            undead: (0..crowd).map(around).collect(),
            more: 0,
            blows: vec![],
        };
        let missed = |r, z| Blow { round: r, ..shot(2, z, Came::Nothing) };
        c.note(deed(0, Deed::Lunge, 70, 1, Came::Held));
        for r in 0..4 {
            if r > 0 {
                c.note(deed(r, Deed::Struggle, 1, 70, Came::Nothing));
            }
            if r == 3 {
                (80..83).for_each(|z| _ = c.note(missed(3, z)));
            }
            (71..70 + crowd).for_each(|z| _ = c.note(deed(r, Deed::Lunge, z, 2, Came::Nothing)));
            if r > 0 {
                c.note(deed(r, Deed::Bite, 70, 1, Came::Torn));
            }
        }
        for r in 4..9 {
            c.note(deed(r, Deed::Struggle, 1, 70, Came::Nothing));
            c.note(deed(r, Deed::Bite, 70, 1, Came::Torn));
        }
        c.note(deed(9, Deed::Struggle, 1, 70, Came::Staggered));
        assert!(c.more > 50 && c.blows.len() > 160, "{} left out of {}", c.more, c.blows.len());
        for brief in [true, false] {
            let mut at: HashMap<Who, P> = c.people.iter().map(|p| ((false, p.id), (p.x, p.y))).collect();
            at.extend(c.undead.iter().map(|p| ((true, p.id), (p.x, p.y))));
            let mut r = Reel::default();
            r.lay(&c, 0.0, brief, &mut at, &OPEN);
            let of = |by: u32, what: Deed| {
                let own = r.moments.iter().filter(move |m| m.by == (false, by));
                own.filter(|m| matches!(m.cue, Cue::Blow(d, _) if d == what)).count()
            };
            assert_eq!((of(1, Deed::Struggle), of(2, Deed::Shot)), (9, 1), "brief: {brief}");
            // (each of them a heave of its own, and the hold lasts from one to the next)
            let heaves: Vec<f32> = r.parts[&(false, 1)].heaves.iter().map(|h| h.0).collect();
            assert!(heaves.len() == 9 && heaves.windows(2).all(|w| w[0] < w[1]), "{heaves:?}");
            has_hold(&r, heaves[0], heaves[8]);
        }
    }

    /// 70 is still at somebody else when person 2 fires at it for the first time, and misses. That is seen when it is
    /// there, once, and nobody waits for it who has nothing to do with it.
    #[test]
    fn the_first_shot_at_one_that_comes_later_is_seen_though_it_misses() {
        let clash = |people: &[(u32, f32)], undead: &[(u32, f32)], blows| Clash {
            how: How::Close,
            b: -1,
            floor: 0,
            people: people.iter().map(|p| part(p.0, p.1)).collect(),
            undead: undead.iter().map(|p| part(p.0, p.1)).collect(),
            more: 0,
            blows,
        };
        let mut first = vec![deed(0, Deed::Lunge, 70, 9, Came::Held)];
        first.extend((1..5).map(|r| deed(r, Deed::Bite, 70, 9, if r < 4 { Came::Torn } else { Came::Killed })));
        let second = vec![
            shot(2, 70, Came::Nothing),
            shot(3, 72, Came::Staggered),
            deed(0, Deed::Lunge, 70, 2, Came::Nothing),
            Blow { round: 1, ..shot(3, 72, Came::Down) },
        ];
        let clashes = vec![
            clash(&[(9, 20.0)], &[(70, 21.0)], first),
            clash(&[(2, 0.0), (3, -3.0)], &[(70, 21.0), (72, -6.0)], second),
        ];
        for brief in [true, false] {
            let mut b = Bout::new(&clashes, &[0, 1], 300.0);
            b.brief = brief;
            let mut at: HashMap<Who, P> = HashMap::new();
            for c in &clashes {
                at.extend(c.people.iter().map(|p| ((false, p.id), (p.x, p.y))));
                at.extend(c.undead.iter().map(|p| ((true, p.id), (p.x, p.y))));
            }
            let (r, _, _) = b.lay(&clashes, &mut at, &OPEN, None);
            let when = |by: Who, of: Who, what: fn(&Cue) -> bool| {
                let m = r.moments.iter().filter(|m| what(&m.cue) && m.by == by && m.of == of);
                m.map(|m| m.at).collect::<Vec<f32>>()
            };
            let blow = |c: &Cue| matches!(c, Cue::Blow(..));
            let missed = when((false, 2), (true, 70), blow);
            assert_eq!(missed.len(), 1, "brief: {brief}");
            let flash = when((false, 2), (true, 70), |c| matches!(c, Cue::Flash(_)));
            assert_eq!(flash, missed, "the flash of it");
            // (the undead hear it when it is seen)
            assert!(r.shots.iter().any(|s| (s.0, s.1, s.2) == (1, 2, missed[0])));
            let killed = *when((true, 70), (false, 9), blow).last().unwrap();
            let others = when((false, 3), (true, 72), blow);
            assert!(others.len() == 2 && others.iter().all(|t| *t < killed), "{others:?}, killed at {killed}");
            assert!(missed[0] > killed, "fires at {missed:?} at one that is at it until {killed}");
        }
    }

    /// So many of the undead come from 9 m off, a step apart, for person 1 at the middle, and lunge in vain in two
    /// rounds. Worked out, and where each of them is at every 20th of a second up to its first lunge, as seen from person
    /// 1, who gives way.
    fn pursuit(undead: u32, gun: bool, ground: &Ground) -> (Reel, Vec<Vec<P>>) {
        let all =
            (0..undead).map(|k| Part { id: 70 + k, x: 9.0 + 0.6 * (k / 3) as f32, y: 0.6 * (k % 3) as f32 - 0.6 });
        let undead: Vec<Part> = all.collect();
        let lunges = |r| undead.iter().map(move |z| deed(r, Deed::Lunge, z.id, 1, Came::Nothing)).collect::<Vec<_>>();
        let mut blows = [lunges(0), lunges(1)].concat();
        if gun {
            blows.insert(0, shot(1, 70, Came::Nothing));
        }
        let c = Clash { how: How::Close, b: 3, floor: 0, people: vec![part(1, 0.0)], undead, more: 0, blows };
        let mut at: HashMap<Who, P> = HashMap::from([((false, 1), (0.0, 0.0))]);
        at.extend(c.undead.iter().map(|p| ((true, p.id), (p.x, p.y))));
        let mut r = Reel::default();
        r.lay(&c, 0.0, false, &mut at, ground);
        let paths = c.undead.iter().map(|z| {
            let first = |m: &&Moment| m.by == (true, z.id) && matches!(m.cue, Cue::Blow(Deed::Lunge, _));
            let end = r.moments.iter().filter(first).map(|m| m.at).fold(f32::MAX, f32::min);
            let walks = |who: Who, mut q: P| {
                let mut path = vec![q];
                let mut t = -EARLY - LEAD;
                while t < end {
                    if let Some(g) = r.parts[&who].goals.iter().rev().find(|g| g.from <= t) {
                        q = mix(q, g.at, if t >= g.to { 1.0 } else { (0.05 / (g.to - t + 0.05)).min(1.0) });
                    }
                    path.push(q);
                    t += 0.05;
                }
                path
            };
            let own = walks((false, 1), (0.0, 0.0));
            let path = walks((true, z.id), (z.x, z.y)).into_iter().zip(own).map(|(a, b)| (a.0 - b.0, a.1 - b.1));
            let path: Vec<P> = path.collect();
            path
        });
        let paths = paths.collect();
        (r, paths)
    }

    fn long_(path: &[P]) -> f32 {
        path.windows(2).map(|w| dist(w[0], w[1])).sum()
    }

    /// With nothing in the way each comes straight for them, whoever looks on from wherever, and they spread only where
    /// they get in each other's way.
    #[test]
    fn the_undead_close_in_straight_where_nothing_is_in_the_way() {
        for (n, gun) in [(1, false), (1, true), (6, false), (6, true)] {
            let mut seen: Vec<Vec<Vec<P>>> = vec![];
            for front in [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)] {
                let (r, paths) = pursuit(n, gun, &Ground { front, ..OPEN });
                for p in &paths {
                    let (from, to) = (p[0], p[p.len() - 1]);
                    assert!(dist(to, (0.0, 0.0)) < 1.1, "{n} {gun} {front:?}: it lunges from {to:?}");
                    // (no way around, never back, and no farther to the side than where it came from and its neighbours need)
                    assert!(long_(p) < dist(from, to) + 1.0, "{n} {gun} {front:?}: {} m from {from:?}", long_(p));
                    let back =
                        p.windows(2).map(|w| dist(w[1], (0.0, 0.0)) - dist(w[0], (0.0, 0.0))).fold(0.0, f32::max);
                    assert!(back < 0.05, "{n} {gun} {front:?}: {back} m back");
                    let side = p.iter().map(|q| q.1.abs()).fold(0.0, f32::max);
                    assert!(side < if n == 1 { 0.7 } else { 1.9 }, "{n} {gun} {front:?}: {side} m aside");
                    // (20 pictures to the s: at no time is it in a rush but for the lunge itself, and it stops for no longer
                    // than half a second once it has set out)
                    let fast = p.windows(2).map(|w| 20.0 * dist(w[0], w[1])).fold(0.0, f32::max);
                    assert!(fast < 10.0, "{n} {gun} {front:?}: {fast} m/s");
                    let on = p.iter().position(|q| dist(*q, from) > 0.01).unwrap();
                    let (mut still, mut most) = (0, 0);
                    for w in p[on..].windows(2) {
                        still = if dist(w[0], w[1]) < 1e-3 { still + 1 } else { 0 };
                        most = most.max(still);
                    }
                    assert!(most <= 12, "{n} {gun} {front:?}: stands still for {} s", most as f32 / 20.0);
                }
                // (and not all at once)
                let when =
                    |z: u32| r.moments.iter().find(|m| m.by == (true, z) && matches!(m.cue, Cue::Blow(..))).unwrap().at;
                let mut all: Vec<f32> = (70..70 + n).map(when).collect();
                all.sort_by(f32::total_cmp);
                assert!(all.windows(2).all(|w| w[1] - w[0] >= AFTER - 1e-3), "{all:?}");
                assert!(n == 1 || all[all.len() - 1] - all[0] > 0.8, "{all:?}");
                seen.push(paths);
            }
            // (from where one looks makes no more of a difference than which of two places side by side it is)
            for other in &seen[1..] {
                for (a, b) in seen[0].iter().zip(other) {
                    let apart = a.iter().zip(b).map(|(a, b)| dist(*a, *b)).fold(0.0, f32::max);
                    assert!(apart < if n == 1 { 0.1 } else { 2.0 * ABREAST + 0.7 }, "{n} {gun}: {apart} m");
                }
            }
        }
    }

    /// When person 1 steps back with the gun up, and where each of the undead lunges.
    fn backs(r: &Reel) -> (Vec<f32>, Vec<f32>) {
        let own = r.parts[&(false, 1)].acts.iter().filter(|a| matches!(a.what, Doing::Back(_))).map(|a| a.from);
        let all = r.moments.iter().filter(|m| matches!(m.cue, Cue::Blow(Deed::Lunge, _))).map(|m| m.at);
        (own.collect(), all.collect())
    }

    /// Whoever keeps one off with a gun steps back once the last of the round has lunged, and so also if it was the only one;
    /// but not to where another stands.
    #[test]
    fn whoever_keeps_them_off_with_a_gun_steps_back_after_the_last_lunge() {
        for n in [1, 2, 3] {
            let (r, _) = pursuit(n, true, &OPEN);
            let (backs, lunges) = backs(&r);
            assert_eq!(lunges.len(), 2 * n as usize);
            assert_eq!(backs.len(), 2, "{n}: once in each of two rounds, {backs:?} {lunges:?}");
            let last = lunges[n as usize - 1];
            assert!(backs[0] > last && backs[0] < last + 0.5, "{n}: {backs:?} {lunges:?}");
            assert!(n == 1 || lunges[n as usize - 2] < last - 0.1);
            assert!(lunges[n as usize] > backs[0] + 0.3, "{n}: the next round comes after it");
        }
        // (another of them right behind, or a wall)
        let blows = vec![shot(1, 70, Came::Nothing), deed(0, Deed::Lunge, 70, 1, Came::Nothing)];
        for (behind, wall, steps) in [(-1.2, false, 0), (-9.0, true, 0), (-9.0, false, 1)] {
            let undead = vec![part(70, 3.0), part(71, behind)];
            let c = Clash {
                how: How::Close,
                b: 3,
                floor: 0,
                people: vec![part(1, 0.0)],
                undead,
                more: 0,
                blows: blows.clone(),
            };
            let mut at =
                HashMap::from([((false, 1), (0.0, 0.0)), ((true, 70), (3.0, 0.0)), ((true, 71), (behind, 0.0))]);
            let mut r = Reel::default();
            let free = |_: P, q: P| !wall || q.0 > -0.5;
            r.lay(&c, 0.0, false, &mut at, &Ground { free: &free, ..OPEN });
            assert_eq!(backs(&r).0.len(), steps, "{behind} {wall}");
        }
    }

    /// Kept off, each of them goes back by the way it came and comes on again, round after round: at no moment does it rush
    /// to some other side of them or stand about, and no two are in one another for long.
    #[test]
    fn after_a_miss_each_comes_on_again_from_where_it_was() {
        for (n, gun) in [(1, false), (1, true), (3, true), (6, false), (6, true), (9, true)] {
            let undead: Vec<Part> = (0..n)
                .map(|k| {
                    let a = 0.35 * (k as f32 - (n - 1) as f32 / 2.0);
                    Part { id: 70 + k, x: 4.0 * a.cos(), y: 4.0 * a.sin() }
                })
                .collect();
            let mut blows: Vec<Blow> = vec![];
            for round in 0..4 {
                blows.extend(gun.then(|| Blow { round, ..shot(1, 70, Came::Nothing) }));
                blows.extend(undead.iter().map(|z| deed(round, Deed::Lunge, z.id, 1, Came::Nothing)));
            }
            // (with their back to a wall)
            let free = |_: P, q: P| q.0 > -0.3;
            let c = Clash { how: How::Close, b: 3, floor: 0, people: vec![part(1, 0.0)], undead, more: 0, blows };
            let mut at: HashMap<Who, P> = HashMap::from([((false, 1), (0.0, 0.0))]);
            at.extend(c.undead.iter().map(|p| ((true, p.id), (p.x, p.y))));
            let mut now: Vec<P> = c.undead.iter().map(|p| (p.x, p.y)).collect();
            let mut r = Reel::default();
            r.lay(&c, 0.0, false, &mut at, &Ground { free: &free, ..OPEN });
            let (_, lunges) = backs(&r);
            assert_eq!(lunges.len(), 4 * n as usize);
            let (from, to) = (lunges[0], lunges[lunges.len() - 1]);
            let (dt, mut t) = (1.0 / 30.0, -EARLY - LEAD);
            let (mut still, mut first) = (vec![0.0f32; n as usize], vec![0.0f32; n as usize]);
            let mut close = 0;
            let mut own = (0.0, 0.0);
            let step = |who: Who, p: P, t: f32| {
                let goal = r.parts[&who].goals.iter().rev().find(|g| g.from <= t);
                goal.map_or(p, |g| mix(p, g.at, if t >= g.to { 1.0 } else { dt / (g.to - t + dt) }))
            };
            while t < to {
                own = step((false, 1), own, t);
                for k in 0..n as usize {
                    let was = now[k];
                    now[k] = step((true, 70 + k as u32), was, t);
                    if t < from {
                        first[k] = now[k].1.atan2(now[k].0);
                        continue;
                    }
                    let fast = dist(was, now[k]) / dt;
                    assert!(fast < 1.3 * RUSHES, "{n} {gun}: {k} goes {fast} m/s at {t}");
                    let side = |p: P| (p.1 - own.1).atan2(p.0 - own.0);
                    let swept = turn(first[k], side(now[k])).abs();
                    assert!(swept < 1.3, "{n} {gun}: {k} is {swept} rad from where it came at {t}");
                    still[k] = if fast < 0.02 { still[k] + dt } else { 0.0 };
                    assert!(still[k] < 1.3, "{n} {gun}: {k} stands still at {t}");
                    close += now[..k].iter().filter(|o| dist(**o, now[k]) < 0.3).count();
                }
                t += dt;
            }
            let share = close as f32 * dt / (to - from) / n as f32;
            assert!(share < 0.1, "{n} {gun}: in one another for {share} of the time");
        }
    }

    /// Person 1 has to wait for 70, which is still at somebody else, before the fight can go on. The three that are there
    /// already go for them one after the other meanwhile, and do not stand before them all that time.
    #[test]
    fn whoever_waits_for_a_late_one_is_not_left_in_peace() {
        let clash = |people: &[(u32, f32)], undead: &[(u32, f32)], blows| Clash {
            how: How::Close,
            b: -1,
            floor: 0,
            people: people.iter().map(|p| part(p.0, p.1)).collect(),
            undead: undead.iter().map(|p| part(p.0, p.1)).collect(),
            more: 0,
            blows,
        };
        let mut first = vec![deed(0, Deed::Lunge, 70, 9, Came::Held)];
        first.extend((1..5).map(|r| deed(r, Deed::Bite, 70, 9, if r < 4 { Came::Torn } else { Came::Killed })));
        let lunge = |z| deed(0, Deed::Lunge, z, 1, Came::Nothing);
        let second = vec![shot(1, 70, Came::Nothing), lunge(71), lunge(72), lunge(73)];
        let clashes = vec![
            clash(&[(9, 20.0)], &[(70, 21.0)], first),
            clash(&[(1, 0.0)], &[(70, 21.0), (71, -2.0), (72, -3.0), (73, 3.0)], second),
        ];
        let b = Bout::new(&clashes, &[0, 1], 300.0);
        let mut at: HashMap<Who, P> = HashMap::new();
        for c in &clashes {
            at.extend(c.people.iter().map(|p| ((false, p.id), (p.x, p.y))));
            at.extend(c.undead.iter().map(|p| ((true, p.id), (p.x, p.y))));
        }
        let (r, _, _) = b.lay(&clashes, &mut at, &OPEN, None);
        let when = |by: Who| r.moments.iter().find(|m| m.by == by && matches!(m.cue, Cue::Blow(..))).unwrap().at;
        let (shot, mut all) = (when((false, 1)), [71, 72, 73].map(|z| when((true, z))));
        all.sort_by(f32::total_cmp);
        assert!(all[2] < shot, "{all:?}, {shot}");
        let gaps = [all[1] - all[0], all[2] - all[1], shot - all[2]];
        assert!(gaps.iter().all(|g| *g > 0.2 * (shot - all[0])), "{gaps:?}");
    }

    /// A wall with one gap in it is between them: all go by the gap, the short way, and on from there as straight as before.
    #[test]
    fn the_undead_take_the_short_way_around_what_is_between() {
        let gap = (4.0, 3.0);
        let crosses = |a: P, b: P| {
            let t = (gap.0 - a.0) / (b.0 - a.0);
            (a.0 - gap.0) * (b.0 - gap.0) < 0.0 && ((a.1 + (b.1 - a.1) * t) - gap.1).abs() > 0.6
        };
        let way = |a: P, b: P| if crosses(a, b) { vec![a, gap, b] } else { vec![a, b] };
        let (free, way) = (|a: P, b: P| !crosses(a, b), way);
        for gun in [false, true] {
            for front in [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)] {
                let (_, paths) = pursuit(6, gun, &Ground { free: &free, way: &way, front, ..OPEN });
                for p in &paths {
                    let (from, to) = (p[0], p[p.len() - 1]);
                    assert!(dist(to, (0.0, 0.0)) < 1.1, "{gun} {front:?}: it lunges from {to:?}");
                    assert!(p.windows(2).all(|w| !crosses(w[0], w[1])), "{gun} {front:?}: through the wall");
                    let least = dist(from, gap) + dist(gap, to);
                    assert!(long_(p) < least + 1.3, "{gun} {front:?}: {} m, {least} would do", long_(p));
                }
            }
        }
    }

    /// Where there are more than find room around somebody the others stand behind them, and not in each other.
    #[test]
    fn a_crowd_fills_up_around_somebody_and_nobody_stands_in_another() {
        for (n, gun) in [(12, true), (24, false)] {
            let (r, _) = pursuit(n, gun, &OPEN);
            // (where each has got to before the first of them lunges)
            let first = r.moments.iter().filter(|m| matches!(m.cue, Cue::Blow(Deed::Lunge, _))).map(|m| m.at);
            let t = first.fold(f32::MAX, f32::min);
            let at = |z: u32| r.parts[&(true, z)].goals.iter().take_while(|g| g.from < t - RUSH).last().unwrap().at;
            let at: Vec<P> = (70..70 + n).map(at).collect();
            for (k, a) in at.iter().enumerate() {
                assert!(dist(*a, (0.0, 0.0)) < if gun { 6.1 } else { 3.3 }, "{k} of {n} at {a:?}");
                let near = at[..k].iter().map(|b| dist(*a, *b)).fold(f32::MAX, f32::min);
                assert!(near > 0.4, "{k} of {n}: {near} m from another");
            }
        }
    }

    /// One that has only just come in at the other end of the house is late, and does not race there; whoever is there
    /// already begins without it.
    #[test]
    fn whoever_has_far_to_go_in_a_house_is_late_and_does_not_race() {
        let blows = [0, 1, 2, 3].map(|r| [71, 70].map(|z| deed(r, Deed::Lunge, z, 1, Came::Nothing))).concat();
        let undead = vec![part(70, 24.0), part(71, 2.0)];
        let c = Clash { how: How::Close, b: 3, floor: 0, people: vec![part(1, 0.0)], undead, more: 0, blows };
        let mut at = HashMap::from([((false, 1), (0.0, 0.0)), ((true, 70), (24.0, 0.0)), ((true, 71), (2.0, 0.0))]);
        let mut r = Reel { since: Some(0.0), ..Reel::default() };
        r.lay(&c, 0.0, false, &mut at, &OPEN);
        let g = r.parts[&(true, 70)].goals[0];
        assert!(g.from >= 0.0 && (24.0 - dist(g.at, (0.0, 0.0))) / (g.to - g.from) < HASTE + 0.1, "{g:?}");
        let when = |z: u32| {
            let own = r.moments.iter().filter(move |m| m.by == (true, z) && matches!(m.cue, Cue::Blow(..)));
            own.map(|m| m.at).collect::<Vec<f32>>()
        };
        assert!(when(71)[0] < g.to && when(71).len() == 4, "{:?} {g:?}", when(71));
        assert!(!when(70).is_empty() && when(70).iter().all(|t| *t >= g.to), "{:?} {g:?}", when(70));
    }

    /// One that is close to somebody with a gun already is fired at where it is.
    #[test]
    fn nobody_makes_room_for_a_shot() {
        for (far, most) in [(0.8, 0.0), (1.8, 0.0), (6.0, 6.0)] {
            let blows = vec![Blow { at: 70, ..shot(1, 70, Came::Down) }];
            let c = Clash {
                how: How::Close,
                b: -1,
                floor: 0,
                people: vec![part(1, 0.0)],
                undead: vec![part(70, far)],
                more: 0,
                blows,
            };
            let mut at: HashMap<Who, P> = HashMap::from([((false, 1), (0.0, 0.0)), ((true, 70), (far, 0.0))]);
            let mut r = Reel::default();
            r.lay(&c, 0.0, false, &mut at, &OPEN);
            let goals = &r.parts[&(true, 70)].goals;
            assert!(goals.iter().all(|g| dist(g.at, (far, 0.0)) <= most + 1e-3), "{far}: {goals:?}");
            assert!(goals.iter().all(|g| dist(g.at, (0.0, 0.0)) <= far + 1e-3), "{far}: {goals:?}");
        }
    }

    #[test]
    fn many_who_have_hold_of_somebody_do_not_stand_in_each_other() {
        let mut blows: Vec<Blow> = (70..76).map(|z| deed(0, Deed::Lunge, z, 1, Came::Held)).collect();
        blows.push(deed(1, Deed::Struggle, 1, 70, Came::Nothing));
        let (_, at) = grapple(6, false, blows);
        for z in 70..76 {
            let far = dist(at[&(true, z)], at[&(false, 1)]);
            assert!((0.4..0.8).contains(&far), "{z} is {far} m from whom it has");
            for o in 70..z {
                let far = dist(at[&(true, z)], at[&(true, o)]);
                assert!(far > 0.4, "{z} and {o}: {far} m");
            }
        }
    }

    #[test]
    fn each_goes_down_over_somebody_in_its_own_time() {
        let mut blows: Vec<Blow> = (70..74).map(|z| deed(0, Deed::Lunge, z, 1, Came::Held)).collect();
        blows.extend([deed(1, Deed::Bite, 70, 1, Came::Felled), deed(2, Deed::Feed, 70, 1, Came::Killed)]);
        let (r, _) = grapple(4, false, blows);
        let mut from: Vec<f32> = (70..74).map(|z| r.when((true, z), Doing::Feed).expect("feeds").0).collect();
        let first = from[0];
        from.sort_by(f32::total_cmp);
        assert_eq!(from[0], first, "the one that did it is the first");
        assert!(from[3] - from[0] > 0.6 && from.windows(2).all(|w| w[1] - w[0] > 0.02), "{from:?}");
        // (and all of them before it is over)
        assert!(from[3] < r.parts[&(false, 1)].down.unwrap() + TOPPLES.2, "{from:?}");
    }

    #[test]
    fn whoever_is_got_free_on_the_ground_gets_up_after_it_is_off_them() {
        let mut blows = vec![deed(0, Deed::Lunge, 70, 1, Came::Held), deed(1, Deed::Bite, 70, 1, Came::Felled)];
        blows.push(deed(2, Deed::Feed, 70, 1, Came::Torn));
        blows.push(Blow { arm: Arm::Knife, ..deed(3, Deed::Swing, 2, 70, Came::Staggered) });
        let (r, at) = grapple(1, true, blows);
        let hit = r.when((true, 70), Doing::Jolt).unwrap().0;
        let rises = r.when((false, 1), Doing::Rise).expect("gets up");
        assert!(rises.0 > hit && rises.1 - rises.0 > 2.0);
        assert!(r.parts[&(true, 70)].acts.iter().all(|a| a.what != Doing::Feed || a.to <= hit));
        assert_ne!(r.parts[&(true, 70)].rest, Some(Doing::Feed));
        assert!(dist(at[&(true, 70)], at[&(false, 1)]) > 1.0);
        assert!(r.parts[&(false, 1)].down.is_none());
    }

    /// Nobody feeds on person 1 once the last grip is broken at `free`, nor does 1 begin to get up before that.
    fn rises_alone(r: &Reel, undead: std::ops::Range<u32>, free: f32) {
        let rises = r.when((false, 1), Doing::Rise).expect("gets up");
        assert!(rises.0 > free && rises.1 - rises.0 > 2.0, "free at {free}, up at {rises:?}");
        for z in undead {
            let z = &r.parts[&(true, z)];
            let fed = z.acts.iter().filter(|a| a.what == Doing::Feed).map(|a| a.to).fold(f32::MIN, f32::max);
            assert!(fed <= free + 1e-3, "still feeds at {fed}, free at {free}");
            assert_ne!(z.rest, Some(Doing::Feed));
        }
        assert!(r.parts[&(false, 1)].down.is_none());
    }

    /// The help can come in the very next round, before anything is fed on (`encounter::help`).
    #[test]
    fn a_blow_right_after_the_fall_ends_the_feeding_for_good() {
        let axe = |came| Blow { arm: Arm::Axe, ..deed(2, Deed::Swing, 2, 70, came) };
        let felled = [deed(0, Deed::Lunge, 70, 1, Came::Held), deed(1, Deed::Bite, 70, 1, Came::Felled)];
        for came in [Came::Staggered, Came::Crippled, Came::Down] {
            let (r, at) = grapple(1, true, [&felled[..], &[axe(came)]].concat());
            let z = &r.parts[&(true, 70)];
            let what = |a: &&Act| matches!(a.what, Doing::Jolt | Doing::Trip | Doing::Drop);
            let hit = z.acts.iter().find(what).expect("is hit").from;
            // (it has begun to by then)
            assert!(z.acts.iter().any(|a| a.what == Doing::Feed && a.from < hit), "{came:?}");
            rises_alone(&r, 70..71, hit);
            if came == Came::Staggered {
                assert!(dist(at[&(true, 70)], at[&(false, 1)]) > 1.0);
            }
        }
        // (and one that nothing came of leaves it at it)
        let (r, _) = grapple(1, true, [&felled[..], &[axe(Came::Hit)]].concat());
        assert_eq!(r.parts[&(true, 70)].rest, Some(Doing::Feed));
    }

    /// Two have hold of them, and are knocked off one after the other; a third never had.
    #[test]
    fn nobody_gets_up_while_another_still_has_them() {
        let knife = |round, z| Blow { arm: Arm::Knife, ..deed(round, Deed::Swing, 2, z, Came::Staggered) };
        let blows = vec![
            deed(0, Deed::Lunge, 70, 1, Came::Held),
            deed(0, Deed::Lunge, 71, 1, Came::Held),
            deed(0, Deed::Lunge, 72, 1, Came::Nothing),
            deed(1, Deed::Bite, 70, 1, Came::Felled),
            knife(2, 70),
            knife(3, 71),
        ];
        let (r, _) = grapple(3, true, blows);
        let hit = |z| r.when((true, z), Doing::Jolt).expect("is hit").0;
        let fed = |z| r.when((true, z), Doing::Feed).expect("feeds").1;
        assert!(hit(71) > hit(70) + 1.0);
        assert!(fed(70) <= hit(70) && fed(71) > hit(70), "{} {}", fed(70), fed(71));
        rises_alone(&r, 70..73, hit(71));
        // (nor while one has them that does not kneel, as it goes for somebody else later)
        let blows = vec![
            deed(0, Deed::Lunge, 70, 1, Came::Held),
            deed(0, Deed::Lunge, 71, 1, Came::Held),
            deed(1, Deed::Bite, 70, 1, Came::Felled),
            knife(2, 70),
            Blow { came: Came::Crippled, ..knife(3, 71) },
            deed(4, Deed::Lunge, 71, 2, Came::Nothing),
        ];
        let (r, _) = grapple(2, true, blows);
        rises_alone(&r, 70..72, r.when((true, 71), Doing::Trip).expect("is hit").0);
    }
}
