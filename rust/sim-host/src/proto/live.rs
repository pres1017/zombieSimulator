//! Who and what moves in view between two ticks, and what shines: buffers for the graphics card.
//!
//! A tick is five minutes, so where someone is at a moment between two ticks is made up here
//! ([`super::gait`]): along the road for those who go somewhere, a few steps to and fro for those who
//! stay. It is never told as a fact and never goes back to the engine.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::sync::Arc;

use sim_core::history::record::{house, state};
use sim_core::tick::blows::{Arm, Clash, Part};
use sim_core::tick::Heard;

use super::chunk::{Fence, Key, Lamp, WIDTH};
use super::clash::{brisk, in_haste, Cue, Doing, Fights, Ground, ENDS};
use super::folk::Folk;
use super::gait::{
    beside, clear_of_walls, dist, mix, plan, straying, turn, veer, Beat, Crowd, Mover, Pace, Track, Trip, P,
};
use super::indoors::{How, Indoors, Seen, Within};
use super::inside::broken_way;
use super::land::{deep, on_segment, Land, Lot};
use super::mesh::{dice, pick};
use super::models;
use super::parking::Grounds;
use super::plan::Plan;
use super::scars::{Scars, BURNT};
use crate::map::{class, Class, Map};
use crate::marks::What;
use crate::scene::Kind;
use crate::snap::{crawls, shown, Snap, DARK};

/// Floats to a figure or a car: a transform (12), a color (4), four numbers.
pub const FLOATS: usize = 20;
/// Floats to a light: a flat transform (8) and a color (4).
pub const LIGHT: usize = 12;
/// From this close (pixels to the meter) people are people, and not dots.
pub const FIGURES_FROM: f32 = 2.2;
/// Up to here there are still dots with them, and marks of those who were lost with what is on the ground.
const DOTS_TO: f32 = 3.2;
const LOSSES_TO: f32 = 0.6;
/// Up to this close it is the county that is looked at: the undead wherever they are, and homes.
pub const COUNTY_TO: f32 = 0.10;
const WALK: f32 = 700.0;
/// Pixels to the meter from which cars at rest are drawn, and how many cars at once at most.
const PARKED_FROM: f32 = 0.5;
const MOST_CARS: usize = 2500;
/// From this many pixels to the meter lamps have a glow of their own about them.
const HALOS_FROM: f32 = 3.0;
/// Street lamps drawn at once at most: beyond that they are a glow, and fewer and brighter make the same.
const MOST_LAMPS: usize = 2000;
const MOST: usize = 6000;
/// From this scale on there is a light about whoever the player wants to make out.
const GLOWS_FROM: f32 = 0.5;
/// Ways worked out in a frame at most.
const WAYS: usize = 48;
/// From so many pixels a second on across the screen something leaves a trail: one faint picture so
/// many s behind, but so near (m, for a figure and for a car) that it is never taken for another one.
const TRAIL_FROM: f32 = 900.0;
const TRAIL: f32 = 0.016;
const TRAIL_LONG: [f32; 2] = [0.45, 2.2];
const TRAIL_FAINT: f32 = 0.72;
/// How much less a way counts on the screen that leads away from the camera (it looks down at 38 degrees).
const DEEP: f32 = 0.62;
/// Trails for so many in a frame at most.
const TRAILS: usize = 400;
/// This near to where they stand in the street somebody walks to a car, or from it, m.
const TO_CAR: f32 = 70.0;
/// One of the undead so near is upon somebody, and those of theirs who are nearer than this are about, m.
const UPON: f32 = 14.0;
const ABOUT: f32 = 60.0;
/// m along the squares by which cars are found.
const PATCH: f32 = 16.0;
/// Ways follow the roads from this close, pixels to the meter: a dot may go straight.
const ROADS_FROM: f32 = 0.35;

/// From this many pixels to the meter people are bodies and not pictures, in the look of Phase 5: where the camera
/// begins to have depth (`TownRig.DEEP_FROM`).
const BODIES_FROM: f32 = 4.5;
/// The figures of `godot/proto/art/people_pack.py`.
pub const MODELS: usize = 8;
/// Somebody on the way from one pose to another.
struct Turn {
    from: f32,
    to: f32,
    since: f32,
    seen: f32,
}

/// Rows of the figures' picture (`godot/proto/art/figures.py`).
mod pose {
    /// The poses that belong together: from which on, how many, and whether they go round.
    const GROUPS: [(f32, f32, bool); 24] = [
        (WALK, 6.0, true),
        (RUN, 6.0, true),
        (20.0, 6.0, true),
        (26.0, 6.0, true),
        (32.0, 6.0, true),
        (LURCH, 6.0, true),
        (REEL, 6.0, true),
        (CRAWL, 2.0, true),
        (SWING, 4.0, false),
        (STAB, 3.0, false),
        (FALL, 2.0, false),
        (JOLT, 2.0, false),
        (DROP, 2.0, false),
        (SHOVE, 2.0, false),
        (FEND, 2.0, false),
        (PRESS, 4.0, true),
        (SEIZE, 4.0, true),
        (FEED, 4.0, true),
        (GRIP, 4.0, true),
        (WRITHE, 4.0, true),
        (BUCKLE, 3.0, false),
        (ROCK, 4.0, false),
        (SPRAWL, 2.0, false),
        (SUPINE, 2.0, false),
    ];

    fn group(p: f32) -> Option<(f32, f32, bool)> {
        GROUPS.into_iter().find(|g| (g.0..g.0 + g.1).contains(&p))
    }

    /// Where the group that a pose belongs to begins, or the pose itself.
    pub fn gait(p: f32) -> f32 {
        let p = p.floor();
        group(p).map_or(p, |g| g.0)
    }

    /// A pose, and the one that comes after it in its group.
    pub fn next(p: f32) -> (f32, f32) {
        let now = p.floor();
        let after = match group(now) {
            Some((from, n, true)) => from + (now - from + 1.0) % n,
            Some((from, n, false)) => (now + 1.0).min(from + n - 1.0),
            None => now,
        };
        (now, after)
    }

    /// The nearest pose there is a picture of, for those who are no bodies, and whether it is to be turned round.
    pub fn plain(p: f32) -> (f32, bool) {
        let k = p - gait(p);
        match gait(p) {
            PRESS => (LURCH + [0.0, 1.0, 4.0, 1.0][k as usize], false),
            SEIZE => (GRAB + k % 2.0, false),
            FEED => (DROP, false),
            GRIP => (HELD + k % 2.0, false),
            WRITHE | SUPINE => (CORPSE[1], true),
            LIMP => (CORPSE[1], false),
            BUCKLE => (FALL + (k / 2.0).floor(), false),
            ROCK => (JOLT + (k / 2.0).floor(), false),
            SPRAWL => (DROP + k, false),
            _ => (p, false),
        }
    }

    /// Whether they lie on the ground in it, or in a bed.
    pub fn lies(p: f32) -> bool {
        (54.0..59.0).contains(&p) || p == LIE || p == LIMP || [WRITHE, SUPINE].contains(&gait(p))
    }

    /// On their back, and as it is when they fell over backwards: the same with the head where the back was.
    pub const BACK: [f32; 2] = [57.0, LIMP];

    /// How somebody dead lies there: people on their back; the undead whom somebody put down however they fell.
    pub fn corpse(undead: bool, who: u32) -> f32 {
        if undead {
            super::pick(&CORPSE, who, 43)
        } else {
            super::pick(&BACK, who, 43)
        }
    }

    pub const STAND: [f32; 4] = [0.0, 11.0, 12.0, 13.0];
    pub const WALK: f32 = 1.0;
    pub const SIT: f32 = 7.0;
    pub const CROUCH: f32 = 8.0;
    pub const LIE: f32 = 9.0;
    pub const WORK: f32 = 10.0;
    pub const RUN: f32 = 14.0;
    /// Four gaits of the undead, six steps each.
    pub const SHAMBLE: [f32; 4] = [20.0, 26.0, 32.0, REEL];
    /// How they stand about, two moments each.
    pub const SLACK: [f32; 4] = [38.0, 40.0, 42.0, 44.0];
    /// At a wall: beating, clawing, leaning on it; two moments each.
    pub const REACH: [f32; 4] = [46.0, 48.0, 50.0, 52.0];
    pub const CRAWL: f32 = 54.0;
    pub const CORPSE: [f32; 3] = [56.0, 57.0, 58.0];
    /// After somebody: falling forward, arms out.
    pub const LURCH: f32 = 59.0;
    pub const REEL: f32 = 65.0;
    pub const COWER: f32 = 73.0;
    /// In a fight: with a long gun, and with one in both hands, each with its kick; loading; something
    /// held up between them; a blow in four steps, a thrust in three; pulling one of them off.
    pub const RIFLE: f32 = 74.0;
    pub const PISTOL: f32 = 76.0;
    pub const LOAD: f32 = 78.0;
    pub const GUARD: f32 = 79.0;
    pub const SWING: f32 = 80.0;
    pub const STAB: f32 = 84.0;
    pub const PULL: f32 = 87.0;
    pub const HELD: f32 = 88.0;
    pub const FALL: f32 = 90.0;
    /// The undead: hands on somebody and then the teeth, thrown back, going down.
    pub const GRAB: f32 = 92.0;
    pub const JOLT: f32 = 94.0;
    pub const DROP: f32 = 96.0;
    /// Keeping one off with both hands, and with a long gun held across; a hand on a wound; the gun let down, a long
    /// one and one in both hands; snatched back from the teeth.
    pub const SHOVE: f32 = 98.0;
    pub const FEND: f32 = 100.0;
    pub const NURSE: f32 = 102.0;
    pub const LOW: f32 = 103.0;
    pub const LOW_PISTOL: f32 = 104.0;
    pub const WINCE: f32 = 105.0;
    /// How many there are pictures of; those that follow are only of bodies (art/figures.py `MORE`): upon somebody and
    /// going for them, the arms around them and the teeth in the neck, on its knees over them; held, on the back
    /// with it over them, the legs going; thrown back; over forwards; and how they lie then.
    pub const PICTURES: f32 = 106.0;
    pub const PRESS: f32 = 106.0;
    pub const SEIZE: f32 = 110.0;
    pub const FEED: f32 = 114.0;
    pub const GRIP: f32 = 118.0;
    pub const WRITHE: f32 = 122.0;
    pub const BUCKLE: f32 = 126.0;
    pub const ROCK: f32 = 129.0;
    pub const SPRAWL: f32 = 133.0;
    pub const LIMP: f32 = 135.0;
    pub const SUPINE: f32 = 136.0;
}

/// What is looked at: the ground in view, m, and from where.
#[derive(Debug, Clone, Copy)]
pub struct Eye {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub ppm: f32,
    /// Radians the camera is turned from north, counterclockwise.
    pub yaw: f32,
    /// Seconds of play, for all that moves; it stands while the run stands.
    pub time: f32,
    /// Seconds that a tick is on the screen.
    pub lasts: f32,
    /// 0 by day to 1 by night.
    pub night: f32,
    pub hour: f32,
}

fn patch(p: P) -> (i32, i32) {
    ((p.0 / PATCH).floor() as i32, (p.1 / PATCH).floor() as i32)
}

impl Eye {
    pub(super) fn sees(&self, x: f32, y: f32, slack: f32) -> bool {
        x >= self.x0 - slack && x <= self.x1 + slack && y >= self.y0 - slack && y <= self.y1 + slack
    }
}

#[derive(Clone, Copy)]
struct Hit {
    kind: Kind,
    id: u32,
    at: P,
    /// The building they are seen in, or -1, and how high.
    b: i32,
    high: f32,
    /// On the ground for good, as far as one has seen: a body that lies there, or whoever has just fallen.
    down: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Shown {
    pub people: usize,
    pub undead: usize,
    pub bodies: usize,
    pub cars: usize,
    pub lights: usize,
    pub left_out: usize,
}

/// A car's place: where, which way it points (radians from east), and whether it is on a road.
#[derive(Clone, Copy, PartialEq, Default)]
struct Berth {
    at: P,
    angle: f32,
    road: bool,
}

/// Where somebody stands, and which way the wall is if it is a building's.
type Stand = (P, Option<f32>);

pub struct Live {
    map: Arc<Map>,
    land: Arc<Land>,
    prev: Option<Arc<Snap>>,
    now: Option<Arc<Snap>>,
    /// Those in view: people, the undead, cars on their way.
    people: Crowd,
    undead: Crowd,
    drives: Crowd,
    beat: Beat,
    /// What was looked at in the last frame.
    was: Option<Eye>,
    /// s to a tick that all who move reckon with.
    lasts: f32,
    /// Trails drawn in this frame.
    trails: usize,
    /// m a second that the camera goes over the ground; nothing while it turns or comes nearer.
    pan: Option<P>,
    /// The chosen one as drawn in this frame: which picture, and how large.
    pub portrait: Option<(f32, f32)>,
    /// A snapshot has come that no frame has shown yet.
    fresh: bool,
    berths: [Vec<Berth>; 2],
    /// The same on the land of another look.
    elsewhere: Vec<Stood>,
    fights: Fights,
    /// To measure what they cost: fights are not played, and what came of them is there at once.
    pub unseen: bool,
    /// Up to when, and to which mark, the picture has been listened to.
    ears: (f32, usize),
    /// When the last shot lit up what is around it.
    lit: f32,
    /// Cars that came in the other way round than they usually stand.
    backed: HashSet<u32>,
    /// Whether nobody sits in each car.
    empty: Vec<bool>,
    /// Which cars stand in each square of [`PATCH`] m.
    stood: HashMap<(i32, i32), Vec<u32>>,
    /// What is paved about the buildings looked at so far.
    paving: RefCell<HashMap<u32, Rc<Grounds>>>,
    /// Where each stands about a place of the map, found once.
    stands: RefCell<HashMap<(u32, u32, u32, u32), Stand>>,
    hits: Vec<Hit>,
    /// The undead (true) and people who have gone in at a door since the last tick came.
    went_in: HashSet<(bool, u32)>,
    /// Who leaves a building in this tick together with others: which of them they are, and how many.
    files: HashMap<(bool, u32), (u8, u8)>,
    /// The building that is open, and who is in it.
    pub inside: Indoors,
    /// So many of the marks have been gone through for which walls gave.
    heard: usize,
    /// The lamps of the squares that are there.
    pub lamps: HashMap<Key, Vec<Lamp>>,
    /// The look of Phase 5 (docs/phase-5a.md): streets in sodium light, shops under cold tubes.
    pub era: bool,
    /// And the glow about each lamp that is lit: like [`Self::figures`], for `puff.gdshader`.
    pub halos: Vec<f32>,
    /// And their fences, which people climb over where their way leads across.
    pub fences: HashMap<Key, Vec<Fence>>,
    pub chosen: Option<(Kind, i64)>,
    /// The car that the chosen one goes in within the tick of this number, and who that is.
    ride: Option<(i64, i64, Option<u32>)>,
    pub dev: bool,
    pub figures: Vec<f32>,
    /// People and the undead as bodies (Phase 5), for each figure of [`Folk::model`]: like [`Self::figures`], but turned
    /// as they are, and where a turn about the vertical leaves room in the matrix: which pose, which next, how far
    /// on the way there, and whether the player wants to make them out (1 + which of the three).
    pub bodies: [Vec<f32>; MODELS],
    last_body: Option<(usize, usize)>,
    /// What each was doing and what they do now, since when: nobody snaps from one pose to another.
    turns: HashMap<(bool, u32), Turn>,
    /// The light about those the player wants to make out: like [`Self::figures`], and through every wall.
    pub glows: Vec<f32>,
    /// Which of them: the undead, the few special ones, the living.
    pub made_out: [bool; 3],
    pub cars: [Vec<f32>; 8],
    pub lights: Vec<f32>,
    /// The dark under cars and feet: only in the refined treatment.
    pub contacts: Vec<f32>,
    /// The shots of this moment, from where to where, and whether the round is seen on its way.
    pub rounds: Vec<(P, P, bool)>,
    pub shown: Shown,
    /// What has been left on the ground. (Only taken out while it is being worked on.)
    scars: Option<Box<Scars>>,
}

/// Where the picture of a run is between two ticks, for another that takes its place.
pub struct Between {
    prev: Option<Arc<Snap>>,
    now: Option<Arc<Snap>>,
    beat: Beat,
    lasts: f32,
    chosen: Option<(Kind, i64)>,
    stood: Vec<Stood>,
    fights: Fights,
    ways: Ways,
}

/// Everybody who is in view, wherever they are on their way.
#[derive(Clone, Default)]
struct Ways {
    people: Crowd,
    undead: Crowd,
    drives: Crowd,
    went_in: HashSet<(bool, u32)>,
    within: Option<Within>,
}

/// Where the cars stood on one of the lands, in the refined look or not, and when: which place is whose
/// comes from who was there first, and whoever comes back to that land finds them there.
struct Stood {
    refined: bool,
    ticks: Ticks,
    berths: [Vec<Berth>; 2],
    /// Everybody, and at what time: as long as it stands still nobody has moved.
    ways: Ways,
    time: f32,
}

type Ticks = (Option<i64>, Option<i64>);

impl Live {
    pub fn new(map: Arc<Map>, land: Arc<Land>) -> Live {
        let scars = Some(Box::new(Scars::new(map.clone(), land.clone())));
        Live {
            map,
            land,
            prev: None,
            now: None,
            people: Crowd::default(),
            undead: Crowd::default(),
            drives: Crowd::default(),
            beat: Beat::default(),
            was: None,
            lasts: 0.0,
            trails: 0,
            pan: None,
            portrait: None,
            fresh: false,
            berths: [vec![], vec![]],
            elsewhere: vec![],
            fights: Fights::default(),
            unseen: false,
            ears: (0.0, usize::MAX),
            lit: f32::MIN,
            backed: HashSet::new(),
            empty: vec![],
            stood: HashMap::new(),
            paving: RefCell::default(),
            stands: RefCell::default(),
            hits: vec![],
            went_in: HashSet::new(),
            files: HashMap::new(),
            inside: Indoors::default(),
            heard: 0,
            lamps: HashMap::new(),
            era: false,
            halos: vec![],
            fences: HashMap::new(),
            chosen: None,
            ride: None,
            dev: false,
            figures: vec![],
            bodies: Default::default(),
            last_body: None,
            turns: HashMap::new(),
            glows: vec![],
            made_out: [false; 3],
            cars: Default::default(),
            lights: vec![],
            contacts: vec![],
            shown: Shown::default(),
            rounds: vec![],
            scars,
        }
    }

    pub fn take(&mut self, s: Arc<Snap>) {
        let near = self.now.as_ref().is_some_and(|n| (0..=3).contains(&(s.tick - n.tick)));
        let next = self.now.as_ref().is_some_and(|n| s.tick == n.tick + 1);
        self.fights.news(&s, next && !self.unseen);
        let last = self.now.replace(s.clone());
        self.empty.clear();
        self.empty.resize(s.cars.x.len(), true);
        for c in s.people.at.iter().filter(|a| **a < -1) {
            if let Some(e) = self.empty.get_mut((-2 - c) as usize) {
                *e = false;
            }
        }
        self.berths.swap(0, 1);
        self.berths[1] = self.park(&s, last.as_deref());
        if !near {
            self.berths[0] = self.berths[1].clone();
        }
        // (at the fastest several ticks may come between two frames: where they all came from is
        // where they were when last looked at)
        self.prev = if near { last } else { None };
        if let Some(m) = &mut self.scars {
            m.take(&s.marks);
        }
        self.fresh = true;
        self.files.clear();
        if let Some(p) = &self.prev {
            for (undead, was, is) in [(false, &p.people, &s.people), (true, &p.undead, &s.undead)] {
                let mut of: HashMap<i32, Vec<u32>> = HashMap::new();
                for (k, (a, b)) in was.at.iter().zip(&is.at).enumerate() {
                    if *a >= 0 && *b == -1 && is.s[k] & state::DEAD == 0 {
                        of.entry(*a).or_default().push(k as u32);
                    }
                }
                for all in of.into_values().filter(|v| v.len() > 1) {
                    let many = all.len().min(200) as u8;
                    self.files.extend(all.iter().enumerate().map(|(n, k)| ((undead, *k), (n.min(200) as u8, many))));
                }
            }
        }
    }

    /// How far it is, for [`Live::go_on`].
    pub fn between(&mut self) -> Between {
        let (prev, now, ticks) = (self.prev.clone(), self.now.clone(), self.ticks());
        let mut stood = std::mem::take(&mut self.elsewhere);
        stood.retain(|s| s.ticks == ticks && s.refined != self.land.refined);
        let ways = Ways {
            people: std::mem::take(&mut self.people),
            undead: std::mem::take(&mut self.undead),
            drives: std::mem::take(&mut self.drives),
            went_in: std::mem::take(&mut self.went_in),
            within: self.inside.within(),
        };
        stood.push(Stood {
            refined: self.land.refined,
            ticks,
            berths: self.berths.clone(),
            ways: ways.clone(),
            time: self.beat.time,
        });
        let fights = std::mem::take(&mut self.fights);
        Between { prev, now, beat: self.beat, lasts: self.lasts, chosen: self.chosen, stood, fights, ways }
    }

    /// Goes on from where another was, with the same clock: whoever is on the way is as far along it, and
    /// what this tick leaves behind is seen when it would have been.
    pub fn go_on(&mut self, from: Between) {
        from.prev.into_iter().chain(from.now).for_each(|s| self.take(s));
        (self.beat, self.lasts, self.chosen) = (from.beat, from.lasts, from.chosen);
        let ticks = self.ticks();
        self.elsewhere = from.stood;
        self.fights = from.fights;
        self.fights.handed = true;
        let mut ways = from.ways;
        let same = |s: &&Stood| s.refined == self.land.refined && s.ticks == ticks && s.time == from.beat.time;
        let stood_still = self.elsewhere.iter().find(same).map(|s| s.ways.clone());
        let exactly = stood_still.is_some();
        if let Some(w) = stood_still {
            ways = w;
        } else {
            for c in [&mut ways.people, &mut ways.undead] {
                c.retain(|m| m.on_other_land(&self.land, from.beat.time));
            }
        }
        self.inside.was = ways.within.take().map(|w| (w, exactly));
        (self.people, self.undead, self.drives, self.went_in) = (ways.people, ways.undead, ways.drives, ways.went_in);
        if let Some(s) = self.elsewhere.iter().find(|s| s.refined == self.land.refined && s.ticks == ticks) {
            self.berths = s.berths.clone();
            self.stood.clear();
            for (k, b) in self.berths[1].iter().enumerate() {
                self.stood.entry(patch(b.at)).or_default().push(k as u32);
            }
        }
        self.fresh = false;
        self.inside.resumes = true;
    }

    fn ticks(&self) -> Ticks {
        let of = |s: &Option<Arc<Snap>>| s.as_ref().map(|s| s.tick);
        (of(&self.prev), of(&self.now))
    }

    /// Lets go of everybody: what is taken next has nothing to do with what was.
    pub fn forget(&mut self) {
        (self.now, self.prev) = (None, None);
        for c in [&mut self.people, &mut self.undead, &mut self.drives] {
            c.clear();
        }
        self.hits.clear();
        self.fights.forget();
        self.chosen = None;
        self.inside.open(&self.map, &self.land, None);
    }

    /// From when to when somebody drawn out of doors is on their way.
    pub fn trip(&self, kind: Kind, id: u32) -> Option<(f32, f32)> {
        let crowd = if kind == Kind::Undead { &self.undead } else { &self.people };
        crowd.get(id)?.trip.as_ref().filter(|t| !t.stroll).map(|t| (t.t0, t.t1))
    }

    /// Where most of the undead are together out of doors: the middle of them, and how many within 20 m of it.
    pub fn crowd(&self) -> Option<(P, usize)> {
        let u = &self.now()?.undead;
        let up = (0..u.x.len()).filter(|&k| u.s[k] & (state::DEAD | state::GONE) == 0 && u.at[k] == -1);
        let up: Vec<P> = up.map(|k| (u.x[k], u.y[k])).collect();
        let mut squares: BTreeMap<(i32, i32), (P, f32)> = BTreeMap::new();
        for p in &up {
            let (all, n) = squares.entry(((p.0 / 30.0).floor() as i32, (p.1 / 30.0).floor() as i32)).or_default();
            (*all, *n) = ((all.0 + p.0, all.1 + p.1), *n + 1.0);
        }
        let (all, n) = squares.values().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let at = (all.0 / n, all.1 / n);
        Some((at, up.iter().filter(|p| dist(**p, at) < 20.0).count()))
    }

    /// The fights of this tick as they are shown.
    pub fn fights(&self) -> &Fights {
        &self.fights
    }

    pub fn beat(&self) -> Beat {
        self.beat
    }

    /// Everybody who is drawn, whether one of the undead and the number, and where.
    pub fn seen_at(&self) -> HashMap<(bool, u32), P> {
        let all = self.hits.iter().filter(|h| h.kind != Kind::Car);
        all.map(|h| ((h.kind == Kind::Undead, h.id), h.at)).collect()
    }

    /// How many marks may be seen by now.
    pub fn shown_marks(&self) -> usize {
        self.now.as_ref().map_or(0, |n| self.known(n))
    }

    pub fn scars(&self) -> &Scars {
        self.scars.as_ref().expect("nobody works on it")
    }

    pub fn scars_mut(&mut self) -> &mut Scars {
        self.scars.as_mut().expect("nobody works on it")
    }

    /// Where somebody lies who died out of doors at a place.
    pub fn lying(&self, x: f32, y: f32, who: u32) -> P {
        self.stand(x, y, who, 11, 6.0).0
    }

    /// Where the way in that was broken is, before the wall, from the building's middle.
    pub fn broken_at(&self, b: u32) -> Option<P> {
        let p = Plan::new(&self.map, &self.land, b);
        let w = p.storeys[0].windows[broken_way(&p, self.inside.gave.get(&b).copied())?];
        let (u, v) = [(0.0, -0.9), (0.9, 0.0), (0.0, 0.9), (-0.9, 0.0)][usize::from(w.side.min(3))];
        Some((w.at.0 + u, w.at.1 + v))
    }

    /// Which walls gave, of the buildings broken into since the last picture.
    fn gave_way(&mut self, now: &Snap) {
        for m in now.marks.since(self.heard.min(now.marks.len())) {
            let Some(h) = usize::try_from(m.b).ok().and_then(|b| self.map.houses.get(b)) else { continue };
            // (a mark in the middle of the building says no more than that it was broken into)
            if m.what == What::Breached && dist((h.x, h.y), (m.x, m.y)) > 0.6 {
                self.inside.gave.insert(m.b as u32, (m.x, m.y));
            }
        }
        self.heard = now.marks.len();
    }

    /// How many of the marks may be seen: those of the tick that is being shown come when most of it has been.
    fn known(&self, now: &Snap) -> usize {
        let last = self.prev.as_ref().map(|p| &p.marks).filter(|m| m.same(&now.marks));
        let soon = self.beat.time < self.beat.came + ENDS * self.beat.lasts;
        last.filter(|_| soon).map_or(now.marks.len(), |m| m.len())
    }

    /// The building that somebody is in, comes to or has just come out of, if one sees them there: what
    /// the engine says, or the open one while they are still between its walls.
    pub fn about(&self, kind: Kind, id: i64) -> Option<u32> {
        let ((x, y), at) = self.place(kind, id)?;
        if at >= 0 {
            return u32::try_from(at).ok();
        }
        let near = |b: u32, by: f32| {
            let l = self.land.lots.get(b as usize)?;
            let (u, v) = l.inward(x, y);
            (u.abs() < l.w / 2.0 + by && v.abs() < l.d / 2.0 + by).then_some(b)
        };
        let f = if kind == Kind::Undead { &self.now.as_ref()?.undead } else { &self.now.as_ref()?.people };
        let goes = f.at.get(usize::try_from(id).ok()?).and_then(|b| u32::try_from(*b).ok()).and_then(|b| near(b, 12.0));
        goes.or_else(|| near(self.inside.building()?, 1.5))
    }

    /// How far somebody is between where the last tick but one and the last have them: 0 still there
    /// (or not to be told), 1 on the way, 2 come to where they are now.
    pub fn going(&self, kind: Kind, id: i64) -> i64 {
        let (Some(now), Ok(k)) = (&self.now, usize::try_from(id)) else { return 0 };
        let of = |s: &'_ Arc<Snap>| {
            let f = if kind == Kind::Undead { &s.undead } else { &s.people };
            Some((*f.at.get(k)?, *f.floor.get(k)?, *f.room.get(k)?, f.s[k] & (state::DEAD | state::GONE)))
        };
        let (Some(was), Some(is)) = (self.prev.as_ref().and_then(of), of(now)) else { return 2 };
        if is.3 != was.3 || self.fights.undecided((kind == Kind::Undead, k as u32)) {
            return 0;
        }
        let under_way = |m: &Mover| match m.trip.as_ref().filter(|t| !t.stroll) {
            Some(t) if self.beat.time <= t.t0 => Some(0),
            Some(_) => Some(1),
            None => None,
        };
        let here = self.inside.building().map_or(-1, |b| b as i32);
        if let Some(g) = self.inside.guests.iter().find(|g| g.kind == kind && g.m.id == k as u32) {
            // (whoever is still in there and has not set out)
            return under_way(&g.m).unwrap_or(if is.0 == here || was == is { 2 } else { 0 });
        }
        let crowd = if kind == Kind::Undead { &self.undead } else { &self.people };
        match crowd.get(k as u32) {
            // (one who is still outside has not come in, also if that was to be a tick ago)
            Some(m) => under_way(m).unwrap_or(if is.0 >= 0 { 1 } else { 2 }),
            None if was == is || is.0 >= 0 && self.went_in.contains(&(kind == Kind::Undead, k as u32)) => 2,
            None => 0,
        }
    }

    /// Where every car stands. One keeps its place for as long as it stays.
    fn park(&mut self, s: &Snap, last: Option<&Snap>) -> Vec<Berth> {
        let c = &s.cars;
        let stays = |k: usize| {
            last.is_some_and(|l| {
                let l = &l.cars;
                k < l.x.len() && (l.x[k], l.y[k], l.b[k], l.s[k]) == (c.x[k], c.y[k], c.b[k], c.s[k])
            })
        };
        let mut out = std::mem::take(&mut self.berths[1]);
        out.clear();
        out.extend_from_slice(&self.berths[0]);
        out.truncate(c.x.len());
        let had = out.len();
        out.resize(c.x.len(), Berth::default());
        let moved: Vec<usize> = (0..c.x.len()).filter(|&k| k >= had || !stays(k)).collect();
        for &k in moved.iter().filter(|&&k| k < had) {
            if let Some(v) = self.stood.get_mut(&patch(out[k].at)) {
                v.retain(|&j| j != k as u32);
            }
        }
        for k in moved {
            let id = k as u32;
            let model = self.model(s, k);
            let home = usize::try_from(c.b[k]).ok().filter(|b| c.s[k] == 0 && *b < self.map.houses.len());
            let at = (c.x[k], c.y[k]);
            let b = home.and_then(|b| self.parked(b as u32, id, model, s, &out)).unwrap_or_else(|| {
                let at = home.map_or(at, |b| self.land.lots[b].road);
                self.on_road(at, id, model, matches!(c.s[k], 4 | 5), s, &out)
            });
            out[k] = b;
            self.stood.entry(patch(b.at)).or_default().push(id);
        }
        out
    }

    /// Which of the models a car is.
    fn model(&self, s: &Snap, k: usize) -> usize {
        match (s.cars.kind[k], self.map.drivers.get(k).copied().unwrap_or(-1)) {
            (2, _) => 3,
            (_, 5) => 4,
            (1, _) => 2,
            _ if dice(k as u32, 17) < 0.45 => 1,
            _ => 0,
        }
    }

    /// Whether no other vehicle stands where one would.
    fn room(&self, b: &Berth, model: usize, id: u32, s: &Snap, all: &[Berth]) -> bool {
        let body = |b: &Berth, model: usize| {
            let (long, wide) = models::SIZE[model];
            Lot { x: b.at.0, y: b.at.1, w: long, d: wide, angle: b.angle, ..self.land.lots[0] }
        };
        let mine = body(b, model);
        let (i, j) = patch(b.at);
        (i - 1..=i + 1).flat_map(|i| (j - 1..=j + 1).map(move |j| (i, j))).all(|c| {
            self.stood.get(&c).into_iter().flatten().all(|&o| {
                let other = &all[o as usize];
                o == id
                    || dist(other.at, b.at) > (models::SIZE[model].0 + 14.4) * 0.6
                    || deep(&mine, &body(other, self.model(s, o as usize))).is_none()
            })
        })
    }

    /// In a lane of a road, along it, behind or before whoever stands there already.
    fn on_road(&self, at: P, id: u32, model: usize, left: bool, s: &Snap, all: &[Berth]) -> Berth {
        let Some((first, _, far)) = self.land.road(&self.map, at.0, at.1, 40.0) else {
            return Berth { at, angle: dice(id, 9) * TAU, road: false };
        };
        let long = models::SIZE[model].0 + 1.6;
        let place = |k: u32, back: f32, lane: f32| {
            let (r, kind) = self.map.roads[k as usize];
            let l = (r[2] - r[0]).hypot(r[3] - r[1]).max(0.1);
            let (cs, sn) = ((r[2] - r[0]) / l, (r[3] - r[1]) / l);
            // (many share a node of the map: they stand one behind the other, as far as the road goes)
            let t = (at.0 - r[0]) * cs + (at.1 - r[1]) * sn + back;
            if back != 0.0 && (t < long / 2.0 || t > l - long / 2.0) {
                return None;
            }
            let t = t.clamp(0.0, l);
            let wide = WIDTH[usize::from(kind.min(4))] * 0.24 * lane;
            let skew = if left { 0.5 * (dice(id, 11) - 0.5) } else { 0.0 };
            // (on the right of the way it points)
            Some(Berth {
                at: (r[0] + cs * t + sn * wide, r[1] + sn * t - cs * wide),
                angle: sn.atan2(cs) + if lane < 0.0 { PI } else { 0.0 } + skew,
                road: true,
            })
        };
        let side = if dice(id, 10) < 0.5 { 1.0 } else { -1.0 };
        let start = if far < 12.0 { (dice(id, 13) - 0.5) * 34.0 } else { 0.0 };
        let mut roads = vec![first];
        roads.extend(self.land.roads_by(at.0, at.1, 60.0).into_iter().filter(|&k| k != first).take(12));
        for k in roads {
            for j in 0..14 {
                let back = start + (if j % 2 == 0 { j / 2 } else { -(j + 1) / 2 }) as f32 * long;
                for side in [side, -side] {
                    let lane = if left { side * (0.4 + 1.2 * dice(id, 12)) } else { side };
                    if let Some(b) = place(k, back, lane).filter(|b| self.room(b, model, id, s, all)) {
                        return b;
                    }
                }
            }
        }
        place(first, 0.0, side).unwrap_or(Berth { at, angle: 0.0, road: true })
    }

    /// At a building: the first of the places that are painted there which is free, if any is.
    fn parked(&mut self, b: u32, id: u32, model: usize, s: &Snap, all: &[Berth]) -> Option<Berth> {
        // (a long truck fits none of them)
        if models::SIZE[model].0 > 7.0 {
            return None;
        }
        let g = self.grounds(b);
        let lot = &self.land.lots[b as usize];
        let n = g.stalls.len();
        let first = if n > 3 { (dice(id, 14) * n.min(12) as f32) as usize } else { 0 };
        let nose = if dice(id, 15) < 0.8 { 0.0 } else { PI };
        (0..n)
            .map(|j| g.stalls[(first + j) % n].at)
            .find_map(|p| {
                let angle = lot.angle + PI / 2.0 + nose + 0.05 * (dice(id, 16) - 0.5);
                let at = lot.outward((p.0 + 0.2 * (dice(id, 19) - 0.5), p.1));
                Some(Berth { at, angle, road: false }).filter(|b| self.room(b, model, id, s, all))
            })
            .or_else(|| {
                let street = || self.along_street(b, id, model, s, all);
                let grass = || self.on_grass(b, id, model, s, all);
                self.land.refined.then(|| street().or_else(grass)).flatten()
            })
    }

    /// Where every place is taken: at the curb of the streets about, the nearest first, clear of
    /// crossings and of anybody's way in.
    fn along_street(&self, b: u32, id: u32, model: usize, s: &Snap, all: &[Berth]) -> Option<Berth> {
        let lot = &self.land.lots[b as usize];
        let homes = matches!(class(self.map.houses[b as usize].kind), Class::Home | Class::Farm);
        // (nobody parks on a road that is a field away)
        let near = lot.w.max(lot.d) / 2.0 + 35.0;
        if lot.far > near {
            return None;
        }
        let reach = near + if homes { 45.0 } else { 90.0 };
        let long = models::SIZE[model].0 + 1.3;
        let mut spots = vec![];
        for k in self.land.roads_by(lot.x, lot.y, reach) {
            let (r, kind) = self.map.roads[k as usize];
            let l = dist((r[0], r[1]), (r[2], r[3]));
            if !(1..=3).contains(&kind) || l < 24.0 {
                continue;
            }
            let (cs, sn) = ((r[2] - r[0]) / l, (r[3] - r[1]) / l);
            let half = WIDTH[usize::from(kind)] / 2.0;
            // (two wheels on the sidewalk, or off on the shoulder)
            let out = half + if self.land.town((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0) { 0.1 } else { 1.0 };
            let n = ((l - 20.0) / long) as i32;
            for j in 0..n {
                let t = 10.0 + (j as f32 + 0.5) * (l - 20.0) / n as f32;
                for side in [1.0, -1.0] {
                    // (on the right of the way it points)
                    let at = (r[0] + cs * t + sn * out * side, r[1] + sn * t - cs * out * side);
                    let far = dist(at, (lot.x, lot.y));
                    if far < reach {
                        spots.push((far, k, at, sn.atan2(cs) + if side < 0.0 { PI } else { 0.0 }));
                    }
                }
            }
        }
        spots.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)));
        let (length, wide) = models::SIZE[model];
        let free = |k: u32, at: P, angle: f32| {
            let body = Lot { x: at.0, y: at.1, w: length + 0.6, d: wide + 0.4, angle, ..*lot };
            let (s, c) = angle.sin_cos();
            let along = [-0.45, 0.0, 0.45].map(|t| (at.0 + c * length * t, at.1 + s * length * t));
            let others = self.land.roads_by(at.0, at.1, 14.0);
            others.into_iter().filter(|&j| j != k).all(|j| {
                // (the next length of the same street does not count, a street that crosses it does)
                let (r, kind) = self.map.roads[j as usize];
                let (dx, dy) = (r[2] - r[0], r[3] - r[1]);
                let straight = (dx * c + dy * s).abs() > 0.94 * dx.hypot(dy);
                let near = dist(at, on_segment(at, &r));
                near > WIDTH[usize::from(kind.min(4))] / 2.0 + if straight { 0.0 } else { 7.0 }
            }) && self
                .land
                .stands_by(at.0, at.1, 6.0)
                .into_iter()
                .all(|j| deep(&body, &self.land.lots[j as usize]).is_none())
                && !along.iter().any(|p| self.land.lanes.holds(*p, 0.4))
                && !self.land.grounds_by(at.0, at.1, 40.0).into_iter().any(|j| {
                    let (g, l) = (self.grounds(j), &self.land.lots[j as usize]);
                    along.iter().any(|p| g.holds(l.inward(p.0, p.1), 0.3))
                })
        };
        spots.into_iter().take(160).find_map(|(_, k, at, angle)| {
            let at = (at.0 + 0.2 * (dice(id, 16) - 0.5), at.1 + 0.2 * (dice(id, 19) - 0.5));
            let it = Berth { at, angle: angle + 0.05 * (dice(id, 15) - 0.5), road: false };
            Some(it).filter(|b| self.room(b, model, id, s, all) && free(k, at, angle))
        })
    }

    /// Where every place is taken: on the lawn and wherever else there is room, as it came to a stop.
    fn on_grass(&self, b: u32, id: u32, model: usize, s: &Snap, all: &[Berth]) -> Option<Berth> {
        let lot = &self.land.lots[b as usize];
        let (a, d) = (lot.w / 2.0, lot.d / 2.0);
        (0..18u32).find_map(|t| {
            let salt = 900 + t * 5;
            let u = |k: u32| dice(id, salt + k);
            // (most of them to the front and the sides, the first ones nearest)
            let out = 3.6 + (5.0 + 1.5 * t as f32) * u(0);
            let p = match u(1) {
                r if r < 0.40 => ((u(2) - 0.5) * 2.0 * (a + 8.0), -d - out),
                r if r < 0.65 => (-a - out, (u(2) - 0.5) * 2.0 * (d + 5.0)),
                r if r < 0.90 => (a + out, (u(2) - 0.5) * 2.0 * (d + 5.0)),
                _ => ((u(2) - 0.5) * 2.0 * a, d + out),
            };
            let at = lot.outward(p);
            // more or less towards the building, as one drives up to it
            let angle = lot.angle + (-p.1).atan2(-p.0) + 1.5 * (u(3) - 0.5) + if u(4) < 0.2 { PI } else { 0.0 };
            let it = Berth { at, angle, road: false };
            let (long, wide) = models::SIZE[model];
            let body = Lot { x: at.0, y: at.1, w: long + 0.8, d: wide + 0.8, angle, ..*lot };
            let free = self
                .land
                .stands_by(at.0, at.1, 6.0)
                .into_iter()
                .all(|j| deep(&body, &self.land.lots[j as usize]).is_none())
                && self
                    .land
                    .road(&self.map, at.0, at.1, 20.0)
                    .is_none_or(|r| r.2 > WIDTH[usize::from(self.map.roads[r.0 as usize].1.min(4))] / 2.0 + 2.2);
            Some(it).filter(|b| free && self.room(b, model, id, s, all))
        })
    }

    /// What is paved about a building, worked out when first asked for.
    fn grounds(&self, b: u32) -> Rc<Grounds> {
        self.paving.borrow_mut().entry(b).or_insert_with(|| Rc::new(self.land.grounds(&self.map, b))).clone()
    }

    /// Whether a place is one where cars stand or go: a marked place, a drive or a lane.
    fn for_cars(&self, p: P) -> bool {
        let stalls = self.land.grounds_by(p.0, p.1, 26.0).into_iter().any(|b| {
            let g = self.grounds(b);
            !g.stalls.is_empty() && g.stall_at(self.land.lots[b as usize].inward(p.0, p.1), 0.25)
        });
        stalls
            || self.land.road(&self.map, p.0, p.1, 12.0).is_some_and(|(k, _, far)| {
                let kind = self.map.roads[k as usize].1.min(4);
                kind != 4 && (far - WIDTH[usize::from(kind)] * 0.24).abs() < 1.35
            })
    }

    /// From one place to another on foot or by car: out to the road, along it, and in again.
    fn way(&self, a: P, b: P) -> Vec<P> {
        let l = dist(a, b);
        if l < 30.0 {
            return vec![a, b];
        }
        let curb = |p: P| self.land.road(&self.map, p.0, p.1, 90.0).filter(|r| r.2 > 1.0).map(|r| r.1);
        // (whoever has a lane takes it)
        let (la, lb) = (self.lane(a), self.lane(b));
        let ca = la.last().copied().or_else(|| curb(a));
        let cb = lb.last().copied().or_else(|| curb(b));
        let mid = self.map.ways.between(ca.unwrap_or(a), cb.unwrap_or(b));
        let mut out = Vec::with_capacity(mid.len() + la.len() + lb.len() + 2);
        // (it begins and ends where they are, also when that is on a road or far from any)
        out.push(a);
        out.extend(la);
        out.extend(mid);
        out.extend(lb.into_iter().rev());
        out.push(b);
        out.dedup_by(|p, q| dist(*p, *q) < 0.3);
        // (nobody goes all around the houses to get across a field)
        if out.windows(2).map(|w| dist(w[0], w[1])).sum::<f32>() > AROUND * l {
            return vec![a, b];
        }
        out
    }

    /// From a place on somebody's ground out to the road, if they have a lane.
    fn lane(&self, p: P) -> Vec<P> {
        let lanes = &self.land.lanes;
        let mine = |b: u32| {
            let lot = &self.land.lots[b as usize];
            lot.holds(p.0, p.1, 5.0) || self.grounds(b).holds(lot.inward(p.0, p.1), 2.5)
        };
        let owner = lanes.by(p, 70.0).into_iter().map(|k| lanes.all[k as usize].b).find(|&b| mine(b));
        owner.and_then(|b| lanes.out(b, p)).unwrap_or_default()
    }

    /// Whether a vehicle that stands now covers a place.
    fn under_car(&self, p: P, slack: f32) -> bool {
        let (i, j) = patch(p);
        (i - 1..=i + 1).flat_map(|i| (j - 1..=j + 1).map(move |j| (i, j))).any(|c| {
            self.stood.get(&c).into_iter().flatten().any(|&o| {
                let Some(b) = self.berths[1].get(o as usize) else { return false };
                let (s, c) = b.angle.sin_cos();
                let (x, y) = (p.0 - b.at.0, p.1 - b.at.1);
                let (long, wide) = models::SIZE[0];
                (x * c + y * s).abs() < long / 2.0 + slack && (y * c - x * s).abs() < wide / 2.0 + slack
            })
        })
    }

    /// Before a building's front door.
    fn door(&self, b: i32) -> Option<P> {
        let lot = self.land.lots.get(usize::try_from(b).ok()?)?;
        Some(lot.outward((0.0, -lot.d / 2.0 - 0.8)))
    }

    /// Somewhere of their own about a place, and which way the wall is if it is a building's:
    /// never inside of one.
    fn stand(&self, x: f32, y: f32, id: u32, salt: u32, loose: f32) -> (P, Option<f32>) {
        let key = (id, x.to_bits(), y.to_bits(), salt);
        if let Some(s) = self.stands.borrow().get(&key) {
            return *s;
        }
        let s = self.stand_new(x, y, id, salt, loose);
        let mut all = self.stands.borrow_mut();
        if all.len() > 30_000 {
            all.clear();
        }
        all.insert(key, s);
        s
    }

    fn stand_new(&self, x: f32, y: f32, id: u32, salt: u32, loose: f32) -> (P, Option<f32>) {
        // (the last tries take a place among cars if there is no other)
        let free = |t: u32, p: P| {
            self.land.house_at(p.0, p.1, 0.45).is_none()
                && (t > 5 || !self.for_cars(p))
                && !(self.land.refined && self.under_car(p, 0.35))
        };
        let at = self.land.house_at(x, y, 1.0).or_else(|| self.map.house_at(x, y, 1.0));
        let mut last = ((x, y), None);
        for t in 0..8 {
            let salt = salt + t * 6;
            let (u, v) = (dice(id, salt) - 0.5, dice(id, salt + 1) - 0.5);
            let Some(b) = at else {
                let k = loose * (1.0 + t as f32 * 0.4);
                last = ((x + u * k, y + v * k), None);
                if free(t, last.0) {
                    return last;
                }
                continue;
            };
            let lot = &self.land.lots[b as usize];
            // most at the front, where the door is
            let r = dice(id, salt + 2);
            let deep = 0.65 + 3.2 * dice(id, salt + 3) * dice(id, salt + 4);
            let (a, d) = (lot.w / 2.0, lot.d / 2.0);
            let (p, wall) = match r {
                r if r < 0.55 => ((u * 2.0 * a, -d - deep), PI / 2.0),
                r if r < 0.72 => ((-a - deep, v * 2.0 * d), 0.0),
                r if r < 0.89 => ((a + deep, v * 2.0 * d), PI),
                _ => ((u * 2.0 * a, d + deep), -PI / 2.0),
            };
            last = (lot.outward(p), Some(lot.angle + wall));
            if free(t, last.0) {
                return last;
            }
        }
        last
    }

    pub fn frame(&mut self, e: Eye) {
        self.hits.clear();
        self.figures.clear();
        self.bodies.iter_mut().for_each(Vec::clear);
        self.last_body = None;
        self.turns.retain(|_, t| e.time - t.seen < 1.0 && t.seen <= e.time);
        self.glows.clear();
        self.lights.clear();
        self.contacts.clear();
        self.cars.iter_mut().for_each(Vec::clear);
        self.shown = Shown::default();
        self.rounds.clear();
        let Some(now) = self.now.clone() else { return };
        let prev = self.prev.clone().unwrap_or_else(|| now.clone());
        let dt = (e.time - self.beat.time).clamp(0.0, 0.25);
        self.keep_share(e);
        self.beat = Beat { time: e.time, came: if self.fresh { e.time } else { self.beat.came }, lasts: e.lasts };
        let fresh = std::mem::take(&mut self.fresh);
        self.trails = 0;
        self.portrait = None;
        self.pan =
            self.was.filter(|w| e.time > w.time && (e.ppm / w.ppm - 1.0).abs() < 1e-3 && e.yaw == w.yaw).map(|w| {
                let by = 0.5 / (e.time - w.time);
                ((e.x0 + e.x1 - w.x0 - w.x1) * by, (e.y0 + e.y1 - w.y0 - w.y1) * by)
            });
        self.keep_pace(e);
        let upto = self.known(&now);
        self.gave_way(&now);
        if let Some(mut s) = self.scars.take() {
            s.frame(&now, e, upto, self);
            self.scars = Some(s);
        }
        self.draw_cars(&now, e, dt);
        if e.ppm < COUNTY_TO {
            self.people.clear();
            self.undead.clear();
            self.county(&now, e);
        } else {
            // (while they fight in view it is what it was like then)
            let mut fights = std::mem::take(&mut self.fights);
            let (now, prev, turned) = fights.scene(&now, &prev, self.beat, |c| self.fought_near(c, e));
            self.fights = fights;
            let fresh = fresh || turned;
            if fresh {
                self.went_in.clear();
                self.inside.news(&now);
            }
            // (until what it left on the ground is there to be seen)
            let waits = self.scars.as_ref().is_some_and(|s| s.drawn.waiting > 0);
            let gone = part(e.ppm, super::scars::SHOWN_FROM, LOSSES_TO);
            if gone < 1.0 {
                self.losses(&now, e, if waits { 0.0 } else { gone });
            }
            // (after they have all been told where they are now)
            if !fresh {
                self.fight(&now, e);
            }
            self.draw_figures(Kind::Undead, &now, &prev, e, dt);
            self.draw_figures(Kind::Person, &now, &prev, e, dt);
            self.draw_inside(&now, &prev, fresh, e, dt);
            self.glow_inside(&now, e);
            if fresh {
                self.fight(&now, e);
            }
            self.stains(&now, upto);
            self.flash(e);
        }
        if e.night > 0.02 && e.ppm > 0.12 {
            self.shine(&now, e);
        }
        self.inside.resumes = false;
        self.fights.handed = false;
        self.was = Some(e);
        self.shown.lights = self.lights.len() / LIGHT;
    }

    /// At another pace a tick is as far as it was, whatever those who are on their way need at least.
    fn keep_share(&mut self, e: Eye) {
        let b = &mut self.beat;
        if b.lasts > 0.0 && e.lasts > 0.0 && b.lasts != e.lasts {
            b.came = b.time - (b.time - b.came) * e.lasts / b.lasts;
        }
    }

    /// At another pace everybody goes on from where they are, faster or slower.
    fn keep_pace(&mut self, e: Eye) {
        let least = self.beat.least();
        let by = e.lasts.max(least) / self.lasts.max(least);
        // (at the fastest a tick takes now a little more, now a little less)
        if self.lasts > 0.0 && (0.75..1.35).contains(&by) {
            return;
        }
        if self.lasts > 0.0 {
            for c in [&mut self.people, &mut self.undead, &mut self.drives] {
                c.all.iter_mut().for_each(|m| m.retime(e.time, by));
            }
            self.inside.retime(e.time, by);
        }
        self.lasts = e.lasts;
    }

    pub(super) fn put(to: &mut Vec<f32>, at: P, angle: f32, size: f32, c: [f32; 4], n: [f32; 4]) {
        // (y up: a turn about it; north is -z)
        let (s, k) = angle.sin_cos();
        let z = size;
        to.extend_from_slice(&[k * z, 0.0, s * z, at.0, 0.0, z, 0.0, 0.0, -s * z, 0.0, k * z, -at.1]);
        to.extend_from_slice(&c);
        to.extend_from_slice(&n);
    }

    /// A dot for each of the undead, also indoors, and for a share of the places with people in them.
    fn county(&mut self, now: &Snap, e: Eye) {
        let z = &now.undead;
        let dots = (0..z.x.len()).filter(|&k| z.s[k] & state::DEAD == 0 && e.sees(z.x[k], z.y[k], 0.0));
        let dots: Vec<usize> = dots.collect();
        let keep = MOST as f32 / dots.len().max(1) as f32;
        let homes = now
            .houses
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, h)| h[1] > 0 && h[0] & (house::POWER | house::GENERATOR) != 0 && h[0] & DARK == 0);
        let n = now.houses.len() / 4;
        // (they come by degrees as one goes farther off: nobody indoors is shown from nearer by)
        let gone = part(e.ppm, 0.75 * COUNTY_TO, COUNTY_TO) * 0.98;
        for (b, _) in homes {
            let h = &self.map.houses[b];
            if dice(b as u32, 62) * (n as f32) < 3000.0 && e.sees(h.x, h.y, 0.0) {
                Live::put(&mut self.figures, (h.x, h.y), 0.0, 1.0, [0.0; 4], [-1.0, 3.0, 0.0, gone]);
            }
        }
        self.losses(now, e, 0.0);
        for k in dots {
            if dice(k as u32, 31) <= keep {
                let gone = if z.at[k] >= 0 { gone } else { 0.0 };
                Live::put(&mut self.figures, (z.x[k], z.y[k]), 0.0, 1.0, [0.0; 4], [-1.0, 1.0, 0.0, gone]);
                self.shown.undead += 1;
            }
        }
    }

    /// From far away: where people were lost.
    fn losses(&mut self, now: &Snap, e: Eye, gone: f32) {
        let upto = self.known(now);
        let Some(s) = &self.scars else { return };
        for (k, p) in s.losses(upto).enumerate() {
            if e.sees(p.0, p.1, 0.0) && self.figures.len() < 2 * MOST * FLOATS && (k < MOST || k % 4 == 0) {
                Live::put(&mut self.figures, p, 0.0, 1.0, [0.0; 4], [-1.0, 4.0, 0.0, gone * 0.98]);
            }
        }
    }

    fn draw_cars(&mut self, now: &Snap, e: Eye, dt: f32) {
        if e.ppm < 0.12 {
            self.drives.clear();
            return;
        }
        self.board(now);
        let ride = self.ride.and_then(|r| Some((r.0 as u32, r.2?)));
        let mut worked = 0;
        // (from far away a car is less than a pixel: those on the road alone, and not too many)
        let roads_only = e.ppm < PARKED_FROM;
        let count = |b: &&Berth| (b.road || !roads_only) && e.sees(b.at.0, b.at.1, 12.0);
        let keep = MOST_CARS as f32 / self.berths[1].iter().filter(count).count().max(1) as f32;
        for k in 0..now.cars.x.len() {
            let id = k as u32;
            let b = self.berths[1][k];
            // (6: over the county line and away)
            if now.cars.s[k] == 6 {
                continue;
            }
            let rides = ride.filter(|r| r.1 == id).map(|r| r.0);
            let chosen = self.chosen == Some((Kind::Car, id.into())) || rides.is_some();
            let mut on_way = self.drives.find(id);
            let a = self.berths[0].get(k).copied().unwrap_or(b);
            if on_way.is_none() && !chosen && (roads_only && !a.road && !b.road || keep < 1.0 && dice(id, 32) > keep) {
                continue;
            }
            let least = self.beat.least() * (1.0 + 0.5 * dice(id, 91));
            let pace = Pace { usual: 5.0, late: 0.8 * dice(id, 90), least };
            let far = dist(a.at, b.at);
            let news = far > 14.0 && self.beat.time < self.beat.came + self.beat.lasts.max(least) + 6.0;
            if on_way.is_none() && news && (chosen || crosses(&e, a.at, b.at, 40.0)) {
                on_way = Some(self.drives.add(Mover::new(id, a.at, self.nose(id, a.angle))));
            }
            let (mut at, mut angle, mut going, mut gone) = (b.at, self.nose(id, b.angle), false, 0.0);
            if let Some(i) = on_way {
                let aim = Some((b.at.0, b.at.1, 0));
                let m = &self.drives.all[i];
                let fresh = m.aim.is_none();
                if m.trip.is_none() && m.aim != aim && worked < WAYS {
                    worked += 1;
                    let way = beside(&self.way(m.at, b.at), 1.9);
                    let way = if e.ppm > ROADS_FROM { clear_of_walls(&self.land, &way, 1.1) } else { way };
                    let track = Track::new(way);
                    let (t0, t1) = plan(track.long(), pace, self.beat, fresh);
                    let m = &mut self.drives.all[i];
                    m.trip = Some(Trip {
                        track,
                        t0,
                        t1,
                        hidden: false,
                        appears: false,
                        vanishes: false,
                        stroll: false,
                        wheels: true,
                        starts: false,
                    });
                    m.aim = aim;
                }
                let m = &mut self.drives.all[i];
                let end = m.trip.as_ref().map(|t| (t.at(e.time).end, e.time > (t.t0 + t.t1) / 2.0));
                m.go(e.time, dt);
                (at, angle, going, gone) = (m.at, m.heading, m.moving, m.gone);
                // (whoever is followed is on the way for as long as their car, and there when it is)
                let theirs = rides.and_then(|p| self.people.find(p)).and_then(|p| self.people.all[p].trip.as_mut());
                if let Some(t) = theirs.filter(|t| t.hidden) {
                    (t.t0, t.t1) = m.trip.as_ref().map_or((e.time - 1.0, e.time), |c| (c.t0, c.t1));
                }
                let rest = self.nose(id, b.angle);
                if let Some((end, true)) = end.filter(|x| x.0 < 6.0) {
                    // in the last meters it comes to stand as it will, nose or tail first
                    let to = if turn(angle, rest).abs() > PI / 2.0 { rest + PI } else { rest };
                    angle = veer(angle, to, 1.0 - end / 6.0);
                }
                let m = &mut self.drives.all[i];
                if m.trip.is_none() && m.aim == aim {
                    if turn(angle, rest).abs() > PI / 2.0 && !self.backed.remove(&id) {
                        self.backed.insert(id);
                    }
                    m.left = Some(f32::MIN); // (it stands now, and is drawn from where it is parked)
                }
            }
            if !e.sees(at.0, at.1, 12.0) {
                continue;
            }
            let model = self.model(now, k);
            let mut c = if model == 4 {
                [0.16, 0.19, 0.26]
            } else {
                pick(
                    &[
                        [0.80, 0.79, 0.75],
                        [0.66, 0.67, 0.68],
                        [0.34, 0.36, 0.40],
                        [0.20, 0.21, 0.24],
                        [0.60, 0.22, 0.18],
                        [0.26, 0.36, 0.52],
                        [0.62, 0.54, 0.40],
                        [0.28, 0.38, 0.32],
                        [0.72, 0.70, 0.64],
                        [0.48, 0.26, 0.22],
                    ],
                    id,
                    18,
                )
            };
            // (4 left behind, 5 wrecked; or stuck in a jam that everybody has walked away from)
            let how = now.cars.s[k];
            let left = (matches!(how, 4 | 5) || how == 2 && self.empty[k]) && !going;
            if left {
                c = c.map(|v| v * 0.72 + 0.04);
            }
            let there = 1.0 - gone;
            let lit = if going && e.night > 0.15 || going && model == 4 { 1.0 } else { 0.0 };
            if there > 0.02 {
                let (long, wide) = models::SIZE[model];
                self.under(at, angle, (long * 1.16, wide * 1.42), 0.62 * there, e);
                Live::put(
                    &mut self.cars[model],
                    at,
                    angle,
                    1.0,
                    [1.0, 1.0, 1.0, there],
                    [c[0], c[1], c[2], lit + 2.0 * f32::from(u8::from(left))],
                );
                self.shown.cars += 1;
            }
            if left && e.ppm > 2.0 {
                if let Some(s) = &mut self.scars {
                    Scars::about_car(
                        &mut s.drawn,
                        id,
                        model,
                        at,
                        angle,
                        [c[0], c[1], c[2]],
                        now.cars.s[k] == 5,
                        e.ppm > 4.0,
                    );
                }
            }
            if let Some(m) = on_way.map(|i| &self.drives.all[i]).filter(|_| going && !chosen) {
                if let Some((p, h)) = trail(m, e, self.pan, &mut self.trails) {
                    let n = [c[0], c[1], c[2], 0.0];
                    Live::put(&mut self.cars[model], p, h, 1.0, [1.0, 1.0, 1.0, 1.0 - TRAIL_FAINT], n);
                }
            }
            if lit > 0.0 && e.night > 0.15 && e.ppm > 0.6 {
                let (s, cs) = angle.sin_cos();
                self.light((at.0 + cs * 8.5, at.1 + s * 8.5), 9.0, [1.0, 0.90, 0.66], 0.62 * e.night * there);
                self.light((at.0 - cs * 3.4, at.1 - s * 3.4), 3.6, [1.0, 0.14, 0.10], 0.42 * e.night * there);
            }
            self.hits.push(Hit { kind: Kind::Car, id, at, b: -1, high: 0.0, down: false });
        }
        let chosen = self.chosen;
        self.drives.retain(|m| {
            m.left.is_none()
                && (chosen == Some((Kind::Car, m.id.into()))
                    || ride.is_some_and(|r| r.1 == m.id)
                    || m.trip.as_ref().map_or(e.sees(m.at.0, m.at.1, 60.0), |t| {
                        let (a, b) = t.covers();
                        crosses(&e, a, b, 60.0)
                    }))
        });
    }

    /// Which car the chosen one goes in who is in one house before and in another after this tick, or somewhere far
    /// off: the one that sets out by the first and stops by the second. They are seen in it and it is followed.
    fn board(&mut self, now: &Snap) {
        let who = self.chosen.filter(|c| c.0 == Kind::Person).map(|c| c.1);
        let Some(p) = who else { return self.ride = None };
        if self.ride.is_some_and(|r| (r.0, r.1) == (p, now.tick)) {
            return;
        }
        let (k, f) = (p as usize, &now.people);
        let car = self.prev.as_ref().filter(|was| k < was.people.x.len() && k < f.x.len()).and_then(|was| {
            let (a, b) = ((was.people.x[k], was.people.y[k]), (f.x[k], f.y[k]));
            if was.people.at[k] < -1 || f.at[k] < -1 || dist(a, b) < 150.0 {
                return None;
            }
            let ends = self.berths[0].iter().zip(&self.berths[1]).enumerate();
            let near = ends.filter(|(_, (c, d))| dist(c.at, d.at) > 100.0).filter_map(|(id, (c, d))| {
                let (c, d) = (dist(c.at, a), dist(d.at, b));
                (c < 120.0 && d < 120.0).then_some((c + d, id as u32))
            });
            near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|c| c.1)
        });
        // (one that was late is still on its way)
        let late = self.ride.filter(|r| r.0 == p && car.is_none()).and_then(|r| r.2);
        let late = late.filter(|&c| self.drives.get(c).is_some_and(|m| m.trip.is_some()));
        self.ride = Some((p, now.tick, car.or(late)));
    }

    fn nose(&self, id: u32, angle: f32) -> f32 {
        if self.backed.contains(&id) {
            angle + PI
        } else {
            angle
        }
    }

    /// Who they are for good: the undead keep the number of whom they were.
    fn who(now: &Snap, undead: bool, id: u32) -> u32 {
        match now.was.get(id as usize) {
            Some(&w) if undead && w >= 0 => w as u32,
            _ if undead => id ^ 0x5555,
            _ => id,
        }
    }

    /// Where whoever one of the undead was until now is seen.
    fn up_from(&self, now: &Snap, undead: bool, k: usize) -> Option<P> {
        let who = *now.was.get(k).filter(|_| undead)?;
        self.people.get(u32::try_from(who).ok()?).map(|m| m.at)
    }

    fn draw_figures(&mut self, kind: Kind, now: &Arc<Snap>, prev: &Arc<Snap>, e: Eye, dt: f32) {
        let undead = kind == Kind::Undead;
        let (f, was) = if undead { (&now.undead, &prev.undead) } else { (&now.people, &prev.people) };
        let close = e.ppm >= FIGURES_FROM;
        let gone = if undead { 0 } else { state::GONE };
        let away = state::DEAD | gone;
        let upto = self.known(now);
        let b = self.beat;
        // (someone got up again: what lies there is not them)
        let mut walks_on: Vec<bool> = vec![];
        if !undead && close {
            walks_on = vec![false; f.x.len()];
            now.was.iter().filter(|w| **w >= 0).for_each(|&w| {
                if let Some(x) = walks_on.get_mut(w as usize) {
                    *x = true;
                }
            });
        }
        let mut crowd = std::mem::take(if undead { &mut self.undead } else { &mut self.people });
        let chosen = self.chosen.filter(|c| c.0 == kind).map(|c| c.1 as usize);
        // whoever goes the same way as the one that is followed goes with them
        let mut lead: Option<(P, P, f32, f32)> = chosen.and_then(|k| crowd.get(k as u32)).and_then(|m| {
            let t = m.trip.as_ref().filter(|t| !t.stroll && !t.hidden)?;
            Some((*t.track.at.first()?, *t.track.at.last()?, t.t0, t.t1))
        });
        let mut worked = 0;
        // (whoever comes to be in the middle of what was already looked at does so by degrees)
        let looked = self.was.filter(|_| dt > 0.0);
        let born = |p: P| if looked.is_some_and(|w| w.sees(p.0, p.1, -1.5)) { e.time } else { f32::MIN };
        let margin = 6.0 + 60.0 / e.ppm;
        let first = chosen.filter(|&k| k < f.x.len());
        for k in first.into_iter().chain((0..f.x.len()).filter(|&k| Some(k) != first)) {
            let id = k as u32;
            let (x, y) = (f.x[k], f.y[k]);
            let on = crowd.find(id);
            let is_chosen = Some(k) == chosen;
            let called = close && self.fights.calls((undead, id));
            if on.is_none() && !is_chosen && !called && !e.sees(x, y, WALK) {
                continue;
            }
            let who = Live::who(now, undead, id);
            let up = walks_on.get(k).copied().unwrap_or(false);
            let lies = f.s[k] & away == state::DEAD && f.at[k] == -1 && (x, y) != (0.0, 0.0) && !up;
            // whoever falls does so where the tick has them: they get there first
            let falls = lies
                && on.is_some_and(|i| {
                    let m = &crowd.all[i];
                    m.left.is_none() && (m.trip.as_ref().is_some_and(|t| !t.stroll) || m.aim != Some((x, y, -1)))
                });
            // and whoever gets into a car walks up to it
            let car = (f.s[k] & away == 0 && f.at[k] < -1).then(|| (-2 - f.at[k]) as usize);
            let boards = car
                .and_then(|c| self.berths[0].get(c).map(|b| b.at))
                .filter(|c| on.is_some_and(|i| crowd.all[i].left.is_none() && dist(crowd.all[i].at, *c) < TO_CAR));
            if (f.s[k] & away != 0 || f.at[k] < -1) && !falls && boards.is_none() {
                // no more, or in a car
                if let Some(i) = on {
                    // (one lies there in the same moment, or gets up)
                    let at_once = lies || up;
                    crowd.all[i].left.get_or_insert(if at_once { f32::MIN } else { e.time });
                }
                if lies && close {
                    let at = self.fights.fell.get(&(undead, id)).copied();
                    let at = at.unwrap_or_else(|| self.stand(x, y, who, 11, 6.0).0);
                    if e.sees(at.0, at.1, 3.0)
                        && !self.scars.as_ref().is_some_and(|s| s.taken(now, undead, id, at, upto))
                    {
                        self.shown.bodies += 1;
                        let p = pose::corpse(undead, who);
                        self.figure(kind, now, id, at, dice(who, 44) * TAU, p, 0.0, e);
                    }
                }
                continue;
            }
            let inside = f.at[k] >= 0;
            let aim = (x, y, f.at[k].max(-1));
            // what they need no more than: nothing has changed, and they are where they belong
            if let Some(i) = on {
                let m = &crowd.all[i];
                if m.aim == Some(aim) || m.trip.as_ref().is_some_and(|t| !t.stroll) {
                    continue;
                }
            }
            // (who was in a car a tick ago gets out of it, if it stopped near)
            let out_of = (k < was.x.len() && was.s[k] & away == 0 && was.at[k] < -1 && !inside)
                .then(|| self.berths[1].get((-2 - was.at[k]) as usize).map(|b| b.at))
                .flatten()
                .filter(|c| dist(*c, (x, y)) < TO_CAR);
            let there = k < was.x.len() && was.s[k] & away == 0 && was.at[k] >= -1;
            let moved = there && (was.at[k] != f.at[k] || (x, y) != (was.x[k], was.y[k]));
            let new = on.is_none();
            if new && inside && (!moved || self.went_in.contains(&(undead, id)) || self.inside.has(kind, id)) {
                continue;
            }
            // (the undead get up where whoever they were went down)
            let up = if there { None } else { self.up_from(now, undead, k) };
            let gate = self.inside.way_in(aim.2, undead).map(|w| w[1]);
            let (spot, wall) = match boards.or(gate).or_else(|| self.door(aim.2)) {
                Some(d) => (d, None),
                None => self.stand(x, y, who, 11, 6.0),
            };
            // (out of an open building one sees them go, from where they were in it)
            let out = if new && moved && !inside { self.inside.way_out(kind, id) } else { None };
            let from = match on {
                Some(i) => crowd.all[i].at,
                None if out.is_some() => out.as_ref().and_then(|w| w.last().copied()).unwrap_or(spot),
                None if moved => self.door(was.at[k]).unwrap_or_else(|| self.stand(was.x[k], was.y[k], who, 11, 6.0).0),
                None => out_of.or(up).unwrap_or(spot),
            };
            let long = dist(from, spot);
            // not in view, nor on a way through it
            if new
                && !is_chosen
                && !called
                && !if moved && long < WALK { crosses(&e, from, spot, 30.0) } else { e.sees(spot.0, spot.1, margin) }
            {
                continue;
            }
            let least = b.least() * (1.0 + 0.5 * dice(id, 90));
            let news = b.time < b.came + b.lasts.max(least) + 6.0;
            // (whoever has come to a fight and went out of view there does not come all the way again)
            if new && (!news || there && !moved || self.fights.has_come((undead, id), b)) {
                if !inside {
                    let mut m = Mover::new(id, spot, wall.unwrap_or(dice(who, 45) * TAU));
                    (m.aim, m.wall) = (Some(aim), wall);
                    m.rest = e.time + 30.0 * dice(id, 48) / b.quick();
                    m.born = born(spot);
                    crowd.add(m);
                }
                continue;
            }
            // a way has to be worked out: not too many at once, the others wait a frame or two
            // (nobody walks that far in a tick; at the fastest several may lie between, and whoever took a while
            // to get out of a door is one behind)
            let hidden = long
                >= if b.lasts > 0.8 {
                    if new {
                        WALK
                    } else {
                        2.0 * WALK
                    }
                } else {
                    3.0 * WALK
                };
            let by_road = e.ppm > ROADS_FROM && long > 30.0 && !hidden;
            if by_road {
                if worked >= WAYS && !is_chosen {
                    continue;
                }
                worked += 1;
            }
            let road = match () {
                // (they go for what they are after, through yards and over fields, streets or none)
                _ if undead && by_road => straying(from, spot, id),
                _ if !undead && by_road || hidden && is_chosen => self.way(from, spot),
                _ => vec![from, spot],
            };
            let side = if dice(id, 47) < 0.5 { 5.2 } else { -5.2 } + 1.6 * (dice(id, 46) - 0.5);
            let mut way = if undead { road } else { beside(&road, side) };
            if e.ppm > ROADS_FROM && !hidden {
                way = clear_of_walls(&self.land, &way, 0.35);
            }
            let walked = out.as_ref().map(|w| w.windows(2).map(|w| dist(w[0], w[1])).sum::<f32>());
            if let Some(mut w) = out {
                w.extend(way.into_iter().skip(1));
                way = w;
            }
            // (one that has to do with somebody at the end of it does not walk past them first)
            let mut spot = spot;
            if undead && !inside && !hidden {
                let of = self.fights.foes(id).filter(|&p| now.people.at[p as usize] == -1).filter_map(|p| {
                    let (x, y) = (now.people.x[p as usize], now.people.y[p as usize]);
                    let m = self.people.get(p).filter(|m| m.aim == Some((x, y, -1)));
                    let q = m.map_or_else(|| self.stand(x, y, Live::who(now, false, p), 11, 6.0).0, ends);
                    short_of(&way, q)
                });
                if let Some(w) = of.min_by_key(Vec::len) {
                    (spot, way) = (w[w.len() - 1], w);
                }
            }
            let track = Track::new(way);
            // those who go to the same place in the same tick go together, more or less
            let party = ((spot.0 / 12.0) as u32).wrapping_mul(31) ^ ((spot.1 / 12.0) as u32).wrapping_mul(17);
            let pace = Pace {
                usual: match f.act[k] {
                    2 if undead => 0.75 + 0.3 * dice(id, 92),
                    _ if undead => 0.30 + 0.25 * dice(id, 92),
                    5 => 1.5 + 0.4 * dice(id, 92),
                    _ => 0.65 + 0.25 * dice(id, 92),
                },
                late: if undead { dice(id, 91) } else { 0.8 * dice(party, 91) + 0.12 * dice(id, 91) },
                least,
            };
            let with = lead.filter(|l| dist(l.0, from) < 25.0 && dist(l.1, spot) < 25.0);
            let (mut t0, mut t1) = plan(track.long(), pace, b, new);
            if !hidden {
                t1 = t1.max(t0 + track.long() / brisk(b.lasts));
            }
            // (it hears the shot first, turns after a moment of its own, and looks there before it sets out: how far it
            // then gets is not up to it)
            let hears = self.hears(now, id).filter(|h| undead && !new && h.2).map(|h| h.0);
            if let Some(from) = hears {
                let t = from.max(t0) + looks(b);
                (t0, t1) = (t, t + (t1 - t0));
            }
            if let Some(l) = with {
                let d = 0.12 * (l.3 - l.2).min(4.0);
                (t0, t1) = (l.2 + d * dice(id, 93), l.3 + d * dice(id, 94));
                let waits = hears.map_or(0.0, |h| h + looks(b) - t0).max(0.0);
                (t0, t1) = (t0 + waits, t1 + waits);
            }
            // out of a car, or up from the ground
            let comes = !there && self.prev.is_some();
            if out_of.is_some() {
                // (once it stands)
                let all = b.lasts.max(b.least());
                (t0, t1) = (b.came + all * 0.9, b.came + all * (1.1 + 0.3 * dice(id, 93)));
            } else if boards.is_some() {
                t0 = b.time;
                t1 = t0 + (long / (1.6 * b.quick())).clamp(0.3, (0.35 * b.lasts).max(0.3));
            } else if new && comes && long < 0.5 {
                (t0, t1) = (b.came, b.came + 0.4);
            }
            let rush = in_haste(track.long(), b.lasts);
            if let Some(due) = self.fights.due((undead, id), b) {
                // (they set out early enough to get there at their own pace, or at once if that is late already;
                // and no faster than others go the furthest that anyone does in a tick)
                // (one who comes into view on the way has been on it since the tick began)
                let since = if new { b.came } else { b.time };
                t1 = t1.min(due.max(since + 0.05 + rush));
                let takes = track.long() / (pace.usual * b.quick());
                t0 = t0.min(t1 - takes.max(0.3)).max(since).min(t1 - 0.05);
            }
            // (a doorway lets them out one after the other)
            if let Some(&(n, of)) = self.files.get(&(undead, id)).filter(|_| !hidden) {
                let by = f32::from(n) * FILE.0.min(FILE.1 * b.lasts / f32::from(of));
                let latest = t1.max(t0 + by + rush);
                (t0, t1) = (t0 + by, if self.fights.due((undead, id), b).is_some() { latest } else { t1 + by });
            }
            if is_chosen && !hidden {
                lead = Some((from, spot, t0, t1));
            }
            let i = match on {
                Some(i) => i,
                None => {
                    let h = track.along(0.0).1;
                    crowd.add(Mover::new(id, from, if long > 0.5 { h } else { wall.unwrap_or(dice(who, 45) * TAU) }))
                }
            };
            let m = &mut crowd.all[i];
            (m.aim, m.home, m.wall) = (Some(aim), spot, wall);
            if new {
                m.born = if out_of.is_some() || moved || up.is_some() { f32::MIN } else { born(spot) };
            }
            m.left = None;
            m.trip = Some(Trip {
                appears: walked.is_none()
                    && new
                    && (there && was.at[k] >= 0 || out_of.is_some() || comes && up.is_none()),
                vanishes: inside && !self.inside.building().is_some_and(|b| b as i32 == aim.2) || boards.is_some(),
                track,
                t0,
                t1,
                hidden,
                stroll: false,
                wheels: false,
                starts: !hidden,
            });
        }
        let mut lost = vec![];
        let shots = if close { self.shots() } else { vec![] };
        let carries = if undead { HARKS } else { LOOKS };
        let land = self.land.clone();
        let open = self.inside.plan.clone();
        let walls = self.inside.walls(&land, open.as_deref());
        for m in &mut crowd.all {
            let trip = m.trip.is_some();
            // (one from too far away to be followed there is in the open building already)
            if m.trip.as_ref().is_some_and(|t| t.hidden) && self.inside.has(kind, m.id) {
                self.went_in.insert((undead, m.id));
                lost.push(m.id);
                continue;
            }
            let k = m.id as usize;
            if !m.go(e.time, dt) {
                // (inside, and not on the way there once more)
                if f.at[k] >= 0 && m.aim == Some((f.x[k], f.y[k], f.at[k])) {
                    self.went_in.insert((undead, m.id));
                }
                lost.push(m.id);
                continue;
            }
            let who = Live::who(now, undead, m.id);
            let corpse = (dice(who, 44) * TAU, falls_back(undead, who));
            self.fights.go(m, (undead, m.id), undead && crawls(f.s[k]), corpse, b, dt, walls);
            // (those who chase somebody hear nothing else, and those at a wall stay there: so the engine has it)
            let looks = if undead { matches!(f.act[k], 0 | 1 | 3) } else { !m.moving };
            if undead {
                self.heed(m, now, dt);
            }
            // (one that the engine has go after a noise looks to that, and to no other)
            let own = undead && self.hears(now, m.id).is_some();
            if !shots.is_empty() && looks && !m.heeds && !own && !self.fights.busy((undead, m.id)) {
                hark(m, &shots, carries, dt);
            }
            if trip && m.trip.is_none() {
                let own = dice(m.id ^ m.strolls, 48);
                m.rest = e.time + if undead { 5.0 + 24.0 * own } else { 14.0 + 40.0 * own } / b.quick();
            }
            if f.at[k] >= 0 && m.trip.is_none() && m.aim == Some((f.x[k], f.y[k], f.at[k])) {
                self.went_in.insert((undead, m.id));
                lost.push(m.id);
                continue;
            }
            let idle = m.trip.is_none() && m.left.is_none() && !self.fights.busy((undead, m.id));
            if close && idle && e.time > m.rest && e.sees(m.at.0, m.at.1, 2.0) {
                self.stroll(m, undead, crawls(f.s[k]), b);
            }
        }
        // (whoever has just gone in at an open building's door is in there from this frame on)
        let seen: Vec<usize> = (0..crowd.all.len())
            .filter(|&i| {
                let m = &crowd.all[i];
                m.gone < 0.98 && !lost.contains(&m.id) && e.sees(m.at.0, m.at.1, 2.5)
            })
            .collect();
        let keep = if seen.len() > MOST { MOST as f32 / seen.len() as f32 } else { 1.0 };
        for i in seen {
            let m = &crowd.all[i];
            let (id, k) = (m.id, m.id as usize);
            if keep < 1.0 && Some(k) != chosen && dice(id, 31) > keep {
                self.shown.left_out += 1;
                continue;
            }
            let rises = || self.fights.gets_up(id, b.time).filter(|_| !undead && !m.moving);
            let p = match self.fights.doing((undead, id)).or_else(rises) {
                _ if !close => 0.0,
                Some(d) => stance(d, m, undead, Live::who(now, undead, id), b),
                None => posture(m, undead, f.s[k], f.act[k], b),
            };
            if close && m.moving && Some(k) != chosen {
                if let Some((at, h)) = trail(m, e, self.pan, &mut self.trails) {
                    self.figure(kind, now, id, at, h, p, TRAIL_FAINT.max(m.gone), e);
                }
            }
            let over = if close && m.moving && !(undead && crawls(f.s[k])) { self.over(m.at, m.heading) } else { 0.0 };
            let had = self.glows.len();
            let (off, turned) = self.fights.swayed((undead, id));
            let at = (m.at.0 + off.0, m.at.1 + off.1);
            self.figure(kind, now, id, at, m.heading + turned, p, m.gone, e);
            if over > 0.0 {
                raise(&mut self.figures, 0, over);
                self.lift(over);
                raise(&mut self.glows, had, over);
            }
            if m.gone < 0.6 {
                let down = self.fights.down((undead, id));
                self.hits.push(Hit { kind, id, at: m.at, b: -1, high: over, down });
            }
            if undead {
                self.shown.undead += 1;
            } else {
                self.shown.people += 1;
            }
        }
        crowd.retain(|m| {
            let stays = Some(m.id as usize) == chosen
                || self.fights.calls((undead, m.id))
                || match &m.trip {
                    Some(t) if !t.stroll => {
                        let (a, b) = t.covers();
                        crosses(&e, a, b, 60.0)
                    }
                    _ => e.sees(m.at.0, m.at.1, 40.0),
                };
            stays && !lost.contains(&m.id)
        });
        *(if undead { &mut self.undead } else { &mut self.people }) = crowd;
    }

    /// Those in the building that is open.
    fn draw_inside(&mut self, now: &Snap, prev: &Snap, fresh: bool, e: Eye, dt: f32) {
        if self.inside.plan.is_none() {
            return;
        }
        let mut inside = std::mem::take(&mut self.inside);
        let b = inside.building().map_or(-1, |b| b as i32);
        let coming = |kind: Kind, id: u32| {
            let crowd = if kind == Kind::Undead { &self.undead } else { &self.people };
            // (or still about something else, before they set out for here)
            crowd.get(id).is_some_and(|m| match &m.trip {
                Some(t) => !t.hidden,
                None => m.left.is_none() && m.aim.is_none_or(|a| a.2 != b),
            })
        };
        let home = inside.plan.as_ref().map_or((0.0, 0.0), |p| (p.lot.x, p.lot.y));
        let taken = |kind: Kind, id: u32| {
            self.scars.as_ref().is_some_and(|s| s.taken(now, kind == Kind::Undead, id, home, usize::MAX))
        };
        inside.due = self.fights.due_in(b, self.beat);
        if fresh || inside.unsettled() {
            inside.after = self.fights.after_in(b);
            inside.engaged = inside.after.keys().copied().filter(|z| self.fights.busy((true, *z))).collect();
        }
        inside.frame(now, prev, fresh, self.beat, dt, &coming, &taken);
        let within = |p: P| inside.plan.as_ref().is_some_and(|o| o.lot.holds(p.0, p.1, 0.3));
        let shots: Vec<_> = self.shots().into_iter().filter(|s| within(s.0)).collect();
        let (land, open) = (self.land.clone(), inside.plan.clone());
        let walls = inside.walls(&land, open.as_deref());
        for g in &mut inside.guests {
            let undead = g.kind == Kind::Undead;
            let lies = undead && crawls(now.undead.s[g.m.id as usize]);
            let corpse = (dice(g.m.id, 44) * TAU, falls_back(undead, Live::who(now, undead, g.m.id)));
            let who = (undead, g.m.id);
            self.fights.go(&mut g.m, who, lies, corpse, self.beat, dt, walls);
            if !undead && g.how == How::Up && !self.fights.busy(who) {
                hark(&mut g.m, &shots, LOOKS, dt);
            }
        }
        let (free, passes) = (|a: P, b: P| walls.free(a, b), |a: P, b: P| walls.passes(a, b));
        inside.keep_apart(&|z| self.fights.doing((true, z)).map(|d| d.0), (&free, &passes), self.beat, dt);
        for v in inside.seen() {
            if v.taken {
                continue;
            }
            let undead = v.kind == Kind::Undead;
            let f = if undead { &now.undead } else { &now.people };
            let k = v.id as usize;
            // (who died on the way in is still seen going)
            if v.dead && if undead { &self.undead } else { &self.people }.find(v.id).is_some() {
                continue;
            }
            let who = Live::who(now, undead, v.id);
            let guest = inside.guests.iter().find(|g| !v.dead && g.kind == v.kind && g.m.id == v.id);
            let rises =
                || self.fights.gets_up(v.id, self.beat.time).filter(|_| !undead && guest.is_some_and(|g| !g.m.moving));
            let does = self.fights.doing((undead, v.id)).or_else(rises).filter(|_| !v.dead);
            let p = match (v.how, guest) {
                (_, Some(g)) if does.is_some() => stance(does.expect("something"), &g.m, undead, who, self.beat),
                (How::InBed, _) => pose::LIE,
                (How::Sits, _) => pose::SIT,
                (_, Some(g)) => match f.act[k] {
                    // (boards a window up)
                    2 if !undead && !g.m.moving => pose::WORK,
                    a => posture(&g.m, undead, f.s[k], a, self.beat),
                },
                _ => pose::corpse(undead, who),
            };
            let high = v.high + if v.dead { 0.02 } else { 0.0 };
            // (whoever lies is drawn in the middle of a picture whose foot is on the spot)
            let body = self.era && self.land.refined && e.ppm > BODIES_FROM;
            let down = if v.how == How::InBed && does.is_none() && !body { 0.72 } else { 0.0 };
            let (off, turned) = if v.dead { Default::default() } else { self.fights.swayed((undead, v.id)) };
            let at = (v.at.0 + off.0 + e.yaw.sin() * down, v.at.1 + off.1 - e.yaw.cos() * down);
            let had = self.glows.len();
            self.figure(v.kind, now, v.id, at, v.heading + turned, p, v.gone, e);
            raise(&mut self.figures, 0, high);
            self.lift(high);
            raise(&mut self.glows, had, high);
            let down = v.dead || self.fights.down((undead, v.id));
            self.hits.push(Hit { kind: v.kind, id: v.id, at: v.at, b, high, down });
            match () {
                _ if v.dead => self.shown.bodies += 1,
                _ if undead => self.shown.undead += 1,
                _ => self.shown.people += 1,
            }
        }
        self.inside = inside;
    }

    /// Whether a fight is in view or near it, or in the building that is open, or the one that is followed
    /// is in it.
    fn fought_near(&self, c: &Clash, e: Eye) -> bool {
        let open = self.inside.building().is_some_and(|b| b as i32 == c.b);
        let followed = |part: &[Part], kind| part.iter().any(|p| self.chosen == Some((kind, i64::from(p.id))));
        e.ppm >= FIGURES_FROM
            && (open
                || followed(&c.people, Kind::Person)
                || followed(&c.undead, Kind::Undead)
                || c.people.iter().any(|p| e.sees(p.x, p.y, 90.0)))
    }

    /// Works out the fights that begin in view.
    fn fight(&mut self, now: &Snap, e: Eye) {
        let mut fights = std::mem::take(&mut self.fights);
        let open = self.inside.plan.clone();
        let walls = self.inside.walls(&self.land, open.as_deref());
        let spot = |(undead, id): (bool, u32)| {
            let f = if undead { &now.undead } else { &now.people };
            let (k, kind) = (id as usize, if undead { Kind::Undead } else { Kind::Person });
            let (x, y) = (*f.x.get(k)?, f.y[k]);
            // (whoever fights outside is not where they were in the house a moment ago)
            if self.inside.building().is_some_and(|b| f.at[k] == b as i32) {
                let g = self.inside.guests.iter().find(|g| g.kind == kind && g.m.id == id && !g.leaves);
                // (the undead go for whom they have to do with from where they are, and not from where they were going)
                return g
                    .map(|g| if undead && g.m.trip.as_ref().is_none_or(|t| !t.hidden) { g.m.at } else { ends(&g.m) });
            }
            if f.at[k] < -1 {
                return self.berths[1].get((-2 - f.at[k]) as usize).map(|b| b.at);
            }
            if f.at[k] != -1 {
                return None;
            }
            // (nor where they were going before that)
            let on = if undead { self.undead.get(id) } else { self.people.get(id) };
            let on = on.filter(|m| m.aim == Some((x, y, -1)));
            Some(on.map_or_else(|| self.stand(x, y, Live::who(now, undead, id), 11, 6.0).0, ends))
        };
        let (free, way) = (|a: P, b: P| walls.free(a, b), |a: P, b: P| walls.way(a, b));
        let near = |(undead, id): (bool, u32)| {
            let f = if undead { &now.undead } else { &now.people };
            if f.at.get(id as usize).is_some_and(|a| *a < -1) {
                1.9
            } else {
                1.0
            }
        };
        let window = |own: P, to: P, taken: &[P]| {
            let (o, floor) = walls.within(own)?;
            let s = &o.storeys[floor];
            s.window(&o.lot, o.lot.inward(own.0, own.1), o.lot.inward(to.0, to.1), &|q| {
                let q = o.lot.outward(q);
                taken.iter().all(|t| dist(*t, q) > 0.5)
            })
            .map(|q| o.lot.outward(q))
        };
        let comes = |(undead, id): (bool, u32)| {
            let f = if undead { &now.undead } else { &now.people };
            let (k, o) = (id as usize, open.as_ref());
            o.is_some_and(|o| f.at.get(k) == Some(&(o.b as i32)) && o.floor(f.floor[k]) == self.inside.floor)
        };
        let about = || {
            let idle = |m: &Mover| !m.moving && m.left.is_none() && m.trip.as_ref().is_none_or(|t| t.stroll);
            let guests = self.inside.guests.iter();
            let within = guests.map(|g| ((g.kind == Kind::Undead, g.m.id), g.m.at, g.how == How::Up && idle(&g.m)));
            let out = |c: &Crowd, undead| c.all.iter().map(|m| ((undead, m.id), m.at, idle(m))).collect::<Vec<_>>();
            within.chain(out(&self.people, false)).chain(out(&self.undead, true)).collect()
        };
        let front = (e.yaw.sin(), -e.yaw.cos());
        let prone = |z: u32| now.undead.s.get(z as usize).is_some_and(|s| crawls(*s));
        let (free, way, near) = (&free, &way, &near);
        let ground = Ground { free, way, near, comes: &comes, window: &window, about: &about, crawls: &prone, front };
        fights.begin(self.beat, &|c| self.fought_near(c, e), &spot, &ground);
        self.fights = fights;
    }

    /// When one of the undead turns to the noise that the engine has it go after (a moment after the gun flashes), where that was made, and whether
    /// it goes there in this tick still. That place comes from the engine, whether or not it is in view.
    fn hears(&self, now: &Snap, id: u32) -> Option<(f32, P, bool)> {
        let of = |all: &[Heard]| all.binary_search_by_key(&id, |h| h.z).ok().map(|k| all[k]);
        let (h, goes) = of(&now.startled).map(|h| (h, true)).or_else(|| of(&now.turned).map(|h| (h, false)))?;
        let (begins, fires) = self.fights.noise(&h).unwrap_or((0.0, None));
        let begins = begins.min(ENDS);
        let own = begins + 0.03 + 0.5 * h.after * (1.0 - begins);
        // (each at a moment of its own, and none before the gun flashes)
        let from = fires.map_or(own, |f| own.max(f + 0.01 + 0.04 * h.after));
        Some((self.beat.came + self.beat.lasts * from, (h.x, h.y), goes))
    }

    /// One of the undead that the engine has hear a shot turns to where it came from, each after a moment of its
    /// own, unless it is on its way or in a fight.
    fn heed(&self, m: &mut Mover, now: &Snap, dt: f32) {
        let b = self.beat;
        if m.moving && m.trip.as_ref().is_some_and(|t| !t.stroll) || self.fights.busy((true, m.id)) {
            return;
        }
        let Some((from, at, goes)) = self.hears(now, m.id) else { return };
        // (the shot can come later than it seemed: whoever is waited for in that fight has only just come)
        if let Some(t) = m.trip.as_mut().filter(|t| goes && !t.stroll && b.time < t.t0) {
            let waits = (from + looks(b) - t.t0).max(0.0);
            (t.t0, t.t1) = (t.t0 + waits, t.t1 + waits);
        }
        let sets_out = m.trip.as_ref().filter(|t| !t.stroll).map(|t| t.t0);
        // (one that has walked already looks there from where it got to, until it sets out in the next tick)
        let until = if goes { sets_out.unwrap_or(from + HEEDS.2) } else { b.came + b.lasts };
        if b.time < from || b.time > until {
            return;
        }
        if sets_out.is_none() {
            (m.trip, m.home) = (None, m.at);
            m.rest = m.rest.max(b.time + 1.0);
        }
        m.heeds = true;
        let to = (at.1 - m.at.1).atan2(at.0 - m.at.0);
        m.heading += turn(m.heading, to).clamp(-4.5 * dt, 4.5 * dt);
    }

    /// What can be heard within `reach` m of a place since the picture was last listened to: five numbers each, what,
    /// where it is (x, y), how much of it there is, and of whom. First what happened in the meantime, each once: a
    /// shot (1), of a long gun (2), a blow at one of the undead (3) or at somebody living (4), a building that was
    /// broken into (5), a wreck (6). Then who is about now: the undead (10; 1 while they walk), people on foot (11; how
    /// fast), cars on their way (12; how fast). It only reads what is there to be seen.
    pub fn heard(&mut self, ear: P, reach: f32) -> Vec<f32> {
        let mut out = vec![];
        let since = (self.beat.time - self.ears.0).clamp(0.0, 1.0);
        self.ears.0 = self.beat.time;
        let near = |p: P| dist(p, ear) < reach;
        for (m, _) in self.fights.moments(self.beat, since) {
            let house = m.from.map(|(b, _)| (self.land.lots[b as usize].x, self.land.lots[b as usize].y));
            let what = match m.cue {
                Cue::Flash(Arm::Handgun) => 1.0,
                Cue::Flash(_) => 2.0,
                Cue::Blow(deed, _) if deed != sim_core::tick::blows::Deed::Shot => {
                    if m.of.0 {
                        3.0
                    } else {
                        4.0
                    }
                }
                _ => continue,
            };
            let at = if what < 3.0 { house.or_else(|| self.fights.seen(m.by)) } else { self.fights.seen(m.of) };
            if let Some(p) = at.filter(|p| near(*p)) {
                out.extend([what, p.0, p.1, 1.0, m.by.1 as f32]);
            }
        }
        if let Some(now) = self.now.clone() {
            let upto = self.known(&now);
            // (whoever begins to listen has not heard what was before)
            let from = if self.ears.1 == usize::MAX || self.ears.1 > upto { upto } else { self.ears.1 };
            for m in now.marks.since(from).into_iter().take(upto - from) {
                let what = match m.what {
                    What::Breached => 5.0,
                    What::Crashed => 6.0,
                    _ => continue,
                };
                if near((m.x, m.y)) {
                    out.extend([what, m.x, m.y, f32::from(m.n), m.b as f32]);
                }
            }
            self.ears.1 = upto;
        }
        let of = |kind: Kind| match kind {
            Kind::Undead => Some((10.0, &self.undead, 10)),
            Kind::Person => Some((11.0, &self.people, 6)),
            Kind::Car => Some((12.0, &self.drives, 3)),
            _ => None,
        };
        for kind in [Kind::Undead, Kind::Person, Kind::Car] {
            let Some((what, crowd, most)) = of(kind) else { continue };
            // (those in the building that is open are its guests and not of the crowd in the street)
            let guest = |id: u32| self.inside.guests.iter().find(|g| g.kind == kind && g.m.id == id).map(|g| &g.m);
            let mut all: Vec<(f32, P, u32, f32)> = self
                .hits
                .iter()
                .filter(|h| h.kind == kind && !h.down)
                .map(|h| {
                    let m = if h.b >= 0 { guest(h.id) } else { crowd.get(h.id) }.filter(|m| m.moving);
                    let trip = |m: &Mover| m.trip.as_ref().map_or(1.2, |t| t.track.long() / (t.t1 - t.t0).max(0.1));
                    let fast = m.map_or(0.0, |m| if kind == Kind::Undead { 1.0 } else { trip(m) });
                    (dist(h.at, ear), h.at, h.id, fast)
                })
                .filter(|h| h.0 < reach && (kind == Kind::Undead || h.3 > 0.0))
                .collect();
            all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
            for (_, at, id, fast) in all.into_iter().take(most) {
                out.extend([what, at.0, at.1, fast, id as f32]);
            }
        }
        out
    }

    /// Minutes since rain fell on the county, as far as one has seen; none if it has not.
    pub fn rain(&self) -> Option<f32> {
        let now = self.now.as_ref()?;
        let upto = self.known(now) as u32;
        let last = self.scars.as_ref()?.storm(upto)?;
        Some((now.tick as f32 - last as f32) * 5.0)
    }

    /// How a place fares by its homes (`Scars::life`).
    pub fn life(&self, at: P) -> Option<f32> {
        let now = self.now.as_ref()?;
        self.scars.as_ref()?.life(now, at, self.known(now))
    }

    /// Where somebody has just fired, and how long ago, s.
    fn shots(&self) -> Vec<(P, f32)> {
        let all = self.fights.moments(self.beat, 1.6).filter(|(m, _)| matches!(m.cue, Cue::Flash(_)));
        all.filter_map(|(m, ago)| {
            let house = m.from.map(|(b, _)| (self.land.lots[b as usize].x, self.land.lots[b as usize].y));
            Some((house.or_else(|| self.fights.seen(m.by))?, ago))
        })
        .collect()
    }

    /// The fire of what is shot, its light by night, and the blood where something lands.
    fn flash(&mut self, e: Eye) {
        if e.ppm < FIGURES_FROM {
            return;
        }
        let mut puffs = vec![];
        let mut lit: Vec<P> = vec![];
        for (m, ago) in self.fights.moments(self.beat, 0.4).collect::<Vec<_>>() {
            let Some(to) = self.fights.seen(m.of) else { continue };
            let level = self.inside.plan.as_ref().filter(|o| o.lot.holds(to.0, to.1, 0.3));
            let level = level.map_or(0.0, |o| o.level(self.inside.floor));
            if let Cue::Blood(last) = m.cue {
                // (out of the wound, away from what made it)
                let lies = self.fights.doing(m.of).is_some_and(|d| matches!(d.0, Doing::Writhe | Doing::Down));
                let high = if lies { 0.3 } else { 1.05 };
                puffs.push(([to.0, to.1, level + high], 4.0, ago / 0.4, if last { 1.15 } else { 0.75 }));
                continue;
            }
            if m.cue == Cue::Dust {
                // (a little beyond them, to one side: where it went is not known)
                let Some(p) = self.fights.seen(m.by).filter(|p| dist(*p, to) > 0.5) else { continue };
                let (l, side) = (dist(p, to), 0.7 * (dice(m.by.1 ^ m.of.1, 415) - 0.5));
                let (u, v) = ((to.0 - p.0) / l, (to.1 - p.1) / l);
                let q = (to.0 + u * 0.9 - v * side, to.1 + v * 0.9 + u * side);
                if self.sees(p, q) {
                    puffs.push(([q.0, q.1, level + 0.25], 6.0, ago / 0.4, 0.6));
                }
                continue;
            }
            let Cue::Flash(arm) = m.cue else { continue };
            // where the barrel ends: before them, or before the wall of the house they fire from
            let (from, body, high) = match (m.from, self.fights.seen(m.by)) {
                (Some((b, floor)), _) => {
                    let lot = self.land.lots[b as usize];
                    let (u, v) = lot.inward(to.0, to.1);
                    let k = (lot.w / 2.0 / u.abs().max(0.1)).min(lot.d / 2.0 / v.abs().max(0.1)).min(1.0);
                    let side = 0.6 * (lot.w.min(lot.d)) * (dice(m.by.1, 410) - 0.5);
                    let along = if lot.w / 2.0 / u.abs().max(0.1) < lot.d / 2.0 / v.abs().max(0.1) {
                        (0.0, side)
                    } else {
                        (side, 0.0)
                    };
                    let at = (u * k * 1.02 + along.0, v * k * 1.02 + along.1);
                    let at = (
                        at.0.clamp(-lot.w / 2.0 - 0.2, lot.w / 2.0 + 0.2),
                        at.1.clamp(-lot.d / 2.0 - 0.2, lot.d / 2.0 + 0.2),
                    );
                    (lot.outward(at), lot.outward(at), 1.5 + 2.8 * f32::from(floor))
                }
                (None, Some(p)) => {
                    let l = dist(p, to).max(0.1);
                    let reach = if arm == Arm::Handgun { 0.62 } else { 0.86 };
                    let end = (p.0 + (to.0 - p.0) / l * reach, p.1 + (to.1 - p.1) / l * reach);
                    (end, p, level + if arm == Arm::Handgun { 1.28 } else { 1.38 })
                }
                _ => continue,
            };
            if ago < 0.10 {
                let size = if arm == Arm::Shotgun { 0.85 } else { 0.62 };
                puffs.push(([from.0, from.1, high], 3.0, ago / 0.10, size));
                // (the round itself, on its way there: not through a wall, for the engine knows nothing of
                // how they saw one another)
                let sees = self.sees(body, to);
                self.rounds.push((body, to, sees));
                if sees {
                    let p = mix(from, to, (ago / 0.10).clamp(0.12, 0.95));
                    puffs.push(([p.0, p.1, high + (level + 1.1 - high) * ago / 0.10], 5.0, 0.0, 0.13));
                }
            }
            // (never a flicker: at most three lights in a second, and one at a time in one place)
            let since = e.time - ago - self.lit;
            if ago < 0.16
                && e.night > 0.05
                && (since.abs() < 0.05 || !(-0.05..0.34).contains(&since))
                && lit.iter().all(|l| dist(*l, from) > 6.0)
            {
                self.lit = e.time - ago;
                lit.push(from);
                self.light(from, 7.5, [1.0, 0.82, 0.52], 0.8 * e.night * (1.0 - ago / 0.16));
            }
        }
        if let Some(s) = &mut self.scars {
            for (p, how, age, size) in puffs {
                super::scars::put_puff(&mut s.drawn.puffs, (p[0], p[1]), p[2], how, age, 1.0, size);
            }
        }
    }

    /// Whether no wall is between two places: of a building, or in the one that is open.
    fn sees(&self, a: P, b: P) -> bool {
        let mut hit = vec![];
        self.land.between(a, b, -0.1, &mut hit);
        let open = self.inside.plan.as_ref();
        hit.iter().all(|k| {
            open.filter(|o| o.b == *k).is_some_and(|o| {
                o.storeys[self.inside.floor].sees(&o.lot, o.lot.inward(a.0, a.1), o.lot.inward(b.0, b.1))
            })
        })
    }

    /// What happened on the floor that is open.
    fn stains(&mut self, now: &Snap, upto: usize) {
        let (Some(p), Some(s)) = (self.inside.plan.clone(), &mut self.scars) else { return };
        let lie: Vec<(u32, P)> =
            self.inside.seen().iter().filter(|v| v.dead && v.kind == Kind::Person).map(|v| (v.id, v.at)).collect();
        let mut out = std::mem::take(&mut s.drawn);
        s.indoors(&mut out, &p, self.inside.floor, now, upto, &lie);
        s.drawn = out;
    }

    /// The floor somebody is on in a building.
    pub fn floor(&self, kind: Kind, id: i64) -> Option<i8> {
        let (now, k) = (self.now.as_ref()?, usize::try_from(id).ok()?);
        let f = if kind == Kind::Undead { &now.undead } else { &now.people };
        f.floor.get(k).copied().filter(|_| kind != Kind::Car && f.at[k] >= 0)
    }

    /// How high somebody in the open building is, m: the floor they are on.
    pub fn high(&self, kind: Kind, id: i64) -> Option<f32> {
        self.hits.iter().find(|h| h.kind == kind && i64::from(h.id) == id && h.b >= 0).map(|h| h.high)
    }

    /// A few steps about where they belong, and not into anything.
    fn stroll(&self, m: &mut Mover, undead: bool, lies: bool, b: Beat) {
        let time = b.time;
        m.strolls += 1;
        let salt = m.id ^ m.strolls.wrapping_mul(7919);
        let reach = match () {
            _ if m.wall.is_some() => 0.5,
            _ if undead => 2.8,
            _ => 1.6,
        };
        for t in 0..3 {
            let to = (
                m.home.0 + (dice(salt, 49 + t * 2) - 0.5) * 2.0 * reach,
                m.home.1 + (dice(salt, 50 + t * 2) - 0.5) * 2.0 * reach,
            );
            let l = dist(m.at, to);
            let mut hit = vec![];
            self.land.between(m.at, to, 0.4, &mut hit);
            if l < 0.4 || !hit.is_empty() {
                continue;
            }
            let v = b.quick()
                * match () {
                    _ if lies => 0.08,
                    _ if undead => 0.18 + 0.15 * dice(m.id, 92),
                    _ => 0.45,
                };
            m.trip = Some(Trip {
                track: Track::new(vec![m.at, to]),
                t0: time,
                t1: time + l / v,
                hidden: false,
                appears: false,
                vanishes: false,
                stroll: true,
                wheels: false,
                starts: false,
            });
            return;
        }
        m.rest = time + 12.0 / b.quick();
    }

    /// Which of the lights somebody has about them, if the player asked for it: 0 the undead, 1 those among
    /// them who are more than that, 2 the living (and whoever is bitten is one of them: nothing is told).
    fn made_out(&self, undead: bool, now: &Snap, k: usize) -> Option<usize> {
        let f = if undead { &now.undead } else { &now.people };
        let which = match () {
            _ if !undead => 2,
            _ if now.variant.get(k).is_some_and(|v| *v > 0) => 1,
            _ => 0,
        };
        (self.made_out[which] && f.s[k] & (state::DEAD | state::GONE) == 0).then_some(which)
    }

    /// A light about whoever is in a building that is closed, where they might stand.
    fn glow_inside(&mut self, now: &Snap, e: Eye) {
        if self.made_out == [false; 3] || e.ppm < GLOWS_FROM {
            return;
        }
        let open = self.inside.building().map_or(-1, |b| b as i32);
        let mut all: Vec<(bool, usize, usize)> = vec![];
        for (undead, f, crowd) in [(true, &now.undead, &self.undead), (false, &now.people, &self.people)] {
            for k in (0..f.at.len()).filter(|&k| f.at[k] >= 0 && f.at[k] != open && e.sees(f.x[k], f.y[k], 40.0)) {
                // (who is still on the way in has theirs already)
                if let Some(which) = self.made_out(undead, now, k).filter(|_| crowd.find(k as u32).is_none()) {
                    all.push((undead, k, which));
                }
            }
        }
        let keep = MOST as f32 / all.len().max(1) as f32;
        for (undead, k, which) in all {
            let id = k as u32;
            let f = if undead { &now.undead } else { &now.people };
            let who = Live::who(now, undead, id);
            if keep < 1.0 && dice(id, 33) > keep {
                self.shown.left_out += 1;
                continue;
            }
            let lot = &self.land.lots[f.at[k] as usize];
            let spot = |salt: u32, size: f32| (dice(who, salt) - 0.5) * (size - 1.6).max(0.4);
            let at = lot.outward((spot(71, lot.w), spot(72, lot.d)));
            let high = 3.0 * f32::from(f.floor.get(k).copied().unwrap_or(0).max(0));
            let folk = self.map.folk.get(who as usize).copied().unwrap_or_else(|| Folk::stranger(who));
            let cell = if e.ppm < FIGURES_FROM {
                -1.0
            } else {
                f32::from(folk.body) * pose::PICTURES * 8.0 + (dice(who, 73) * 8.0).floor()
            };
            self.glow(at, high, folk.size, cell, which, 0.0);
        }
    }

    /// How high off the ground somebody is who comes by `at`: over a fence that is in their way, or not at all.
    pub fn over(&self, at: P, heading: f32) -> f32 {
        const BEFORE: f32 = 0.9;
        let (s, c) = heading.sin_cos();
        let mut high = 0.0f32;
        for &(p, q, h) in self.fences.values().flatten() {
            if (p.0 - at.0).abs() > 4.0 || (p.1 - at.1).abs() > 4.0 {
                continue;
            }
            let (u, v) = (q.0 - p.0, q.1 - p.1);
            let long = u.hypot(v);
            let along = ((at.0 - p.0) * u + (at.1 - p.1) * v) / long;
            let off = ((at.0 - p.0) * v - (at.1 - p.1) * u) / long;
            // (who walks along it stays on the ground)
            let across = ((c * v - s * u) / long).abs();
            if (-0.1..=long + 0.1).contains(&along) && off.abs() < BEFORE && across > 0.3 {
                high = high.max(h * 0.8 * (1.0 - (off / BEFORE).powi(2)));
            }
        }
        high
    }

    fn glow(&mut self, at: P, high: f32, size: f32, cell: f32, which: usize, gone: f32) {
        Live::put(&mut self.glows, at, 0.0, size, [0.0; 4], [cell, which as f32, 0.0, gone]);
        raise(&mut self.glows, 0, high);
    }

    #[allow(clippy::too_many_arguments)]
    fn figure(&mut self, kind: Kind, now: &Snap, id: u32, at: P, heading: f32, p: f32, gone: f32, e: Eye) {
        let undead = kind == Kind::Undead;
        let s = if undead { now.undead.s[id as usize] } else { shown(now.people.s[id as usize], self.dev) };
        let mark = if self.chosen == Some((kind, id.into())) { 1.0 } else { 0.0 };
        let light = self.made_out(undead, now, id as usize).filter(|_| e.ppm >= GLOWS_FROM);
        if let Some(which) = light.filter(|_| e.ppm < FIGURES_FROM) {
            self.glow(at, 0.0, 1.0, -1.0, which, gone);
        }
        if e.ppm < DOTS_TO {
            // a dot, the same on the screen however far (and fading as they themselves are there to be seen)
            let how = match () {
                _ if undead => 1.0,
                _ if s & state::INFECTED != 0 => 2.0,
                _ => 0.0,
            };
            // (the living have none where the whole county is in view, and those who lie dead have none at all)
            let near = part(e.ppm, FIGURES_FROM, DOTS_TO);
            let far = if undead || mark > 0.0 { 0.0 } else { 1.0 - part(e.ppm, COUNTY_TO, 1.4 * COUNTY_TO) };
            if s & state::DEAD == 0 || near == 0.0 {
                let gone = gone.max(near).max(far) * 0.98;
                Live::put(&mut self.figures, at, 0.0, 1.0, [0.0; 4], [-1.0, how, mark, gone]);
            }
            if e.ppm < FIGURES_FROM {
                return;
            }
        }
        let folk = if undead {
            let who = now.was.get(id as usize).copied().unwrap_or(-1);
            usize::try_from(who).ok().and_then(|w| self.map.folk.get(w)).copied().unwrap_or_else(|| Folk::stranger(id))
        } else {
            self.map.folk.get(id as usize).copied().unwrap_or_else(|| Folk::stranger(id))
        };
        // the side they show to the camera: 0 is towards it, and on round by eighths
        let deep = self.era && self.land.refined && e.ppm > BODIES_FROM;
        let (plain, round) = if deep { (p, false) } else { pose::plain(p.floor()) };
        let p = if deep { p } else { plain };
        let toward = if round { heading + std::f32::consts::PI } else { heading } - e.yaw + std::f32::consts::FRAC_PI_2;
        let side = (-toward / std::f32::consts::FRAC_PI_4).round().rem_euclid(8.0);
        let (p, exact) = (p.floor(), p);
        let row = f32::from(folk.body) * pose::PICTURES + plain;
        let blood = match () {
            _ if undead => 0.45 + 0.55 * dice(id, 52),
            _ if pose::CORPSE.contains(&p) || p >= pose::WRITHE && pose::lies(p) => 0.9,
            _ if pose::gait(p) == pose::BUCKLE => 0.7,
            _ if s & state::INFECTED != 0 => 0.35,
            _ => 0.0,
        };
        let c = [folk.skin, folk.hair, folk.top, folk.bottom].map(f32::from);
        // (whether they are undead and as what kind of them, and how much there is not of them, in one number)
        let variant = now.variant.get(id as usize).copied().filter(|_| undead).unwrap_or(0);
        let how = if undead { 2.0 + 2.0 * f32::from(variant) } else { 0.0 } + gone * 0.98;
        let size = folk.size * if variant == BRUTE { 1.32 } else { 1.0 };
        if mark > 0.0 {
            self.portrait = Some((row * 8.0 + side, size));
        }
        // (dead, or crawling, or in bed)
        let lies = pose::lies(p);
        if deep {
            if lies {
                self.under(at, heading, (1.95 * size, 0.95 * size), 0.50 * (1.0 - gone), e);
            } else {
                self.under(at, e.yaw, (0.72 * size, 0.62 * size), 0.62 * (1.0 - gone), e);
            }
            let light = light.filter(|_| gone != TRAIL_FAINT).map_or(0.0, |w| 1.0 + w as f32);
            let (a, b, t) = self.turned((undead, id), exact, gone == TRAIL_FAINT, e.time);
            let to = &mut self.bodies[usize::from(folk.model)];
            Live::put(
                to,
                at,
                heading + std::f32::consts::FRAC_PI_2,
                size,
                c,
                [f32::from(folk.model), blood, mark, how],
            );
            let n = to.len() - FLOATS;
            (to[n + 1], to[n + 9], to[n + 4], to[n + 6]) = (a, b, t, light);
            self.last_body = Some((usize::from(folk.model), n));
            return;
        }
        self.last_body = None;
        if lies {
            // (the picture of one who lies there has its middle half a meter beyond the place)
            let up = 0.50 * size;
            let at = (at.0 - e.yaw.sin() * up, at.1 + e.yaw.cos() * up);
            self.under(at, heading, (1.95 * size, 0.95 * size), 0.50 * (1.0 - gone), e);
        } else {
            self.under(at, e.yaw, (0.80 * size, 0.58 * size), 0.62 * (1.0 - gone), e);
        }
        // (a figure that only trails behind somebody who runs has none)
        if let Some(which) = light.filter(|_| gone != TRAIL_FAINT) {
            self.glow(at, 0.0, size, row * 8.0 + side, which, gone);
        }
        Live::put(&mut self.figures, at, 0.0, size, c, [row * 8.0 + side, blood, mark, how]);
    }

    /// The one drawn last, on an upper floor.
    fn lift(&mut self, high: f32) {
        if let Some((k, n)) = self.last_body {
            self.bodies[k][n + 7] = high;
        }
    }

    /// Between which two poses somebody is, and how far. `p`: the pose, and within a gait how far to the next.
    fn turned(&mut self, who: (bool, u32), p: f32, trail: bool, time: f32) -> (f32, f32, f32) {
        let (now, next) = pose::next(p);
        if trail {
            return (now, next, p.fract());
        }
        // (a blow or a shot is over in a moment)
        let takes = match pose::gait(now) {
            pose::RIFLE.. if [pose::BUCKLE, pose::SUPINE, pose::WRITHE, pose::FEED].contains(&pose::gait(now)) => 0.2,
            71.0..106.0 => 0.10,
            106.0.. => 0.14,
            _ => 0.24,
        };
        let t = self.turns.entry(who).or_insert(Turn { from: now, to: now, since: time - 9.0, seen: time });
        t.seen = time;
        if pose::gait(t.to) != pose::gait(now) {
            // (who fell over backwards lies the same, and is only drawn from the other end now)
            let same = pose::gait(t.to) == pose::SUPINE && (pose::BACK.contains(&now));
            *t = Turn { from: t.to, to: now, since: if same { time - 9.0 } else { time }, seen: time };
        }
        // (from whichever it is nearer to, when something else comes)
        t.to = if p.fract() > 0.5 { next } else { now };
        let far = (time - t.since) / takes;
        if (0.0..1.0).contains(&far) {
            return (t.from, now, far);
        }
        (now, next, p.fract())
    }

    /// The ground is dark under whatever stands on it: `size` m along `angle` and across.
    fn under(&mut self, at: P, angle: f32, size: P, how: f32, e: Eye) {
        if !self.land.refined
            || e.ppm < 4.0
            || self.inside.plan.is_some() && self.land.house_at(at.0, at.1, 0.0).is_some()
        {
            return;
        }
        let (s, c) = angle.sin_cos();
        self.contacts.extend_from_slice(&[
            c * size.0,
            0.0,
            s * size.1,
            at.0,
            0.0,
            1.0,
            0.0,
            0.0,
            -s * size.0,
            0.0,
            c * size.1,
            -at.1,
            f32::from(u8::from(size.0 > 3.0)),
            1.0,
            1.0,
            how,
            0.0,
            0.0,
            0.0,
            0.0,
        ]);
    }

    fn light(&mut self, at: P, r: f32, c: [f32; 3], how: f32) {
        // (a flat picture of the ground, south down)
        self.lights.extend_from_slice(&[
            r * 2.0,
            0.0,
            0.0,
            at.0,
            0.0,
            r * 2.0,
            0.0,
            -at.1,
            c[0] * how,
            c[1] * how,
            c[2] * how,
            1.0,
        ]);
    }

    /// The light of what burns, never quite still.
    fn blaze(&mut self, e: Eye) {
        let at: Vec<(P, f32)> = self.scars().fires().map(|l| ((l.x, l.y), l.w.max(l.d))).collect();
        for (p, r) in at {
            let k = 0.85 + 0.1 * (e.time * 9.0).sin() + 0.08 * (e.time * 23.0 + p.0).sin();
            self.light(p, r + 26.0, [1.0, 0.46, 0.16], 1.0 * k * e.night);
        }
    }

    fn shine(&mut self, now: &Snap, e: Eye) {
        let on = |b: i32| match usize::try_from(b) {
            Ok(b) => now.houses.get(b * 4).is_some_and(|h| h & (house::POWER) != 0),
            Err(_) => false,
        };
        for r in self.inside.lit(now, self.inside.plan.as_ref().is_some_and(|p| self.left_on(now, p.b as usize))) {
            // (a room is lit to its walls: `lamp.gdshader` knows it by the last number)
            let angle = self.inside.plan.as_ref().map_or(0.0, |p| p.lot.angle);
            let (s, c) = angle.sin_cos();
            let k = 0.92 * e.night;
            self.lights.extend_from_slice(&[
                c * r.w,
                -s * r.d,
                0.0,
                r.at.0,
                -s * r.w,
                -c * r.d,
                0.0,
                -r.at.1,
                r.light[0] * k,
                r.light[1] * k,
                r.light[2] * k,
                if self.land.refined { 0.25 } else { 0.5 },
            ]);
        }
        self.halos.clear();
        let mut lit = vec![];
        let mut seen: std::collections::HashSet<(i32, i32)> = Default::default();
        for l in self.lamps.values().flatten() {
            // (a far square and a near one both know the same lamp)
            if e.sees(l.x, l.y, 14.0) && on(l.b) && seen.insert(((l.x * 2.0) as i32, (l.y * 2.0) as i32)) {
                lit.push((l.x, l.y));
            }
        }
        let keep = (MOST_LAMPS as f32 / lit.len().max(1) as f32).min(1.0);
        for at in lit {
            if keep == 1.0 || dice((at.0 * 8.0) as u32 ^ ((at.1 * 8.0) as u32).rotate_left(16), 33) < keep {
                // (refined: each in a pool of its own, with dark between them)
                let (r, how) = if self.land.refined { (10.0, 0.98) } else { (12.5, 0.80) };
                if self.era {
                    self.light(at, 12.5 / keep.sqrt(), [1.0, 0.60, 0.24], 1.05 * e.night);
                    if e.ppm > HALOS_FROM {
                        super::scars::put_puff(&mut self.halos, at, 0.0, 8.0, 0.0, e.night, 5.9);
                        super::scars::put_puff(&mut self.halos, at, 5.85, 7.0, 0.0, e.night, 4.6);
                    }
                    continue;
                }
                self.light(at, r / keep.sqrt(), [1.0, 0.74, 0.40], how * e.night);
            }
        }
        let size = (e.x1 - e.x0).max(e.y1 - e.y0);
        let near = self.map.houses_in(e.x0, e.y0, size);
        let keep = (3.0 * MOST_LAMPS as f32 / near.len().max(1) as f32).min(1.0);
        self.blaze(e);
        for b in near {
            if dice(b, 34) > keep {
                continue;
            }
            let how = self.shines(now, b as usize);
            if how == 0.0 {
                continue;
            }
            let lot = self.land.lots[b as usize];
            if !e.sees(lot.x, lot.y, 25.0) {
                continue;
            }
            let (s, c) = lot.angle.sin_cos();
            let v = -lot.d / 2.0 - 2.0;
            let r = lot.w.max(lot.d) * 0.62 + 3.5;
            if self.era && matches!(self.map.houses[b as usize].kind, 4..=9 | 17 | 18) {
                // (tubes behind a wide window: cold, and strongest right before it)
                let at = (lot.x - v * s, lot.y + v * c);
                self.light(at, r.min(15.0), [0.60, 1.0, 0.80], (0.38 + 0.45 * how) * e.night);
                continue;
            }
            self.light((lot.x - v * s, lot.y + v * c), r.min(17.0), [1.0, 0.68, 0.34], (0.30 + 0.4 * how) * e.night);
        }
    }

    /// How much of a building is lit, the light that somebody left on included.
    fn shines(&self, now: &Snap, b: usize) -> f32 {
        let how = glow(now, b, self.map.houses[b].kind);
        if how == 0.0 && self.left_on(now, b) {
            0.35
        } else {
            how
        }
    }

    /// Whether a light burns in a home that was left in a hurry, with nobody in it, living or dead or hiding.
    fn left_on(&self, now: &Snap, b: usize) -> bool {
        let Some(h) = now.houses.get(b * 4..b * 4 + 4) else { return false };
        h[0] & (house::POWER | house::GENERATOR) != 0
            && h[0] & DARK == 0
            && h[1] == 0
            && self.scars().left_on(b, now.marks.len())
    }

    /// Four bytes a building for the shader: how it is, how much of it is lit, how badly it was
    /// hurt, and how far it is boarded up.
    pub fn states(&self) -> Vec<u8> {
        let Some(now) = &self.now else { return vec![] };
        let mut out = Vec::with_capacity(now.houses.len());
        for (b, h) in now.houses.as_chunks::<4>().0.iter().enumerate() {
            let how = self.shines(now, b);
            let (worn, hurt) = self.scars().wear(b, h, now.tick as i32);
            let bits = h[0] & (house::POWER | house::BREACHED | house::GENERATOR)
                | worn
                | if h[0] & DARK != 0 { 16 } else { 0 };
            // (of a house on fire nobody looks at the boards)
            let boards = now.boards.get(b).copied().unwrap_or(0);
            let boards = if worn & BURNT != 0 {
                if self.scars().burns(b) {
                    255
                } else {
                    0
                }
            } else {
                boards
            };
            out.extend([bits, (how * 255.0) as u8, hurt, boards]);
        }
        out
    }

    pub fn now(&self) -> Option<&Arc<Snap>> {
        self.now.as_ref()
    }

    /// The ground that each vehicle at rest takes, and whether it stands on a road.
    pub fn vehicles(&self) -> Vec<(Lot, bool)> {
        let Some(now) = &self.now else { return vec![] };
        let body = |(k, b): (usize, &Berth)| {
            let (long, wide) = models::SIZE[self.model(now, k)];
            (Lot { x: b.at.0, y: b.at.1, w: long, d: wide, angle: b.angle, ..self.land.lots[0] }, b.road)
        };
        self.berths[1].iter().enumerate().map(body).collect()
    }

    /// Who is drawn in the open building, and how.
    pub fn indoors(&self) -> Vec<Seen> {
        self.inside.seen()
    }

    /// Everyone and everything drawn, and where.
    pub fn seen(&self) -> impl Iterator<Item = (Kind, u32, P)> + '_ {
        self.hits.iter().map(|h| (h.kind, h.id, h.at))
    }

    /// One of the undead out of doors, as it is drawn: where it is, which way it looks, rad, and whether it is on its
    /// way or in a fight.
    pub fn stands(&self, id: u32) -> Option<(P, f32, bool)> {
        let m = self.undead.all.iter().find(|m| m.id == id)?;
        let busy = m.moving && m.trip.as_ref().is_some_and(|t| !t.stroll) || self.fights.busy((true, id));
        Some((m.at, m.heading, busy))
    }

    /// When one of the undead turns to what it heard in this tick, s.
    pub fn turns_at(&self, id: u32) -> Option<f32> {
        self.hears(self.now.as_ref()?, id).map(|h| h.0)
    }

    /// The person, undead or car drawn nearest to a place, within `reach` m.
    /// `up`: how that place moves for each meter one goes up along the line of sight.
    pub fn touch(&self, at: P, up: P, reach: f32) -> Option<(Kind, i64)> {
        let far = |h: &Hit| dist(h.at, (at.0 + up.0 * h.high, at.1 + up.1 * h.high));
        let rank = |h: &Hit| far(h) * if h.kind == Kind::Person { 0.6 } else { 1.0 };
        let mut near: Vec<&Hit> =
            self.hits.iter().filter(|h| far(h) <= if h.kind == Kind::Car { reach.max(2.0) } else { reach }).collect();
        near.sort_by(|a, b| rank(a).total_cmp(&rank(b)));
        for h in near {
            if h.kind == Kind::Car {
                let of = |s: &Snap| s.people.at.iter().position(|&a| a == -2 - h.id as i32);
                let who = self.now.as_deref().and_then(of);
                // (or who drove it, if both are still seen arriving)
                let came = || {
                    self.prev
                        .as_deref()
                        .and_then(of)
                        .filter(|&p| self.place(Kind::Person, p as i64).is_some_and(|q| dist(q.0, h.at) < TO_CAR))
                };
                let who = who.or_else(came);
                if let Some(p) = who {
                    return Some((Kind::Person, p as i64));
                }
                continue;
            }
            return Some((h.kind, h.id.into()));
        }
        None
    }

    /// How many of the undead that are up are within `r` m of somebody alive, and how near the nearest is, as far
    /// as one can see by now: where they are drawn, and of who is not in view where the last tick that has been
    /// shown to its end has them. Nothing of the tick that is still under way.
    pub fn beset(&self, p: i64, r: f32) -> (usize, f32) {
        let none = (0, f32::INFINITY);
        let (Ok(k), Some(now)) = (u32::try_from(p), &self.now) else { return none };
        let over = self.beat.time >= self.beat.came + self.beat.lasts;
        let s = self.prev.as_ref().filter(|_| !over).unwrap_or(now);
        let i = k as usize;
        if i >= s.people.x.len() || s.people.s[i] & (state::DEAD | state::GONE) != 0 {
            return none;
        }
        let near = |at: P, all: &mut dyn Iterator<Item = P>| {
            all.map(|q| dist(at, q)).filter(|d| *d <= r).fold(none, |n, d| (n.0 + 1, n.1.min(d)))
        };
        if let Some(h) = self.hits.iter().find(|h| h.kind == Kind::Person && h.id == k) {
            return near(h.at, &mut self.hits.iter().filter(|h| h.kind == Kind::Undead && !h.down).map(|h| h.at));
        }
        let up = |z: &usize| s.undead.s[*z] & (state::DEAD | state::GONE) == 0;
        let all = (0..s.undead.x.len()).filter(up);
        near((s.people.x[i], s.people.y[i]), &mut all.map(|z| (s.undead.x[z], s.undead.y[z])))
    }

    /// What belongs in the picture with somebody, the most needed first: themselves, those of the undead that are
    /// upon them, who fights at their side, and then whoever of `with` is about, the nearest first. Where they are
    /// drawn, nothing more. (The first number: how many are there for the danger, themselves among them.)
    pub fn scene(&self, p: i64, with: &[i64]) -> (usize, Vec<P>) {
        let (Ok(k), Some((own, _))) = (u32::try_from(p), self.place(Kind::Person, p)) else { return (0, vec![]) };
        let sorted = |mut of: Vec<P>, most: usize| {
            of.sort_by(|a, b| dist(own, *a).total_cmp(&dist(own, *b)));
            of.truncate(most);
            of
        };
        let mut out = vec![own];
        if self.hits.iter().any(|h| h.kind == Kind::Person && h.id == k) {
            let near = |h: &&Hit| dist(own, h.at) < UPON;
            let undead = self.hits.iter().filter(near).filter(|h| h.kind == Kind::Undead && !h.down);
            out.extend(sorted(undead.map(|h| h.at).collect(), 4));
            let beside = self.hits.iter().filter(near).filter(|h| h.kind == Kind::Person && h.id != k);
            let beside = beside.filter(|h| self.fights.against((false, k), (false, h.id)));
            out.extend(sorted(beside.map(|h| h.at).collect(), 3));
        }
        let danger = out.len();
        let others = with.iter().filter(|&&q| q != p).filter_map(|&q| self.place(Kind::Person, q));
        out.extend(sorted(others.map(|x| x.0).filter(|at| dist(own, *at) < ABOUT).collect(), 6));
        (danger, out)
    }

    /// Where someone or something is now, and the building or car they are in: -1 outdoors.
    pub fn place(&self, kind: Kind, id: i64) -> Option<(P, i32)> {
        let k = usize::try_from(id).ok()?;
        let now = self.now.as_ref()?;
        let hit = |kind: Kind, id: u32| self.hits.iter().find(|h| h.kind == kind && h.id == id).map(|h| h.at);
        let within = |kind: Kind, id: u32| self.hits.iter().find(|h| h.kind == kind && h.id == id).map_or(-1, |h| h.b);
        // (on its way out of view, or where it stands)
        let car = |id: u32| {
            let way = || self.drives.get(id).map(|m| m.at);
            hit(Kind::Car, id).or_else(way).or_else(|| self.berths[1].get(id as usize).map(|b| b.at))
        };
        match kind {
            Kind::Building => self.land.lots.get(k).map(|h| ((h.x, h.y), id as i32)),
            Kind::Town => self.map.towns.get(k).map(|t| ((t.x, t.y), -1)),
            Kind::Car => car(k as u32).map(|p| (p, -1)),
            Kind::Person | Kind::Undead => {
                let f = if kind == Kind::Person { &now.people } else { &now.undead };
                // (gone from the county, or never there)
                if k >= f.x.len() || f.s[k] & state::GONE != 0 || (f.x[k] == 0.0 && f.y[k] == 0.0) {
                    return None;
                }
                // (whoever is still seen falling is where they fall, also if they got up in the same tick)
                if let Some(p) = hit(kind, k as u32) {
                    return Some((p, within(kind, k as u32)));
                }
                if kind == Kind::Person && f.s[k] & state::DEAD != 0 {
                    if let Some(z) = now.was.iter().rposition(|&w| i64::from(w) == id) {
                        return self.place(Kind::Undead, z as i64);
                    }
                }
                let at = f.at[k];
                // on the way, in something or too far off to be drawn
                let crowd = if kind == Kind::Person { &self.people } else { &self.undead };
                // (or about to set out, still where they come from)
                let goes = |m: &&Mover| m.moving || m.trip.as_ref().is_some_and(|t| !t.stroll);
                if let Some(m) = crowd.get(k as u32).filter(|m| at >= -1 && goes(m)) {
                    // (in a car, that is seen on its way)
                    let hidden = m.trip.as_ref().is_some_and(|t| t.hidden);
                    let ride = self.ride.filter(|r| kind == Kind::Person && hidden && r.0 == id).and_then(|r| r.2);
                    if let Some((c, m)) = ride.and_then(|c| Some((c, self.drives.get(c)?))) {
                        return Some((m.at, -2 - c as i32));
                    }
                    return Some((m.at, if m.trip.as_ref().is_some_and(|t| t.hidden) { -2 } else { -1 }));
                }
                if at <= -2 {
                    return car((-2 - at) as u32).map(|p| (p, at));
                }
                if let Some(h) = usize::try_from(at).ok().and_then(|b| self.land.lots.get(b)) {
                    return Some(((h.x, h.y), at));
                }
                let who = Live::who(now, kind == Kind::Undead, k as u32);
                Some((self.stand(f.x[k], f.y[k], who, 11, 6.0).0, at))
            }
        }
    }
}

/// The last of `to` stands that high, m, if there was one put there since it had `had` numbers.
fn raise(to: &mut [f32], had: usize, high: f32) {
    if to.len() > had {
        let y = to.len() - FLOATS + 7;
        to[y] = high;
    }
}

/// What is drawn behind whoever crosses the screen faster than the eye follows: where, and which way.
/// It goes by what is seen: beside a camera that keeps up with them nobody is fast.
fn trail(m: &Mover, e: Eye, pan: Option<P>, drawn: &mut usize) -> Option<(P, f32)> {
    let (t, pan) = (m.trip.as_ref().filter(|t| !t.stroll && !t.hidden && e.time - TRAIL > t.t0)?, pan?);
    let was = t.at(e.time - TRAIL);
    let by = (m.at.0 - was.at.0 - pan.0 * TRAIL, m.at.1 - was.at.1 - pan.1 * TRAIL);
    let (s, c) = e.yaw.sin_cos();
    let seen = (by.0 * c + by.1 * s).hypot((by.1 * c - by.0 * s) * DEEP) * e.ppm / TRAIL;
    if seen < TRAIL_FROM || *drawn >= TRAILS {
        return None;
    }
    *drawn += 1;
    let back = (TRAIL_LONG[usize::from(t.wheels)] / by.0.hypot(by.1)).min(1.0);
    Some(((m.at.0 - by.0 * back, m.at.1 - by.1 * back), was.heading))
}

/// Whether a stretch of ground from one place to another touches what is in view.
fn crosses(e: &Eye, a: P, b: P, slack: f32) -> bool {
    a.0.min(b.0) <= e.x1 + slack
        && a.0.max(b.0) >= e.x0 - slack
        && a.1.min(b.1) <= e.y1 + slack
        && a.1.max(b.1) >= e.y0 - slack
}

/// Steps of a walk (six to two paces) a second that can be seen as steps: beyond, the paces get longer.
const STEPS: f32 = 21.0;

/// The row of the figures' picture: everyone stands, walks and beats on walls in their own way.
fn posture(m: &Mover, undead: bool, s: u8, act: i8, b: Beat) -> f32 {
    let own = dice(m.id, 51);
    // (what they do where they stand is quicker at a quicker pace too, but nobody flickers)
    let quick = (b.quick() / 3.5).clamp(0.6, 2.6);
    let two = |every: f32| ((b.time * quick / every + own * 9.0) as i64 % 2) as f32;
    // the legs go as far as the ground does
    let step = |stride: f32| {
        let v = m.trip.as_ref().map_or(1.0, Trip::speed);
        (m.walked / stride.max(v / STEPS) + own * 6.0).rem_euclid(6.0).min(5.999)
    };
    if undead {
        return match () {
            _ if crawls(s) => pose::CRAWL + if m.moving { step(0.3) % 2.0 } else { two(1.7) },
            _ if m.moving && act == 2 => pose::LURCH + step(0.19),
            _ if m.moving => pick(&pose::SHAMBLE, m.id, 53) + step(0.13),
            _ if m.wall.is_some() => {
                // not all of them all the time
                if dice(m.id ^ m.strolls, 54) < 0.72 {
                    pick(&pose::REACH, m.id ^ m.strolls, 55) + two(0.45 + 0.5 * own)
                } else {
                    pick(&pose::SLACK, m.id, 56) + two(1.6 + own)
                }
            }
            _ => pick(&pose::SLACK, m.id, 56) + two(1.4 + 1.5 * own),
        };
    }
    match act {
        // (in flight, luring them away, to somebody's rescue)
        5 | 16 | 30 if m.moving => pose::RUN + step(0.34),
        _ if m.moving => pose::WALK + step(0.24),
        // (between two bouts: hands up, and no blows at nothing)
        6 => pose::SHOVE,
        7 => pose::CROUCH,
        8 => pose::COWER,
        _ => pick(&pose::STAND, m.id ^ (m.strolls / 2), 57),
    }
}

/// s from one to the next of those who leave a building in the same tick, and the share of the tick that all of
/// them take at most.
const FILE: (f32, f32) = (0.4, 0.15);
/// How far something is from one end to the other, 0 to 1.
fn part(x: f32, from: f32, to: f32) -> f32 {
    ((x - from) / (to - from)).clamp(0.0, 1.0)
}

/// How many times as far as straight on somebody goes to keep to the roads.
const AROUND: f32 = 3.0;
/// The one kind of the undead that is larger than it was ([`Snap::variant`]).
const BRUTE: i8 = 1;
/// s that one of the undead looks to where it heard a shot before it sets out, or that share of a tick, and for
/// how long at least it does if it goes nowhere.
const HEEDS: (f32, f32, f32) = (0.9, 0.04, 2.5);

/// How long one of them looks to where a shot was fired before it sets out for it, s.
fn looks(b: Beat) -> f32 {
    HEEDS.0.min(HEEDS.1 * b.lasts)
}

/// How far off one of the undead who stands about turns to a shot, m. (The engine lets it carry 1,500 m, and those
/// who hear it set out for it in the next tick.)
const HARKS: f32 = 150.0;
/// The same for one of the living: no more than a look over there, before what the engine has them do about it.
const LOOKS: f32 = 40.0;

/// Somebody who stands about turns to where a shot was fired, each in its own time.
fn hark(m: &mut Mover, shots: &[(P, f32)], carries: f32, dt: f32) {
    if m.trip.as_ref().is_some_and(|t| !t.stroll) {
        return;
    }
    let after = 0.12 + 0.6 * dice(m.id, 416);
    let heard = shots.iter().filter(|s| s.1 > after && dist(s.0, m.at) < carries);
    let Some((at, _)) = heard.min_by(|a, b| a.1.total_cmp(&b.1)) else { return };
    m.trip = None;
    m.home = m.at;
    m.rest += dt;
    let to = (at.1 - m.at.1).atan2(at.0 - m.at.0);
    m.heading += turn(m.heading, to).clamp(-3.5 * dt, 3.5 * dt);
}

/// A way that comes close by `q` and goes on, as far as arm's length before it. Nothing, if it does not.
fn short_of(way: &[P], q: P) -> Option<Vec<P>> {
    const STOPS: f32 = 1.5;
    let end = dist(*way.last()?, q);
    let mut out = vec![*way.first()?];
    for w in way.windows(2) {
        let n = (dist(w[0], w[1]) / 0.25).ceil().max(1.0) as usize;
        for k in 1..=n {
            let t = k as f32 / n as f32;
            let p = (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t);
            // (as near as it gets to them, or near enough)
            let (was, far) = (dist(out[out.len() - 1], q), dist(p, q));
            if was < 2.0 * STOPS && (was <= STOPS || far > was) {
                return (end > was + 1.0 && out.len() > 1).then_some(out);
            }
            if k < n {
                out.push(p);
            }
        }
        out.push(w[1]);
    }
    None
}

/// Where somebody will be who is on the way, or is.
fn ends(m: &Mover) -> P {
    let way = m.trip.as_ref().filter(|t| !t.stroll);
    way.and_then(|t| t.track.at.last().copied()).unwrap_or(m.at)
}

/// Whether they fall over backwards who are put down or killed.
fn falls_back(undead: bool, who: u32) -> bool {
    pose::BACK.contains(&pose::corpse(undead, who))
}

/// The picture of what somebody does in a fight.
fn stance((what, far): (Doing, f32), m: &Mover, undead: bool, who: u32, b: Beat) -> f32 {
    let quick = (b.quick() / 3.5).clamp(0.6, 2.6);
    let two = |every: f32| ((b.time * quick / every + dice(m.id, 51) * 9.0) as i64 % 2) as f32;
    let step = |stride: f32| (m.walked / stride).rem_euclid(6.0).min(5.999);
    // (four that go round, each in so many s, from one to the next with a start and a stop)
    let ease = |x: f32| x.floor() + x.fract() * x.fract() * (3.0 - 2.0 * x.fract());
    let round = |every: f32| ease((b.time * quick / every + dice(m.id, 51) * 9.0).rem_euclid(4.0)).min(3.999);
    // (one after the other: from when until when each is held)
    let steps = |at: &[(f32, f32)]| {
        let k = at.iter().rposition(|s| s.0 <= far).unwrap_or(0);
        let next = at.get(k + 1).map_or(0.0, |n| ((far - at[k].1) / (n.0 - at[k].1).max(1e-3)).clamp(0.0, 0.999));
        k as f32 + ease(next)
    };
    // (no two of them at the same beat)
    let own = 0.85 + 0.4 * dice(m.id, 53);
    let gun = |a: Arm| if a == Arm::Handgun { pose::PISTOL } else { pose::RIFLE };
    match what {
        Doing::Ready => pose::STAND[0],
        Doing::Aim(a) => gun(a),
        Doing::Fire(a) => gun(a) + 1.0,
        Doing::Load => pose::LOAD,
        Doing::Guard => pose::GUARD,
        // (it lands in the middle of it)
        Doing::Swing => pose::SWING + steps(&[(0.0, 0.36), (0.44, 0.44), (0.51, 0.66), (1.0, 1.0)]),
        Doing::Stab => pose::STAB + steps(&[(0.0, 0.38), (0.50, 0.62), (1.0, 1.0)]),
        Doing::Pull => pose::PULL,
        // (the hands go out, and come back)
        Doing::Ward => pose::SHOVE + (0.5 + 0.5 * (b.time * quick * 3.1 + dice(m.id, 51) * 9.0).sin()).min(0.999),
        Doing::Shove(a) => {
            (if a.gun() && a != Arm::Handgun { pose::FEND } else { pose::SHOVE }) + steps(&[(0.0, 0.12), (0.34, 1.0)])
        }
        Doing::Back(a) if two(0.22) > 0.0 => gun(a),
        Doing::Back(Arm::Handgun) => pose::LOW_PISTOL,
        Doing::Back(_) => pose::FEND,
        Doing::Held => pose::GRIP + round(0.36),
        Doing::Strain => pose::SHOVE + steps(&[(0.0, 0.35), (0.6, 1.0)]),
        // (one foot after the other, the eyes on them)
        Doing::Backs => pose::WALK + (5.999 - step(0.24)).max(0.0),
        Doing::Wince => pose::WINCE,
        Doing::Nurse => pose::NURSE,
        Doing::Lower(Arm::Handgun) => pose::LOW_PISTOL,
        Doing::Lower(_) => pose::LOW,
        Doing::Cower => pose::COWER,
        Doing::Fall => pose::BUCKLE + steps(&[(0.0, 0.1), (0.5, 0.55), (0.95, 1.0)]),
        // (up on their arms, onto the knees with a hand on the floor, and the weight over the feet)
        Doing::Rise if far < 0.3 => pose::BUCKLE + 2.0 - 0.9 * part(far, 0.0, 0.3),
        Doing::Rise if far < 0.72 => pose::CROUCH,
        Doing::Rise => pose::BUCKLE + 0.6 * (1.0 - part(far, 0.72, 1.0)),
        Doing::Writhe => pose::WRITHE + round(0.42),
        // (arms out: the hands are on somebody only when it has got hold of them)
        Doing::Lunge => pose::LURCH + step(0.30),
        // (never still: the hands go for them)
        Doing::Claws if m.moving => pose::LURCH + step(0.22),
        Doing::Claws => pose::PRESS + round(0.40),
        Doing::Grab => pose::SEIZE + round(0.34 * own),
        Doing::Feed if m.moving => pose::LURCH + step(0.19),
        Doing::Feed => pose::FEED + round(0.50 * own),
        Doing::Jolt => pose::ROCK + steps(&[(0.0, 0.0), (0.28, 0.40), (0.72, 0.72), (1.0, 1.0)]),
        // (put down: over backwards, or on its face)
        Doing::Drop if falls_back(undead, who) => pose::BUCKLE + steps(&[(0.0, 0.05), (0.45, 0.5), (0.95, 1.0)]),
        Doing::Drop | Doing::Trip => pose::SPRAWL + steps(&[(0.1, 0.35), (0.85, 1.0)]),
        Doing::Down if falls_back(undead, who) => {
            pose::SUPINE + f32::from(u8::from(pose::corpse(undead, who) == pose::LIMP))
        }
        Doing::Down => pose::corpse(undead, who),
        Doing::Crawl => pose::CRAWL + two(1.2),
        Doing::Goes if undead => pose::LURCH + step(0.19),
        Doing::Goes => pose::RUN + step(0.34),
    }
}

/// How much of a building is lit, 0 to 1: with power (or a generator) and somebody up in it who does
/// not hide; shops leave a light on.
fn glow(now: &Snap, b: usize, kind: i8) -> f32 {
    let Some(h) = now.houses.get(b * 4..b * 4 + 2) else { return 0.0 };
    if h[0] & (house::POWER | house::GENERATOR) == 0 || h[0] & DARK != 0 || kind == 23 {
        return 0.0;
    }
    let home = matches!(class(kind), Class::Home | Class::Farm);
    let own = dice(b as u32, 61);
    match (home, h[1] > 0) {
        (true, true) => 0.45 + 0.5 * own,
        (false, true) => 0.9,
        (false, false) if own < 0.55 => 0.45,
        _ => 0.0,
    }
}
