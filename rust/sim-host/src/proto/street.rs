//! One street of the county as it could look before the outbreak, on its first night, while people
//! flee, when it is lost, and weeks later; and the same street with the outbreak held. Made up like the
//! scenes of [`super::staged`], and seen from one place, so that its days can be laid side by side.
//!
//! It is made of marks and snapshots as a run hands them over, and drawn by the same rules. One thing
//! in it no run has yet: a house on fire. The engine knows no fire.

use sim_core::history::record::{house, state};
use sim_core::tick::decide::{A_FIGHT, A_FLEE, A_HIDE, A_STAY};

use super::gait::{dist, P};
use super::land::Land;
use super::staged::{family, none, Scene, Step, HUNT, ROAM, UNDEAD};
use crate::map::Map;
use crate::marks::{Mark, Marks, What};
use crate::snap::{Snap, DARK};

/// The home it is about, the homes along the street, its middle and which way it runs.
type Place = (u32, Vec<u32>, P, P);

/// The two, as the menu names them.
pub const STREETS: [&str; 2] = ["One street, lost", "The same street, held"];

const DAY: i64 = 288;
/// m about the middle of the street that the scene plays in.
const AROUND: f32 = 75.0;

struct Street<'a> {
    map: &'a Map,
    b: u32,
    /// The houses on it, the nearest first.
    near: Vec<u32>,
    /// A place on the road before the first house, and which way the road goes.
    mid: P,
    way: P,
    /// What the camera looks at, all the while.
    look: P,
    now: Snap,
    steps: Vec<Step>,
}

/// A home on a town's street with others all about it.
fn choose(map: &Map, land: &Land) -> Option<Place> {
    let mut best: Option<(i32, Place)> = None;
    for (b, h) in map.houses.iter().enumerate().filter(|(b, h)| h.kind == 0 && map.fits[*b].1 > 1) {
        if !(3..=200).contains(&land.dense(h.x, h.y)) {
            continue;
        }
        let Some((r, mid, far)) = land.road(map, h.x, h.y, 45.0) else { continue };
        let (r, kind) = map.roads[r as usize];
        let long = (r[2] - r[0]).hypot(r[3] - r[1]);
        if long < 60.0 || far > 32.0 || kind == 0 {
            continue;
        }
        let mut near: Vec<u32> = map.houses_in(mid.0 - AROUND, mid.1 - AROUND, 2.0 * AROUND);
        let off = |k: &u32| dist((map.houses[*k as usize].x, map.houses[*k as usize].y), mid);
        near.retain(|k| off(k) < AROUND);
        near.sort_by(|p, q| off(p).total_cmp(&off(q)).then(p.cmp(q)));
        let homes = near.iter().filter(|k| map.houses[**k as usize].kind == 0 && map.fits[**k as usize].1 > 0).count();
        let close = near.iter().filter(|k| map.houses[**k as usize].kind == 0 && off(k) < 42.0).count();
        // (as many as fit, but no more than one can take in)
        let good = homes.min(9) as i32 * 4 + close.min(6) as i32 * 6 - (near.len() as i32 - 11).max(0) * 3;
        if homes >= 4 && best.as_ref().is_none_or(|b| good > b.0) {
            near.retain(|k| *k != b as u32);
            near.insert(0, b as u32);
            best = Some((good, (b as u32, near, mid, ((r[2] - r[0]) / long, (r[3] - r[1]) / long))));
        }
    }
    best.map(|b| b.1)
}

impl Street<'_> {
    /// `a` m along the road from its middle, `c` m to its left.
    fn at(&self, a: f32, c: f32) -> P {
        (self.mid.0 + self.way.0 * a - self.way.1 * c, self.mid.1 + self.way.1 * a + self.way.0 * c)
    }

    fn mark(&mut self, what: What, at: P, b: i32, who: i32, n: u16) {
        self.now.marks.add(&[Mark { t: self.now.tick as i32, what, x: at.0, y: at.1, b, room: 0, who, n, floor: -1 }]);
    }

    /// Something happens to the `k`th house.
    fn on(&mut self, what: What, k: usize, n: u16) {
        let Some(&b) = self.near.get(k) else { return };
        let h = &self.map.houses[b as usize];
        self.mark(what, (h.x, h.y), b as i32, -1, n);
    }

    fn house(&mut self, k: usize, bits: u8, boards: u8) {
        let Some(&b) = self.near.get(k) else { return };
        self.now.houses[b as usize * 4] = bits;
        self.now.boards[b as usize] = boards;
    }

    fn all(&mut self, bits: u8) {
        (0..self.near.len()).for_each(|k| self.house(k, bits, 0));
    }

    fn person(&mut self, p: u32, at: P, act: i8) {
        let (f, k) = (&mut self.now.people, p as usize);
        (f.x[k], f.y[k], f.at[k], f.s[k], f.act[k]) = (at.0, at.1, -1, state::AWARE, act);
    }

    fn home(&mut self, p: u32) {
        let (f, k) = (&mut self.now.people, p as usize);
        let b = self.map.homes[k];
        let h = &self.map.houses[b.max(0) as usize];
        (f.x[k], f.y[k], f.at[k], f.s[k], f.act[k]) = (h.x, h.y, b, state::AWARE, A_STAY);
    }

    fn gone(&mut self, p: u32) {
        self.now.people.s[p as usize] = state::GONE;
        self.mark(What::Left, self.mid, -1, p as i32, 1);
    }

    fn dies(&mut self, p: u32, at: P) {
        self.person(p, at, A_STAY);
        self.now.people.s[p as usize] = state::DEAD;
        self.mark(What::Died, at, -1, p as i32, 1);
    }

    fn undead(&mut self, z: usize, at: P, act: i8) {
        let f = &mut self.now.undead;
        (f.x[z], f.y[z], f.at[z], f.s[z], f.act[z]) = (at.0, at.1, -1, 0, act);
    }

    fn away(&mut self, z: std::ops::Range<usize>) {
        z.for_each(|z| (self.now.undead.s[z], self.now.undead.x[z], self.now.undead.y[z]) = (state::DEAD, 0.0, 0.0));
    }

    /// The undead put down where they stand.
    fn felled(&mut self, z: usize) {
        self.now.undead.s[z] |= state::DEAD;
        self.now.fell[z] = self.now.tick as i32;
        let at = (self.now.undead.x[z], self.now.undead.y[z]);
        self.mark(What::Fought, at, -1, -1, 1);
    }

    /// The `n`th car of the street left standing on the road.
    fn leave(&mut self, n: usize, at: P) {
        let mine = |k: &usize| self.now.cars.kind[*k] < 2 && self.now.cars.b[*k] >= 0;
        let near = |k: &usize| usize::try_from(self.now.cars.b[*k]).is_ok_and(|b| self.near.contains(&(b as u32)));
        let Some(k) = (0..self.now.cars.x.len()).find(|k| mine(k) && near(k)) else { return };
        let c = &mut self.now.cars;
        (c.x[k], c.y[k], c.b[k], c.s[k]) = (at.0, at.1, -1, 4);
        self.mark(What::LeftCar, at, -1, k as i32, n as u16);
    }

    fn show(&mut self, hour: f32, holds: f32, text: &str) {
        for &b in &self.near {
            let k = b as usize * 4;
            let there = |f: &crate::snap::Figures| {
                let in_it =
                    f.at.iter().zip(&f.s).filter(|x| *x.0 == b as i32 && x.1 & (state::DEAD | state::GONE) == 0);
                in_it.count().min(255) as u8
            };
            (self.now.houses[k + 1], self.now.houses[k + 2]) = (there(&self.now.people), there(&self.now.undead));
        }
        self.steps.push(Step {
            snap: std::sync::Arc::new(self.now.clone()),
            text: text.into(),
            holds,
            at: self.look,
            close: 1.0,
            hour: Some(hour),
        });
        self.now.tick += 1;
    }

    /// Goes on to so many days later: nothing on the screen walks there from where it was.
    fn later(&mut self, days: i64) {
        self.now.tick += days * DAY;
    }
}

/// One of [`STREETS`], or None if the county has no street for it.
pub fn scene(map: &Map, land: &Land, real: &Snap, which: usize) -> Option<Scene> {
    let (b, near, mid, way) = choose(map, land)?;
    let mut now = real.clone();
    now.people = none(map.homes.len(), state::GONE);
    now.undead = none(UNDEAD, state::DEAD);
    now.was = vec![-1; UNDEAD];
    now.fell = vec![i32::MIN; UNDEAD];
    now.asleep = vec![false; map.homes.len()];
    now.marks = Marks::default();
    now.houses.as_chunks_mut::<4>().0.iter_mut().for_each(|h| *h = [house::POWER, 0, 0, 0]);
    now.boards.iter_mut().for_each(|b| *b = 0);
    now.stock.iter_mut().for_each(|s| *s = 255);
    // (all cars at home, where their people are)
    for k in 0..now.cars.x.len() {
        let c = &mut now.cars;
        c.s[k] = if c.b[k] >= 0 { 0 } else { 6 };
    }
    let next = near.get(1).map_or(mid, |&k| (map.houses[k as usize].x, map.houses[k as usize].y));
    let look = (mid.0 + 0.4 * (next.0 - mid.0), mid.1 + 0.4 * (next.1 - mid.1));
    let mut s = Street { map, b, near, mid, way, look, now, steps: vec![] };
    let folk: Vec<u32> = s.near.iter().flat_map(|&b| family(map, b)).collect();
    if folk.len() < 8 {
        return None;
    }
    let night = house::POWER | DARK;
    let own = |k: usize| folk[k % folk.len()];

    // --- before, and the first night: the same in both
    folk.iter().for_each(|&p| s.home(p));
    let out = [(-9.0, 7.0), (-7.6, 7.4), (6.0, -7.0), (14.0, 7.2), (15.4, 6.8), (-22.0, -7.0)];
    out.iter().enumerate().for_each(|(k, o)| s.person(own(k), s.at(o.0, o.1), A_STAY));
    s.show(19.4, 9.0, "An ordinary evening. People are home or out for a walk, and the lights come on.");
    s.later(1);
    folk.iter().for_each(|&p| s.home(p));
    s.person(own(0), s.at(-3.0, 5.5), A_STAY);
    s.undead(0, s.at(7.0, 6.0), HUNT);
    s.show(22.6, 6.0, "The first night. Somebody goes out to see who is standing in the street.");
    s.undead(0, s.at(-2.0, 5.5), HUNT);
    s.person(own(0), s.at(-3.0, 5.5), A_FIGHT);
    s.mark(What::Bitten, s.at(-3.0, 5.5), -1, own(0) as i32, 1);
    s.show(22.7, 8.0, "They are bitten before anybody understands what it is.");

    if which == 0 {
        s.later(1);
        s.away(0..1);
        s.gone(own(0));
        for (k, (a, c)) in [(-17.0, 0.0), (-9.0, 1.0), (4.0, -1.0), (19.0, 0.0)].into_iter().enumerate() {
            s.leave(k, s.at(a, c));
        }
        for k in 1..9 {
            s.person(own(k), s.at(-40.0 + 9.5 * k as f32, if k % 2 == 0 { 4.6 } else { -4.8 }), A_FLEE);
        }
        (0..7).for_each(|z| s.undead(z, s.at(24.0 + 4.0 * z as f32, -6.0 + 3.0 * (z % 5) as f32), HUNT));
        s.on(What::Breached, 1, 9);
        s.house(1, house::POWER | house::BREACHED, 0);
        s.show(8.3, 6.0, "Two mornings on. Everybody leaves at once, and the road does not hold them all.");
        for k in 1..9 {
            s.person(own(k), s.at(-66.0 + 9.0 * k as f32, if k % 2 == 0 { 5.2 } else { -5.4 }), A_FLEE);
        }
        (0..7).for_each(|z| s.undead(z, s.at(3.0 + 4.0 * z as f32, -5.0 + 2.4 * (z % 5) as f32), HUNT));
        s.dies(own(8), s.at(5.0, 5.2));
        s.dies(own(7), s.at(-1.5, -5.4));
        s.show(8.4, 9.0, "They leave the cars and run. Not all of them get away.");

        s.later(4);
        folk.iter().skip(1).filter(|p| ![own(7), own(8)].contains(p)).for_each(|&p| s.gone(p));
        // one house holds, boarded up
        s.all(DARK);
        s.house(0, DARK, 255);
        s.on(What::Besieged, 0, 12);
        for (k, n) in [(1, 14), (2, 11), (3, 9), (4, 6)] {
            s.on(What::Breached, k, n);
            s.house(k, house::BREACHED, if k == 3 { 90 } else { 0 });
        }
        // (those who fell on the third and fourth day)
        s.now.tick -= 2 * DAY;
        for (k, (a, c)) in [(-20.0, 3.0), (11.0, -3.0), (24.0, 7.0), (-30.0, -6.0), (-4.0, 8.5)].into_iter().enumerate()
        {
            s.mark(What::Fought, s.at(a, c), -1, -1, 3);
            if folk.len() > 10 + k {
                s.dies(folk[10 + k], s.at(a + 3.0, c));
            }
        }
        s.now.tick += 2 * DAY;
        s.on(What::Burnt, 1, 1);
        for z in 0..UNDEAD - 4 {
            let (a, c) = (-48.0 + 3.6 * z as f32, [-9.0, 5.0, -2.0, 9.0, 1.5][z % 5]);
            s.undead(z, s.at(a, c), if z % 4 == 0 { HUNT } else { ROAM });
        }
        s.show(21.4, 12.0, "The first week ends. The power is out, a house burns, and the street belongs to the dead.");

        s.later(19);
        s.away(2..UNDEAD);
        s.on(What::Burnt, 1, 2);
        s.mark(What::Storm, (0.0, 0.0), -1, -1, 1);
        s.undead(0, s.at(-13.0, 6.0), ROAM);
        s.undead(1, s.at(29.0, -6.5), ROAM);
        let lost = |p: &u32| {
            folk.iter().position(|q| q == p).is_some_and(|k| k == 0 || k == 7 || k == 8 || (10..15).contains(&k))
        };
        let one = family(map, b).into_iter().rev().find(|p| !lost(p))?;
        s.home(one);
        s.now.people.act[one as usize] = A_HIDE;
        s.show(
            10.5,
            14.0,
            "Weeks later. The horde has moved on, but what it did is still to be read here. Behind boards, somebody is alive.",
        );
    } else {
        s.later(1);
        folk.iter().for_each(|&p| s.home(p));
        s.gone(own(0));
        s.undead(0, s.at(-12.0, 5.0), HUNT);
        s.undead(1, s.at(9.0, -5.0), HUNT);
        s.felled(0);
        s.felled(1);
        s.mark(What::Shots, s.at(-6.0, 3.0), -1, -1, 14);
        s.mark(What::Roadblock, s.at(-19.0, 0.0), -1, -1, 1);
        s.on(What::Breached, 1, 3);
        s.house(1, house::POWER | house::BREACHED, 0);
        for (k, (a, c)) in [(-15.6, 2.4), (-15.0, -2.0), (-1.0, 5.6), (0.8, 5.0)].into_iter().enumerate() {
            s.person(own(k + 1), s.at(a, c), A_STAY);
        }
        s.show(8.3, 9.0, "The morning after. Neighbors have put two of the dead down, and the road is closed.");

        s.later(4);
        folk.iter().skip(1).for_each(|&p| s.home(p));
        for k in 0..s.near.len() {
            s.house(k, if k == 1 { night | house::BREACHED } else { night }, if k % 3 == 1 { 60 } else { 200 });
        }
        for (k, (a, c)) in [(-21.6, 1.0), (-28.0, -8.5), (-25.0, 5.0)].into_iter().enumerate() {
            s.undead(k + 2, s.at(a, c), HUNT);
            if k > 0 {
                s.felled(k + 2);
            }
        }
        for (k, (a, c)) in [(-16.4, 2.0), (-15.8, -2.4)].into_iter().enumerate() {
            s.person(own(k + 1), s.at(a, c), A_FIGHT);
        }
        s.show(
            21.4,
            12.0,
            "The first week ends here too. Windows are boarded, the lights stay off, and the road is watched.",
        );

        s.later(19);
        s.away(0..UNDEAD);
        s.mark(What::Storm, (0.0, 0.0), -1, -1, 1);
        s.mark(What::AllClear, (0.0, 0.0), -1, -1, 1);
        folk.iter().skip(1).for_each(|&p| s.home(p));
        s.all(house::POWER);
        for k in 0..s.near.len() {
            s.on(What::CameBack, k, 1);
        }
        for (k, (a, c)) in [(-9.0, 7.0), (-7.6, 7.4), (6.0, -7.0), (14.0, 7.2), (-22.0, -7.0)].into_iter().enumerate() {
            s.person(own(k + 1), s.at(a, c), A_STAY);
        }
        s.show(
            10.5,
            14.0,
            "Weeks later. People are out again. A few panes are still missing, and where the blood was scrubbed off it can be seen.",
        );
    }
    Some(Scene { b: s.b, hour: 19.4, broken: None, steps: s.steps, open: false })
}
