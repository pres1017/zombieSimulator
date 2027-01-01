//! Those who are in the building that is open: each in the room that the engine has them in, at a
//! place of their own in it, and on foot through the doors when that changes.
//!
//! The engine knows the room and nothing finer. Where in it somebody stands, by which door they
//! leave, and that the undead stand at the door of a room somebody hides in (and not among those who
//! hide there) is made up here, from what it does know, and never goes back to it.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use sim_core::history::record::{house, state};
use sim_core::tick::decide::{A_BUNKER, A_FLEE, A_HIDE, A_ISOLATE, A_LURE, A_STAY};
use sim_core::tick::rooms::{HUB, LOCK, WORK};

use super::clash::{hastens, Doing};
use super::gait::{dist, plan as schedule, Beat, Mover, Pace, Track, Trip, P};
use super::inside::{broken_way, State};
use super::land::Land;
use super::mesh::dice;
use super::plan::{Plan, Storey, OUT};
use super::walls::Walls;
use crate::map::Map;
use crate::scene::Kind;
use crate::snap::{Figures, Snap, DARK};

const FIGHT: i8 = 6;
const FREEZE: i8 = 8;
/// Of the undead: shut in.
const CONTAINED: i8 = 6;

/// How somebody is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum How {
    Up,
    InBed,
    Sits,
    /// Outside of a shut door, or before somebody.
    At,
}

/// Those in the open building, and on which floor; whether somebody is still on the way to it.
#[derive(Clone)]
pub struct Within {
    b: u32,
    floor: usize,
    guests: Vec<Guest>,
    waits: bool,
}

#[derive(Clone)]
pub struct Guest {
    pub kind: Kind,
    pub m: Mover,
    pub room: usize,
    pub how: How,
    spot: P,
    /// Goes out of this floor by the stairs.
    pub(super) leaves: bool,
    /// How far beside their way they are seen, so as not to be in one another, m.
    pub aside: P,
    /// Where they were seen last.
    seen: P,
}

/// m between the places that are tried when a room is full.
const CLOSER: f32 = 0.3;

/// Somebody to be drawn.
#[derive(Debug, Clone, Copy)]
pub struct Seen {
    pub kind: Kind,
    pub id: u32,
    pub at: P,
    /// m up.
    pub high: f32,
    pub heading: f32,
    pub gone: f32,
    pub how: How,
    pub dead: bool,
    /// Who lay there has been taken away.
    pub taken: bool,
}

/// A room that is lit, or a part of one: its middle, along and across, m.
pub struct Lit {
    pub at: P,
    pub w: f32,
    pub d: f32,
    pub light: [f32; 3],
}

#[derive(Default)]
pub struct Indoors {
    pub plan: Option<Rc<Plan>>,
    pub floor: usize,
    pub guests: Vec<Guest>,
    pub state: State,
    /// Where those lie who fell while one looked on.
    fell: HashMap<(bool, u32), P>,
    bodies: Vec<Seen>,
    /// Plans worked out lately: the latest last.
    kept: Vec<Rc<Plan>>,
    /// Just opened, or on another floor: nobody comes, everybody is there.
    new: bool,
    /// It takes the place of another in the middle of a tick ([`super::live::Live::go_on`]): those who walk
    /// are as far as they would be.
    pub resumes: bool,
    /// Who was in the building that was open in the other, and the floor; whether nothing has changed since
    /// they stood in this very one.
    pub was: Option<(Within, bool)>,
    /// By when those have to be where they are going who fight there in this tick.
    pub due: HashMap<(bool, u32), f32>,
    /// Whom each of the undead goes for in the first of its fights here.
    pub after: HashMap<u32, u32>,
    /// Those of them whose fight has been worked out: they are on their way in it.
    pub engaged: HashSet<u32>,
    /// Somebody is still on the way to the door.
    waits: bool,
    /// A window of a building that is the one broken there, whatever [`broken_way`] says (staged scenes).
    pub forced: Option<(u32, usize)>,
    /// Where the buildings gave that were broken into, as far as it is known.
    pub gave: HashMap<u32, P>,
    /// ms that the last plan took.
    pub took: f32,
}

/// From this size on, m2, a room is so large that somebody in it may not have seen one of the undead
/// in there with them; then they are drawn at least so far from it, m.
const HALL: f32 = 110.0;
const APART: f32 = 9.0;

/// Those who stand in a room keep so far from each other, and from whoever lies there, m.
const CLEAR: (f32, f32) = (0.8, 1.0);

/// How far apart the undead are seen to walk, and to stand before somebody, m; how fast they make room for each other, m/s;
/// and how far from their own way at most, m.
const ROOM: (f32, f32) = (0.62, 0.46);
const DRIFTS: f32 = 0.8;
const ASIDE: f32 = 0.7;

/// So many plans are kept: whoever goes to and fro between two houses.
const KEPT: usize = 6;

/// Something that is so of one of them or not.
type Of<'a> = dyn Fn(Kind, u32) -> bool + 'a;

/// Something that is so of two places or not.
type Step<'a> = &'a dyn Fn(P, P) -> bool;

fn both(s: &Snap, kind: Kind) -> &Figures {
    if kind == Kind::Undead {
        &s.undead
    } else {
        &s.people
    }
}

/// Whether somebody hides from what may come in, or is shut in.
fn hides(f: &Figures, k: usize) -> bool {
    [A_HIDE, A_BUNKER, A_ISOLATE].contains(&f.act[k]) || f.s[k] & state::ISOLATED != 0
}

/// Whether what somebody does tells that they know of the undead by them: they flee, fight, hide or stand
/// frozen. (The engine settles all that by building and floor, and what they do is what it says of it.)
fn minds(act: i8) -> bool {
    [A_FLEE, FIGHT, A_HIDE, FREEZE, A_LURE, A_ISOLATE, A_BUNKER].contains(&act)
}

impl Indoors {
    /// Opens a floor of a building, or closes what is open.
    pub fn open(&mut self, map: &Map, land: &Land, b: Option<(u32, i8)>) {
        let Some((b, floor)) = b.filter(|b| (b.0 as usize) < map.houses.len()) else {
            self.close();
            return;
        };
        if self.plan.as_ref().is_none_or(|p| p.b != b) {
            self.close();
            let t = std::time::Instant::now();
            let k = self.kept.iter().position(|p| p.b == b);
            let p = k.map_or_else(|| Rc::new(Plan::new(map, land, b)), |k| self.kept.remove(k));
            self.took = t.elapsed().as_secs_f32() * 1e3;
            self.kept.push(p.clone());
            if self.kept.len() > KEPT {
                self.kept.remove(0);
            }
            self.plan = Some(p);
            self.new = true;
        }
        let floor = self.plan.as_ref().map_or(0, |p| p.floor(floor));
        if floor != self.floor {
            self.floor = floor;
            self.guests.clear();
            self.new = true;
        }
    }

    fn close(&mut self) {
        self.plan = None;
        self.floor = 0;
        self.guests.clear();
        self.bodies.clear();
        self.fell.clear();
        self.state = State::default();
    }

    /// Whether somebody is drawn in here.
    pub fn has(&self, kind: Kind, id: u32) -> bool {
        self.guests.iter().any(|g| g.kind == kind && g.m.id == id)
    }

    /// Whether it is still to be settled who stands where, as it has just opened or somebody is on the way in.
    pub fn unsettled(&self) -> bool {
        self.new || self.waits
    }

    pub fn building(&self) -> Option<u32> {
        self.plan.as_ref().map(|p| p.b)
    }

    pub fn bytes(&self) -> usize {
        self.kept.iter().map(|p| p.bytes()).sum()
    }

    /// What stands in the way of those who fight. `open` is the plan of the building that is open.
    pub fn walls<'a>(&self, land: &'a Land, open: Option<&'a Plan>) -> Walls<'a> {
        let gap = open.filter(|_| self.floor == 0).and_then(|o| self.way_in(o.b as i32, true));
        Walls { land, open: open.map(|o| (o, self.floor)), gap }
    }

    /// Where the undead come in: the window or the door that was broken, inside and before it.
    pub fn way_in(&self, b: i32, undead: bool) -> Option<[P; 2]> {
        let p = self.plan.as_ref().filter(|p| p.b as i32 == b)?;
        let s = &p.storeys[0];
        let to = |i: P, o: P| Some([p.lot.outward(i), p.lot.outward(o)]);
        if let Some(w) = self.state.broken.filter(|_| undead).and_then(|k| s.windows.get(k)) {
            let (u, v) = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)][usize::from(w.side)];
            return to((w.at.0 - u * 0.5, w.at.1 - v * 0.5), (w.at.0 + u * 0.8, w.at.1 + v * 0.8));
        }
        let d = s.doors.iter().find(|d| d.to == OUT)?;
        to(d.sides(0.5)[1], d.sides(0.8)[0])
    }

    /// How somebody gets out who has just left: from where they are through a door, without passing a
    /// room with the undead in it if there is another way. The last place is outside.
    pub fn way_out(&self, kind: Kind, id: u32) -> Option<Vec<P>> {
        let p = self.plan.as_ref()?;
        let g = self.guests.iter().find(|g| g.kind == kind && g.m.id == id)?;
        let s = &p.storeys[self.floor];
        if self.floor > 0 {
            return None;
        }
        let from = p.lot.inward(g.m.at.0, g.m.at.1);
        let bad: HashSet<usize> = self
            .guests
            .iter()
            .filter(|o| o.kind == Kind::Undead && kind == Kind::Person)
            .filter_map(|o| s.room_at(p.lot.inward(o.m.at.0, o.m.at.1)))
            .collect();
        let here = s.room_at(from);
        let mut best: Option<(f32, Vec<P>)> = None;
        for d in s.doors.iter().filter(|d| d.to == OUT) {
            let sides = d.sides(0.8);
            let outside = if p.storeys[0].room_at(sides[0]).is_some() { sides[1] } else { sides[0] };
            let mut way = s.way(&p.lot, from, d.at);
            let long: f32 = way.windows(2).map(|w| dist(w[0], w[1])).sum();
            let past = way.windows(2).flat_map(|w| [w[1], ((w[0].0 + w[1].0) / 2.0, (w[0].1 + w[1].1) / 2.0)]);
            let past = past.filter_map(|q| s.room_at(q)).filter(|r| Some(*r) != here && bad.contains(r)).count();
            let cost = long + 40.0 * past as f32;
            if best.as_ref().is_none_or(|b| cost < b.0) {
                way.push(outside);
                best = Some((cost, way));
            }
        }
        Some(best?.1.into_iter().map(|q| p.lot.outward(q)).collect())
    }

    /// The pace has changed ([`Mover::retime`]).
    pub fn retime(&mut self, now: f32, by: f32) {
        self.guests.iter_mut().for_each(|g| g.m.retime(now, by));
    }

    /// `fresh`: there is a newer snapshot. `coming`: whether somebody is still outside, on the way in.
    /// `taken`: whether one of the dead who lay here has been taken away.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&mut self, now: &Snap, prev: &Snap, fresh: bool, beat: Beat, dt: f32, coming: &Of, taken: &Of) {
        let Some(p) = self.plan.clone() else { return };
        let was =
            self.was.take().filter(|w| self.new && self.resumes && !fresh && (w.0.b, w.0.floor) == (p.b, self.floor));
        if let Some((w, true)) = was {
            (self.guests, self.waits, self.new) = (w.guests, w.waits, false);
            self.lay_out(&p, now, taken);
            self.look(&p, now);
        } else if self.new && self.resumes && !fresh {
            self.settle(&p, prev, prev, beat, coming, taken);
            self.new = false;
            self.settle(&p, now, prev, beat, coming, taken);
            self.place_as(&p, was.map_or(vec![], |w| w.0.guests), beat.time);
        }
        if fresh || self.new || self.waits {
            self.settle(&p, now, prev, beat, coming, taken);
            self.new = false;
        }
        self.guests.retain_mut(|g| {
            let walked = g.m.trip.is_some();
            g.m.go(beat.time, dt) && !(g.leaves && walked && g.m.trip.is_none())
        });
    }

    /// Everybody in here, for another look.
    pub fn within(&mut self) -> Option<Within> {
        let (b, floor, waits) = (self.building()?, self.floor, self.waits);
        Some(Within { b, floor, guests: std::mem::take(&mut self.guests), waits })
    }

    /// Those who were here in another look stand where they stood, if there is room, and go on from there.
    fn place_as(&mut self, p: &Plan, was: Vec<Guest>, time: f32) {
        let s = &p.storeys[self.floor];
        let clear = |way: &[P]| {
            let way: Vec<P> = way.iter().map(|q| p.lot.inward(q.0, q.1)).collect();
            way.windows(2).all(|w| s.clear(&p.lot, w[0], w[1])) && s.walkable(&p.lot, way[0])
        };
        for w in was {
            let Some(g) = self.guests.iter_mut().find(|g| g.kind == w.kind && g.m.id == w.m.id) else { continue };
            let way = w.m.rest_of_way();
            let at = p.lot.inward(w.m.at.0, w.m.at.1);
            if w.m.trip.is_none() && (w.how != How::Up || g.how != How::Up || s.room_at(at) != Some(g.room)) {
                continue;
            }
            if clear(&way) {
                g.m = w.m;
            } else if s.walkable(&p.lot, at) && w.m.trip.is_some() {
                g.m = w.m;
                let way = s.way(&p.lot, at, g.spot);
                g.m.go_by(way.into_iter().map(|q| p.lot.outward(q)).collect(), time);
            }
        }
    }

    fn broken(&self, p: &Plan, breached: bool) -> Option<usize> {
        let forced = self.forced.filter(|f| f.0 == p.b).map(|f| f.1);
        forced.or_else(|| broken_way(p, self.gave.get(&p.b).copied())).filter(|_| breached)
    }

    /// There is a newer snapshot: who comes in now does so by what is broken now.
    pub fn news(&mut self, now: &Snap) {
        if let Some(p) = self.plan.clone() {
            let breached = now.houses.get(p.b as usize * 4).is_some_and(|h| h & house::BREACHED != 0);
            self.state.broken = self.broken(&p, breached);
        }
    }

    fn look(&mut self, p: &Plan, now: &Snap) {
        let b = p.b as usize;
        let n = p.storeys[self.floor].rooms.len();
        let bits = now.houses.get(b * 4).copied().unwrap_or(0);
        let mut st = State {
            boards: now.boards.get(b).copied().unwrap_or(0) / 16 * 16,
            breached: bits & house::BREACHED != 0,
            shut: vec![false; n],
            barred: vec![false; n],
            stock: now.stock.get(b).copied().unwrap_or(255) / 32 * 32 + 31,
            fallen: vec![],
            broken: None,
        };
        st.broken = self.broken(p, st.breached);
        let rooms = &p.storeys[self.floor].rooms;
        for (k, r) in self.there(p, now, Kind::Person) {
            if rooms[r].is(LOCK) && !rooms[r].is(HUB) && hides(&now.people, k) {
                st.shut[r] = true;
                // (only once somebody here has done the work: to shut a door takes no time, to block it does)
                st.barred[r] |= st.boards >= 32;
            }
        }
        st.fallen = self.bodies.iter().filter(|s| !s.taken).map(|s| p.lot.inward(s.at.0, s.at.1)).collect();
        self.state = st;
    }

    /// Who is on this floor, alive or up, and in which room.
    fn there<'a>(&self, p: &'a Plan, s: &'a Snap, kind: Kind) -> impl Iterator<Item = (usize, usize)> + 'a {
        let f = both(s, kind);
        let gone = if kind == Kind::Undead { state::DEAD } else { state::DEAD | state::GONE };
        let floor = self.floor;
        let rooms = &p.storeys[floor].rooms;
        let hub = rooms.iter().position(|r| r.is(HUB)).unwrap_or(0);
        (0..f.at.len())
            .filter(move |&k| f.at[k] == p.b as i32 && f.s[k] & gone == 0 && p.floor(f.floor[k]) == floor)
            .map(move |k| (k, usize::try_from(f.room[k]).ok().filter(|&r| r < rooms.len()).unwrap_or(hub)))
    }

    fn settle(&mut self, p: &Plan, now: &Snap, prev: &Snap, beat: Beat, coming: &Of, taken: &Of) {
        let s = &p.storeys[self.floor];
        self.lay_out(p, now, taken);
        self.look(p, now);
        self.waits = false;
        let people: Vec<(usize, usize)> = self.there(p, now, Kind::Person).collect();
        let undead: Vec<(usize, usize)> = self.there(p, now, Kind::Undead).collect();
        // whoever is here no more: down the stairs, or gone in the moment that others see them outside
        let on: HashSet<(bool, u32)> =
            people.iter().map(|x| (false, x.0 as u32)).chain(undead.iter().map(|x| (true, x.0 as u32))).collect();
        let mut kept = vec![];
        for mut g in std::mem::take(&mut self.guests) {
            let k = g.m.id as usize;
            let z = g.kind == Kind::Undead;
            if on.contains(&(z, g.m.id)) {
                g.leaves = false;
                kept.push(g);
                continue;
            }
            let f = both(now, g.kind);
            let elsewhere = f.at[k] == p.b as i32 && f.s[k] & state::DEAD == 0;
            if let Some(to) = s.stairs.filter(|_| elsewhere && !g.leaves) {
                self.walk(p, &mut g, to, beat, 1.0);
                g.leaves = true;
                kept.push(g);
            } else if g.leaves && elsewhere {
                kept.push(g);
            }
        }
        self.guests = kept;
        let mut taken: Vec<P> = self.guests.iter().filter(|g| !g.leaves).map(|g| g.spot).collect();
        taken.extend(self.bodies.iter().filter(|b| !b.taken).map(|b| p.lot.inward(b.at.0, b.at.1)));
        for (z, all) in [(false, &people), (true, &undead)] {
            let kind = if z { Kind::Undead } else { Kind::Person };
            let f = both(now, kind);
            for &(k, room) in all {
                let id = k as u32;
                // (somebody else who comes in does not send them elsewhere)
                if z && self.engaged.contains(&id) && self.has(kind, id) {
                    continue;
                }
                let (how, spot, face) = self.spot(p, s, now, z, k, room, &taken);
                let at = self.guests.iter().position(|g| g.kind == kind && g.m.id == id);
                if let Some(i) = at {
                    let g = &self.guests[i];
                    let turned = |a: Option<f32>| a.zip(face).is_none_or(|(a, b)| super::gait::turn(a, b).abs() > 0.3);
                    if g.room == room && g.how == how && (how == How::Up || dist(g.spot, spot) < 0.1) {
                        if face.is_some() && turned(g.m.wall) {
                            self.guests[i].m.wall = face;
                        }
                        continue;
                    }
                } else if coming(kind, id) {
                    self.waits = true;
                    continue;
                }
                let was = both(prev, kind);
                let before = was.at.get(k).copied().filter(|_| !self.new);
                let pace = match () {
                    _ if z => 0.4 + 0.25 * dice(id, 92),
                    _ if f.act[k] == 5 => 1.5,
                    _ => 0.75 + 0.25 * dice(id, 92),
                };
                taken.push(spot);
                match at {
                    Some(i) => {
                        let mut g = self.guests.swap_remove(i);
                        (g.room, g.how, g.spot, g.leaves) = (room, how, spot, false);
                        g.m.wall = face;
                        self.walk(p, &mut g, spot, beat, pace);
                        self.guests.push(g);
                    }
                    None => {
                        let from = match before {
                            // (nobody saw where they come from)
                            None => None,
                            Some(a) if a != p.b as i32 => self
                                .way_in(p.b as i32, z)
                                .filter(|_| self.floor == 0)
                                .map(|w| p.lot.inward(w[0].0, w[0].1)),
                            Some(_) if was.floor[k] != f.floor[k] => s.stairs,
                            // the undead get up where whoever they were went down
                            Some(_) => None,
                        };
                        let up = usize::try_from(now.was.get(k).copied().unwrap_or(-1)).ok().filter(|_| z);
                        let up = up.and_then(|w| self.fell.get(&(false, w as u32)).copied());
                        let from = up.or(from);
                        let start = from.unwrap_or(spot);
                        let w = p.lot.outward(start);
                        let mut m = Mover::new(id, w, face.unwrap_or(dice(id, 45) * std::f32::consts::TAU));
                        m.wall = face;
                        let mut g = Guest { kind, m, room, how, spot, leaves: false, aside: (0.0, 0.0), seen: w };
                        if from.is_some() {
                            self.walk(p, &mut g, spot, beat, pace);
                        }
                        self.guests.push(g);
                    }
                }
            }
        }
    }

    /// Those who lie on this floor.
    fn lay_out(&mut self, p: &Plan, now: &Snap, taken: &Of) {
        let s = &p.storeys[self.floor];
        // (whoever one saw fall lies where they fell)
        for g in &self.guests {
            let f = both(now, g.kind);
            if f.s[g.m.id as usize] & state::DEAD != 0 {
                self.fell.insert((g.kind == Kind::Undead, g.m.id), p.lot.inward(g.m.at.0, g.m.at.1));
            }
        }
        let up: HashSet<i32> = now.was.iter().copied().collect();
        self.bodies.clear();
        for kind in [Kind::Person, Kind::Undead] {
            let f = both(now, kind);
            let z = kind == Kind::Undead;
            for k in 0..f.at.len() {
                if f.at[k] != p.b as i32
                    || f.s[k] & (state::DEAD | state::GONE) != state::DEAD
                    || p.floor(f.floor[k]) != self.floor
                {
                    continue;
                }
                if !z && up.contains(&(k as i32)) {
                    continue;
                }
                let id = k as u32;
                let hub = s.rooms.iter().position(|r| r.is(HUB)).unwrap_or(0);
                let room = usize::try_from(f.room[k]).ok().filter(|&r| r < s.rooms.len()).unwrap_or(hub);
                let spots = &s.rooms[room].spots;
                let at = self.fell.get(&(z, id)).copied().unwrap_or_else(|| {
                    let n = spots.len();
                    let first = ((dice(id, 270) * n as f32) as usize).min(n - 1);
                    let of = |j: usize| spots[n - 1 - (first + j) % n];
                    // (beside those who lie there already, not on them, if there is room)
                    let lies = |q: P| self.bodies.iter().any(|b| dist(p.lot.inward(b.at.0, b.at.1), q) < CLEAR.1);
                    (0..n).map(of).find(|q| !lies(*q)).unwrap_or_else(|| of(0))
                });
                // (and stays there when others come to lie there too)
                self.fell.entry((z, id)).or_insert(at);
                self.bodies.push(Seen {
                    kind,
                    id,
                    at: p.lot.outward(at),
                    high: p.level(self.floor),
                    heading: dice(id, 44) * std::f32::consts::TAU,
                    gone: 0.0,
                    how: How::Up,
                    dead: true,
                    taken: taken(kind, id),
                });
            }
        }
    }

    /// Where somebody is in a room: how, the place, and which way they look if that matters.
    #[allow(clippy::too_many_arguments)]
    fn spot(
        &self,
        p: &Plan,
        s: &Storey,
        now: &Snap,
        z: bool,
        k: usize,
        room: usize,
        taken: &[P],
    ) -> (How, P, Option<f32>) {
        let id = k as u32;
        let r = &s.rooms[room];
        let kind = if z { Kind::Undead } else { Kind::Person };
        let own = self.guests.iter().find(|g| g.kind == kind && g.m.id == id);
        let free = |q: P| !taken.iter().any(|t| dist(*t, q) < 0.45);
        // (so that one can tell who holds what, and who lies there: if there is room for it)
        let roomy = |q: P| {
            let lies = |b: &Seen| !b.taken && dist(p.lot.inward(b.at.0, b.at.1), q) < CLEAR.1;
            !taken.iter().any(|t| dist(*t, q) < CLEAR.0) && !self.bodies.iter().any(lies)
        };
        let mine = |q: P| own.is_some_and(|g| dist(g.spot, q) < 0.05);
        let near = |q: P, least: f32| {
            let c = r.spots.iter().filter(|t| (free(**t) || mine(**t)) && dist(**t, q) >= least);
            // (over whoever lies there only if there is no other place about as near)
            let far = |t: &P| dist(*t, q) + if roomy(*t) || mine(*t) { 0.0 } else { 0.8 };
            c.min_by(|a, b| far(a).total_cmp(&far(b))).copied()
        };
        let toward = |a: P, b: P| {
            let (a, b) = (p.lot.outward(a), p.lot.outward(b));
            (b.1 - a.1).atan2(b.0 - a.0)
        };
        if z {
            // whoever it goes for in this tick, and not first to somebody else or to a door
            let foe =
                self.after.get(&id).and_then(|a| self.guests.iter().find(|g| g.kind == Kind::Person && g.m.id == *a));
            if let Some(g) = foe.filter(|g| !g.leaves) {
                let of = s.room_at(g.spot).map_or(&r.spots, |k| &s.rooms[k].spots);
                let from = own.map_or(g.spot, |o| p.lot.inward(o.m.at.0, o.m.at.1));
                // (on the side from which it comes)
                let c = of.iter().filter(|t| (free(**t) || mine(**t)) && dist(**t, g.spot) >= 0.55);
                let far = |t: &P| 2.0 * dist(*t, g.spot) + dist(*t, from);
                if let Some(q) = c.min_by(|a, b| far(a).total_cmp(&far(b))).copied() {
                    return (How::At, q, Some(toward(q, g.spot)));
                }
            }
            if self.state.shut.get(room) == Some(&true) && now.undead.act[k] != CONTAINED {
                // somebody holds that door: it is before it
                let doors =
                    s.doors.iter().filter(|d| d.to != OUT && d.from != d.to && (d.from == room || d.to == room));
                if let Some(d) = doors.into_iter().next() {
                    let inner = d.sides(0.6).into_iter().position(|q| r.r.holds(q)).unwrap_or(0);
                    if let Some(g) = own.filter(|g| g.how == How::At && dist(g.spot, d.at) < 2.4) {
                        return (How::At, g.spot, Some(toward(g.spot, d.at)));
                    }
                    for n in 0..14 {
                        let side = [0.0, -0.55, 0.55, -1.1, 1.1][n % 5];
                        let back = 0.55 + 0.6 * (n / 5) as f32;
                        let q = d.sides(back)[1 - inner];
                        let q = if d.upright { (q.0, q.1 + side) } else { (q.0 + side, q.1) };
                        if s.walkable(&p.lot, q) && free(q) {
                            return (How::At, q, Some(toward(q, d.at)));
                        }
                    }
                }
            }
            // before one of those who are there and have to do with it
            let there: Vec<&Guest> =
                self.guests.iter().filter(|g| g.kind == Kind::Person && g.room == room && !g.leaves).collect();
            let knows = |g: &&&Guest| r.r.area() < HALL || minds(now.people.act[g.m.id as usize]);
            let prey: Vec<&Guest> = there.iter().filter(knows).copied().collect();
            if !prey.is_empty() {
                let g = prey[(dice(id, 271) * prey.len() as f32) as usize % prey.len()];
                if let Some(q) = near(g.spot, 0.55) {
                    return (How::At, q, Some(toward(q, g.spot)));
                }
            } else if !there.is_empty() {
                // nobody has noticed it, in a department as large as a hall: it is where they are not
                if let Some(g) = own.filter(|g| g.room == room && g.how == How::Up) {
                    return (How::Up, g.spot, None);
                }
                let far = |q: P| there.iter().map(|g| dist(g.spot, q)).fold(APART * 2.0, f32::min);
                let c = r.spots.iter().filter(|q| free(**q));
                if let Some(q) = c.max_by(|a, b| far(**a).total_cmp(&far(**b))) {
                    return (How::Up, *q, None);
                }
            }
        } else if now.asleep.get(k) == Some(&true) {
            let first = (dice(id, 272) * r.beds.len().max(1) as f32) as usize;
            let beds = (0..r.beds.len()).map(|n| r.beds[(first + n) % r.beds.len()]);
            if let Some((q, head)) = beds.into_iter().find(|b| free(b.0) || mine(b.0)) {
                return (How::InBed, q, Some(p.lot.angle + head));
            }
        }
        // (whoever goes about their business has not seen the one that is in there with them)
        let hall = r.r.area() >= HALL;
        let undead: Vec<P> = if z {
            vec![]
        } else {
            let all = self.guests.iter().filter(|g| g.kind == Kind::Undead && g.room == room && !g.leaves);
            all.map(|g| g.spot).collect()
        };
        let unseen = |q: P| {
            !hall || minds(now.people.act.get(k).copied().unwrap_or(0)) || undead.iter().all(|u| dist(*u, q) > APART)
        };
        // an ordinary evening is spent sitting down
        let quiet = !z && now.people.act[k] <= A_STAY && (hall || undead.is_empty());
        if quiet && dice(id, 276) < 0.7 {
            let first = (dice(id, 277) * r.seats.len().max(1) as f32) as usize;
            let seats = (0..r.seats.len()).map(|n| r.seats[(first + n) % r.seats.len()]);
            if let Some((q, face)) = seats.into_iter().find(|b| (free(b.0) || mine(b.0)) && unseen(b.0)) {
                return (How::Sits, q, Some(p.lot.angle + face));
            }
        }
        let face = (!z && [FIGHT, FREEZE].contains(&now.people.act[k]))
            .then(|| self.guests.iter().find(|g| g.kind == Kind::Undead && g.room == room))
            .flatten()
            .map(|g| toward(own.map_or(r.r.mid(), |o| o.spot), g.spot));
        if let Some(g) = own.filter(|g| g.room == room && g.how == How::Up && unseen(g.spot)) {
            return (How::Up, g.spot, face);
        }
        // the first free ones by the middle, a family together; at work anywhere
        let n = r.spots.len();
        let skip = match () {
            _ if r.is(WORK) => (dice(id, 273) * n as f32) as usize,
            // (in a hall each company somewhere else)
            _ if hall => (dice(id / 3, 273) * n as f32) as usize,
            _ => (dice(id, 274) * 2.99) as usize,
        };
        let all = || (0..n).map(|j| r.spots[(skip + j) % n]).filter(|q| free(*q) && unseen(*q));
        let q = all().find(|q| roomy(*q)).or_else(|| all().next());
        // (a kitchen with a table in it holds few: whoever comes late stands closer, or just outside; as near as can
        // be to whom they have to do with, or to where they are)
        let foe = self.guests.iter().find(|g| g.kind != kind && g.room == room && !g.leaves);
        let by = foe.filter(|_| z || face.is_some()).or(own).map_or(r.r.mid(), |g| g.spot);
        let q = q.or_else(|| {
            let (w, d) = ((r.r.w() / CLOSER) as i32, (r.r.d() / CLOSER) as i32);
            let at = |i: i32| (r.r.a0 + (i / d.max(1)) as f32 * CLOSER, r.r.b0 + (i % d.max(1)) as f32 * CLOSER);
            let ok = |q: &P| r.r.grown(-0.3).holds(*q) && s.walkable(&p.lot, *q) && free(*q);
            let within = (0..w * d).map(at).filter(ok);
            within.min_by(|a, b| dist(*a, by).total_cmp(&dist(*b, by)))
        });
        let q = q.or_else(|| {
            let others = s.rooms.iter().flat_map(|o| o.spots.iter().copied()).filter(|q| free(*q));
            others.min_by(|a, b| dist(*a, by).total_cmp(&dist(*b, by)))
        });
        (How::Up, q.unwrap_or_else(|| r.spots[(dice(id, 275) * n as f32) as usize % n]), face)
    }

    fn walk(&self, p: &Plan, g: &mut Guest, to: P, beat: Beat, pace: f32) {
        let s = &p.storeys[self.floor];
        let from = p.lot.inward(g.m.at.0, g.m.at.1);
        let way: Vec<P> = s.way(&p.lot, from, to).into_iter().map(|q| p.lot.outward(q)).collect();
        let track = Track::new(way);
        let id = g.m.id;
        let least = beat.least() * (1.0 + 0.4 * dice(id, 90));
        let pace = Pace { usual: pace, late: 0.5 * dice(id, 91), least };
        let (mut t0, mut t1) = schedule(track.long(), pace, beat, self.resumes);
        if let Some(due) = self.due.get(&(g.kind == Kind::Undead, id)) {
            if g.kind == Kind::Undead && self.after.contains_key(&id) {
                // (it gets there when it begins, and does not stand before them until then; a longer way takes it longer,
                // but no more than it would at half its pace)
                // (one that has only just come in is late, and does not race there)
                let takes = (t1 - t0).max(0.3);
                t1 = due.max(beat.time + (track.long() / hastens(beat.lasts)).max(0.05));
                t0 = (t1 - 2.0 * takes).max(beat.time).min(t1 - 0.05);
            } else {
                t1 = t1.min(due.max(beat.time + 0.05));
                t0 = t0.min(t1 - 0.3);
            }
        }
        g.m.home = p.lot.outward(to);
        g.m.trip = Some(Trip {
            track,
            t0,
            t1,
            hidden: false,
            appears: false,
            vanishes: false,
            stroll: false,
            wheels: false,
            starts: true,
        });
    }

    /// The undead do not walk in one another. Two whose ways come together drift apart by a step, whoever is behind the
    /// most, and that one stays back where there is no room beside. Those who have somebody, or lunge, stand where they are
    /// to be. Only where they are seen changes, never when they get anywhere. `does`: what one of them does in a fight; `free`: whether one can stand
    /// at the second place when one belongs at the first; `passes`: whether no wall is between two.
    pub fn keep_apart(
        &mut self,
        does: &dyn Fn(u32) -> Option<Doing>,
        (free, passes): (Step, Step),
        beat: Beat,
        dt: f32,
    ) {
        struct One {
            guest: usize,
            at: P,
            ahead: P,
            fixed: bool,
            walks: bool,
            push: P,
        }
        let all = self.guests.iter().enumerate().filter(|(_, g)| g.kind == Kind::Undead && g.m.gone < 0.5);
        let mut all: Vec<One> = all
            .map(|(guest, g)| {
                let what = does(g.m.id);
                let fixed = matches!(
                    what,
                    Some(Doing::Grab | Doing::Feed | Doing::Lunge | Doing::Drop | Doing::Trip | Doing::Down)
                );
                One {
                    guest,
                    at: (g.m.at.0 + g.aside.0, g.m.at.1 + g.aside.1),
                    ahead: (g.m.heading.cos(), g.m.heading.sin()),
                    fixed,
                    walks: matches!(what, None | Some(Doing::Goes)),
                    push: (0.0, 0.0),
                }
            })
            .collect();
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                let (a, b) = (&all[i], &all[j]);
                let d = (b.at.0 - a.at.0, b.at.1 - a.at.1);
                let least = if a.walks && b.walks { ROOM.0 } else { ROOM.1 };
                if d.0.abs() > least || d.1.abs() > least || a.fixed && b.fixed {
                    continue;
                }
                let far = d.0.hypot(d.1);
                if far >= least {
                    continue;
                }
                let d = if far > 0.01 { (d.0 / far, d.1 / far) } else { (-a.ahead.1, a.ahead.0) };
                // (how much of it is for the first of them)
                let share = match (a.fixed, b.fixed) {
                    (true, _) => 0.0,
                    (_, true) => 1.0,
                    _ if d.0 * (a.ahead.0 + b.ahead.0) + d.1 * (a.ahead.1 + b.ahead.1) > 0.0 => 0.7,
                    _ => 0.3,
                };
                let (one, other) = ((least - far) * share, (least - far) * (1.0 - share));
                all[i].push = (all[i].push.0 - d.0 * one, all[i].push.1 - d.1 * one);
                all[j].push = (all[j].push.0 + d.0 * other, all[j].push.1 + d.1 * other);
            }
        }
        let quick = (30.0 / beat.lasts.max(1e-3)).clamp(1.0, 8.0);
        for o in all {
            let g = &mut self.guests[o.guest];
            let off = g.aside;
            let was = std::mem::replace(&mut g.seen, g.m.at);
            if off == (0.0, 0.0) && o.push == (0.0, 0.0) {
                continue;
            }
            // (and back to their own way when there is room again)
            let back = if o.fixed { 3.0 } else { 0.5 };
            let by = (8.0 * o.push.0 - back * off.0, 8.0 * o.push.1 - back * off.1);
            let long = by.0.hypot(by.1);
            let step = quick * dt * (DRIFTS / long.max(DRIFTS));
            let to = (off.0 + step * by.0, off.1 + step * by.1);
            let behind = (off.0 - DRIFTS * quick * dt * o.ahead.0, off.1 - DRIFTS * quick * dt * o.ahead.1);
            // (nor through the corner of a wall where their own way goes around it)
            let fits = |q: &P| {
                let at = (g.m.at.0 + q.0, g.m.at.1 + q.1);
                q.0.hypot(q.1) < ASIDE && free(g.m.at, at) && passes(was, at)
            };
            let pushed = o.push != (0.0, 0.0);
            let less = (1.0 - (DRIFTS * quick * dt / off.0.hypot(off.1).max(1e-3)).min(1.0)).max(0.0);
            let nearer = [less, 0.5, 0.25, 0.0].map(|k| (off.0 * k, off.1 * k));
            let all = [to].into_iter().chain(pushed.then_some(behind)).chain(nearer);
            g.aside = all.into_iter().find(fits).unwrap_or_default();
            if !pushed && g.aside.0.hypot(g.aside.1) < 0.004 {
                g.aside = (0.0, 0.0);
            }
            g.seen = (g.m.at.0 + g.aside.0, g.m.at.1 + g.aside.1);
        }
    }

    /// Everyone on the open floor as they are now.
    pub fn seen(&self) -> Vec<Seen> {
        let Some(p) = &self.plan else { return vec![] };
        let y = p.level(self.floor);
        let mut all = self.bodies.clone();
        all.extend(self.guests.iter().map(|g| {
            let still = g.m.trip.is_none();
            let how = if still || g.how == How::Up { g.how } else { How::Up };
            Seen {
                kind: g.kind,
                id: g.m.id,
                at: (g.m.at.0 + g.aside.0, g.m.at.1 + g.aside.1),
                high: y + if how == How::InBed { 0.62 } else { 0.0 },
                heading: if how == How::InBed { g.m.wall.unwrap_or(g.m.heading) } else { g.m.heading },
                gone: g.m.gone,
                how,
                dead: false,
                taken: false,
            }
        }));
        all
    }

    /// The rooms with a light on: where somebody is up who does not hide.
    pub fn lit(&self, now: &Snap, left_on: bool) -> Vec<Lit> {
        let Some(p) = &self.plan else { return vec![] };
        let bits = now.houses.get(p.b as usize * 4).copied().unwrap_or(0);
        let home = matches!(p.kind, 0..=3 | 22..=24);
        let s = &p.storeys[self.floor];
        // (a building with halls is not all dark because somebody hides in it: no light shows outside,
        // and inside there is one where people work on)
        let dark = bits & DARK != 0;
        let halls = !home && s.rooms.iter().any(|r| r.r.area() >= HALL);
        if bits & (house::POWER | house::GENERATOR) == 0 || (dark && !halls) {
            return vec![];
        }
        let up = |k: usize| now.asleep.get(k) != Some(&true) && !hides(&now.people, k);
        let mut on = vec![false; s.rooms.len()];
        for (k, r) in self.there(p, now, Kind::Person) {
            on[r] |= up(k);
        }
        // (a business with somebody in it is lit throughout, and leaves one on where one comes in)
        let hub = s.rooms.iter().position(|r| r.is(HUB)).unwrap_or(0);
        on[hub] |= !home && !dark || left_on;
        let all = !home && !dark && now.houses[p.b as usize * 4 + 1] > 0;
        let awake = |g: &&Guest| g.kind == Kind::Person && up(g.m.id as usize);
        let about: Vec<P> = self.guests.iter().filter(awake).map(|g| p.lot.inward(g.m.at.0, g.m.at.1)).collect();
        let glow = |k: f32| if home { [k, 0.80 * k, 0.52 * k] } else { [0.46 * k, 0.47 * k, 0.42 * k] };
        let mut out = vec![];
        for (r, on) in s.rooms.iter().zip(on).filter(|x| x.1 || all) {
            // (a hall has a lamp over each part of it, or its ends lie in the dark with the power on)
            let hall = halls && r.r.area() >= HALL;
            let of = |l: f32| if hall { (l / 13.0).ceil() } else { 1.0 };
            let (n, m) = (of(r.r.w()), of(r.r.d()));
            let (w, d) = (r.r.w() / n, r.r.d() / m);
            for k in 0..(n * m) as usize {
                let (i, j) = ((k % n as usize) as f32, (k / n as usize) as f32);
                let c = (r.r.a0 + (i + 0.5) * w, r.r.b0 + (j + 0.5) * d);
                let near = |q: &P| (q.0 - c.0).abs() <= w / 2.0 && (q.1 - c.1).abs() <= d / 2.0;
                let k = match on && (!hall || about.iter().any(near)) {
                    true => 1.0,
                    false if dark => continue,
                    false => 0.55,
                };
                out.push(Lit { at: p.lot.outward(c), w, d, light: glow(k) });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two of the undead walk the same way for 6 s at 0.9 m/s, the second `behind` m after the first and `beside` it: how
    /// far apart they are seen at each of 30 pictures a second, and where the second is seen.
    fn walk(behind: f32, beside: f32, free: &dyn Fn(P, P) -> bool) -> Vec<(f32, [P; 2])> {
        let mut all = Indoors::default();
        for (id, at) in [(1, (0.0, 0.0)), (2, (-behind, beside))] {
            let (kind, m) = (Kind::Undead, Mover::new(id, at, 0.0));
            all.guests.push(Guest {
                kind,
                m,
                room: 0,
                how: How::Up,
                spot: at,
                leaves: false,
                aside: (0.0, 0.0),
                seen: at,
            });
        }
        let (dt, beat) = (1.0 / 30.0, Beat { time: 0.0, came: 0.0, lasts: 30.0 });
        let mut seen = vec![];
        for _ in 0..180 {
            all.guests.iter_mut().for_each(|g| g.m.at.0 += 0.9 * dt);
            all.keep_apart(&|_| None, (free, free), beat, dt);
            let at = [0, 1].map(|k| {
                let g = &all.guests[k];
                (g.m.at.0 + g.aside.0, g.m.at.1 + g.aside.1)
            });
            seen.push((dist(at[0], at[1]), at));
        }
        seen
    }

    #[test]
    fn two_on_the_same_way_do_not_walk_in_one_another() {
        for (behind, beside) in [(0.1, 0.0), (0.0, 0.0), (0.2, 0.1), (0.0, 0.15)] {
            let seen = walk(behind, beside, &|_, _| true);
            assert!(seen[45..].iter().all(|s| s.0 > 0.5), "{behind} {beside}: {:?}", seen[179]);
            // (no leap, nor a way of its own)
            for k in [0, 1] {
                let most = seen.windows(2).map(|w| 30.0 * dist(w[0].1[k], w[1].1[k])).fold(0.0, f32::max);
                assert!(most < 0.9 + DRIFTS + 0.01, "{behind} {beside}: {most} m/s");
                assert!(seen.iter().all(|s| s.1[k].1.abs() < ASIDE + 0.2));
            }
        }
        // (and with enough room between them each keeps to its own way)
        let seen = walk(0.0, 0.8, &|_, _| true);
        assert!(seen.iter().all(|s| s.1[0].1 == 0.0 && s.1[1].1 == 0.8));
    }

    #[test]
    fn where_there_is_no_room_beside_the_second_stays_behind() {
        let free = |_: P, q: P| q.1.abs() < 0.1;
        for beside in [0.0, 0.05] {
            let seen = walk(0.1, beside, &free);
            assert!(seen.iter().all(|s| s.1.iter().all(|q| q.1.abs() < 0.1)), "through the wall");
            let (far, [first, second]) = seen[179];
            assert!(far > 0.45 && first.0 - second.0 > 0.45, "{beside}: {far} m, {first:?} {second:?}");
            let back = seen.windows(2).map(|w| w[0].1[1].0 - w[1].1[1].0).fold(0.0, f32::max);
            assert!(back < 1e-3, "{beside}: it goes {back} m backwards");
        }
    }
}
