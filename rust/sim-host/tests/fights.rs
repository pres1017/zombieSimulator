//! Fights as they are shown (Phase 3F.5): every blow that the engine settled and no other, whoever falls
//! falls when it is their turn, what comes of it is told only then, and none of it changes the run.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use sim_core::history::record::state;
use sim_core::tick::blows::{Arm, Blow, Came, Clash, Deed, How, Part};
use sim_core::tick::Heard;
use sim_host::map::Map;
use sim_host::proto::clash::{Cue, Doing, Who, ENDS};
use sim_host::proto::gait::{dist, turn};
use sim_host::proto::indoors::How as Stands;
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live, FLOATS};
use sim_host::proto::plan::Plan;
use sim_host::{Host, Kind, Phase, Setup, Snap};

mod common;
use common::{begin_with, digest, eye, ticks, wait, Dir, TICKS};

const FPS: f32 = 20.0;
/// For how long the look to a shot is waited for, s.
const HEARS: f32 = 2.0;

type P = (f32, f32);

fn county(d: &Dir, name: &str) -> (sim_host::Host, Arc<Map>, Arc<Land>) {
    // (a run with enough fights of every kind in these ticks)
    let h =
        begin_with(d, name, "configs/small.yaml", &["run.seed=7", "strain.virulence=2.5", "infection.first_cases=4"]);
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
    fps: f32,
}

impl Seen {
    fn new(map: &Arc<Map>, land: &Arc<Land>, w: &[Arc<Snap>], c: &Clash, lasts: f32) -> Seen {
        Seen::with(map, land, w, c, lasts, (c.b >= 0).then_some((c.b as u32, c.floor)))
    }

    /// With some building open.
    fn with(map: &Arc<Map>, land: &Arc<Land>, w: &[Arc<Snap>], c: &Clash, lasts: f32, open: Option<(u32, i8)>) -> Seen {
        let mut live = Live::new(map.clone(), land.clone());
        let p = c.people[0];
        let e = Eye { lasts, ppm: 16.0, ..eye(p.x, p.y, 4.0, 0.0) };
        live.inside.open(map, land, open);
        live.take(w[0].clone());
        let mut s = Seen { live, time: 0.0, e, fps: FPS };
        s.frames(1.0, &mut |_, _| {});
        s.live.take(w[1].clone());
        s
    }

    /// How far the tick is.
    fn share(&self) -> f32 {
        let b = self.live.beat();
        (b.time - b.came) / b.lasts
    }

    /// For so many s; `see` gets how far the tick is.
    fn frames(&mut self, long: f32, see: &mut dyn FnMut(&Live, f32)) {
        for _ in 0..(long * self.fps) as usize {
            self.time += 1.0 / self.fps;
            self.live.frame(Eye { time: self.time, ..self.e });
            see(&self.live, (self.time - 1.0 - 1.0 / self.fps) / self.e.lasts);
        }
    }
}

/// Whether somebody of a fight sits in a car: what they do in there is not seen.
fn in_a_car(s: &Snap, c: &Clash) -> bool {
    c.people.iter().any(|p| s.people.at[p.id as usize] < -1)
}

/// The fights that are seen on their own: nobody in them is in another one of the tick, and they are
/// neither too long to be shown blow by blow nor empty.
fn fights(s: &Snap) -> Vec<&Clash> {
    let mut times: HashMap<Who, usize> = HashMap::new();
    s.clashes.iter().flat_map(everybody).for_each(|w| *times.entry(w).or_default() += 1);
    let own = |c: &&Clash| everybody(c).all(|w| times[&w] == 1) && c.more == 0 && !c.blows.is_empty();
    let own = |c: &&Clash| own(c) && !in_a_car(s, c);
    s.clashes.iter().filter(own).filter(|c| matches!(c.how, How::Close)).collect()
}

#[test]
fn every_blow_is_shown_once_and_whoever_falls_falls_in_their_turn() {
    let d = Dir::new("fights");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 60);
    let (mut outdoors, mut indoors, mut shots, mut struck, mut fell, mut far) = (0, 0, 0, 0, 0, [vec![], vec![]]);
    let (mut open, mut within, mut fallen_near) = (vec![], vec![], 0);
    let mut heard = 0;
    for w in snaps.windows(2) {
        // (of those in which nothing comes of anything a few will do)
        let mut dull = 0;
        for c in fights(&w[1]) {
            dull += usize::from(c.blows.iter().all(|b| b.deed.of_the_undead()));
            if dull != usize::from(w[1].tick % 4 == 0) && c.blows.iter().all(|b| b.deed.of_the_undead()) {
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
                        Some(Doing::Lunge | Doing::Swing | Doing::Stab | Doing::Aim(_) | Doing::Held | Doing::Shove(_))
                    );
                    if does == Some(Doing::Down) {
                        down.entry(who).or_insert(share);
                    }
                }
                // (whoever has been seen to go down is no danger any more, and until then they are)
                let one = i64::from(c.people[0].id);
                if l.seen().any(|s| s.0 == Kind::Person && i64::from(s.1) == one) {
                    let all: Vec<_> = l.seen().filter(|s| s.0 == Kind::Undead).map(|s| s.1).collect();
                    let lies = |z: &&u32| {
                        l.fights().doing((true, **z)).is_some_and(|d| d.0 == Doing::Down)
                            || l.indoors().iter().any(|s| s.dead && s.kind == Kind::Undead && s.id == **z)
                    };
                    let lie = all.iter().filter(lies).count();
                    assert_eq!(l.beset(one, f32::MAX).0, all.len() - lie, "in danger from who lies there, tick {last}");
                    fallen_near += usize::from(lie > 0);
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
                                // (how near the nearest of them is that still stands)
                                let p = l.fights().seen(m.by).expect("the one who fires");
                                let up = |z: &u32| !down.contains_key(&(true, *z));
                                let all = c.undead.iter().map(|z| z.id).filter(up);
                                let near = all.filter_map(|z| l.fights().seen((true, z))).map(|q| dist(p, q));
                                let held = matches!(l.fights().doing(m.by), Some((Doing::Shove(_) | Doing::Held, _)));
                                assert!(!held, "{:?} fires while they keep one off", m.by);
                                (if c.b < 0 { &mut open } else { &mut within }).push(near.fold(f32::MAX, f32::min));
                            }
                        }
                        Cue::Blood(_) => hit = true,
                        Cue::Dust => {}
                        Cue::Blow(..) => {}
                    }
                    // (whoever strikes stands near enough to do it)
                    if let (true, Some(p), Some(q)) = (
                        l.fights().doing(m.by).is_some_and(|d| matches!(d.0, Doing::Swing | Doing::Stab)),
                        l.fights().seen(m.by),
                        l.fights().seen(m.of),
                    ) {
                        struck += 1;
                        // (in a fight of a dozen against a dozen each turns to another before they are there)
                        let crowd = c.people.len().min(c.undead.len()) > 8;
                        far[usize::from(crowd)].push((p.0 - q.0).hypot(p.1 - q.1));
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
            let by_hand = |d: Deed| matches!(d, Deed::Struggle | Deed::Pull);
            let counts = |b: &sim_core::tick::blows::Blow| b.came >= Came::Hit && !by_hand(b.deed);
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
            // (one of the undead who stands in the open building is heard there as one in the street is)
            let here = (c.people[0].x, c.people[0].y);
            let sounds = s.live.heard(here, 400.0);
            let undead: Vec<u32> = sounds.chunks(5).filter(|s| s[0] == 10.0).map(|s| s[4] as u32).collect();
            let up = |z: &u32| {
                !s.live.fights().down((true, *z))
                    && s.live.indoors().iter().any(|v| v.kind == Kind::Undead && v.id == *z && !v.dead && !v.taken)
                    && s.live.place(Kind::Undead, i64::from(*z)).is_some_and(|p| p.1 >= 0)
            };
            let there: Vec<u32> = s.live.seen().filter(|h| h.0 == Kind::Undead).map(|h| h.1).filter(up).collect();
            assert!(undead.len() == 10 || there.iter().all(|z| undead.contains(z)), "{there:?} {undead:?}");
            heard += there.len();
        }
    }
    assert!(heard > 0, "nobody is heard in a building");
    let near = far.each_ref().map(|all| all.iter().filter(|f| **f < 1.9).count());
    println!("{outdoors} out of doors, {indoors} indoors, {shots} shots, {struck} blows seen, {near:?} of {} and {} within reach, {fell} fell", far[0].len(), far[1].len());
    assert!(outdoors > 5 && indoors > 10 && shots > 5 && fell > 5 && fallen_near > 0);
    assert!(near[0] * 10 >= far[0].len() * 9 && near[1] * 10 >= far[1].len() * 7, "{near:?} of {far:?}");
    // nobody waits with a gun until they are at arm's length, where there is room (but for one that they have just
    // shaken off)
    for all in [&mut open, &mut within] {
        all.sort_by(f32::total_cmp);
        println!("shots at {:?} m", all.iter().map(|d| (d * 10.0).round() / 10.0).collect::<Vec<_>>());
    }
    assert!(open.iter().filter(|d| **d > 1.4).count() * 10 >= open.len() * 7);
}

/// What is seen of the blows of a tick, frame by frame, wherever they are dealt and whoever else is in it:
/// who, at whom, what and what came of it, in the order in which it is seen.
type Told = (Who, Who, Deed, Came);

fn as_told(b: &Blow) -> Told {
    let undead = b.deed.of_the_undead();
    ((undead, b.by), (!undead, b.at), b.deed, b.came)
}

/// `last`: what was seen just as the last frame came (it may be a hair within this one too, and is no new blow).
fn cues(l: &Live, last: &mut Vec<Told>) -> Vec<Told> {
    let mut new: Vec<_> = l.fights().moments(l.beat(), 1.0 / FPS).collect();
    new.sort_by(|a, b| b.1.total_cmp(&a.1));
    let told = new.into_iter().filter_map(|(m, ago)| match m.cue {
        Cue::Blow(deed, came) => Some(((m.by, m.of, deed, came), ago)),
        _ => None,
    });
    let told: Vec<_> = told.filter(|(b, ago)| *ago < 1.0 / FPS - 1e-3 || !last.contains(b)).collect();
    *last = told.iter().filter(|x| x.1 < 1e-3).map(|x| x.0).collect();
    told.into_iter().map(|x| x.0).collect()
}

#[test]
fn linked_and_distant_fights_keep_the_order_of_the_engine_and_what_came_of_each_blow() {
    let d = Dir::new("fights-linked");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 60);
    let (mut shots, mut strokes, mut lunges, mut lame, mut barred, mut open) = (0, 0, 0, 0, 0, 0);
    let mut early = 0;
    for w in snaps.windows(2) {
        let mut times: HashMap<Who, usize> = HashMap::new();
        w[1].clashes.iter().flat_map(everybody).for_each(|w| *times.entry(w).or_default() += 1);
        let linked = |c: &&Clash| {
            c.how != How::Close
                || everybody(c).any(|w| times[&w] > 1)
                || c.blows.iter().any(|b| b.came == Came::Crippled || b.deed == Deed::Swing)
        };
        let of = w[1].clashes.iter().filter(|c| c.blows.iter().any(|b| b.came > Came::Stopped)).filter(linked);
        let of = of.filter(|c| !in_a_car(&w[1], c));
        // (of those of a tick one with somebody crippled or struck, or the one with the most shots)
        let lamed = |c: &&Clash| c.blows.iter().any(|b| b.came == Came::Crippled);
        let all = |c: &&Clash, d: Deed| c.blows.iter().filter(|b| b.deed == d).count();
        let Some(c) = of.max_by_key(|c| (u8::from(lamed(c)) + u8::from(all(c, Deed::Swing) > 0), all(c, Deed::Shot)))
        else {
            continue;
        };
        let mut s = Seen::new(&map, &land, w, c, 40.0);
        let (mut seen, mut had): (Vec<Told>, Vec<Told>) = (vec![], vec![]);
        let mut lies: HashMap<Who, usize> = HashMap::new();
        s.frames(ENDS * 40.0 - 0.1, &mut |l, _| {
            let new = cues(l, &mut had);
            for &(by, of, deed, came) in &new {
                let does = |w: Who| l.fights().doing(w).map(|d| d.0);
                // (those in a house that is not open are not seen themselves)
                let low = |w: Who| lies.contains_key(&w) || does(w) == Some(Doing::Crawl);
                match deed {
                    Deed::Shot => {
                        shots += 1;
                        assert!(does(by).is_none_or(|d| matches!(d, Doing::Fire(_))), "{by:?} {:?}", does(by));
                    }
                    Deed::Swing => {
                        strokes += 1;
                        // (but for one of the undead that the engine has in two fights in one tick, out in the street
                        // and on a floor of a house: it is seen in one of them, and nobody strikes at the air in the
                        // other)
                        let there = |k: &&Clash| k.how == How::Close && everybody(k).any(|w| w == of);
                        let places: HashSet<_> = w[1]
                            .clashes
                            .iter()
                            .filter(there)
                            .map(|k| (k.b, if k.b < 0 { 0 } else { k.floor }))
                            .collect();
                        let gone = l.fights().seen(by).zip(l.fights().seen(of)).is_some_and(|(a, b)| dist(a, b) >= 3.0);
                        // (nor in a room full of people, when it has not got to whom the engine has it at, nor when
                        // whoever strikes has had to do with another one on the way there, and is not there yet)
                        let two = w[1].clashes.iter().filter(|k| everybody(k).any(|w| w == by)).count() > 1;
                        let sits = w[1].people.at[by.1 as usize] < -1; // (in a car)
                        let elsewhere = sits || (places.len() > 1 || two || everybody(c).count() > 8) && gone;
                        early += usize::from(elsewhere && !sits);
                        let strikes = matches!(does(by), Some(Doing::Swing | Doing::Stab));
                        assert!(strikes || elsewhere, "{by:?} {:?}", does(by));
                    }
                    Deed::Lunge | Deed::Bite | Deed::Feed => {
                        lunges += 1;
                        let at = matches!(does(by), Some(Doing::Lunge | Doing::Grab | Doing::Feed));
                        // (no room to kneel at whoever lies there: it reaches for them over the others)
                        let over = does(by) == Some(Doing::Claws)
                            && matches!(does(of), Some(Doing::Down | Doing::Writhe | Doing::Drop));
                        assert!(at || over || low(by), "{by:?} {:?} {of:?} {:?}", does(by), does(of));
                    }
                    _ => {}
                }
                if came == Came::Nothing && matches!(deed, Deed::Shot | Deed::Swing) {
                    // (whoever is missed is not hurt)
                    let hurt =
                        l.fights().moments(l.beat(), 0.05).any(|(m, _)| matches!(m.cue, Cue::Blood(_)) && m.of == of);
                    let others = new.iter().any(|o| o.1 == of && o.3 >= Came::Hit);
                    assert!(!hurt || others || seen.iter().any(|o| o.1 == of && o.3 >= Came::Hit));
                }
            }
            seen.extend(new);
            // whoever is crippled goes down and stays there
            for (who, n) in &mut lies {
                *n += 1;
                let does = l.fights().doing(*who).map(|d| d.0);
                let low = matches!(does, None | Some(Doing::Crawl | Doing::Down | Doing::Drop | Doing::Trip));
                assert!(
                    low && (*n < 14
                        || !matches!(does, Some(Doing::Drop | Doing::Trip))
                        || seen.iter().any(|o| o.1 == *who && o.3 == Came::Down)),
                    "{who:?} gets up again: {does:?}"
                );
            }
            let fell =
                seen.iter().filter(|o| o.3 == Came::Crippled).map(|o| o.1).filter(|w| l.fights().doing(*w).is_some());
            for w in fell.collect::<Vec<_>>() {
                lies.entry(w).or_insert(0);
            }
            for &(a, b, sees) in &l.rounds {
                // a building on the way, looked for anew in small steps
                let n = ((a.0 - b.0).hypot(a.1 - b.1) / 0.05) as usize + 1;
                let at = |k: usize| (a.0 + (b.0 - a.0) * k as f32 / n as f32, a.1 + (b.1 - a.1) * k as f32 / n as f32);
                let wall = (0..=n).map(at).filter_map(|p| land.house_at(p.0, p.1, -0.25)).any(|k| k as i32 != c.b);
                assert!(!sees || !wall, "a round goes through a house: {a:?} to {b:?}");
                *(if sees { &mut open } else { &mut barred }) += 1;
            }
        });
        lame += lies.len();
        // each of those in view: what is done to them comes in the engine's order, and nothing that matters is missing
        // (what goes on in a house that is not open is not seen)
        let seen_from_here = |o: &&Clash| o.b < 0 || o.b == c.b || o.how != How::Close;
        let all = w[1].clashes.iter().enumerate().filter(|c| seen_from_here(&c.1));
        let all: Vec<(Told, (usize, u8))> =
            all.flat_map(|(k, c)| c.blows.iter().map(move |b| (as_told(b), (k, b.round)))).collect();
        for who in everybody(c) {
            let told: Vec<_> =
                all.iter().filter(|b| b.0 .1 == who && !matches!(b.0 .2, Deed::Break | Deed::Reload)).collect();
            let got: Vec<_> = seen.iter().filter(|b| b.1 == who).collect();
            // (one of the undead that comes from another fight is later at them than the others: it is seen after what
            // those do in the same round, but before the next)
            let late = told.iter().any(|b| b.0 .0 .0 && times.get(&b.0 .0).is_some_and(|n| *n > 1));
            let (mut left, mut round) = (told.clone(), (0, 0));
            let mut next = |g: &Told| {
                let k = left.iter().position(|t| t.0 == *g && t.1 >= round)?;
                round = left[k].1;
                _ = if late { vec![left.remove(k)] } else { left.drain(..=k).collect() };
                Some(())
            };
            assert!(got.iter().all(|g| next(g).is_some()), "{who:?}, tick {}: {got:?} of {told:?}", w[1].tick);
            let counts = |b: &Told| b.3 > Came::Stopped;
            let (n, m) = (got.iter().filter(|b| counts(b)).count(), told.iter().filter(|b| counts(&b.0)).count());
            assert_eq!(n, m, "{who:?}, tick {}: {got:?} of {told:?}", w[1].tick);
        }
    }
    println!("{shots} shots, {strokes} strokes, {lunges} lunges, {lame} crippled; {open} rounds seen, {barred} not");
    assert!(shots > 20 && strokes > 5 && lunges > 5 && lame > 0, "{shots} {strokes} {lunges} {lame}");
    println!("{early} strokes by somebody or at one of the undead that was in another place too");
    assert!(early * 20 < strokes, "{early} of {strokes}");
}

#[test]
fn no_round_goes_through_the_inner_walls_of_an_open_house() {
    let d = Dir::new("fights-walls");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 60);
    let (mut open, mut barred, mut doors, mut windows) = (0, 0, 0, 0);
    for w in snaps.windows(2) {
        let inside = |c: &&Clash| c.b >= 0 && c.blows.iter().any(|b| b.deed == Deed::Shot);
        for c in w[1].clashes.iter().filter(inside) {
            let plan = Plan::new(&map, &land, c.b as u32);
            let (lot, floor) = (plan.lot, plan.floor(c.floor));
            let storey = &plan.storeys[floor];
            let mut s = Seen::new(&map, &land, w, c, 40.0);
            s.frames(ENDS * 40.0 - 0.1, &mut |l, _| {
                for &(a, b, sees) in &l.rounds {
                    // every 2 cm of it: next to a wall, it is in the gap of a door or at a window
                    let (a, b) = (lot.inward(a.0, a.1), lot.inward(b.0, b.1));
                    let n = (dist(a, b) / 0.02) as usize + 1;
                    let at = |k: usize| {
                        let t = k as f32 / n as f32;
                        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
                    };
                    let (mut wall, mut door, mut window) = (None, false, false);
                    for k in 1..=n {
                        let (p, q) = (at(k - 1), at(k));
                        let crosses = storey.walls.iter().any(|&(_, _, u, v)| {
                            // (walls run along the house or across it)
                            let upright = (u.0 - v.0).abs() < 1e-3;
                            let along = |p: P| if upright { p.1 } else { p.0 };
                            let across = |p: P| if upright { p.0 } else { p.1 };
                            let i = across(u);
                            let (lo, hi) = (along(u).min(along(v)), along(u).max(along(v)));
                            (across(p) - i) * (across(q) - i) <= 0.0
                                && across(p) != across(q)
                                && (lo..=hi).contains(&along(q))
                        });
                        let held = |p: P| p.0.abs() <= lot.w / 2.0 && p.1.abs() <= lot.d / 2.0;
                        let gap = storey.doors.iter().any(|d| dist(d.at, q) < d.wide / 2.0 + 0.03);
                        let pane = storey.windows.iter().any(|w| dist(w.at, q) < w.wide / 2.0 + 0.33);
                        if (crosses && !gap) || (held(p) != held(q) && !gap && !pane) {
                            wall = Some(q);
                        }
                        door |= crosses && gap;
                        window |= held(p) != held(q) && pane;
                    }
                    assert!(!sees || wall.is_none(), "building {} floor {floor}: {a:?} to {b:?} at {wall:?}", c.b);
                    *(if sees { &mut open } else { &mut barred }) += 1;
                    doors += usize::from(sees && door);
                    windows += usize::from(sees && window);
                }
            });
        }
    }
    println!("frames with a round: {open} seen, {doors} through a door, {windows} by a window; {barred} not drawn");
    assert!(open > 20 && barred > 0, "{open} seen, {barred} not");
}

#[test]
fn at_another_pace_nothing_that_is_still_to_come_is_passed_over() {
    let d = Dir::new("fights-share");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 60);
    let (mut n, mut late) = (0, 0);
    for w in snaps.windows(2) {
        let Some(c) = fights(&w[1]).into_iter().find(|c| !fallen(c).is_empty()) else { continue };
        for (from, to) in [(5.0, 1.0), (1.0, 5.0), (25.0, 1.0)] {
            let mut s = Seen::new(&map, &land, w, c, from);
            let (mut seen, mut had) = (vec![], vec![]);
            loop {
                s.frames(1.001 / FPS, &mut |l, _| seen.extend(cues(l, &mut had)));
                if s.share() > 0.50 {
                    break;
                }
            }
            let (was, before) = (s.share(), seen.len());
            assert_eq!(s.live.shown_marks(), w[0].marks.len());
            // it is as far as it was, and what has been seen is not seen again
            s.e.lasts = to;
            s.live.frame(Eye { time: s.time, ..s.e });
            assert!((s.share() - was).abs() < 1e-3, "{was} to {}", s.share());
            assert_eq!(s.live.shown_marks(), w[0].marks.len(), "marks before their time");
            while s.share() < ENDS + 0.05 {
                s.frames(1.001 / FPS, &mut |l, _| seen.extend(cues(l, &mut had)));
            }
            late += seen.len() - before;
            assert_eq!(s.live.shown_marks(), w[1].marks.len());
            let mut told: Vec<Told> = c.blows.iter().map(as_told).filter(|b| b.3 > Came::Stopped).collect();
            let own = |b: &Told| everybody(c).any(|w| w == b.1) && b.3 > Came::Stopped;
            let mut got: Vec<Told> = seen.into_iter().filter(own).collect();
            let by = |a: &Told| format!("{a:?}");
            told.sort_by_key(by);
            got.sort_by_key(by);
            assert_eq!(got, told, "tick {}, {from} to {to} s", w[1].tick);
            n += 1;
        }
    }
    println!("{n} times, {late} blows after it");
    assert!(n > 20 && late > 5);
}

#[test]
fn a_fight_goes_on_through_a_pause_another_pace_and_another_look() {
    let d = Dir::new("fights-pace");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 60);
    let (mut n, mut still) = (0, 0);
    for w in snaps.windows(2) {
        let Some(c) = fights(&w[1]).into_iter().find(|c| !fallen(c).is_empty()) else { continue };
        for quick in [5.0, 1.0, 0.2] {
            let mut s = Seen::new(&map, &land, w, c, 25.0);
            s.frames(25.0 * 0.5, &mut |_, _| {});
            let what =
                |l: &Live| everybody(c).map(|w| (w, l.fights().doing(w), l.fights().seen(w))).collect::<Vec<_>>();
            // it stands still, and in another look everybody does what they did
            let was = what(&s.live);
            let places = s.live.seen_at();
            s.live.frame(Eye { time: s.time, ..s.e });
            assert_eq!(what(&s.live), was);
            let mut other = Live::new(map.clone(), land.clone());
            other.go_on(s.live.between());
            other.inside.open(&map, &land, (c.b >= 0).then_some((c.b as u32, c.floor)));
            other.frame(Eye { time: s.time, ..s.e });
            // where they did it: whoever is in the open house or outdoors has not moved at all
            // (but at the edge of what is seen, 125 m off, where one may be taken up anew)
            let near = |at: P| (at.0 - c.people[0].x).abs().max((at.1 - c.people[0].y).abs()) < 115.0;
            for (who, at) in other.seen_at().into_iter().filter(|w| near(w.1)) {
                let Some(p) = places.get(&who) else { panic!("{who:?} was not there") };
                assert!(dist(at, *p) < 1e-3, "{who:?}, tick {}: {p:?} to {at:?}", w[1].tick);
                still += 1;
            }
            let count = |of: &HashMap<Who, P>| of.values().filter(|p| near(**p)).count();
            assert_eq!(count(&other.seen_at()), count(&places));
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
    println!("{n} times, {still} in place");
    assert!(n > 5 && still > 50, "{n}, {still}");
}

#[test]
fn watching_fights_changes_nothing() {
    let d = Dir::new("fights-watched");
    let alone = digest(&mut county(&d, "unseen").0);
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

/// A household held up in its house in East Navarro runs for it past the undead at its door, several in
/// one tick: it ends the same whether nobody looks, somebody has the house open all the while, or the run is
/// closed as they run and opened again.
#[test]
fn a_household_runs_for_it_the_same_watched_or_not_and_across_a_save() {
    let d = Dir::new("fights-run-for-it");
    let sets = sim_host::severity::with("severe", "navarro_east", vec!["run.seed=1".into()]).unwrap();
    let sets: Vec<&str> = sets.iter().map(String::as_str).collect();
    let begin = |name: &str| begin_with(&d, name, "configs/navarro_east.yaml", &sets);
    let state = |h: &mut Host, t: i64| -> String {
        ticks(h, t, t + 1);
        wait(h, |h| h.status().phase == Phase::Paused);
        let n = h.question(serde_json::json!({"do": "digest"}).to_string());
        loop {
            if let Some(a) = h.answers().into_iter().find(|a| a.0 == n) {
                return a.1;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };

    // nobody looks; and which house it is
    let mut h = begin("unseen");
    let snaps = ticks(&mut h, 150, 400);
    let left = |w: &[Arc<Snap>]| {
        let mut of: HashMap<i32, Vec<u32>> = HashMap::new();
        for c in w[1].clashes.iter().filter(|c| c.b < 0 && !c.blows.is_empty()) {
            for p in &c.people {
                let was = w[0].people.at[p.id as usize];
                if was >= 0 {
                    of.entry(was).or_default().push(p.id);
                }
            }
        }
        of.retain(|_, v| v.len() >= 3);
        of.into_iter().min()
    };
    let (t, b, who) =
        snaps.windows(2).find_map(|w| left(w).map(|(b, v)| (w[1].tick, b, v))).expect("nobody runs for it");
    println!("tick {t}: {who:?} run out of building {b}");
    let end = 402;
    let alone = state(&mut h, end);
    println!("nobody looks: {alone}");
    drop(h);

    // watched, with their house open, frame by frame, at the slowest pace of the app (4 times life) and at 30 times
    for (name, lasts) in [("slowly", 75.0), ("fast", 10.0)] {
        let mut h = begin(name);
        let map = h.map().unwrap();
        let land = Arc::new(Land::of(&map, true));
        let mut live = Live::new(map.clone(), land.clone());
        live.inside.open(&map, &land, Some((b as u32, 0)));
        let at = (map.houses[b as usize].x, map.houses[b as usize].y);
        let mut time = 0.0;
        for s in ticks(&mut h, t - 3, t + 4) {
            live.take(s);
            for _ in 0..(lasts * 20.0) as usize {
                time += 0.05;
                live.frame(Eye { lasts, ppm: 24.0, ..eye(at.0, at.1, 4.0, time) });
            }
        }
        let seen = state(&mut h, end);
        println!("watched {name}: {seen}");
        assert_eq!(seen, alone, "watched {name}");
    }

    // closed in the tick before they run and in the one they run in, and opened again each time
    let mut h = begin("again");
    for t in [t - 1, t] {
        ticks(&mut h, t, t + 1);
        wait(&h, |h| h.status().phase == Phase::Paused);
        h.stop(true);
        wait(&h, Host::ended);
        h = Host::start(Setup::Open { dir: d.0.join("again"), save: None });
        wait(&h, |h| h.status().phase != Phase::Starting);
        assert_eq!(h.status().tick, t, "it goes on from there");
    }
    let again = state(&mut h, end);
    println!("closed and opened again: {again}");
    assert_eq!(again, alone, "across a save");
}

/// In a real town, tick after tick: whatever one does to another in the open, no house stands between them (but the
/// one either of them is at). By the outlines themselves, whatever the engine asks.
#[test]
fn nobody_in_a_town_is_got_at_through_a_house() {
    std::thread::scope(|s| {
        for seed in [1, 3] {
            s.spawn(move || nobody_is_got_at_through_a_house(seed));
        }
    });
}

fn nobody_is_got_at_through_a_house(seed: u32) {
    let d = Dir::new(&format!("fights-lines-{seed}"));
    sim_host::runs::lay_out(&d.0).unwrap();
    let sets = sim_host::severity::with("severe", "navarro_east", vec![format!("run.seed={seed}")]).unwrap();
    let (snap, native) = sim_core::start::from_config(&d.0, Some("configs/navarro_east.yaml".as_ref()), &sets).unwrap();
    let mut r = sim_core::save::store::Store::create(&d.0.join("run"), snap, native).unwrap().1;
    let w = r.sim().walls.clone();
    let of = |v: &Option<sim_core::state::codec::Nd<f64, 1>>| v.as_ref().unwrap().data.clone();
    let (cx, cy, c, s, hw, hd) = (of(&w.cx), of(&w.cy), of(&w.c), of(&w.s), of(&w.hw), of(&w.hd));
    // how far before the walls of a house
    let before = |k: usize, p: P| {
        let (x, y) = (f64::from(p.0) - cx[k], f64::from(p.1) - cy[k]);
        let (u, v) = (x * c[k] + y * s[k], y * c[k] - x * s[k]);
        (u.abs() - hw[k]).max(v.abs() - hd[k])
    };
    // (a step every quarter of a meter: whether any is within the walls)
    let stands_between = |a: P, b: P| {
        let (a, b) = ((f64::from(a.0), f64::from(a.1)), (f64::from(b.0), f64::from(b.1)));
        let far = (b.0 - a.0).hypot(b.1 - a.1);
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        (0..cx.len()).filter(|&k| (cx[k] - mid.0).hypot(cy[k] - mid.1) < far / 2.0 + hw[k].hypot(hd[k])).find(|&k| {
            let deep = |p: (f64, f64)| {
                let (x, y) = (p.0 - cx[k], p.1 - cy[k]);
                let (u, v) = (x * c[k] + y * s[k], y * c[k] - x * s[k]);
                (hw[k] - u.abs()).min(hd[k] - v.abs())
            };
            let n = (far * 4.0) as usize + 1;
            let at = |i: usize| {
                let t = i as f64 / n as f64;
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            };
            deep(a) < -0.05 && deep(b) < -0.05 && (1..n).any(|i| deep(at(i)) > 0.05)
        })
    };
    let (mut n, mut far, mut bad) = ([0, 0], 0.0f32, vec![]);
    for _ in 0..1000 {
        let was = r.sim().H.b.data.clone();
        r.run_ticks(1, "day").unwrap();
        for c in r.clashes().iter().filter(|c| c.b < 0 && c.how != How::Watch) {
            let mut told = HashSet::new();
            for b in c.blows.iter().filter(|b| told.insert((b.by, b.at, b.deed.of_the_undead()))) {
                let (p, z) = if b.deed.of_the_undead() { (b.at, b.by) } else { (b.by, b.at) };
                let one = |v: &[Part], id: u32| v.iter().find(|x| x.id == id).map(|x| (x.x, x.y));
                let (Some(p), Some(z)) = (one(&c.people, p), one(&c.undead, z)) else { continue };
                n[usize::from(b.deed == Deed::Shot)] += 1;
                far = far.max(dist(p, z));
                // (one that is in a house meets those who leave it, and some of them came in only now)
                let who = if b.deed.of_the_undead() { [b.at, b.by] } else { [b.by, b.at] };
                let at = r.sim().Z.b.data[who[1] as usize];
                if at >= 0 && (at == was[who[0] as usize] || before(at as usize, p) <= 3.1) {
                    continue;
                }
                if let Some(k) = stands_between(p, z) {
                    bad.push(format!("tick {}: {:?} {b:?}, {:.0} m, house {k}", r.sim().tick, c.how, dist(p, z)));
                }
            }
        }
    }
    println!("seed {seed}: {} hand to hand, {} shot at, up to {far:.0} m; {} through a house", n[0], n[1], bad.len());
    assert!(bad.is_empty(), "seed {seed}: {} of {n:?}: {:#?}", bad.len(), &bad[..bad.len().min(12)]);
    // (an outbreak may stay small in one of them)
    assert!(n[0] > 300 && n[1] > 15, "{n:?}");
}

/// Where somebody goes through a wall between two frames: that of a building, but for the open one's doors and
/// windows, or one within the open one, but for its doors.
fn through(land: &Land, plan: &Plan, floor: usize, a: P, b: P) -> Option<P> {
    let storey = &plan.storeys[floor];
    let mut hit = vec![];
    land.between(a, b, -0.05, &mut hit);
    // (the ground plans of some that stand close to one another overlap)
    let both =
        |k: u32| [a, b].iter().any(|p| land.lots[k as usize].holds(p.0, p.1, 0.0) && plan.lot.holds(p.0, p.1, 1.5));
    if hit.iter().any(|k| *k != plan.b && !both(*k)) {
        // (in a hurry one is around a corner from one picture to the next)
        let within = |p: P| land.house_at(p.0, p.1, -0.05).is_some();
        return (within(a) != within(b) || !within(a) && dist(a, b) < 0.5).then_some(b);
    }
    let (a, b) = (plan.lot.inward(a.0, a.1), plan.lot.inward(b.0, b.1));
    let (n, slack) = ((dist(a, b) / 0.05) as usize + 1, 0.5 + dist(a, b) / 2.0);
    let quick = dist(a, b) >= 0.5 && storey.room_at(a) == storey.room_at(b);
    let outside = [a, b].iter().all(|p| p.0.abs() > plan.lot.w / 2.0 || p.1.abs() > plan.lot.d / 2.0);
    if outside && dist(a, b) >= 0.5 {
        return None;
    }
    let at = |k: usize| (a.0 + (b.0 - a.0) * k as f32 / n as f32, a.1 + (b.1 - a.1) * k as f32 / n as f32);
    (1..=n).map(|k| (at(k - 1), at(k))).find_map(|(p, q)| {
        let held = |p: P| p.0.abs() <= plan.lot.w / 2.0 && p.1.abs() <= plan.lot.d / 2.0;
        let gap = storey.doors.iter().any(|d| dist(d.at, q) < d.wide / 2.0 + slack);
        let pane = storey.windows.iter().any(|w| dist(w.at, q) < w.wide / 2.0 + slack);
        let inner = storey.walls.iter().any(|&(_, _, u, v)| {
            // (walls run along the house or across it)
            let upright = (u.0 - v.0).abs() < 1e-3;
            let turned = |p: P| if upright { p } else { (p.1, p.0) };
            let (u, v, p, q) = (turned(u), turned(v), turned(p), turned(q));
            (p.0 - u.0) * (q.0 - u.0) < 0.0 && q.1 > u.1.min(v.1) + 0.1 && q.1 < u.1.max(v.1) - 0.1
        });
        (held(p) != held(q) && !gap && !pane || inner && held(p) && held(q) && !gap && !quick).then_some(q)
    })
}

#[test]
fn nobody_who_fights_goes_through_a_wall() {
    let d = Dir::new("fights-out");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 120);
    let (mut all, mut n, mut bad, mut steps) = (0, [0, 0], vec![], 0);
    for w in snaps.windows(2) {
        for c in w[1].clashes.iter().filter(|c| !c.blows.is_empty()) {
            // with the building open that they fight in, or were in, or that is near
            let p = c.people[0];
            let was = c.people.iter().map(|p| w[0].people.at[p.id as usize]).find(|a| *a >= 0);
            let near = land.house_at(p.x, p.y, 6.0);
            let Some(b) = u32::try_from(c.b).ok().or(was.map(|b| b as u32)).or(near) else { continue };
            // (some of them, and more of those who have just come out)
            let of = [if was.is_some() { 2 } else { 5 }, 8][usize::from(c.b >= 0)];
            all += 1;
            if all % of > 0 {
                continue;
            }
            n[usize::from(c.b >= 0)] += 1;
            let plan = Plan::new(&map, &land, b);
            let floor = plan.floor(if c.b >= 0 { c.floor } else { 0 });
            let lasts = [12.0, 40.0][n[0] % 2];
            let mut s = Seen::with(&map, &land, w, c, lasts, Some((b, floor as i8)));
            // (so that nobody is around a corner between two pictures)
            s.fps = 100.0;
            let mut last: HashMap<Who, P> = HashMap::new();
            let mut told = HashSet::new();
            s.frames(ENDS * lasts - 0.1, &mut |l, share| {
                // (as they are drawn)
                let drawn: HashMap<Who, P> = l.seen().map(|(k, id, at)| ((k == Kind::Undead, id), at)).collect();
                for who in everybody(c).filter(|w| l.fights().busy(*w)) {
                    let Some(&q) = drawn.get(&who) else { continue };
                    let Some(p) = last.insert(who, q) else { continue };
                    // (not on a way of their own that they were on before it)
                    let kind = if who.0 { Kind::Undead } else { Kind::Person };
                    if l.trip(kind, who.1).is_some() {
                        continue;
                    }
                    steps += usize::from(p != q);
                    if let Some(x) = through(&land, &plan, floor, p, q).filter(|_| told.insert(who)) {
                        let does = l.fights().doing(who);
                        bad.push(format!(
                            "tick {}, fight in {}, open {b} floor {floor}, {who:?}: {p:?} to {q:?} at {x:?}, {share:.3}, {does:?}",
                            w[1].tick, c.b
                        ));
                    }
                }
            });
        }
    }
    println!("{} fights outside, {} inside, {steps} steps", n[0], n[1]);
    assert!(n[0] > 20 && n[1] > 10 && steps > 10_000, "{n:?}, {steps}");
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn nobody_races_to_a_fight() {
    // Preston saw undead zip past others: whoever was expected at a fight had waited, and then ran 35 m/s
    const LASTS: f32 = 25.0;
    let d = Dir::new("fights-paces");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 120);
    let mut fastest: Vec<(f32, i64, Who)> = vec![];
    let mut unseen = 0;
    let mut live = Live::new(map.clone(), land.clone());
    let mut time = 0.0;
    live.take(snaps[0].clone());
    // (tick after tick, as it is watched: some are still on the way from the last)
    for s in &snaps[1..] {
        let Some(c) = fights(s).into_iter().find(|c| c.b < 0) else {
            live = Live::new(map.clone(), land.clone());
            live.take(s.clone());
            continue;
        };
        live.take(s.clone());
        let p = c.people[0];
        let mut paths: HashMap<Who, Vec<(usize, P)>> = HashMap::new();
        for n in 0..(LASTS * FPS) as usize {
            time += 1.0 / FPS;
            live.frame(Eye { lasts: LASTS, ppm: 16.0, ..eye(p.x, p.y, 4.0, time) });
            for (k, id, at) in live.seen().filter(|x| x.0 != Kind::Car) {
                paths.entry((k == Kind::Undead, id)).or_default().push((n, at));
            }
        }
        for who in everybody(c) {
            let half = (FPS / 2.0) as usize;
            let path = paths.get(&who).map_or(&[][..], |p| p);
            // (half a second in which they were in view all the time)
            let whole = |w: &&[(usize, P)]| w[half].0 - w[0].0 == half;
            let v = path.windows(half + 1).filter(whole).map(|w| 2.0 * dist(w[0].1, w[half].1)).reduce(f32::max);
            // (who never was says nothing of how fast anybody is)
            match v {
                Some(v) => fastest.push((v, s.tick, who)),
                None => unseen += 1,
            }
        }
    }
    fastest.sort_by(|a, b| a.0.total_cmp(&b.0));
    let of = |undead: bool| fastest.iter().filter(|x| x.2 .0 == undead).map(|x| x.0).collect::<Vec<_>>();
    let share = |v: &[f32], over: f32| v.iter().filter(|x| **x > over).count() as f32 / v.len() as f32;
    let (undead, people) = (of(true), of(false));
    println!(
        "{unseen} never seen; undead {}: half under {:.1} m/s, {:.3} over 20; people {}: {:.1}, {:.3} over 20; the fastest {:?}",
        undead.len(),
        undead[undead.len() / 2],
        share(&undead, 20.0),
        people.len(),
        people[people.len() / 2],
        share(&people, 20.0),
        fastest.last().unwrap()
    );
    assert!(undead.len() > 100 && people.len() > 100);
    // (five minutes in 25 s, and part of that is the fight: people who ran 300 m in them are fast)
    assert!(undead[undead.len() / 2] < 10.0 && share(&undead, 20.0) < 0.15, "{fastest:?}");
    assert!(share(&people, 20.0) < 0.5 && fastest.last().unwrap().0 < 36.0, "{fastest:?}");
}

/// People come to a fight from far off. A camera at the edge of it, which they pass through, and one on their way
/// that leaves and comes back see them where one does that has all of it in view, or never leaves: they go there
/// once, and are not made to run it again.
#[test]
fn nobody_comes_to_a_fight_twice() {
    const LASTS: f32 = 25.0;
    let d = Dir::new("fights-twice");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 120);
    let mut watched = 0;
    // (how far apart two of them see one, for each pair of cameras)
    let mut apart: [Vec<(f32, i64, u32, usize)>; 2] = Default::default();
    let mut again = vec![];
    for w in snaps.windows(2).step_by(3) {
        for c in fights(&w[1]).into_iter().filter(|c| c.b < 0) {
            // whoever comes from the farthest, on foot the whole tick
            let at = |s: &Snap, id: u32| (s.people.x[id as usize], s.people.y[id as usize]);
            let out = |s: &Snap, id: u32| s.people.at.get(id as usize) == Some(&-1);
            let who = c.people.iter().map(|p| p.id).filter(|&p| out(&w[0], p) && out(&w[1], p));
            let long = |p: u32| dist(at(&w[0], p), at(&w[1], p));
            let Some(p) = who.max_by(|a, b| long(*a).total_cmp(&long(*b))).filter(|&p| long(p) > 150.0) else {
                continue;
            };
            watched += 1;
            let (a, b) = (at(&w[0], p), at(&w[1], p));
            let there = |t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let far = |ppm: f32, at: P, time: f32| Eye { lasts: LASTS, ..eye(at.0, at.1, ppm, time) };
            // (31 m to each side is in view from close by, and whoever is 40 m farther off is forgotten)
            let edge = there(1.0 - 85.0 / long(p));
            let looks = |k: usize, n: usize| match k {
                0 => (2.5, b),
                1 => (16.0, edge),
                3 if n % 60 > 20 => (16.0, (a.0 + 900.0, a.1 + 900.0)),
                _ => (16.0, there(0.4)),
            };
            let mut lives: Vec<Live> = (0..4).map(|_| Live::new(map.clone(), land.clone())).collect();
            lives.iter_mut().for_each(|l| l.take(w[0].clone()));
            // (when each camera saw them last, and how far they had to go)
            let mut last: [Option<(usize, f32)>; 4] = [None; 4];
            for n in 0..(LASTS * FPS) as usize {
                if n == 10 {
                    lives.iter_mut().for_each(|l| l.take(w[1].clone()));
                }
                let mut seen = [None; 4];
                for (k, l) in lives.iter_mut().enumerate() {
                    let (ppm, at) = looks(k, n);
                    l.frame(far(ppm, at, n as f32 / FPS));
                    seen[k] = l.seen().find(|s| s.0 == Kind::Person && s.1 == p).map(|s| s.2);
                }
                for (k, at) in seen.iter().enumerate().filter(|_| n > 10) {
                    let Some(left) = at.map(|at| dist(at, b)) else { continue };
                    // (out of sight for a while, and farther back than before)
                    if last[k].is_some_and(|l| n - l.0 > 1 && left > l.1 + 20.0) {
                        again.push((w[1].tick, p, k, n, last[k], left));
                    }
                    last[k] = Some((n, left));
                }
                for (pair, apart) in apart.iter_mut().enumerate().filter(|_| n > 10) {
                    if let (Some(x), Some(y)) = (seen[2 * pair], seen[2 * pair + 1]) {
                        apart.push((dist(x, y), w[1].tick, p, n));
                    }
                }
            }
        }
    }
    println!("{} times one begins again", again.len());
    assert!(again.is_empty(), "{:?}", &again[..again.len().min(12)]);
    for (apart, what) in apart.iter_mut().zip(["all of it and its edge", "always and now and then"]) {
        apart.sort_by(|a, b| a.0.total_cmp(&b.0));
        let n = apart.len();
        let over = apart.iter().filter(|a| a.0 > 5.0).count();
        println!(
            "{watched} who come from afar, {what}: seen by both {n} times, {over} of them over 5 m apart, {:?}",
            apart.last()
        );
        assert!(watched >= 15 && n > 300, "{watched}, {n}");
        assert!(over == 0, "{what}: {:?}", &apart[n - over.min(12)..]);
    }
}

/// Whoever of the undead hears a shot looks to where it was fired before it goes anywhere, also where a wall lets
/// it go no farther than a step or two, and also when it has done its walking for the tick; those who are after
/// somebody go on.
#[test]
fn whoever_hears_a_shot_looks_to_it() {
    const LASTS: f32 = 25.0;
    let d = Dir::new("fights-heard");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 120);
    // (as it was, as if a wall had stopped it after 2.2 m, at once; and those that had walked already)
    let (mut looked, mut busy, mut unseen, mut not, mut several) = ([0; 4], 0, 0, vec![], 0);
    for w in snaps.windows(2) {
        let at = |s: &Snap, z: u32| (s.undead.x[z as usize], s.undead.y[z as usize]);
        let out = |s: &Snap, z: u32| s.undead.at.get(z as usize) == Some(&-1);
        let (a, b) = (|z| at(&w[0], z), |z| at(&w[1], z));
        let some = |all: &[Heard]| {
            all.iter().copied().filter(|h| out(&w[0], h.z) && out(&w[1], h.z)).take(3).collect::<Vec<_>>()
        };
        let whole = |z: u32| dist(a(z), b(z));
        // (a few of each tick, each looked at from close by)
        let still = some(&w[1].startled).into_iter().map(|h| (h, vec![(0, whole(h.z)), (1, 2.2), (2, 0.0)]));
        let walked = some(&w[1].turned).into_iter().map(|h| (h, vec![(3, whole(h.z))]));
        for (h, ways) in still.chain(walked) {
            let z = h.z;
            // (with a shot from elsewhere in the same tick to take it for)
            let fired = |c: &&Clash| c.blows.iter().any(|b| b.deed == Deed::Shot);
            let elsewhere = |c: &Clash| dist((c.people[0].x, c.people[0].y), (h.x, h.y)) > 60.0;
            several += usize::from(w[1].clashes.iter().filter(fired).any(elsewhere));
            for (k, far) in ways {
                let mut now = (*w[1]).clone();
                let (a, b) = (a(z), b(z));
                let share = (far / dist(a, b).max(0.01)).min(1.0);
                now.undead.x[z as usize] = a.0 + (b.0 - a.0) * share;
                now.undead.y[z as usize] = a.1 + (b.1 - a.1) * share;
                let now = Arc::new(now);
                let mut live = Live::new(map.clone(), land.clone());
                live.take(w[0].clone());
                let (mut free, mut taken, mut faced) = (0, 0, false);
                // (whoever is at a large building may be drawn on the other side of it: one looks where they stand, and
                // goes with them)
                let mut place = if k == 3 {
                    b
                } else {
                    let mut wide = Live::new(map.clone(), land.clone());
                    wide.take(w[0].clone());
                    wide.frame(Eye { lasts: LASTS, ..eye(a.0, a.1, 4.0, 0.0) });
                    wide.stands(z).map_or(a, |s| s.0)
                };
                for n in 0..((LASTS + 1.0) * FPS) as usize {
                    if n == FPS as usize {
                        live.take(now.clone());
                    }
                    live.frame(Eye { lasts: LASTS, ..eye(place.0, place.1, 16.0, n as f32 / FPS) });
                    place = live.stands(z).map_or(place, |s| s.0);
                    if n <= FPS as usize {
                        continue;
                    }
                    let Some((at, heading, busy)) = live.stands(z) else { continue };
                    let ago = n as f32 / FPS - live.turns_at(z).expect("it heard something");
                    // (which way that is, from what the engine says and not from what the picture makes of it)
                    let off = turn(heading, (h.y - at.1).atan2(h.x - at.0)).abs();
                    taken += usize::from(ago >= 0.0 && busy);
                    // (one that is still on its way looks there once it has arrived)
                    if ago >= 0.0 && (ago < HEARS || k == 3) && !busy {
                        free += 1;
                        faced |= off < 0.3;
                    }
                }
                match (free, faced) {
                    (_, true) => looked[k] += 1,
                    // (half a turn takes it 0.7 s)
                    (0..16, false) if taken > 0 => {
                        busy += 1;
                        break;
                    }
                    (0, false) => unseen += 1,
                    _ => not.push((w[1].tick, z, k, far, free)),
                }
            }
        }
    }
    println!("{looked:?} looked to it, {busy} seen in a fight or on their way all the time, {unseen} never seen, {several} with a shot elsewhere, not: {not:?}");
    assert!(unseen == 0 && several > 10, "{unseen}, {several}");
    assert!(looked.iter().all(|&n| n > 15), "{looked:?}");
    assert!(not.is_empty(), "{not:?}");
}

/// Two fire at once on either side of one of the undead. It looks to the one that the engine has it go after, not to
/// the fight that comes first, nor to somebody beside the one who fired; also if that one is far out of view.
#[test]
fn of_two_shots_it_looks_to_the_one_it_goes_after() {
    const LASTS: f32 = 25.0;
    let d = Dir::new("fights-two-shots");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 20);
    let (was, now) = (&snaps[snaps.len() - 2], &snaps[snaps.len() - 1]);
    let out = |z: &usize| was.undead.at[*z] == -1 && now.undead.at[*z] == -1;
    let own: Vec<usize> = (0..now.undead.at.len()).filter(out).take(3).collect();
    let [z, za, zb] = own[..] else { panic!("too few of the undead are out: {own:?}") };
    let at = (now.undead.x[z], now.undead.y[z]);
    // (the one who fires on this side stands behind somebody who does not, off to the side)
    let [a0, a1, b0] = [10, 11, 12usize];
    for (far, side, first) in [30.0, 250.0]
        .into_iter()
        .flat_map(|f| [1.0, -1.0].into_iter().flat_map(move |s| [true, false].map(|o| (f, s, o))))
    {
        let there = |dx: f32, dy: f32| (at.0 + side * dx, at.1 + dy);
        let people = [(a0, there(0.8 * far, 0.6 * far)), (a1, there(far, 0.0)), (b0, there(-far, 0.0))];
        let dead = [(z, at), (za, there(far + 25.0, 0.0)), (zb, there(-far - 25.0, 0.0))];
        let placed = |s: &Snap| {
            let mut s = s.clone();
            for (p, q) in people {
                (s.people.x[p], s.people.y[p], s.people.at[p], s.people.s[p]) = (q.0, q.1, -1, 0);
            }
            for (z, q) in dead {
                (s.undead.x[z], s.undead.y[z], s.undead.s[z], s.undead.act[z]) = (q.0, q.1, 0, 0);
                s.fell[z] = i32::MIN;
            }
            s
        };
        let part = |all: &[(usize, (f32, f32))]| {
            all.iter().map(|o| Part { id: o.0 as u32, x: o.1 .0, y: o.1 .1 }).collect::<Vec<_>>()
        };
        let fight = |who: &[(usize, (f32, f32))], by: usize, of: (usize, (f32, f32))| {
            let shot = Blow {
                round: 0,
                deed: Deed::Shot,
                came: Came::Nothing,
                arm: Arm::Handgun,
                by: by as u32,
                at: of.0 as u32,
                of: u32::MAX,
            };
            Clash {
                how: How::Approach,
                b: -1,
                floor: 0,
                people: part(who),
                undead: part(&[of]),
                blows: vec![shot],
                more: 0,
            }
        };
        let (a, b) = (fight(&people[..2], a1, dead[1]), fight(&people[2..], b0, dead[2]));
        let mut now = placed(now);
        now.clashes = Arc::new(if first { vec![a, b] } else { vec![b, a] });
        let q = people[1].1;
        now.startled = vec![Heard { z: z as u32, after: 0.4, x: q.0, y: q.1, kind: 0, gun: true, by: a1 as i32 }];
        now.turned.clear();
        let mut live = Live::new(map.clone(), land.clone());
        live.take(Arc::new(placed(was)));
        let now = Arc::new(now);
        let (mut seen, mut faced) = (0, 0);
        for n in 0..((LASTS + 1.0) * FPS) as usize {
            if n == FPS as usize {
                live.take(now.clone());
            }
            live.frame(Eye { lasts: LASTS, ..eye(at.0, at.1, 16.0, n as f32 / FPS) });
            let Some((p, heading, busy)) = live.stands(z as u32).filter(|_| n > FPS as usize) else { continue };
            let ago = n as f32 / FPS - live.turns_at(z as u32).unwrap();
            if (1.0..2.4).contains(&ago) && !busy {
                seen += 1;
                faced += usize::from(turn(heading, (q.1 - p.1).atan2(q.0 - p.0)).abs() < 0.2);
            }
        }
        assert!(seen > 10 && faced == seen, "{far} m, side {side}, first {first}: {faced} of {seen}");
    }
}

/// When somebody first fires, s on the screen, as whoever looks at them sees the gun flash.
fn flashes(map: &Arc<Map>, land: &Arc<Land>, w: [&Arc<Snap>; 2], h: &Heard, lasts: f32) -> Option<f32> {
    let mut live = Live::new(map.clone(), land.clone());
    live.take(w[0].clone());
    for n in 0..((lasts + 1.0) * FPS) as usize {
        if n == FPS as usize {
            live.take(w[1].clone());
        }
        live.frame(Eye { lasts, ..eye(h.x, h.y, 16.0, n as f32 / FPS) });
        let mut all = live.fights().moments(live.beat(), 2.0 / FPS);
        if let Some((_, ago)) =
            all.find(|(m, _)| matches!(m.cue, Cue::Flash(_)) && i64::from(m.by.1) == i64::from(h.by))
        {
            return Some(n as f32 / FPS - ago);
        }
    }
    None
}

/// Nobody turns to a shot, nor sets out for it, before the gun has flashed: in a close fight that one shot decides,
/// where it is fired rounds later, with another fight on the other side, near by or out of view, slow and fast.
#[test]
fn nobody_turns_to_a_shot_before_the_gun_flashes() {
    let d = Dir::new("fights-flash");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 20);
    let (was, now) = (&snaps[snaps.len() - 2], &snaps[snaps.len() - 1]);
    let out = |z: &usize| was.undead.at[*z] == -1 && now.undead.at[*z] == -1;
    let own: Vec<usize> = (0..now.undead.at.len()).filter(out).take(3).collect();
    let [z, za, zb] = own[..] else { panic!("too few of the undead are out: {own:?}") };
    // (on open ground, so that no wall is in its way)
    let near = (now.undead.x[z], now.undead.y[z]);
    let open = |q: P| (-4..=4).all(|k| !land.lots.iter().any(|l| l.holds(q.0 + 5.0 * k as f32, q.1, 4.0)));
    let at = (0..400).map(|k| (near.0, near.1 + 10.0 * k as f32)).find(|q| open(*q)).expect("open ground");
    let blow = |round, deed: Deed, came, by: usize, of: usize| {
        let (by, at) = (by as u32, of as u32);
        Blow { round, deed, came, arm: Arm::Handgun, by, at, of: u32::MAX }
    };
    let (a, b) = (10, 12usize);
    let one = vec![blow(0, Deed::Shot, Came::Down, a, za)];
    let late = vec![
        blow(0, Deed::Lunge, Came::Stopped, za, a),
        blow(1, Deed::Lunge, Came::Stopped, za, a),
        blow(2, Deed::Lunge, Came::Stopped, za, a),
        blow(3, Deed::Shot, Came::Down, a, za),
    ];
    let mut tried = 0;
    for (what, how, blows) in
        [("one round", How::Close, &one), ("a later round", How::Close, &late), ("from afar", How::Approach, &one)]
    {
        for (far, side, other, lasts) in [30.0, 250.0].into_iter().flat_map(|f| {
            [1.0, -1.0]
                .into_iter()
                .flat_map(move |s| [false, true].into_iter().flat_map(move |o| [5.0, 10.0, 25.0].map(|l| (f, s, o, l))))
        }) {
            let there = |dx: f32| (at.0 + side * dx, at.1);
            // (the other fight, on the other side, is of the same kind and has its shot at once)
            let people = [(a, there(far)), (b, there(-far))];
            let dead = [(za, there(far + 5.0)), (zb, there(-far - 5.0))];
            let placed = |s: &Snap, to: P| {
                let mut s = s.clone();
                for (p, q) in people {
                    (s.people.x[p], s.people.y[p], s.people.at[p], s.people.s[p]) = (q.0, q.1, -1, 0);
                }
                for (z, q) in dead.into_iter().chain([(z, to)]) {
                    (s.undead.x[z], s.undead.y[z], s.undead.s[z], s.undead.act[z]) = (q.0, q.1, 0, 0);
                    s.fell[z] = i32::MIN;
                }
                s
            };
            let part = |o: (usize, P)| vec![Part { id: o.0 as u32, x: o.1 .0, y: o.1 .1 }];
            let fight = |k: usize, blows: Vec<Blow>| {
                let (people, undead) = (part(people[k]), part(dead[k]));
                Clash { how, b: -1, floor: 0, people, undead, blows, more: 0 }
            };
            let mut clashes = vec![fight(0, blows.clone())];
            if other {
                clashes.insert(0, fight(1, vec![blow(0, Deed::Shot, Came::Down, b, zb)]));
            }
            // (it goes there in this tick still)
            let mut now = placed(now, there(12.0));
            now.clashes = Arc::new(clashes);
            let q = there(far);
            let h = Heard { z: z as u32, after: 0.0, x: q.0, y: q.1, kind: 0, gun: true, by: a as i32 };
            now.startled = vec![h];
            now.turned.clear();
            let (was, now) = (Arc::new(placed(was, at)), Arc::new(now));
            let mut live = Live::new(map.clone(), land.clone());
            live.take(was.clone());
            live.frame(Eye { lasts, ..eye(at.0, at.1, 16.0, 0.0) });
            // (it can only be told of one that looks elsewhere at first)
            let first = live.stands(z as u32).expect("it is there");
            if turn(first.1, (q.1 - first.0 .1).atan2(q.0 - first.0 .0)).abs() < 0.6 {
                continue;
            }
            let shot = flashes(&map, &land, [&was, &now], &h, lasts).expect("a shot");
            let (mut before, mut turned, mut left, mut stood) = (vec![], None, None, None);
            for n in 0..((2.0 * lasts + 1.0) * FPS) as usize {
                if n == FPS as usize {
                    live.take(now.clone());
                }
                let time = n as f32 / FPS;
                live.frame(Eye { lasts, ..eye(at.0, at.1, 16.0, time) });
                let Some((p, heading, _)) = live.stands(z as u32).filter(|_| n >= FPS as usize) else { continue };
                let off = turn(heading, (q.1 - p.1).atan2(q.0 - p.0)).abs();
                if time < shot {
                    before.push(off);
                } else if off < 0.2 {
                    turned = turned.or(Some(time));
                }
                if dist(p, *stood.get_or_insert(p)) > 2.0 {
                    left = left.or(Some(time));
                }
            }
            let case = format!("{what}, {far} m, side {side}, another {other}, {lasts} s a tick: fired at {shot:.2}, turned {turned:?}, left {left:?}");
            let looks_there = before.iter().any(|b| *b < 0.03); // (nearly there it can stand by chance)
            tried += 1;
            println!("{case}");
            assert!(!looks_there, "looked there before: {case}");
            assert!(turned.is_some_and(|t| t > shot && t < shot + 0.1 * lasts + 1.5), "{case}");
            assert!(left.is_some_and(|l| l > turned.unwrap()), "{case}");
        }
    }
    assert!(tried >= 36, "{tried}");
}

/// The same in a run as it is played: no turn is due before the flash that somebody who looks at the shooter sees.
/// Also where the camera is with the one who hears it and goes over to the shooter in the middle of the fight, before
/// the turn or just after it: whoever has turned to a shot has turned to one that has been fired.
#[test]
fn every_turn_comes_after_the_flash() {
    let d = Dir::new("fights-flash-run");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 120);
    let (mut n, mut early, mut unseen, mut never, mut crossed, mut late) = (0, vec![], 0, vec![], 0, vec![]);
    for (k, w) in snaps.windows(2).enumerate() {
        let out = |z: u32| w.iter().all(|s| s.undead.at.get(z as usize) == Some(&-1));
        // (those who turn soonest after it, and first to a shot in a close fight, which comes latest in it)
        let close = |h: &Heard| {
            let by = |c: &&Clash| c.people.iter().any(|p| i64::from(p.id) == i64::from(h.by));
            w[1].clashes.iter().find(by).is_some_and(|c| c.how == How::Close)
        };
        let some = |all: &[Heard]| {
            let mut all: Vec<Heard> = all.iter().copied().filter(|h| h.gun && out(h.z)).collect();
            all.sort_by(|a, b| close(b).cmp(&close(a)).then(a.after.total_cmp(&b.after)));
            all.truncate(2);
            all
        };
        for h in some(&w[1].startled).into_iter().chain(some(&w[1].turned)) {
            let lasts = [5.0, 5.0, 10.0][k % 3];
            let Some(shot) = flashes(&map, &land, [&w[0], &w[1]], &h, lasts) else {
                unseen += 1;
                continue;
            };
            let (x, y) = (w[0].undead.x[h.z as usize], w[0].undead.y[h.z as usize]);
            // when it turns, and when the gun is seen to flash after the camera went there at `goes`
            let play = |goes: f32| {
                let mut live = Live::new(map.clone(), land.clone());
                live.take(w[0].clone());
                let (mut turned, mut flash) = (None, None);
                for n in 0..((lasts + 1.0) * FPS) as usize {
                    if n == FPS as usize {
                        live.take(w[1].clone());
                    }
                    let time = n as f32 / FPS;
                    let at = if time < goes { (x, y) } else { (h.x, h.y) };
                    live.frame(Eye { lasts, ..eye(at.0, at.1, 16.0, time) });
                    if n > FPS as usize && live.turns_at(h.z).is_some_and(|t| t <= time) {
                        turned = turned.or(Some(time));
                    }
                    // (the first of its shots, also if that was before the camera came)
                    let all = live.fights().moments(live.beat(), lasts);
                    let own =
                        all.filter(|(m, _)| matches!(m.cue, Cue::Flash(_)) && i64::from(m.by.1) == i64::from(h.by));
                    flash = flash.or(own.map(|(_, ago)| time - ago).reduce(f32::min));
                }
                (turned, flash)
            };
            n += 1;
            let Some(turned) = play(f32::MAX).0 else {
                never.push((w[1].tick, h.z, h.by, shot));
                continue;
            };
            if turned < shot {
                early.push((w[1].tick, h.z, h.by, turned, shot));
            }
            for goes in [shot - 0.3, shot + 0.05, turned + 0.05] {
                let (turned, flash) = play(goes);
                crossed += 1;
                if let (Some(t), Some(f)) = (turned, flash) {
                    if t < f {
                        late.push((w[1].tick, h.z, h.by, goes, t, f));
                    }
                }
            }
        }
    }
    println!(
        "{n} turns, {} before the flash, {} that never come: {never:?}, {unseen} whose shot is not to be seen; \
         {crossed} times the camera went over there, {} times to a flash after the turn: {late:?}",
        early.len(),
        never.len(),
        late.len()
    );
    assert!(n > 40 && early.is_empty() && never.is_empty(), "{n} {early:?} {never:?}");
    assert!(crossed > 120 && late.is_empty(), "{crossed} {late:?}");
}

/// A household that runs for it leaves the house one after the other, and nobody is at full speed at once.
#[test]
fn a_household_files_out_of_the_door() {
    const LASTS: f32 = 25.0;
    const FINE: f32 = 30.0;
    let d = Dir::new("fights-files-out");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 120);
    let (mut houses, mut gaps, mut starts) = (0, vec![], vec![]);
    for w in snaps.windows(2).step_by(5) {
        let mut left: HashMap<i32, Vec<u32>> = HashMap::new();
        for p in 0..w[1].people.x.len() {
            let (from, to) = (w[0].people.at[p], w[1].people.at[p]);
            let at = |s: &Snap| (s.people.x[p], s.people.y[p]);
            if from >= 0 && to == -1 && dist(at(&w[0]), at(&w[1])) > 60.0 {
                left.entry(from).or_default().push(p as u32);
            }
        }
        for (b, who) in left.into_iter().filter(|l| l.1.len() > 2).take(2) {
            let lot = &land.lots[b as usize];
            let mut live = Live::new(map.clone(), land.clone());
            live.inside.open(&map, &land, Some((b as u32, 0)));
            live.take(w[0].clone());
            let mut paths: HashMap<u32, Vec<(f32, P)>> = HashMap::new();
            for n in 0..((LASTS + 1.0) * FINE) as usize {
                if n == FINE as usize {
                    live.take(w[1].clone());
                }
                let time = n as f32 / FINE;
                live.frame(Eye { lasts: LASTS, ..eye(lot.x, lot.y, 16.0, time) });
                for (k, id, at) in live.seen().filter(|s| s.0 == Kind::Person && who.contains(&s.1)) {
                    assert!(k == Kind::Person);
                    paths.entry(id).or_default().push((time, at));
                }
            }
            // (when each is out of the door, and how fast it went in the first moments and at its fastest)
            let mut out: Vec<f32> = vec![];
            for p in paths.values().filter(|p| lot.holds(p[0].1 .0, p[0].1 .1, 0.0)) {
                out.extend(p.iter().find(|a| !lot.holds(a.1 .0, a.1 .1, 0.0)).map(|a| a.0));
                let speed = |i: usize| dist(p[i].1, p[i - 3].1) / (p[i].0 - p[i - 3].0);
                let Some(first) = (3..p.len()).find(|&i| speed(i) > 0.3) else { continue };
                let most = (first..p.len()).map(speed).fold(0.0, f32::max);
                if most > 3.0 {
                    starts.push(speed(first) / most);
                }
            }
            out.sort_by(f32::total_cmp);
            houses += usize::from(out.len() > 2);
            if out.len() > 2 {
                gaps.push((out[out.len() - 1] - out[0]) / (out.len() - 1) as f32);
            }
        }
    }
    gaps.sort_by(f32::total_cmp);
    starts.sort_by(f32::total_cmp);
    let (few, usual, most) = (gaps[gaps.len() / 20], gaps[gaps.len() / 2], starts[starts.len() - 1]);
    println!("{houses} houses, {usual:.2} s between one and the next, one house in twenty under {few:.2} s");
    println!("{} people, in their first tenth of a second at {most:.2} of their full speed at most", starts.len());
    assert!(houses > 20 && starts.len() > 60, "{houses} {}", starts.len());
    assert!(usual > 0.5 && few > 0.15, "{gaps:?}");
    // (one who is at full speed at once has a third of it by then)
    assert!(most < 0.25, "{most}");
}

/// When somebody pulls one of the undead off another: one sees who does it, with their hands on it, it reels away
/// from whom it had, and those two are out of each other's reach before anything else comes of it.
#[test]
fn one_sees_who_pulls_whom_off() {
    let d = Dir::new("fights-pulls");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 120);
    let (mut pulls, mut apart, mut bad) = (0, vec![], vec![]);
    for w in snaps.windows(2) {
        for c in fights(&w[1]) {
            let off = |b: &&Blow| b.deed == Deed::Pull && b.came == Came::Staggered;
            // (one to a fight: what follows moves them on)
            let Some(b) = c.blows.iter().find(off) else { continue };
            let (helper, z, held) = ((false, b.by), (true, b.at), (false, b.of));
            let mut seen = Seen::new(&map, &land, w, c, 25.0);
            // (when it begins, how far it was from whom it held, how near the helper was, how far it got)
            let mut at: Option<(f32, f32, f32, f32)> = None;
            let mut time = 0.0;
            seen.frames(25.0, &mut |l, _| {
                time += 1.0 / FPS;
                let all = l.seen_at();
                let (Some(&h), Some(&z_), Some(&p)) = (all.get(&helper), all.get(&z), all.get(&held)) else { return };
                // (a pull that comes to nothing may go before)
                let now = cues(l, &mut vec![]).contains(&(helper, z, Deed::Pull, Came::Staggered));
                let pulling = matches!(l.fights().doing(helper), Some(d) if d.0 == Doing::Pull);
                if at.is_none() && now && pulling {
                    at = Some((time, dist(z_, p), dist(h, z_), dist(z_, p)));
                }
                if let Some(a) = at.as_mut().filter(|a| time - a.0 < 1.2) {
                    a.2 = a.2.min(dist(h, z_));
                    a.3 = a.3.max(dist(z_, p));
                }
            });
            let Some((_, was, near, far)) = at else {
                bad.push((w[1].tick, b.by, 0.0, 0.0, 0.0));
                continue;
            };
            pulls += 1;
            apart.push(far - was);
            if near > 1.2 || far < 1.2 || far < was + 0.4 {
                bad.push((w[1].tick, b.by, was, near, far));
            }
        }
    }
    apart.sort_by(f32::total_cmp);
    println!("{pulls} pulled off, by so many m {apart:?}, not: {bad:?}");
    assert!(pulls > 5, "{pulls}");
    assert!(bad.is_empty(), "{bad:?}");
}

/// Whoever is followed on the way to a fight goes there at one pace, also when the fight itself comes into view
/// only at the end: they do not run the last of it.
#[test]
fn whoever_is_followed_to_a_fight_goes_at_one_pace() {
    const LASTS: f32 = 25.0;
    let d = Dir::new("fights-one-pace");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 120);
    let (mut most, mut rushed) = (vec![], vec![]);
    for w in snaps.windows(2).step_by(2) {
        let at = |s: &Snap, id: u32| (s.people.x[id as usize], s.people.y[id as usize]);
        let out = |s: &Snap, id: u32| s.people.at.get(id as usize) == Some(&-1);
        let long = |p: &u32| dist(at(&w[0], *p), at(&w[1], *p));
        for c in fights(&w[1]).into_iter().filter(|c| c.b < 0) {
            let who = c.people.iter().map(|p| p.id).filter(|&p| out(&w[0], p) && out(&w[1], p));
            let Some(p) = who.max_by(|a, b| long(a).total_cmp(&long(b))).filter(|p| long(p) > 120.0) else { continue };
            let mut live = Live::new(map.clone(), land.clone());
            live.take(w[0].clone());
            // (as the camera does, from where they are drawn: out of the walls of a hall, that can be some way off)
            live.frame(Eye { lasts: LASTS, ..eye(at(&w[0], p).0, at(&w[0], p).1, 16.0, 0.0) });
            let mut path = vec![live.place(Kind::Person, i64::from(p)).map_or(at(&w[0], p), |s| s.0)];
            for n in 0..((LASTS + 1.0) * FPS) as usize {
                if n == FPS as usize {
                    live.take(w[1].clone());
                }
                let last = path[path.len() - 1];
                live.frame(Eye { lasts: LASTS, ..eye(last.0, last.1, 16.0, n as f32 / FPS) });
                path.push(live.seen().find(|s| s.0 == Kind::Person && s.1 == p).map_or(last, |s| s.2));
            }
            let mut pace: Vec<f32> =
                path[FPS as usize + 1..].windows(5).map(|q| dist(q[0], q[4]) * FPS / 4.0).collect();
            pace.retain(|v| *v > 1.0);
            pace.sort_by(f32::total_cmp);
            if pace.len() > 40 {
                let (usual, top) = (pace[pace.len() / 2], pace[pace.len() - 1]);
                most.push(top);
                if top > 1.5 * usual.max(6.0) || top > 37.0 {
                    rushed.push((w[1].tick, p, usual, top));
                }
            }
        }
    }
    most.sort_by(f32::total_cmp);
    println!("{} followed, at most {:?} m/s; a rush: {rushed:?}", most.len(), most.last());
    assert!(most.len() > 10, "{}", most.len());
    assert!(rushed.is_empty(), "{rushed:?}");
}

/// Whoever the camera stays with, before a fight, through it and after it, indoors and out, and whenever the
/// clock takes another pace: from no frame to the next are they somewhere else. (Astra saw somebody who had
/// just pulled free, and the camera with them, leap to the far end of the porch and back.)
#[test]
fn whoever_is_followed_never_leaps() {
    let d = Dir::new("fights-leaps");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 120);
    let (mut n, mut changes, mut leaps) = (0, 0, vec![]);
    for i in (1..snaps.len() - 2).step_by(5) {
        for c in snaps[i].clashes.iter().filter(|c| c.more == 0 && !c.blows.is_empty()).take(1) {
            let up =
                |p: &u32| snaps[i + 1].people.s.get(*p as usize).is_some_and(|s| s & (state::DEAD | state::GONE) == 0);
            let Some(p) = c.people.iter().map(|p| p.id).find(up) else { continue };
            n += 1;
            let id = i64::from(p);
            let mut live = Live::new(map.clone(), land.clone());
            live.chosen = Some((Kind::Person, id));
            let (mut time, mut at, mut open) = (0.0, (c.people[0].x, c.people[0].y), None);
            // (where, in which building if it is open, and at which pace)
            let mut path: Vec<(P, i32, f32)> = vec![];
            for (s, paces) in [(i - 1, [5.0, 5.0]), (i, [30.0, 10.0]), (i + 1, [5.0, 30.0]), (i + 2, [30.0, 5.0])] {
                live.take(snaps[s].clone());
                for lasts in paces {
                    for _ in 0..(lasts / 2.0 * FPS) as usize {
                        time += 1.0 / FPS;
                        live.frame(Eye { lasts, ..eye(at.0, at.1, 14.0, time) });
                        let Some((q, b)) = live.place(Kind::Person, id) else { continue };
                        let want = u32::try_from(b).ok().map(|b| (b, live.floor(Kind::Person, id).unwrap_or(0)));
                        path.push((q, if want == open { b } else { -3 }, lasts));
                        at = q;
                        if want != open {
                            open = want;
                            live.inside.open(&map, &land, open);
                        }
                    }
                }
            }
            let step = |k: usize| dist(path[k].0, path[k + 1].0);
            for k in 1..path.len() - 2 {
                // (on foot, or in the open building: a closed one is one place, and in a car they are where that is)
                if path[k - 1..k + 3].iter().any(|q| q.1 != path[k].1 || q.1 < -1) {
                    continue;
                }
                changes += usize::from(path[k].2 != path[k + 1].2);
                // (a corner of the way makes a step short: so also by what anybody does at that pace)
                let most = 36.0 / FPS * 25.0 / path[k + 1].2;
                if step(k) > most && step(k) > 1.5 * step(k - 1).max(step(k + 1)) {
                    leaps.push((snaps[i].tick, p, path[k], path[k + 1], step(k)));
                }
            }
        }
    }
    println!("{n} followed, {changes} other paces, {} leaps", leaps.len());
    assert!(n > 25 && changes > 40, "{n}, {changes}");
    assert!(leaps.is_empty(), "{leaps:#?}");
}

/// In an open building those who stand do so clear of each other and of whoever lies there, as far as there is
/// room for it, so that one can tell who holds what.
#[test]
fn those_indoors_stand_clear_of_each_other_and_of_the_dead() {
    let d = Dir::new("fights-indoors-room");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, TICKS, TICKS + 120);
    // (how many stand, how many of them too close to another, on one who lies there; the dead, and those on another)
    let mut all = [0; 5];
    for w in snaps.windows(2).step_by(29) {
        let mut in_: HashMap<i32, (usize, usize)> = HashMap::new();
        for (f, dead) in [(&w[1].people, false), (&w[1].undead, false), (&w[1].people, true), (&w[1].undead, true)] {
            for k in (0..f.at.len()).filter(|&k| f.at[k] >= 0 && (f.s[k] & state::DEAD != 0) == dead) {
                let n = in_.entry(f.at[k]).or_default();
                *(if dead { &mut n.1 } else { &mut n.0 }) += 1;
            }
        }
        let mut full: Vec<_> = in_.into_iter().filter(|(_, n)| n.0 > 2 && n.0 < 40 && (n.1 > 0 || n.0 > 4)).collect();
        full.sort_unstable();
        for (b, _) in full.into_iter().take(150) {
            let lot = &land.lots[b as usize];
            let mut live = Live::new(map.clone(), land.clone());
            live.inside.open(&map, &land, Some((b as u32, 0)));
            live.take(w[1].clone());
            (0..3).for_each(|n| live.frame(eye(lot.x, lot.y, 16.0, n as f32 / FPS)));
            let seen = live.inside.seen();
            let dead: Vec<P> = seen.iter().filter(|s| s.dead && !s.taken).map(|s| s.at).collect();
            let up: Vec<P> = seen.iter().filter(|s| !s.dead && s.how == Stands::Up).map(|s| s.at).collect();
            all[0] += up.len();
            all[1] += up.iter().enumerate().filter(|(n, a)| up[..*n].iter().any(|b| dist(**a, *b) < 0.7)).count();
            all[2] += up.iter().filter(|a| dead.iter().any(|b| dist(**a, *b) < 0.9)).count();
            all[3] += dead.len();
            all[4] += dead.iter().enumerate().filter(|(n, a)| dead[..*n].iter().any(|b| dist(**a, *b) < 0.9)).count();
        }
    }
    println!("{} stand, {} too close, {} on a body; {} dead, {} on another", all[0], all[1], all[2], all[3], all[4]);
    assert!(all[0] > 1000 && all[3] > 5, "{all:?}");
    assert!(all[1] * 100 < all[0] && all[2] * 300 < all[0] && all[4] * 10 < all[3], "{all:?}");
}

/// From the street to the whole county nothing that marks the outbreak appears or goes at once: dots come as the
/// figures get too small, and the marks of those who were lost as the ground no longer shows them.
#[test]
fn marks_of_the_outbreak_do_not_pop_as_one_goes_farther_off() {
    let d = Dir::new("fights-zoom");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, TICKS + 138, TICKS + 140);
    let mut live = Live::new(map.clone(), land.clone());
    live.take(snaps[0].clone());
    live.take(snaps[1].clone());
    let undead = (0..snaps[1].undead.x.len()).filter(|&k| snaps[1].undead.s[k] & state::DEAD == 0);
    let k = undead.clone().find(|&k| snaps[1].undead.at[k] < 0).unwrap();
    let at = (snaps[1].undead.x[k], snaps[1].undead.y[k]);
    // (how much there is of the dots of each kind; all of the county in view from however far: nobody walks in)
    let mut last: Option<[f32; 5]> = None;
    let (mut all, mut most) = ([0.0f32; 5], [0.0f32; 5]);
    let mut ppm = 4.0f32;
    for n in 0.. {
        let e = Eye {
            x0: at.0 - 6e4,
            y0: at.1 - 6e4,
            x1: at.0 + 6e4,
            y1: at.1 + 6e4,
            ..eye(0.0, 0.0, ppm, n as f32 / FPS)
        };
        live.frame(Eye { lasts: 600.0, ..e });
        // (what is on the ground is made in the first pictures)
        if n > 40 {
            ppm *= 0.985;
            let mut now = [0.0; 5];
            for f in live.figures.chunks(FLOATS).filter(|f| f[16] < 0.0) {
                now[f[17] as usize] += 1.0 - f[19];
            }
            if let Some(was) = last {
                for k in 0..5 {
                    all[k] = all[k].max(now[k]);
                    most[k] = most[k].max((now[k] - was[k]).abs());
                }
            }
            last = Some(now);
        }
        if ppm < 0.05 {
            break;
        }
    }
    println!("at most {all:?}, from one picture to the next at most {most:?}");
    assert!(all[1] > 5.0 && all[4] > 5.0, "{all:?}");
    assert!((0..5).all(|k| most[k] <= (0.2 * all[k]).max(2.0)), "{most:?} of {all:?}");
}

/// Whoever of the undead is in a house with somebody it is after goes for them, and not to somebody else or to a door
/// first; and if it has only just come in it is late, and does not get there in one leap.
#[test]
fn the_undead_in_a_house_go_for_whom_they_are_after_and_never_leap() {
    const LASTS: f32 = 25.0;
    let d = Dir::new("fights-pursuit");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 120);
    let (mut extra, mut leaps, mut steps) = (vec![], vec![], 0);
    for w in snaps.windows(2).step_by(4) {
        for c in fights(&w[1]).into_iter().filter(|c| c.b >= 0) {
            let plan = Plan::new(&map, &land, c.b as u32);
            let floor = plan.floor(c.floor);
            let within = |p: P| plan.lot.holds(p.0, p.1, 0.0);
            let way = |a: P, b: P| -> f32 {
                let way = plan.storeys[floor].way(&plan.lot, plan.lot.inward(a.0, a.1), plan.lot.inward(b.0, b.1));
                way.windows(2).map(|w| dist(w[0], w[1])).sum()
            };
            let mut paths: HashMap<Who, Vec<P>> = HashMap::new();
            let mut ends: HashMap<u32, (usize, P)> = HashMap::new();
            let mut s = Seen::new(&map, &land, w, c, LASTS);
            s.frames(ENDS * LASTS - 0.1, &mut |l, _| {
                for (k, id, at) in l.seen().filter(|x| x.0 != Kind::Car && within(x.2)) {
                    paths.entry((k == Kind::Undead, id)).or_default().push(at);
                }
                for (m, _) in l.fights().moments(l.beat(), 1.0 / FPS) {
                    if let (Cue::Blow(Deed::Lunge, _), Some(p)) = (m.cue, l.fights().seen(m.of)) {
                        ends.entry(m.by.1).or_insert((paths.get(&m.by).map_or(0, Vec::len), p));
                    }
                }
            });
            for (z, (n, prey)) in ends {
                let path = &paths.get(&(true, z)).map_or(&[][..], |p| p)[..n];
                let Some(&from) = path.first() else { continue };
                let walked: f32 = path.windows(2).map(|w| dist(w[0], w[1])).sum();
                extra.push((walked - way(from, prey), w[1].tick, z));
                steps += path.len();
                let most = path.windows(2).map(|w| FPS * dist(w[0], w[1])).fold(0.0, f32::max);
                leaps.extend((most > 24.0).then_some((most, w[1].tick, z)));
            }
        }
    }
    extra.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (n, of) = (extra.len(), |k: f32| extra[((extra.len() - 1) as f32 * k) as usize].0);
    println!(
        "{n} of them, {steps} steps: half go {:.1} m farther than they have to, 90% {:.1}, {:?}",
        of(0.5),
        of(0.9),
        extra.last()
    );
    println!("leaps: {leaps:?}");
    assert!(n > 30 && steps > 1000);
    assert!(of(0.5) < 1.0 && of(0.9) < 4.0, "{extra:?}");
    assert!(leaps.is_empty(), "{leaps:?}");
}

/// What is seen after each lunge that came to nothing, and how near to each other the undead in a house are, at ten
/// simulated seconds a second: whoever was kept off reels and comes on again on the side where it was. It does not shoot
/// back, nor to some other side of them.
#[test]
fn after_a_miss_the_undead_neither_spring_back_nor_change_sides() {
    const LASTS: f32 = 30.0;
    let d = Dir::new("fights-recovery");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 40, TICKS + 120);
    // (each miss: the fastest step after it, m/s, how far around them it got, rad, and when that was)
    let mut all: Vec<(f32, f32, i64, u32)> = vec![];
    // (in houses, and in the open)
    let (mut close, mut pairs, mut within) = ([0, 0], [0, 0], 0);
    for w in snaps.windows(2).step_by(8) {
        for c in fights(&w[1]) {
            let lunges = |z: u32| c.blows.iter().filter(move |b| b.by == z && b.deed == Deed::Lunge);
            // (those that go for one person all the time, in vain)
            let same = |z: u32| lunges(z).all(|b| b.came == Came::Nothing && b.at == lunges(z).next().unwrap().at);
            let own: HashSet<u32> =
                c.undead.iter().map(|z| z.id).filter(|z| lunges(*z).next().is_some() && same(*z)).collect();
            if own.is_empty() {
                continue;
            }
            let mut s = Seen::new(&map, &land, w, c, LASTS);
            s.fps = 30.0;
            // (since when, at whom, and what of it has been seen so far)
            let mut after: HashMap<u32, (f32, Who, f32, Option<f32>, f32)> = HashMap::new();
            let mut last: HashMap<Who, P> = HashMap::new();
            s.frames(ENDS * LASTS - 0.1, &mut |l, _| {
                let seen = l.seen().filter(|x| x.0 != Kind::Car);
                let now: HashMap<Who, P> = seen.map(|x| ((x.0 == Kind::Undead, x.1), x.2)).collect();
                let time = l.beat().time;
                after.retain(|z, (at, of, fast, side, swept)| {
                    let me = (true, *z);
                    let (Some(p), Some(was), Some(q)) = (now.get(&me), last.get(&me), now.get(of)) else {
                        return false;
                    };
                    // (nobody can help where the one goes that it is after)
                    if last.get(of).is_none_or(|o| dist(*o, *q) > 0.02) {
                        return false;
                    }
                    *fast = fast.max(30.0 * dist(*p, *was));
                    let to = (p.1 - q.1).atan2(p.0 - q.0);
                    *swept = swept.max(turn(*side.get_or_insert(to), to).abs());
                    let over = time > *at + 0.6;
                    if over {
                        all.push((*fast, *swept, w[1].tick, *z));
                    }
                    !over
                });
                for (m, _) in l.fights().moments(l.beat(), 1.0 / 30.0) {
                    if matches!(m.cue, Cue::Blow(Deed::Lunge, _)) && m.by.0 && own.contains(&m.by.1) {
                        after.insert(m.by.1, (time, m.of, 0.0, None, 0.0));
                    }
                }
                within += usize::from(c.b >= 0);
                let up = c.undead.iter().map(|z| (true, z.id)).filter(|z| !l.fights().down(*z));
                let up: Vec<P> = up.filter_map(|z| now.get(&z).copied()).collect();
                let place = usize::from(c.b < 0);
                for (k, a) in up.iter().enumerate() {
                    pairs[place] += k;
                    close[place] += up[..k].iter().filter(|b| dist(*a, **b) < 0.3).count();
                }
                last = now;
            });
        }
    }
    let of = |around: bool| {
        let mut v: Vec<(f32, i64, u32)> = all.iter().map(|a| (if around { a.1 } else { a.0 }, a.2, a.3)).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        [0.5, 0.95, 1.0].map(|k| v[((v.len() - 1) as f32 * k) as usize])
    };
    let (fast, side) = (of(false), of(true));
    println!("{} misses: fastest step m/s {fast:?}, around them rad {side:?}", all.len());
    println!("{close:?} of {pairs:?} pairs in one another, {within} pictures in houses");
    assert!(all.len() > 100 && pairs[0] > 1000);
    assert!(fast[2].0 < 5.5, "{fast:?}");
    assert!(side[1].0 < 0.6 && side[2].0 < 1.0, "{side:?}");
    assert!((close[0] as f32) < 0.013 * pairs[0] as f32, "{close:?} of {pairs:?}");
}
