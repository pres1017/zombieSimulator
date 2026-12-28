//! Watching a run while it is played.

use std::collections::{BTreeMap, VecDeque};

use super::{centre, Corner, Event, Figure, Lens, Sound, Told, Update, World, CRAWLS, NOT_NOTED};
use crate::history::record::{at_of, bits_of, house_of};
use crate::state::generated::Sim;
use crate::tick::decide::{A_FREEZE, A_STAY, HELD};
use crate::tick::Run;

/// Whether fear keeps them from running, as it was when they last decided (`sim.fright`, which is what their story
/// says too): for whoever looks on that is no calm staying put. `Some(true)`: they stand frozen; `Some(false)`: they
/// go on as they were, and have not the nerve to run.
pub fn fright(s: &Sim, p: usize) -> Option<bool> {
    let h = &s.H;
    let how = s.fright.as_ref().map_or(0, |v| v.data[p]);
    if how == 0 || ![A_STAY, A_FREEZE].contains(&h.action.data[p]) || h.asleep.data[p] {
        return None;
    }
    Some(how == HELD && !h.moving.data[p])
}

impl World for Run {
    fn tick(&self) -> i64 {
        self.sim().tick
    }
    fn people(&self) -> usize {
        self.sim().H.n as usize
    }
    fn person(&self, p: usize) -> Figure {
        let s = self.sim();
        let h = &s.H;
        Figure {
            who: p as i32,
            at: at_of(s, p),
            x: h.x.data[p],
            y: h.y.data[p],
            s: bits_of(s, p),
            act: match fright(s, p) {
                Some(true) => A_FREEZE,
                Some(false) => A_STAY,
                None => h.action.data[p],
            },
            floor: h.floor.data[p],
            room: s.interiors.h.data.get(p).copied().unwrap_or(NOT_NOTED.into()),
        }
    }
    fn undead(&self) -> usize {
        self.sim().Z.n as usize
    }
    fn one_of_undead(&self, k: usize) -> Figure {
        let s = self.sim();
        let z = &s.Z;
        let dead = if z.alive.data[k] { 0 } else { crate::history::record::state::DEAD };
        Figure {
            who: k as i32,
            at: z.b.data[k].max(crate::history::record::OUT),
            x: z.x.data[k],
            y: z.y.data[k],
            s: dead | if z.crawl.data[k] { CRAWLS } else { 0 },
            act: z.state.data[k],
            floor: z.floor.data[k],
            room: s.interiors.z.data.get(k).copied().unwrap_or(NOT_NOTED.into()),
        }
    }
    fn was(&self, z: usize) -> i32 {
        self.sim().Z.person.data[z]
    }
    fn houses(&self) -> usize {
        self.sim().b_hp.data.len()
    }
    fn place(&self, b: usize) -> (f32, f32) {
        let w = &self.sim().world.b;
        (w.x.data[b], w.y.data[b])
    }
    fn house(&self, b: usize) -> (u8, i32, i32) {
        let s = self.sim();
        (house_of(s, b), s.b_pressure.data[b], s.b_hp.data[b].round() as i32)
    }
}

/// Someone who watches a run in play. Any number of them can, each through their own lens; the
/// run knows of none.
pub struct Observer {
    lens: Lens,
    told: Told,
    /// Lines of the log seen, counted from the start of the run.
    lines: i64,
    /// Noted since the last update, of what will be gone by the next tick.
    next: Update,
    /// What was ahead of people on foot after the last tick (points), and of cars (roads).
    walks: BTreeMap<i64, VecDeque<(f64, f64)>>,
    drives: BTreeMap<i64, VecDeque<i64>>,
}

impl Observer {
    /// Watch from now on; of a run not begun yet, from the lines its log starts with.
    pub fn new(run: &Run, lens: Lens) -> Observer {
        let first = if run.sim().tick == 0 { run.snap.meta.events.len() } else { 0 };
        let mut o = Observer {
            lens,
            told: Told::default(),
            lines: run.sim().log.n - first as i64,
            next: Update::default(),
            walks: BTreeMap::new(),
            drives: BTreeMap::new(),
        };
        o.ways(run);
        o
    }

    pub fn lens(&self) -> &Lens {
        &self.lens
    }

    /// Look at something else, or in another way; the next update has everything there is to it.
    pub fn turn(&mut self, lens: Lens) {
        (self.lens, self.told) = (lens, Told::default());
    }

    /// To be called after each tick (and before the run is saved, which takes the log's lines with
    /// it): an update when one is due.
    pub fn after_tick(&mut self, run: &Run) -> Option<Update> {
        self.note(run);
        self.lens.due(run.sim().tick).then(|| self.look(run))
    }

    /// An update now, whether one is due or not.
    pub fn look(&mut self, run: &Run) -> Update {
        let noted = std::mem::take(&mut self.next);
        let mut u = self.told.look(run, &self.lens);
        (u.events, u.missed, u.sounds, u.corners) = (noted.events, noted.missed, noted.sounds, noted.corners);
        u
    }

    /// Everything again at the next look, as at the first.
    pub fn afresh(&mut self) {
        self.told = Told::default();
    }

    /// Note what the tick just played leaves no trace of. [`Observer::after_tick`] does.
    pub fn note(&mut self, run: &Run) {
        let s = run.sim();
        let t = s.tick - 1;
        let held = &run.snap.meta.events;
        let new = s.log.n - std::mem::replace(&mut self.lines, s.log.n);
        let lost = (new - held.len() as i64).max(0);
        self.next.missed += lost as u64;
        if self.lens.events.is_some() {
            let at = centre(run, &self.lens.scope);
            for (k, l) in held[held.len() - (new - lost) as usize..].iter().enumerate() {
                let n = s.log.n - (new - lost) + k as i64;
                let e = Event::read(n as u64, l);
                let place = |b: usize| (b < run.houses()).then(|| run.place(b));
                self.next.events.extend(e.filter(|e| self.lens.shows(e, at, place)));
            }
        }
        if let Some(far) = self.lens.sounds {
            let loud = run.last_sound.iter().filter(|e| e.2 >= f64::from(far));
            self.next.sounds.extend(loud.map(|e| Sound { t, x: e.0, y: e.1, range: e.2 as f32, kind: e.4 as i32 }));
        }
        self.ways(run);
    }

    /// What is no longer ahead of someone, they have passed.
    fn ways(&mut self, run: &Run) {
        if !self.lens.corners {
            return;
        }
        let s = run.sim();
        let t = s.tick - 1;
        let walks: BTreeMap<_, _> = s.H.path.0.iter().cloned().collect();
        let drives: BTreeMap<_, _> = s.V.route.0.iter().cloned().collect();
        let out = &mut self.next.corners;
        for (p, was) in &self.walks {
            let there = s.H.alive.data[*p as usize] && s.H.b.data[*p as usize] >= 0;
            let done = was.iter().take(passed(was, walks.get(p), there));
            out.extend(done.map(|&(x, y)| Corner { t, who: *p as i32, x: x as f32, y: y as f32 }));
        }
        for (v, of) in s.V.occ.0.iter() {
            let Some(was) = self.drives.get(v) else { continue };
            for &road in was.iter().take(passed(was, drives.get(v), false)) {
                let n = s.world.e_u.data[road as usize] as usize; // where they turned into it
                let (x, y) = (s.world.node_x.data[n], s.world.node_y.data[n]);
                out.extend(of.iter().map(|&p| Corner { t, who: p as i32, x, y }));
            }
        }
        (self.walks, self.drives) = (walks, drives);
    }
}

/// How many steps of a way are done, by what is left of it; if nothing is, all, once they are
/// `there`. Of a way given up for another there is nothing to say.
fn passed<T: PartialEq>(was: &VecDeque<T>, left: Option<&VecDeque<T>>, there: bool) -> usize {
    match left {
        Some(l) if l.len() <= was.len() && was.iter().skip(was.len() - l.len()).eq(l) => was.len() - l.len(),
        None if there => was.len(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_passed_is_what_is_no_longer_ahead() {
        let way = |x: &[i64]| x.iter().copied().collect::<VecDeque<_>>();
        let was = way(&[1, 2, 3, 4]);
        assert_eq!(passed(&was, Some(&way(&[3, 4])), false), 2);
        assert_eq!(passed(&was, Some(&was), false), 0);
        assert_eq!(passed(&was, None, true), 4, "they are there");
        assert_eq!(passed(&was, None, false), 0, "they stopped on the way");
        assert_eq!(passed(&was, Some(&way(&[7, 8])), false), 0, "they turned to go elsewhere");
        assert_eq!(passed(&was, Some(&way(&[0, 1, 2, 3, 4])), false), 0, "they go back a way first");
    }
}
