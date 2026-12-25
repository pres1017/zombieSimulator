//! Seven scenes made up to show what rooms can show: a family behind a bedroom door, a hospital that
//! falls room by room. None of it comes from a run or goes into one. A scene is a row of snapshots as
//! the engine would hand them over, with everybody but its cast left out, shown in place of the run's
//! while that stands still; so it is drawn by the same rules as what really happens.
//!
//! The buildings are the county's, and so are the faces. What happens to them is not.

use std::sync::Arc;

use sim_core::history::record::{house, state};
use sim_core::tick::decide::{A_FIGHT, A_FLEE, A_FREEZE, A_HIDE, A_STAY};
use sim_core::tick::rooms::{BED, HOME, HUB, LOCK};

use super::folk::Folk;
use super::gait::{dist, P};
use super::land::Land;
use super::live::Live;
use super::plan::{Plan, OUT};
use crate::map::Map;
use crate::marks::Marks;
use crate::snap::{Figures, Snap, DARK};

/// Of the undead: about, and after somebody.
pub(super) const ROAM: i8 = 0;
pub(super) const HUNT: i8 = 2;

/// The seven, as the menu names them.
pub const SCENES: [&str; 7] = [
    "Behind the bedroom door",
    "Through the kitchen window",
    "Out by the other door",
    "A hospital, room by room",
    "In the next room",
    "Out into the street",
    "One door for all",
];

/// s that a tick of a scene is reckoned to take: so slowly do people go in it.
pub const PACE: f32 = 18.0;

pub struct Step {
    pub snap: Arc<Snap>,
    pub text: String,
    /// s until the next.
    pub holds: f32,
    /// What to look at, and how close: 1 for all of the building.
    pub at: P,
    pub close: f32,
    /// If it is another than the scene's.
    pub hour: Option<f32>,
}

pub struct Scene {
    pub b: u32,
    pub hour: f32,
    /// The window that is broken, if it is one that the scene needs.
    pub broken: Option<usize>,
    pub steps: Vec<Step>,
    /// The building's roof is off.
    pub open: bool,
}

#[derive(Clone, Copy)]
enum At {
    /// A room of a floor.
    Room(usize, usize),
    /// Out of doors: m along the front from its middle, and m away from the building's wall, before
    /// it if less than 0 and behind it if more.
    Yard(f32, f32),
    /// From the building's middle, m.
    Spot(f32, f32),
}

struct Set {
    plan: Plan,
    now: Snap,
    steps: Vec<Step>,
    look: (P, f32),
}

pub(super) fn none(n: usize, s: u8) -> Figures {
    Figures {
        x: vec![0.0; n],
        y: vec![0.0; n],
        at: vec![-1; n],
        s: vec![s; n],
        act: vec![0; n],
        floor: vec![0; n],
        room: vec![-1; n],
    }
}

/// The most of the undead in a scene.
pub(super) const UNDEAD: usize = 32;

impl Set {
    fn new(map: &Map, land: &Land, real: &Snap, b: u32) -> Set {
        let people = map.homes.len();
        let mut now = real.clone();
        now.people = none(people, state::GONE);
        now.undead = none(UNDEAD, state::DEAD);
        now.was = vec![-1; UNDEAD];
        now.fell = vec![i32::MIN; UNDEAD];
        now.asleep = vec![false; people];
        // (nobody drives through)
        now.cars.s.iter_mut().for_each(|s| *s = 0);
        let k = b as usize * 4;
        now.houses[k..k + 4].copy_from_slice(&[house::POWER, 0, 0, 0]);
        now.stock[b as usize] = 255;
        now.boards[b as usize] = 0;
        // (nor has anything happened here)
        now.marks = Marks::default();
        let plan = Plan::new(map, land, b);
        let mid = (plan.lot.x, plan.lot.y);
        Set { plan, now, steps: vec![], look: (mid, 1.0) }
    }

    fn put(&mut self, undead: bool, k: usize, at: At, act: i8) {
        let (plan, now) = (&self.plan, &mut self.now);
        let f = if undead { &mut now.undead } else { &mut now.people };
        let lot = &plan.lot;
        let (b, floor, room, p) = match at {
            At::Room(floor, room) => (plan.b as i32, floor, room as i16, (lot.x, lot.y)),
            At::Yard(u, v) => (-1, 0, -1, lot.outward((u, v + lot.d / 2.0 * v.signum()))),
            At::Spot(u, v) => (-1, 0, -1, lot.outward((u, v))),
        };
        (f.at[k], f.floor[k], f.room[k]) = (b, floor as i8, room);
        ((f.x[k], f.y[k]), f.act[k]) = (p, act);
        f.s[k] = if undead { 0 } else { state::AWARE };
    }

    fn person(&mut self, p: u32, at: At, act: i8) {
        self.put(false, p as usize, at, act);
    }

    fn undead(&mut self, z: usize, at: At, act: i8) {
        self.put(true, z, at, act);
    }

    fn dies(&mut self, p: u32) {
        self.now.people.s[p as usize] |= state::DEAD;
    }

    /// Who died gets up, as the `z`th of the undead.
    fn rises(&mut self, p: u32, z: usize) {
        let f = &self.now.people;
        let at = At::Room(f.floor[p as usize].max(0) as usize, f.room[p as usize].max(0) as usize);
        self.now.was[z] = p as i32;
        self.undead(z, at, ROAM);
    }

    /// How the building is: some of `record::house`, and DARK.
    fn house(&mut self, bits: u8) {
        self.now.houses[self.plan.b as usize * 4] = bits;
    }

    /// This is how things stand now.
    fn show(&mut self, holds: f32, text: &str) {
        let b = self.plan.b as i32;
        let there =
            |f: &Figures| f.at.iter().zip(&f.s).filter(|x| *x.0 == b && x.1 & (state::DEAD | state::GONE) == 0).count();
        let k = b as usize * 4;
        let now = &mut self.now;
        (now.houses[k + 1], now.houses[k + 2]) = (there(&now.people).min(255) as u8, there(&now.undead).min(255) as u8);
        now.tick += 1;
        self.steps.push(Step {
            snap: Arc::new(now.clone()),
            text: text.into(),
            holds,
            at: self.look.0,
            close: self.look.1,
            hour: None,
        });
    }

    /// From now on look there: m from the building's middle, and how close.
    fn look(&mut self, at: P, close: f32) {
        self.look = (self.plan.lot.outward(at), close);
    }

    /// The first room of the ground floor by one of these names, or else one with these uses.
    fn room(&self, names: &[&str], flags: u8) -> At {
        let rooms = &self.plan.storeys[0].rooms;
        let named = names.iter().find_map(|n| rooms.iter().position(|r| r.name == *n));
        At::Room(0, named.or_else(|| rooms.iter().position(|r| r.flags & flags == flags)).unwrap_or(0))
    }

    fn hub(&self) -> At {
        self.room(&[], HUB)
    }

    fn end(self, hour: f32, broken: Option<usize>) -> Scene {
        Scene { b: self.plan.b, hour, broken, steps: self.steps, open: true }
    }
}

/// The buildings of these kinds that will do, those in the thick of a town first.
fn find(map: &Map, land: &Land, kinds: &[i8], good: impl Fn(u32) -> bool) -> Option<u32> {
    let mut all: Vec<(usize, u8, u32)> = (map.houses.iter().enumerate())
        .filter_map(|(k, h)| Some((kinds.iter().position(|x| *x == h.kind)?, 255 - land.dense(h.x, h.y), k as u32)))
        .collect();
    all.sort_unstable();
    all.into_iter().map(|x| x.2).find(|&b| good(b))
}

/// Who lives there: the grown-ups first.
pub(super) fn family(map: &Map, b: u32) -> Vec<u32> {
    let mut all: Vec<u32> = (0..map.homes.len() as u32).filter(|&p| map.homes[p as usize] == b as i32).collect();
    all.sort_by_key(|&p| (map.folk[p as usize].body == 2, p));
    all
}

/// The nearest to a building who look so.
fn neighbors(map: &Map, b: u32, n: usize, like: impl Fn(&Folk) -> bool) -> Vec<u32> {
    let h = &map.houses[b as usize];
    let far = |p: &u32| {
        usize::try_from(map.homes[*p as usize])
            .ok()
            .map_or(f32::MAX, |k| dist((map.houses[k].x, map.houses[k].y), (h.x, h.y)))
    };
    let mut all: Vec<u32> = (0..map.homes.len() as u32).filter(|&p| like(&map.folk[p as usize])).collect();
    all.sort_by(|p, q| far(p).total_cmp(&far(q)).then(p.cmp(q)));
    all.truncate(n);
    all
}

/// One of [`SCENES`] in this county, or None if it has no building for it.
pub fn scene(map: &Map, land: &Land, real: &Snap, which: usize) -> Option<Scene> {
    let set = |b: u32| Set::new(map, land, real, b);
    let lived = |b: u32| usize::from(map.fits[b as usize].1);
    let grown = |b: u32| family(map, b).iter().filter(|&&p| map.folk[p as usize].body != 2).count();
    let low = |b: u32| map.floors[b as usize] <= 1;
    let house = |good: &dyn Fn(u32) -> bool| find(map, land, &[0, 2], |b| low(b) && good(b));
    let night = house::POWER | DARK;
    Some(match which {
        0 => {
            let b = house(&|b| (3..=5).contains(&lived(b)) && (2..lived(b)).contains(&grown(b)))?;
            let (mut s, who) = (set(b), family(map, b));
            let (hall, kitchen, bed) = (s.hub(), s.room(&["kitchen"], HOME), s.room(&["main bedroom"], BED | LOCK));
            for (k, &p) in who.iter().enumerate() {
                s.person(p, if k == 0 { kitchen } else { hall }, A_STAY);
            }
            s.show(5.0, "An evening at home. One of them is in the kitchen, the others in the living room.");
            for z in 0..3 {
                s.undead(z, At::Yard(-3.0 + 3.0 * z as f32, -9.0), HUNT);
            }
            s.show(6.0, "The undead come up the front yard, drawn by the light.");
            who.iter().for_each(|&p| s.person(p, bed, A_HIDE));
            s.house(night);
            s.now.boards[b as usize] = 32;
            s.show(7.0, "The family runs for the bedroom, shuts the door and pushes the furniture against it.");
            s.house(night | house::BREACHED);
            (0..3).for_each(|z| s.undead(z, hall, HUNT));
            s.show(8.0, "They break in at the front.");
            s.undead(0, bed, HUNT);
            s.undead(1, bed, HUNT);
            s.show(8.0, "Two of them are at the bedroom door. It holds, for now.");
            s.undead(2, kitchen, ROAM);
            s.show(9.0, "The third wanders through the kitchen. One door is all that keeps the family from them.");
            s.end(21.0, None)
        }
        1 => {
            let kitchen_window = |b: u32| {
                let s = &Plan::new(map, land, b).storeys[0];
                s.windows.iter().position(|w| s.rooms[w.room].name == "kitchen")
            };
            let b = house(&|b| lived(b) == 2 && grown(b) == 2 && kitchen_window(b).is_some())?;
            let (mut s, who) = (set(b), family(map, b));
            let glass = kitchen_window(b)?;
            let w = s.plan.storeys[0].windows[glass];
            let out = |by: f32, along: f32| match w.side {
                0 => At::Yard(w.at.0 + along, -by),
                2 => At::Yard(w.at.0 + along, by),
                1 => At::Spot(w.at.0 + by, w.at.1 + along),
                _ => At::Spot(w.at.0 - by, w.at.1 + along),
            };
            let (near, by) = (out(2.0, 0.0), out(7.0, 2.0));
            let (hall, kitchen, bed) = (s.hub(), s.room(&["kitchen"], HOME), s.room(&["bedroom"], BED | LOCK));
            s.person(who[0], kitchen, A_STAY);
            s.person(who[1], bed, A_STAY);
            s.now.asleep[who[1] as usize] = true;
            s.show(5.0, "Late at night. One of them is still up in the kitchen, the other asleep.");
            s.undead(0, by, HUNT);
            s.show(5.0, "Somebody comes along the wall, to the only light there is.");
            s.undead(0, near, HUNT);
            s.undead(1, by, HUNT);
            s.show(5.0, "It is at the kitchen window.");
            s.house(house::POWER | house::BREACHED);
            s.undead(0, kitchen, HUNT);
            s.person(who[0], kitchen, A_FREEZE);
            s.show(6.0, "The window gives. It is in the kitchen with them.");
            s.person(who[0], hall, A_FLEE);
            s.now.asleep[who[1] as usize] = false;
            s.person(who[1], hall, A_STAY);
            s.undead(1, kitchen, HUNT);
            s.show(6.0, "One gets away into the living room. The noise has woken the other.");
            s.undead(0, hall, HUNT);
            s.person(who[0], hall, A_FIGHT);
            s.person(who[1], bed, A_HIDE);
            s.show(9.0, "The first comes after them.");
            s.end(23.5, Some(glass))
        }
        2 => {
            // (a house whose back door is not in the living room)
            let two = |b: u32| {
                let s = &Plan::new(map, land, b).storeys[0];
                let hub = s.rooms.iter().position(|r| r.is(HUB));
                s.doors.iter().any(|d| d.to == OUT && Some(d.from) != hub && s.rooms[d.from].name == "kitchen")
            };
            let b = house(&|b| lived(b) == 1 && grown(b) == 1 && two(b))?;
            let (mut s, who) = (set(b), family(map, b));
            let (hall, kitchen) = (s.hub(), s.room(&["kitchen"], HOME));
            s.person(who[0], hall, A_STAY);
            s.show(4.0, "Afternoon. Somebody is alone at home.");
            for z in 0..3 {
                s.undead(z, At::Yard(-2.0 + 2.0 * z as f32, -5.0), HUNT);
            }
            s.show(6.0, "The undead stand before the front door.");
            s.person(who[0], kitchen, A_FLEE);
            s.house(house::POWER | house::BREACHED);
            (0..3).for_each(|z| s.undead(z, hall, HUNT));
            s.show(6.0, "They come in at the front as the one they are after runs to the kitchen.");
            let back = s.plan.lot.d / 2.0;
            s.look((3.0, back), 1.0);
            s.person(who[0], At::Yard(4.0, 7.0), A_FLEE);
            (0..2).for_each(|z| s.undead(z, kitchen, HUNT));
            s.show(7.0, "The kitchen has a door of its own. Out by the back, and away over the yard.");
            s.person(who[0], At::Yard(9.0, 24.0), A_FLEE);
            s.show(7.0, "What they came for is gone. They have the house to themselves.");
            s.end(16.5, None)
        }
        3 => {
            let b = find(map, land, &[8, 9, 21], |_| true)?;
            let mut s = set(b);
            let rooms: Vec<usize> = (0..s.plan.storeys[0].rooms.len()).collect();
            let hub = s.hub();
            let At::Room(_, hall) = hub else { return None };
            // from the entrance to the farthest room
            let mid = |k: usize| s.plan.storeys[0].rooms[k].r.mid();
            let door = s.plan.entry();
            let mut far: Vec<usize> = rooms.iter().copied().filter(|&k| k != hall).collect();
            far.sort_by(|&p, &q| dist(mid(p), door).total_cmp(&dist(mid(q), door)));
            let staff = neighbors(map, b, 6, |f| matches!(f.top, 40 | 41) && f.body != 2);
            let ill = neighbors(map, b, 12, |f| !matches!(f.top, 40 | 41));
            let all: Vec<u32> = staff.iter().copied().chain(ill).collect();
            for (k, &p) in all.iter().enumerate() {
                s.person(p, At::Room(0, far[k % far.len()]), A_STAY);
                let beds = s.plan.storeys[0].rooms[far[k % far.len()]].is(BED);
                s.now.asleep[p as usize] = beds && !staff.contains(&p);
            }
            s.show(5.0, "The hospital at night: the staff at work, the patients in their beds.");
            s.house(house::POWER | house::BREACHED);
            (0..5).for_each(|z| s.undead(z, hub, HUNT));
            s.show(7.0, "Five of the undead are in the corridor.");
            // each room falls, and those who fell in it get up and go on to the next
            let mut z = 5;
            let mut last: Vec<u32> = vec![];
            for (n, &k) in far.iter().enumerate().take(4) {
                let name = s.plan.storeys[0].rooms[k].name.clone();
                let name = if name.starts_with("ward") { name } else { format!("the {name}") };
                let (r, h) = (s.plan.storeys[0].rooms[k].r, s.plan.storeys[0].rooms[hall].r);
                s.look(
                    ((r.mid().0 + r.mid().0.clamp(h.a0, h.a1)) / 2.0, (r.mid().1 + r.mid().1.clamp(h.b0, h.b1)) / 2.0),
                    1.9,
                );
                for q in last.drain(..) {
                    s.rises(q, z);
                    s.undead(z, At::Room(0, k), ROAM);
                    z += 1;
                }
                let here: Vec<u32> =
                    all.iter().copied().enumerate().filter(|(i, _)| far[i % far.len()] == k).map(|x| x.1).collect();
                (0..5).for_each(|z| s.undead(z, At::Room(0, k), HUNT));
                // (one gets away to the room after, if there is one)
                for (i, &p) in here.iter().enumerate() {
                    s.now.asleep[p as usize] = false;
                    match far.get(n + 1).filter(|_| i == 0) {
                        Some(&next) => s.person(p, At::Room(0, next), A_FLEE),
                        None => s.person(p, At::Room(0, k), if i % 2 == 0 { A_FIGHT } else { A_FREEZE }),
                    }
                }
                s.show(5.5, &format!("They are in {name}."));
                for &p in here.iter().skip(usize::from(n + 1 < far.len())) {
                    s.dies(p);
                    last.push(p);
                }
                s.show(5.0, &format!("Lost: {name}. Those who died there will get up again."));
            }
            for q in last {
                s.rises(q, z);
                z += 1;
            }
            s.look((0.0, 0.0), 1.0);
            s.show(8.0, "Room by room the dead outnumber the living.");
            s.end(22.0, None)
        }
        4 => {
            let b = house(&|b| lived(b) == 1 && grown(b) == 1 && map.houses[b as usize].kind == 0)?;
            let (mut s, who) = (set(b), family(map, b));
            let (hall, kitchen, bath) = (s.hub(), s.room(&["kitchen"], HOME), s.room(&["bathroom"], LOCK));
            s.person(who[0], bath, A_HIDE);
            s.house(night | house::BREACHED);
            s.now.boards[b as usize] = 200;
            s.show(5.0, "The boards did not hold. Whoever lives here has locked themselves in the bathroom.");
            (0..2).for_each(|z| s.undead(z, hall, ROAM));
            s.show(7.0, "Two are in the living room, a wall away. They do not know that anybody is here.");
            s.undead(0, kitchen, ROAM);
            s.show(7.0, "One goes on into the kitchen.");
            s.undead(0, hall, ROAM);
            s.undead(1, kitchen, ROAM);
            s.show(7.0, "To and fro. Not a sound from the bathroom.");
            s.undead(0, At::Yard(-4.0, -12.0), ROAM);
            s.undead(1, At::Yard(3.0, -16.0), ROAM);
            s.show(9.0, "They leave as they came. The door stays shut.");
            s.end(20.5, None)
        }
        5 => {
            let b = house(&|b| lived(b) == 1 && grown(b) == 1 && map.houses[b as usize].kind == 0)?;
            let b = find(map, land, &[0], |o| o != b && low(o) && lived(o) == 2 && grown(o) == 2).unwrap_or(b);
            let (mut s, who) = (set(b), family(map, b));
            let hall = s.hub();
            who.iter().for_each(|&p| s.person(p, hall, A_STAY));
            let front = -s.plan.lot.d / 2.0;
            s.look((0.0, front - 4.0), 0.85);
            for z in 0..7 {
                s.undead(z, At::Yard(-15.0 + 5.0 * z as f32, -17.0 - 3.0 * (z % 3) as f32), ROAM);
            }
            s.show(5.0, "The house is safe. The street is not.");
            who.iter().enumerate().for_each(|(k, &p)| s.person(p, At::Yard(-1.0 + 2.0 * k as f32, -6.0), A_STAY));
            s.show(6.0, "They have to go out all the same.");
            for z in 0..7 {
                s.undead(z, At::Yard(-7.5 + 2.5 * z as f32, -12.0 - 2.0 * (z % 2) as f32), HUNT);
            }
            who.iter().for_each(|&p| s.person(p, At::Yard(0.0, -5.0), A_FREEZE));
            s.show(6.0, "Heads turn. There is no way through.");
            who.iter().for_each(|&p| s.person(p, hall, A_FLEE));
            s.show(6.0, "Back in, and quickly.");
            (0..7).for_each(|z| s.undead(z, At::Yard(-4.5 + 1.5 * z as f32, -1.5), HUNT));
            s.now.houses[b as usize * 4 + 3] = 7;
            who.iter().for_each(|&p| s.person(p, hall, A_HIDE));
            s.show(8.0, "Now they know where to look.");
            s.end(18.5, None)
        }
        6 => {
            let b = find(map, land, &[11, 5, 18], |_| true)?;
            let mut s = set(b);
            let hub = s.hub();
            let At::Room(_, hall) = hub else { return None };
            let other = (0..s.plan.storeys[0].rooms.len()).find(|&k| k != hall).unwrap_or(hall);
            let all = neighbors(map, b, 14, |_| true);
            all.iter().for_each(|&p| s.person(p, hub, A_STAY));
            let front = -s.plan.lot.d / 2.0;
            s.look((0.0, front), 0.95);
            s.show(6.0, "Fourteen people have taken shelter together.");
            s.house(house::POWER | house::BREACHED);
            (0..4).for_each(|z| s.undead(z, At::Room(0, other), HUNT));
            s.show(6.0, "The undead are in by the back rooms.");
            (0..4).for_each(|z| s.undead(z, hub, HUNT));
            for (k, &p) in all.iter().enumerate() {
                if k < 11 {
                    s.person(p, At::Yard(-9.0 + 1.8 * k as f32, -12.0 - 1.5 * (k % 3) as f32), A_FLEE);
                } else {
                    s.person(p, hub, A_FREEZE);
                }
            }
            s.show(9.0, "All of them make for the same door. It takes one at a time.");
            all[11..].iter().for_each(|&p| s.dies(p));
            for (k, &p) in all[..11].iter().enumerate() {
                s.person(p, At::Yard(-30.0 + 6.0 * k as f32, -32.0), A_FLEE);
            }
            s.show(8.0, "Eleven get out. Three were too far from the door.");
            s.end(17.0, None)
        }
        _ => return None,
    })
}

/// Buildings worth a look inside, of any county: what they are, and which.
pub fn examples(map: &Map, land: &Land) -> Vec<(&'static str, u32)> {
    let floors = |b: u32| map.floors[b as usize];
    let lived = |b: u32| map.fits[b as usize].1;
    let any = |_: u32| true;
    let all = [
        ("A small house", find(map, land, &[0, 3], |b| floors(b) == 1 && lived(b) == 2)),
        ("A large house", find(map, land, &[0, 2], |b| floors(b) == 2 && lived(b) >= 5)),
        ("A farmhouse", find(map, land, &[2], any)),
        ("Apartments", find(map, land, &[1], any)),
        ("A grocery store", find(map, land, &[4, 5], any)),
        ("A pharmacy", find(map, land, &[6], any)),
        ("A diner", find(map, land, &[18], any)),
        ("A hospital", find(map, land, &[8], any)),
        ("A clinic", find(map, land, &[9], any)),
        ("A school", find(map, land, &[10], any)),
        ("A church", find(map, land, &[11], any)),
        ("The sheriff's office", find(map, land, &[15], any)),
        ("A motel", find(map, land, &[20], any)),
    ];
    all.into_iter().filter_map(|(n, b)| Some((n, b?))).collect()
}

/// A scene that is being shown.
pub struct Play {
    pub scene: Scene,
    /// The step on the screen.
    pub at: usize,
}

impl Play {
    /// Shows the first step, in place of whatever was shown.
    pub fn begin(scene: Scene, live: &mut Live) -> Play {
        live.forget();
        live.inside.forced = scene.broken.map(|w| (scene.b, w));
        live.take(scene.steps[0].snap.clone());
        Play { scene, at: 0 }
    }

    /// The next step. Whether there was one.
    pub fn next(&mut self, live: &mut Live) -> bool {
        let Some(s) = self.scene.steps.get(self.at + 1) else { return false };
        live.take(s.snap.clone());
        self.at += 1;
        true
    }

    /// Any step at all, at once: nobody walks there from the one before.
    pub fn jump(&mut self, at: usize, live: &mut Live) {
        self.at = at.min(self.scene.steps.len() - 1);
        live.forget();
        live.take(self.step().snap.clone());
    }

    /// Back to the run as it stands.
    pub fn end(self, live: &mut Live, real: Option<Arc<Snap>>) {
        live.forget();
        live.inside.forced = None;
        if let Some(s) = real {
            live.take(s);
        }
    }

    pub fn step(&self) -> &Step {
        &self.scene.steps[self.at]
    }
}
