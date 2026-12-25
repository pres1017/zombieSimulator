//! Buildings with their roofs off (Phase 3F): the rooms are the engine's, everybody in them is in the
//! room the engine has them in and gets there on foot, looking changes nothing, and nothing piles up.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sim_core::history::record::state;
use sim_core::tick::rooms::{self, HUB};
use sim_host::proto::chunk::{Grain, Key};
use sim_host::proto::gait::dist;
use sim_host::proto::indoors::How;
use sim_host::proto::inside::{behind, draw, State};
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::proto::loader::Loader;
use sim_host::proto::plan::{Plan, OUT};
use sim_host::proto::staged;
use sim_host::{Host, Kind, Map, Snap};

mod common;
use common::{begin, digest, eye, ticks, Dir, TICKS};

const DT: f32 = 1.0 / 30.0;

fn county(d: &Dir, name: &str) -> (Host, Arc<Map>, Arc<Land>) {
    let h = begin(d, name);
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    (h, map, land)
}

/// Who is on a floor of a building, as the engine has it: number, room.
fn there(s: &Snap, plan: &Plan, floor: usize, kind: Kind) -> Vec<(u32, usize)> {
    let f = if kind == Kind::Undead { &s.undead } else { &s.people };
    let gone = state::DEAD | if kind == Kind::Undead { 0 } else { state::GONE };
    let hub = plan.storeys[floor].rooms.iter().position(|r| r.is(HUB)).unwrap_or(0);
    (0..f.at.len())
        .filter(|&k| f.at[k] == plan.b as i32 && f.s[k] & gone == 0 && plan.floor(f.floor[k]) == floor)
        .map(|k| (k as u32, usize::try_from(f.room[k]).unwrap_or(hub)))
        .collect()
}

#[test]
fn a_building_has_the_engines_rooms_and_one_gets_into_all_of_them() {
    let d = Dir::new("plans");
    let (_h, map, land) = county(&d, "run");
    let mut kinds: HashMap<i8, usize> = HashMap::new();
    for b in 0..map.houses.len() as u32 {
        let k = b as usize;
        let seen = kinds.entry(map.houses[k].kind).or_default();
        *seen += 1;
        if *seen > 25 {
            continue;
        }
        let (p, again) = (Plan::new(&map, &land, b), Plan::new(&map, &land, b));
        assert_eq!(format!("{p:?}"), format!("{again:?}"), "building {b}");
        let (cap, lived) = map.fits[k];
        let l = rooms::layout(map.houses[k].kind.into(), map.floors[k].into(), cap.into(), lived.into());
        assert_eq!(l.len(), p.storeys.len());
        for (f, (s, rooms)) in p.storeys.iter().zip(&l).enumerate() {
            let what = format!("building {b} of kind {}, floor {f}", map.houses[k].kind);
            let same = s.rooms.iter().zip(rooms).all(|(a, b)| a.name == b.name && a.flags == b.flags);
            assert!(same && s.rooms.len() == rooms.len(), "{what}");
            // from the way in (or the stairs) to where anybody may stand
            let from = if f == 0 {
                p.entry()
            } else {
                s.stairs.unwrap_or_else(|| {
                    panic!("{what}: no stairs, hub {:?}", s.rooms.iter().find(|r| r.is(HUB)).map(|r| r.r))
                })
            };
            assert_eq!(f == 0, s.doors.iter().any(|d| d.to == OUT), "{what}: a way out");
            for r in &s.rooms {
                let at = r.spots[0];
                assert!(r.r.holds(at) && s.walkable(&p.lot, at), "{what}: {}", r.name);
                let way = s.way(&p.lot, from, at);
                assert!(dist(*way.last().unwrap(), at) < 0.01);
                let steps = way.windows(2).skip(1);
                assert!(
                    steps.clone().all(|w| s.clear(&p.lot, w[0], w[1])),
                    "{what}: the way to the {} {way:?}",
                    r.name
                );
                assert!(r.beds.iter().chain(&r.seats).all(|x| r.r.grown(0.3).holds(x.0)), "{what}: {}", r.name);
            }
            for refined in [false, true] {
                let m = draw(&p, f, &State::default(), behind(&p, 0.4), refined);
                assert!(!m.idx.is_empty() && m.pos.iter().flatten().all(|v| v.is_finite()), "{what}");
            }
        }
    }
    assert!(kinds.len() > 8, "{kinds:?}");
}

/// The building with the most coming and going in these ticks.
fn busiest(snaps: &[Arc<Snap>], houses: usize) -> u32 {
    let mut n = vec![0usize; houses];
    for w in snaps.windows(2) {
        for (a, b) in [(&w[0].people, &w[1].people), (&w[0].undead, &w[1].undead)] {
            for (x, y) in a.at.iter().zip(&b.at).filter(|(x, y)| x != y) {
                [*x, *y].into_iter().filter(|b| *b >= 0).for_each(|b| n[b as usize] += 1);
            }
        }
    }
    (0..houses).max_by_key(|&k| n[k]).unwrap() as u32
}

#[test]
fn everybody_is_in_the_room_the_engine_has_them_in_and_goes_there_on_foot() {
    let d = Dir::new("indoors");
    let (mut h, map, land) = county(&d, "run");
    let snaps = ticks(&mut h, 100, TICKS);
    let b = busiest(&snaps, map.houses.len());
    let at = (map.houses[b as usize].x, map.houses[b as usize].y);
    let mut live = Live::new(map.clone(), land.clone());
    let (lasts, frames) = (5.0, 150);
    let (mut sat, mut crossed, mut in_all, mut outdoors) = (0, 0, 0, 0);
    let mut last: Vec<(Kind, u32, (f32, f32))> = vec![];
    for f in 0..snaps.len() * frames {
        if f % frames == 0 {
            live.take(snaps[f / frames].clone());
        }
        live.inside.open(&map, &land, Some((b, 0)));
        // (from close by, but over all of the way in)
        live.frame(Eye { lasts, ppm: 14.0, ..eye(at.0, at.1, 2.0, f as f32 * DT) });
        let plan = live.inside.plan.clone().unwrap();
        let now: Vec<_> = live.indoors().iter().filter(|s| !s.dead).map(|s| (s.kind, s.id, s.at)).collect();
        let drawn: HashSet<_> = live.seen().filter(|s| s.0 != Kind::Car).map(|s| (s.0 as u8, s.1)).collect();
        let mut once = HashSet::new();
        for (kind, id, p) in live.seen().filter(|s| s.0 != Kind::Car) {
            let g = live
                .inside
                .guests
                .iter()
                .find(|g| (g.kind, g.m.id) == (kind, id))
                .map(|g| (g.room, g.how, g.m.trip.is_some()));
            assert!(
                once.insert((kind as u8, id)),
                "{kind:?} {id} is in two places, {p:?} the second, {g:?}, frame {f}"
            );
        }
        // (whoever is seen outside has not come in yet, whatever the tick says: the card waits for it)
        for &(kind, id) in live.seen().map(|s| (s.0, s.1)).collect::<HashSet<_>>().iter() {
            let of = |s: &Snap| if kind == Kind::Undead { s.undead.at[id as usize] } else { s.people.at[id as usize] };
            let outside = kind != Kind::Car && !now.iter().any(|n| (n.0, n.1) == (kind, id));
            if outside && f >= frames && of(&snaps[f / frames]) == b as i32 {
                let far = live.going(kind, id.into());
                assert!(far < 2, "{kind:?} {id} has come in and is seen outside, frame {f}");
                outdoors += usize::from(far == 1);
            }
        }
        for &(kind, id, p) in &now {
            let Some(was) = last.iter().find(|l| (l.0, l.1) == (kind, id)) else { continue };
            let v = dist(was.2, p) / DT;
            assert!(v < 40.0, "{kind:?} {id} at {v} m/s from {:?} to {p:?}", was.2);
            crossed += usize::from(v > 0.1);
        }
        last = now;
        if f % frames < frames - 1 {
            continue;
        }
        // a tick is over: they are where it has them
        let s = &snaps[f / frames];
        for kind in [Kind::Person, Kind::Undead] {
            for (id, room) in there(s, &plan, 0, kind) {
                in_all += 1;
                let Some(g) = live.inside.guests.iter().find(|g| g.kind == kind && g.m.id == id) else {
                    // (still outside, on the way in)
                    assert!(
                        drawn.contains(&(kind as u8, id)),
                        "{kind:?} {id} is not to be seen, tick {}, before in {:?}",
                        s.tick,
                        snaps.get((f / frames).wrapping_sub(1)).map(|s| (
                            s.people.at.get(id as usize),
                            s.people.floor.get(id as usize),
                            s.people.act[id as usize]
                        ))
                    );
                    continue;
                };
                sat += usize::from(matches!(g.how, How::Sits | How::InBed));
                assert_eq!(g.room, room);
                let p = plan.lot.inward(g.m.at.0, g.m.at.1);
                let before_a_door = g.how == How::At && live.inside.state.shut[room];
                if g.m.trip.is_none() && !before_a_door {
                    assert!(
                        plan.storeys[0].rooms[room].r.grown(0.3).holds(p),
                        "{kind:?} {id} is not in room {room}: {p:?}"
                    );
                }
            }
        }
        let here: HashSet<_> = [Kind::Person, Kind::Undead]
            .into_iter()
            .flat_map(|k| there(s, &plan, 0, k).into_iter().map(move |x| (k as u8, x.0)))
            .collect();
        assert!(live.inside.guests.iter().all(|g| here.contains(&(g.kind as u8, g.m.id)) || g.m.trip.is_some()));
    }
    println!("building {b}: {in_all} stays, {sat} sitting or lying, {crossed} steps");
    assert!(in_all > 40 && crossed > 0 && outdoors > 0);
}

#[test]
fn opening_buildings_changes_nothing_and_keeps_nothing() {
    let d = Dir::new("opened");
    let alone = digest(&mut begin(&d, "unseen"));
    let (mut h, map, land) = county(&d, "seen");
    let mut live = Live::new(map.clone(), land.clone());
    let mut most = (0, 0);
    let (mut frame, mut shown) = (0usize, 0);
    h.play(60.0);
    while h.status().tick < TICKS - 5 {
        if let Some(s) = h.snap() {
            live.take(s);
        }
        frame += 1;
        if live.now().is_none() {
            continue;
        }
        let b = (frame / 7 * 131 % map.houses.len()) as u32;
        let to = (frame % 41 > 5).then_some((b, (frame % 3) as i8));
        live.inside.open(&map, &land, to);
        let p = &map.houses[b as usize];
        live.frame(eye(p.x, p.y, 14.0, frame as f32 * 0.03));
        shown += live.indoors().len();
        most = (most.0.max(live.inside.bytes()), most.1.max(live.inside.guests.len()));
        if to.is_none() {
            assert!(live.inside.guests.is_empty() && live.indoors().is_empty() && live.inside.plan.is_none());
        }
        // a staged scene now and then: the run goes on underneath, and is there again after it
        if frame.is_multiple_of(400) {
            let real = live.now().cloned().unwrap();
            if let Some(s) = staged::scene(&map, &land, &real, frame / 400 % 7) {
                let mut play = staged::Play::begin(s, &mut live);
                while play.next(&mut live) {
                    live.frame(eye(p.x, p.y, 14.0, frame as f32 * 0.03));
                }
                play.end(&mut live, Some(real.clone()));
                assert!(Arc::ptr_eq(live.now().unwrap(), &real));
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("at most {} KB of plans, {} people in one; {frame} frames", most.0 / 1024, most.1);
    assert!(most.0 < 4 << 20 && shown > 0, "{most:?}");
    assert_eq!(digest(&mut h), alone);
}

#[test]
fn staged_scenes_show_their_cast_and_nobody_else() {
    let d = Dir::new("staged");
    let (mut h, map, land) = county(&d, "run");
    let real = ticks(&mut h, 3, 4).pop().unwrap();
    let mut played = 0;
    for which in 0..staged::SCENES.len() {
        let Some(scene) = staged::scene(&map, &land, &real, which) else { continue };
        played += 1;
        let b = scene.b;
        let mut live = Live::new(map.clone(), land.clone());
        live.take(real.clone());
        let mut play = staged::Play::begin(scene, &mut live);
        let mut time = 0.0;
        loop {
            let step = play.step();
            let (s, at) = (step.snap.clone(), step.at);
            for _ in 0..(step.holds / DT) as usize {
                time += DT;
                live.inside.open(&map, &land, Some((b, 0)));
                live.frame(Eye { lasts: staged::PACE, ..eye(at.0, at.1, 10.0, time) });
            }
            let cast = |f: &sim_host::snap::Figures| f.x.iter().filter(|x| **x != 0.0).count();
            let all = live.seen().filter(|s| s.0 != Kind::Car).count();
            let whole = cast(&s.people) + cast(&s.undead);
            // (who died and got up is one)
            let risen = s.was.iter().filter(|w| **w >= 0).count();
            assert!(
                all > 0 && all <= whole - risen,
                "{}: {all} of {whole}: {:?}",
                staged::SCENES[which],
                live.seen().filter(|s| s.0 != Kind::Car).collect::<Vec<_>>()
            );
            if !play.next(&mut live) {
                break;
            }
        }
    }
    assert!(played >= 5, "{played}");
}

#[test]
fn the_newest_wish_is_the_only_one() {
    let d = Dir::new("wishes");
    let (_h, map, land) = county(&d, "run");
    let mut l = Loader::new(map.clone(), land);
    let at = |x: f32, y: f32| Key {
        i: (x / Grain::Near.size()) as i32,
        j: (y / Grain::Near.size()) as i32,
        grain: Grain::Near,
    };
    let far: Vec<Key> = (0..40).map(|k| at(map.width * k as f32 / 40.0, map.height / 2.0)).collect();
    let near = vec![at(map.towns[0].x, map.towns[0].y), at(map.towns[0].x + 200.0, map.towns[0].y)];
    l.want(&far);
    std::thread::sleep(Duration::from_millis(30));
    l.want(&near);
    let (t, mut got) = (Instant::now(), vec![]);
    while got.len() < near.len() {
        assert!(t.elapsed() < Duration::from_secs(20));
        got.extend(l.take().map(|x| x.0));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(got.iter().collect::<HashSet<_>>(), near.iter().collect());
    assert_eq!(l.waiting(), 0);
    // (what was begun before the wish changed, and no more)
    assert!(l.in_vain <= 5, "{} made for nobody", l.in_vain);
}
