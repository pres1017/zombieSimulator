//! Fights as they are shown (Phase 3F.5): every blow that the engine settled and no other, whoever falls
//! falls when it is their turn, what comes of it is told only then, and none of it changes the run.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use sim_core::history::record::state;
use sim_core::tick::blows::{Came, Clash, Deed, How};
use sim_host::map::Map;
use sim_host::proto::clash::{Cue, Doing, Who, ENDS};
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::{Kind, Snap};

mod common;
use common::{begin, digest, eye, ticks, Dir, TICKS};

const FPS: f32 = 20.0;

fn county(d: &Dir, name: &str) -> (sim_host::Host, Arc<Map>, Arc<Land>) {
    let h = begin(d, name);
    let map = h.map().unwrap();
    let land = Arc::new(Land::of(&map, true));
    (h, map, land)
}

fn fallen(c: &Clash) -> HashSet<Who> {
    let of = c.blows.iter().filter_map(|b| match b.came {
        Came::Down => Some((true, b.at)),
        Came::Killed => Some((false, b.at)),
        _ => None,
    });
    of.collect()
}

fn everybody(c: &Clash) -> impl Iterator<Item = Who> + '_ {
    c.people.iter().map(|p| (false, p.id)).chain(c.undead.iter().map(|p| (true, p.id)))
}

/// Sees one fight, from the tick before to the end of its own.
struct Seen {
    live: Live,
    time: f32,
    e: Eye,
}

impl Seen {
    fn new(map: &Arc<Map>, land: &Arc<Land>, w: &[Arc<Snap>], c: &Clash, lasts: f32) -> Seen {
        let mut live = Live::new(map.clone(), land.clone());
        let p = c.people[0];
        let e = Eye { lasts, ppm: 16.0, ..eye(p.x, p.y, 4.0, 0.0) };
        live.inside.open(map, land, (c.b >= 0).then_some((c.b as u32, c.floor)));
        live.take(w[0].clone());
        let mut s = Seen { live, time: 0.0, e };
        s.frames(1.0, &mut |_, _| {});
        s.live.take(w[1].clone());
        s
    }

    /// For so many s; `see` gets how far the tick is.
    fn frames(&mut self, long: f32, see: &mut dyn FnMut(&Live, f32)) {
        for _ in 0..(long * FPS) as usize {
            self.time += 1.0 / FPS;
            self.live.frame(Eye { time: self.time, ..self.e });
            see(&self.live, (self.time - 1.0 - 1.0 / FPS) / self.e.lasts);
        }
    }
}

/// The fights that are seen on their own: nobody in them is in another one of the tick, and they are
/// neither too long to be shown blow by blow nor empty.
fn fights(s: &Snap) -> Vec<&Clash> {
    let mut times: HashMap<Who, usize> = HashMap::new();
    s.clashes.iter().flat_map(everybody).for_each(|w| *times.entry(w).or_default() += 1);
    let own = |c: &&Clash| everybody(c).all(|w| times[&w] == 1) && c.more == 0 && !c.blows.is_empty();
    s.clashes.iter().filter(own).filter(|c| matches!(c.how, How::Close)).collect()
}

#[test]
fn every_blow_is_shown_once_and_whoever_falls_falls_in_their_turn() {
    let d = Dir::new("fights");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 60);
    let (mut outdoors, mut indoors, mut shots, mut struck, mut fell, mut far) = (0, 0, 0, 0, 0, vec![]);
    for w in snaps.windows(2) {
        // (of those in which nothing comes of anything a few will do)
        let mut dull = 0;
        for c in fights(&w[1]) {
            dull += usize::from(c.blows.iter().all(|b| b.deed == Deed::Lunge));
            if dull != usize::from(w[1].tick % 4 == 0) && c.blows.iter().all(|b| b.deed == Deed::Lunge) {
                continue;
            }
            let mut s = Seen::new(&map, &land, w, c, 40.0);
            let (known, last) = (w[0].marks.len(), w[1].tick);
            let mut fired: HashMap<(u32, u32), Vec<f32>> = HashMap::new();
            let mut down: HashMap<Who, f32> = HashMap::new();
            let mut hit = false;
            let mut acted = false;
            let time = &std::cell::Cell::new(0.0f32);
            s.frames(ENDS * 40.0 - 0.1, &mut |l, share| {
                time.set(time.get() + 1.0 / FPS);
                assert_eq!(l.shown_marks(), known, "marks before their time");
                for who in everybody(c) {
                    let kind = if who.0 { Kind::Undead } else { Kind::Person };
                    assert_eq!(l.going(kind, i64::from(who.1)), 0, "told of {who:?} too early, tick {last}");
                    let does = l.fights().doing(who).map(|d| d.0);
                    acted |= matches!(
                        does,
                        Some(Doing::Lunge | Doing::Swing | Doing::Stab | Doing::Aim(_) | Doing::Held | Doing::Hurt)
                    );
                    if does == Some(Doing::Down) {
                        down.entry(who).or_insert(share);
                    }
                }
                for (m, ago) in l.fights().moments(l.beat(), 1.0 / FPS + 1e-3) {
                    if !everybody(c).any(|w| w == m.by) {
                        continue;
                    }
                    match m.cue {
                        Cue::Flash(arm) => {
                            assert!(arm.gun() && !m.by.0 && m.of.0);
                            let all = fired.entry((m.by.1, m.of.1)).or_default();
                            let at = time.get() - ago;
                            if all.iter().all(|t| (t - at).abs() > 0.01) {
                                all.push(at);
                            }
                        }
                        Cue::Blood => hit = true,
                    }
                    // (whoever strikes stands near enough to do it)
                    if let (true, Some(p), Some(q)) = (
                        l.fights().doing(m.by).is_some_and(|d| matches!(d.0, Doing::Swing | Doing::Stab)),
                        l.fights().seen(m.by),
                        l.fights().seen(m.of),
                    ) {
                        struck += 1;
                        far.push((p.0 - q.0).hypot(p.1 - q.1));
                    }
                }
            });
            assert!(acted, "nothing of it is seen, tick {last}: {c:?}");
            // every shot that was fired, at whom, and no other
            let mut told: HashMap<(u32, u32), usize> = HashMap::new();
            for b in c.blows.iter().filter(|b| b.deed == Deed::Shot) {
                *told.entry((b.by, b.at)).or_default() += 1;
            }
            let seen: HashMap<_, _> = fired.iter().map(|(k, v)| (*k, v.len())).collect();
            assert_eq!(seen, told, "tick {last}: {c:?}");
            shots += told.values().sum::<usize>();
            let counts = |b: &sim_core::tick::blows::Blow| b.came >= Came::Hit;
            assert_eq!(hit, c.blows.iter().any(counts), "blood and wounds, tick {last}: {c:?}");
            // whoever fell, each of them, and nobody else
            assert_eq!(down.keys().copied().collect::<HashSet<_>>(), fallen(c), "tick {last}: {c:?}");
            assert!(down.values().all(|s| *s < ENDS));
            fell += down.len();
            // then the tick has happened
            s.frames(1.0, &mut |_, _| {});
            assert_eq!(s.live.shown_marks(), w[1].marks.len());
            for who in everybody(c) {
                assert!(s.live.fights().doing(who).is_none() && !s.live.fights().undecided(who));
            }
            *(if c.b < 0 { &mut outdoors } else { &mut indoors }) += 1;
        }
    }
    let near = far.iter().filter(|f| **f < 1.9).count();
    println!("{outdoors} out of doors, {indoors} indoors, {shots} shots, {struck} blows seen, {near} within reach, {fell} fell");
    assert!(outdoors > 5 && indoors > 20 && shots > 5 && fell > 5);
    assert!(near * 10 >= struck * 9, "{far:?}");
}

#[test]
fn a_fight_goes_on_through_a_pause_another_pace_and_another_look() {
    let d = Dir::new("fights-pace");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 60);
    let mut n = 0;
    for w in snaps.windows(2) {
        let Some(c) = fights(&w[1]).into_iter().find(|c| !fallen(c).is_empty()) else { continue };
        for quick in [5.0, 1.0, 0.2] {
            let mut s = Seen::new(&map, &land, w, c, 25.0);
            s.frames(25.0 * 0.5, &mut |_, _| {});
            let what =
                |l: &Live| everybody(c).map(|w| (w, l.fights().doing(w), l.fights().seen(w))).collect::<Vec<_>>();
            // it stands still, and in another look everybody does what they did
            let was = what(&s.live);
            s.live.frame(Eye { time: s.time, ..s.e });
            assert_eq!(what(&s.live), was);
            let mut other = Live::new(map.clone(), land.clone());
            other.go_on(s.live.between());
            other.inside.open(&map, &land, (c.b >= 0).then_some((c.b as u32, c.floor)));
            other.frame(Eye { time: s.time, ..s.e });
            for ((who, a, _), (_, b, _)) in what(&other).iter().zip(&was) {
                assert!(b.is_none() || a.map(|a| a.0) == b.map(|b| b.0), "{who:?}: {b:?}, then {a:?}");
            }
            s.live = other;
            // the rest of it in a hurry: it comes to the same end
            s.e.lasts = quick;
            for _ in 0..(quick * FPS) as usize + 2 {
                s.time += 1.0 / FPS;
                s.live.frame(Eye { time: s.time, ..s.e });
            }
            assert_eq!(s.live.shown_marks(), w[1].marks.len());
            assert!(everybody(c).all(|w| !s.live.fights().undecided(w)));
            n += 1;
        }
    }
    assert!(n > 5, "{n}");
}

#[test]
fn watching_fights_changes_nothing() {
    let d = Dir::new("fights-watched");
    let alone = digest(&mut begin(&d, "unseen"));
    let (mut h, map, land) = county(&d, "seen");
    let mut live = Live::new(map.clone(), land.clone());
    let (mut time, mut n) = (0.0, 0);
    for t in 1..TICKS {
        let s = ticks(&mut h, t, t + 1).remove(0);
        let at = s.clashes.iter().find(|c| !c.blows.is_empty()).map(|c| (c.people[0], c.b, c.floor));
        live.take(s);
        if let Some((_, b, floor)) = at {
            live.inside.open(&map, &land, (b >= 0).then_some((b as u32, floor)));
            n += 1;
        }
        let p = at.map_or((map.towns[0].x, map.towns[0].y), |a| (a.0.x, a.0.y));
        for _ in 0..40 {
            time += 0.05;
            live.frame(Eye { lasts: 2.0, ppm: 14.0, ..eye(p.0, p.1, 4.0, time) });
        }
    }
    assert!(n > 20);
    assert_eq!(digest(&mut h), alone);
    let gone = state::DEAD | state::GONE;
    assert!(h.snap().unwrap().people.s.iter().any(|s| s & gone != 0));
}
