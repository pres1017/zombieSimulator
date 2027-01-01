//! The prototype's town (Phase 3F): the same square of the county is always the same, whoever is
//! drawn can be touched and found again, and none of it makes any difference to the run.

use std::sync::Arc;
use std::time::Duration;

use sim_core::history::record::{house, state};
use sim_host::map::Map;
use sim_host::proto::chunk::{make, Grain, Key, WIDTH};
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::proto::mesh::Mesh;
use sim_host::proto::parking::Paving;
use sim_host::snap::DARK;
use sim_host::Kind;

mod common;
use common::{begin, begin_in, begin_with, digest, eye, ticks, Dir, TICKS};

fn whole(m: &Mesh, what: &str) {
    let n = m.pos.len();
    assert!([m.nrm.len(), m.col.len(), m.uv.len(), m.bay.len(), m.what.len()].iter().all(|&l| l == n), "{what}");
    assert!(m.idx.iter().all(|&i| i >= 0 && (i as usize) < n) && m.idx.len().is_multiple_of(3), "{what}");
    assert!(m.pos.iter().flatten().all(|v| v.is_finite() && v.abs() < 2000.0), "{what}");
}

#[test]
fn a_square_is_the_same_whenever_it_is_made() {
    let d = Dir::new("squares");
    let h = begin(&d, "run");
    let map = h.map().unwrap();
    // (as it is, and in the refined look)
    for refined in [false, true] {
        squares(&map, &Land::of(&map, refined), &Land::of(&map, refined));
    }
}

fn squares(map: &Map, land: &Land, again: &Land) {
    assert_eq!(land.cover, again.cover);
    let (mut faces, mut lamps, mut houses) = (0, 0, 0);
    for t in &map.towns {
        for grain in [Grain::Far, Grain::Near] {
            let k = Key { i: (t.x / grain.size()) as i32, j: (t.y / grain.size()) as i32, grain };
            let (a, b) = (make(map, land, &map.floors, k), make(map, again, &map.floors, k));
            for (m, n) in [(&a.ground, &b.ground), (&a.solid, &b.solid), (&a.dark, &b.dark)] {
                whole(m, "a square");
                assert_eq!((&m.pos, &m.col, &m.what, &m.idx), (&n.pos, &n.col, &n.what, &n.idx));
            }
            assert_eq!((&a.plants, &a.wires), (&b.plants, &b.wires));
            faces += a.solid.idx.len();
            lamps += a.lamps.len();
            // every building of the square is in it, by its number: what the shader lights it by
            for (id, h) in map.houses.iter().enumerate() {
                let inside = h.x >= a.x && h.x < a.x + grain.size() && h.y >= a.y && h.y < a.y + grain.size();
                houses += usize::from(inside);
                assert!(!inside || a.solid.what.iter().any(|w| w[2] == id as f32), "building {id} is not drawn");
            }
        }
    }
    assert!(faces > 0 && lamps > 0 && houses > 0);
}

#[test]
fn watching_from_the_street_changes_nothing_and_shows_who_is_there() {
    for refined in [false, true] {
        watched(refined);
    }
}

fn watched(refined: bool) {
    let d = Dir::new(if refined { "street-refined" } else { "street" });
    let alone = digest(&mut begin(&d, "unseen"));

    let mut h = begin(&d, "seen");
    let map = h.map().unwrap();
    let land = Arc::new(Land::of(&map, refined));
    let mut live = Live::new(map.clone(), land.clone());
    let (mut within, mut bodies) = (0, 0);
    // (the look of Phase 5 is made of the refined one: bodies and portraits of its own, which are drawn here too)
    live.era = refined;
    let (mut frame, mut people, mut undead, mut touched, mut heard) = (0usize, 0, 0, 0, 0);
    h.play(60.0);
    while h.status().tick < TICKS - 5 {
        if let Some(s) = h.snap() {
            live.take(s);
        }
        frame += 1;
        let Some(now) = live.now().cloned() else { continue };
        // near whoever is out of doors
        let at = |k: usize| (now.people.x[k], now.people.y[k]);
        let out =
            (0..now.people.x.len()).filter(|&k| now.people.at[k] == -1 && now.people.s[k] == 0).nth(frame / 96 % 7);
        let mut p = out.map_or((map.towns[0].x, map.towns[0].y), at);
        // (and every other time in the building where somebody is)
        let inside = |k: &usize| now.people.at[*k] >= 0 && now.people.s[*k] == 0;
        let open = (0..now.people.x.len())
            .filter(inside)
            .nth(frame / 96 * 37 % 400)
            .map(|k| now.people.at[k] as u32)
            .filter(|_| refined && frame / 96 % 2 == 1);
        if let Some(b) = open {
            p = (map.houses[b as usize].x, map.houses[b as usize].y);
        }
        live.inside.open(&map, &land, open.map(|b| (b, 0)));
        live.frame(eye(p.0, p.1, [0.03, 0.3, 4.0, 20.0][frame / 24 % 4], frame as f32 * 0.03));
        assert!(live.figures.iter().chain(&live.lights).all(|v| v.is_finite()));
        (people, undead) = (people + live.shown.people, undead + live.shown.undead);
        // what is heard there is there, and as near as was asked for
        let sounds = live.heard(p, 90.0);
        for s in sounds.chunks(5) {
            assert!((1.0..=12.0).contains(&s[0]) && (s[1] - p.0).hypot(s[2] - p.1) < 90.0, "{s:?} {p:?}");
            // (and who is heard is who is drawn, where they are drawn, in the street or in the open building)
            if s[0] >= 10.0 {
                let kind = [Kind::Undead, Kind::Person, Kind::Car][s[0] as usize - 10];
                assert!(live.seen().any(|h| h.0 == kind && h.1 == s[4] as u32 && h.2 == (s[1], s[2])), "{s:?}");
            }
        }
        heard += sounds.len();
        within += live.inside.guests.len();
        bodies += live.bodies.iter().map(Vec::len).sum::<usize>();
        live.rain();
        if frame / 24 % 4 >= 2 && live.shown.people > 0 {
            // whoever is touched is where they are said to be
            let found = (0..now.people.x.len() as i64).find_map(|id| {
                live.place(Kind::Person, id).filter(|p| p.1 == -1 && live.touch(p.0, (0.0, 0.0), 0.5).is_some())
            });
            if let Some((at, _)) = found {
                let (kind, id) = live.touch(at, (0.0, 0.0), 0.5).unwrap();
                live.chosen = Some((kind, id));
                let (again, _) = live.place(kind, id).unwrap();
                let far = |p: (f32, f32)| (p.0 - at.0).hypot(p.1 - at.1);
                // (a car stands for who came in it, and they may have walked some way from it)
                let by_car = live.seen().any(|h| h.0 == Kind::Car && far(h.2) <= 2.0);
                assert!(far(again) <= if by_car { 70.0 } else { 0.5 }, "{kind:?} {id} {at:?} {again:?}");
                touched += 1;
            }
        }
        assert_eq!(live.states().len(), map.houses.len() * 4);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(people > 0 && undead > 0 && touched > 0 && heard > 0, "{people} {undead} {touched} {heard}");
    assert!(!refined || within > 0 && bodies > 0, "{within} seen indoors, {bodies} bodies");
    assert_eq!(digest(&mut h), alone);
}

#[test]
fn no_building_stands_in_another_or_in_a_road() {
    let d = Dir::new("lots");
    let map = begin_in(&d, "run", "configs/navarro_east.yaml").map().unwrap();
    // (as it is, and in the refined look)
    for refined in [false, true] {
        let land = Land::of(&map, refined);
        // (docks reach into the lake)
        let stands = |k: usize| map.houses[k].kind != 24;
        for (k, l) in land.lots.iter().enumerate().filter(|(k, _)| stands(*k)) {
            assert!(l.w >= 3.0 && l.d >= 3.0, "building {k} is {} by {} m", l.w, l.d);
            for (j, o) in land.lots.iter().enumerate().skip(k + 1).filter(|(j, _)| stands(*j)) {
                // told by their corners alone: none lies in the other
                let into = |a: &sim_host::proto::land::Lot, b: &sim_host::proto::land::Lot| {
                    a.corners(-0.05).iter().any(|c| b.holds(c.0, c.1, -0.05))
                };
                assert!(!into(l, o) && !into(o, l), "buildings {k} and {j}");
            }
            // (a road's end is round, and a corner may touch that)
            for c in l.corners(0.0) {
                for (r, kind) in map.roads.iter().filter(|r| r.1 < 4) {
                    let (dx, dy) = (r[2] - r[0], r[3] - r[1]);
                    let t = (((c.0 - r[0]) * dx + (c.1 - r[1]) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
                    let far = (r[0] + dx * t - c.0).hypot(r[1] + dy * t - c.1);
                    assert!(
                        far >= WIDTH[usize::from(*kind)] / 2.0 - 0.5,
                        "building {k} reaches {far} m from the middle of a road {r:?} {kind}: {l:?} {:?}",
                        map.houses[k]
                    );
                }
            }
        }
    }
}

/// Lots, drives and walks end where the roads begin and lie under no building, and cars stand where
/// places for them are painted, or in a lane, and not in each other.
#[test]
fn what_is_paved_and_parked_keeps_clear_of_roads_walls_and_cars() {
    let d = Dir::new("paved");
    let mut h = begin_in(&d, "run", "configs/navarro_east.yaml");
    let snaps = ticks(&mut h, 1, 40);
    let map = h.map().unwrap();
    // (as it is, and in the refined look)
    for refined in [false, true] {
        let land = Arc::new(Land::of(&map, refined));
        let into_road = |c: (f32, f32)| {
            let far = |&k: &u32| {
                let (r, kind) = &map.roads[k as usize];
                let (dx, dy) = (r[2] - r[0], r[3] - r[1]);
                let t = (((c.0 - r[0]) * dx + (c.1 - r[1]) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
                WIDTH[usize::from((*kind).min(4))] / 2.0 - (r[0] + dx * t - c.0).hypot(r[1] + dy * t - c.1)
            };
            land.roads_by(c.0, c.1, 14.0).iter().map(far).fold(f32::MIN, f32::max)
        };
        let (mut stalls, mut drives) = (0, 0);
        for k in 0..map.houses.len() as u32 {
            let (g, lot) = (land.grounds(&map, k), land.lots[k as usize]);
            stalls += g.stalls.len();
            drives += usize::from(g.strips.iter().any(|s| s.paving == Paving::Drive));
            for s in &g.strips {
                for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    let end = s.end.0 + (s.end.1 - s.end.0) * t;
                    for v in [0.0, 0.25, 0.5, 0.75, 1.0] {
                        let at = lot.outward((s.x.0 + (s.x.1 - s.x.0) * t, s.y0 + (end - s.y0) * v));
                        // (a drive or a way in ends under the pavement's edge, which lies over it)
                        assert!(into_road(at) < 1.5, "{:?} of {k} {} m into a road", s.paving, into_road(at));
                        let within = land.house_at(at.0, at.1, -0.3).filter(|&j| j != k);
                        assert!(within.is_none(), "{:?} of {k} runs under {within:?}", s.paving);
                    }
                }
            }
            for s in &g.stalls {
                for (u, v) in [(-1.1, -2.8), (1.1, -2.8), (1.1, 2.8), (-1.1, 2.8), (0.0, 0.0)] {
                    let p = (s.at.0 + u, s.at.1 + v);
                    assert!(g.strips.iter().any(|_| g.holds(p, 0.15)), "a place of {k} lies beside the paving");
                    let at = lot.outward(p);
                    assert!(into_road(at) < -0.8 && land.house_at(at.0, at.1, 0.0).is_none(), "a place of {k}");
                }
            }
        }
        assert!(stalls > 1000 && drives > 1000, "{stalls} places, {drives} drives");
        let mut live = Live::new(map.clone(), land.clone());
        for s in snaps.iter().cloned() {
            live.take(s);
        }
        let cars = live.vehicles();
        let (mut close, mut tight) = (0, 0);
        for (k, (a, road)) in cars.iter().enumerate() {
            let hit = cars[k + 1..].iter().any(|(b, _)| sim_host::proto::land::deep(a, b).is_some_and(|d| d.0 > 0.05));
            close += usize::from(hit);
            tight += usize::from(!road && a.corners(-0.1).iter().any(|c| land.house_at(c.0, c.1, 0.0).is_some()));
        }
        println!("{stalls} places, {drives} drives; {} cars, {close} in each other, {tight} in walls", cars.len());
        assert!(close * 200 <= cars.len() && tight == 0, "{close} of {} in each other, {tight} in walls", cars.len());
    }
}

/// Everybody comes to a road: by a drive, a way in, a walk or a lane, which goes through no house and no
/// water; a street that leads nowhere ends in something; and hardly any car stands on the grass.
#[test]
fn every_building_comes_to_a_road() {
    let d = Dir::new("joined");
    let mut h = begin_with(&d, "run", "configs/small.yaml", &["run.seed=3"]);
    let map = h.map().unwrap();
    let snap = ticks(&mut h, 1, 2).pop().unwrap();
    let land = Arc::new(Land::of(&map, true));
    let lanes = &land.lanes;
    let mine: std::collections::HashSet<u32> = lanes.all.iter().map(|l| l.b).collect();
    let (mut all, mut lost) = (0, vec![]);
    for (k, h) in map.houses.iter().enumerate().filter(|(_, h)| !matches!(h.kind, 19 | 22..=24)) {
        all += 1;
        let to_it =
            |s: &sim_host::proto::parking::Strip| matches!(s.paving, Paving::Drive | Paving::Mouth | Paving::Walk);
        if !mine.contains(&(k as u32)) && !land.grounds(&map, k as u32).strips.iter().any(to_it) {
            lost.push((k, h.kind));
        }
    }
    assert!(lost.len() * 50 < all, "{} of {all} without any way: {lost:?}", lost.len());
    let road = |p: (f32, f32)| {
        land.road(&map, p.0, p.1, 40.0)
            .map_or(f32::MAX, |r| r.2 - WIDTH[usize::from(map.roads[r.0 as usize].1.min(4))] / 2.0)
    };
    let (mut through, mut hit) = (0, vec![]);
    for l in &lanes.all {
        let way = lanes.out(l.b, l.pts[0]).expect("a lane leads somewhere");
        let end = *way.last().unwrap();
        assert!(road(end) < 0.5, "the lane of {} ends {} m from a road", l.b, road(end));
        for w in l.pts.windows(2) {
            land.between(w[0], w[1], 0.5, &mut hit);
            through += usize::from(hit.iter().any(|&k| k != l.b));
        }
    }
    assert!(through * 50 < lanes.all.len(), "{through} of {} lanes go through a house", lanes.all.len());
    assert!(!lanes.ends.is_empty() && lanes.ends.keys().all(|e| (e.0 as usize) < map.roads.len()));
    let mut live = Live::new(map.clone(), land.clone());
    live.take(snap.clone());
    let cars = live.vehicles();
    let on_grass = cars.iter().enumerate().filter(|(k, (l, on))| {
        let b = snap.cars.b[*k];
        let at_home = snap.cars.s[*k] == 0 && b >= 0 && !on;
        let g = || land.grounds(&map, b as u32).stall_at(land.lots[b as usize].inward(l.x, l.y), 0.3);
        at_home && !g() && road((l.x, l.y)) > 1.4
    });
    let n = on_grass.count();
    println!(
        "{all} buildings, {} without a way, {} lanes; {n} of {} cars on the grass",
        lost.len(),
        lanes.all.len(),
        cars.len()
    );
    assert!(n * 50 < cars.len(), "{n} of {} cars on the grass", cars.len());
}

/// Whoever is in view goes all of their way in sight, at every speed the run may have: through no
/// wall, without a jump, and gone from sight only through a door, into a car or by dying.
#[test]
fn nobody_darts_about_vanishes_or_goes_through_walls() {
    let d = Dir::new("gait");
    let mut h =
        begin_with(&d, "run", "configs/small.yaml", &["run.seed=3", "strain.virulence=2.5", "infection.first_cases=4"]);
    let map = h.map().unwrap();
    let mut snaps = ticks(&mut h, 100, TICKS + 100);
    // (from when somebody walks through the middle of the town: at the slowest one sees no more than two ticks)
    let t = &map.towns[0];
    let about = |s: &sim_host::Snap| {
        let near = |k: &usize| (s.people.x[*k] - t.x).hypot(s.people.y[*k] - t.y) < 300.0;
        let out = |k: &usize| s.people.at[*k] == -1 && s.people.s[*k] & (state::DEAD | state::GONE) == 0;
        (0..s.people.at.len()).filter(out).filter(near).count()
    };
    let from = snaps.windows(3).position(|w| about(&w[0]) > 0 && about(&w[1]) > 0).expect("nobody goes out");
    snaps.drain(..from);
    snaps.truncate(TICKS as usize);
    // (as it is, and in the refined look)
    for refined in [false, true] {
        let land = Arc::new(Land::of(&map, refined));
        let t = &map.towns[0];
        let dt = 1.0 / 30.0;
        for lasts in [75.0, 25.0, 5.0, 1.0, 1.0 / 6.0, 0.03] {
            let mut live = Live::new(map.clone(), land.clone());
            let (mut next, mut shown, mut walked) = (0, 0, 0);
            let mut last: Vec<(Kind, u32, (f32, f32))> = vec![];
            // (as far as anyone goes in a tick, in the time that it is shown; when ticks are quicker
            // than anyone can be shown to walk, several at once: 2100 m as the crow flies, more by road)
            let far = if lasts > 0.8 { 1500.0 } else { 3150.0 };
            let most = 12.0 + far / f32::max(lasts, 0.5);
            for f in 0..2400 {
                let time = f as f32 * dt;
                while next < snaps.len() && time >= next as f32 * lasts {
                    live.take(snaps[next].clone());
                    next += 1;
                }
                // (all of the town, looked at as from the street)
                let e = Eye {
                    x0: t.x - 400.0,
                    y0: t.y - 400.0,
                    x1: t.x + 400.0,
                    y1: t.y + 400.0,
                    lasts,
                    ..eye(0.0, 0.0, 20.0, time)
                };
                live.frame(e);
                let now: Vec<_> = live.seen().filter(|s| s.0 != Kind::Car).collect();
                for &(kind, id, at) in &now {
                    shown += 1;
                    assert!(
                        land.house_at(at.0, at.1, -0.1).is_none(),
                        "{kind:?} {id} is in a wall at {at:?}, {lasts} s a tick"
                    );
                    let Some(was) = last.iter().find(|l| (l.0, l.1) == (kind, id)) else { continue };
                    let v = (was.2 .0 - at.0).hypot(was.2 .1 - at.1) / dt;
                    walked += usize::from(v > 0.1);
                    assert!(v < most, "{kind:?} {id} at {v} m/s, {lasts} s a tick, {was:?} {at:?} {time}");
                }
                // in the open, nobody is gone from one frame to the next while the run has them out there
                // (unless they are out of view in that time)
                for &(kind, id, at) in &last {
                    let inner = (at.0 - t.x).abs().max((at.1 - t.y).abs()) < 400.0 - f32::max(50.0, most * dt);
                    if !inner || now.iter().any(|n| (n.0, n.1) == (kind, id)) {
                        continue;
                    }
                    let out = |s: &sim_host::Snap| {
                        let f = if kind == Kind::Person { &s.people } else { &s.undead };
                        f.at.get(id as usize) == Some(&-1) && f.s[id as usize] & (state::DEAD | state::GONE) == 0
                    };
                    // (as the run had them in the last three seconds: whoever is still on their way in when
                    // the run has them out again goes in first)
                    let recent = &snaps[(((time - 3.0) / lasts).max(0.0) as usize).min(next - 1)..next];
                    assert!(
                        !recent.iter().all(|s| out(s)),
                        "{kind:?} {id} vanishes at {at:?}, {lasts} s a tick, {time}"
                    );
                }
                last = now;
            }
            assert!(shown > 0 && walked > 0, "{lasts}: {shown} {walked}");
        }
    }
}

/// Nobody in the run knows of the map's edge, but whoever looks does: no highway ends in a field.
#[test]
fn whoever_crosses_a_fence_climbs_over_it() {
    // Astra saw somebody who fled walk through one, and through the next
    let d = Dir::new("proto-fences");
    let h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::of(&map, true));
    let mut live = Live::new(map.clone(), land.clone());
    let size = Grain::Near.size();
    for k in (0..map.houses.len()).step_by(40) {
        let h = &map.houses[k];
        let key = Key { i: (h.x / size) as i32, j: (h.y / size) as i32, grain: Grain::Near };
        live.fences.insert(key, make(&map, &land, &map.floors, key).fences);
    }
    let all: Vec<_> = live.fences.values().flatten().copied().collect();
    assert!(all.len() > 100, "{} lengths of fence", all.len());
    for (p, q, high) in all {
        let (u, v) = (q.0 - p.0, q.1 - p.1);
        let (long, along) = (u.hypot(v), v.atan2(u));
        let by = |off: f32| ((p.0 + q.0) / 2.0 - v / long * off, (p.1 + q.1) / 2.0 + u / long * off);
        let across = along + std::f32::consts::FRAC_PI_2;
        let top = live.over(by(0.0), across);
        assert!(top > 0.7 * high && top < 1.2, "{top} over {high}");
        assert!(live.over(by(0.5), across) < top && live.over(by(-0.5), across) > 0.0);
    }
    // (on open ground nobody leaves it)
    live.fences.clear();
    assert_eq!(live.over((0.0, 0.0), 0.0), 0.0);
}

#[test]
fn highways_go_on_to_the_edge_of_the_map() {
    let d = Dir::new("edge");
    let map = begin_in(&d, "run", "configs/navarro.yaml").map().unwrap();
    let mut ends: std::collections::HashMap<(u32, u32), Vec<u8>> = Default::default();
    for (r, kind) in &map.roads {
        for p in [(r[0], r[1]), (r[2], r[3])] {
            ends.entry((p.0.to_bits(), p.1.to_bits())).or_default().push(*kind);
        }
    }
    let loose =
        ends.iter().filter(|(_, k)| k.len() == 1 && k[0] <= 1).map(|(p, _)| (f32::from_bits(p.0), f32::from_bits(p.1)));
    let mut n = 0;
    for (x, y) in loose {
        n += 1;
        let inside = x.min(y).min(map.width - x).min(map.height - y);
        assert!(inside <= 0.0, "a highway ends at ({x}, {y}), {inside} m from the edge");
    }
    assert!(n >= 8, "{n}");
}

/// No light without power, and none where somebody hides or all are asleep: what is drawn is what
/// the undead can see.
#[test]
fn lights_go_out_with_the_power_and_where_people_hide() {
    let d = Dir::new("lights");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    let snaps = ticks(&mut h, 1, 60);
    let t = &map.towns[0];
    let lamps = |live: &mut Live| {
        for i in -1..=1 {
            for j in -1..=1 {
                let g = Grain::Near.size();
                let k = Key { i: (t.x / g) as i32 + i, j: (t.y / g) as i32 + j, grain: Grain::Near };
                live.lamps.insert(k, make(&map, &land, &map.floors, k).lamps);
            }
        }
    };
    let lit = |s: Arc<sim_host::Snap>| {
        let mut live = Live::new(map.clone(), land.clone());
        lamps(&mut live);
        live.take(s);
        live.frame(eye(t.x, t.y, 4.0, 1.0));
        (live.shown.lights, live.states())
    };
    let mut hid = 0;
    for s in &snaps {
        for (k, &b) in s.people.at.iter().enumerate().filter(|(_, b)| **b >= 0) {
            if s.people.act[k] == 7 && s.people.s[k] & (state::DEAD | state::GONE) == 0 {
                hid += 1;
                assert!(s.houses[b as usize * 4] & DARK != 0, "{k} hides in {b}, tick {}", s.tick);
            }
        }
    }
    let last = snaps.last().unwrap();
    let (n, how) = lit(last.clone());
    assert!(n > 0 && how.as_chunks::<4>().0.iter().any(|h| h[1] > 0));
    for (b, h) in how.as_chunks::<4>().0.iter().enumerate() {
        assert!(last.houses[b * 4] & DARK == 0 || h[1] == 0, "{b} is dark, and lit");
    }
    let mut out = (**last).clone();
    out.houses.as_chunks_mut::<4>().0.iter_mut().for_each(|h| h[0] &= !(house::POWER | house::GENERATOR));
    let (n, how) = lit(Arc::new(out));
    assert_eq!(n, 0, "lights in a power cut");
    assert!(how.as_chunks::<4>().0.iter().all(|h| h[1] == 0));
    assert!(hid > 0, "nobody hid");
}

/// Boards go up as they are nailed on: as much in a tick as those who work at it there get done.
#[test]
fn boards_go_up_no_faster_than_people_work() {
    let d = Dir::new("boards");
    let mut h = begin(&d, "run");
    let snaps = ticks(&mut h, 0, TICKS);
    assert!(snaps[0].boards.iter().all(|&b| b == 0));
    let mut done = 0;
    for w in snaps.windows(2) {
        for (b, (was, is)) in w[0].boards.iter().zip(&w[1].boards).enumerate() {
            if is > was {
                // (also who has just come or gone)
                let at = |s: &sim_host::Snap| s.people.at.iter().filter(|&&at| at == b as i32).count();
                let hands = at(&w[0]) + at(&w[1]);
                // (the handiest get 4.7 of the least that anything is built to done: 27 of 255)
                assert!(hands > 0 && usize::from(is - was) <= 14 * hands + 1, "{b}: {was} to {is} by {hands}");
                done += 1;
            }
        }
    }
    println!("{done} times");
    assert!(done > 0);
}

/// The looks stand on two lands. Whoever switches in the middle of a stride sees everybody as far along
/// as they were, the chosen one still chosen, and the marks of the tick when they would have come.
#[test]
fn another_look_goes_on_in_the_middle_of_a_stride() {
    let d = Dir::new("switch");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let lands = [false, true].map(|refined| Arc::new(Land::of(&map, refined)));
    let new = |refined: usize| Live::new(map.clone(), lands[refined].clone());
    let stand = |l: &Live| l.vehicles().iter().map(|v| (v.0.x, v.0.y, v.0.angle)).collect::<Vec<_>>();
    let lasts = 25.0; // (12 times as fast as life)
    let snaps = ticks(&mut h, 60, TICKS);
    let (mut strides, mut early, mut indoors) = (0, 0, 0);
    for w in snaps.windows(2) {
        let (a, b) = (&w[0].people, &w[1].people);
        // somebody who walks out of doors, seen as they go; and somebody who walks in a building
        let gone = state::DEAD | state::GONE;
        let there = |k: usize| (a.s[k] | b.s[k]) & gone == 0;
        let far = |k: usize| (a.x[k] - b.x[k]).hypot(a.y[k] - b.y[k]);
        let out =
            (0..a.x.len()).find(|&k| there(k) && b.at[k] == -1 && a.at[k] >= -1 && (30.0..250.0).contains(&far(k)));
        let within = (0..a.x.len()).find(|&k| {
            there(k) && a.at[k] >= 0 && a.at[k] == b.at[k] && a.room[k] != b.room[k] && a.floor[k] == b.floor[k]
        });
        for (k, open) in
            out.map(|k| (k, None)).into_iter().chain(within.map(|k| (k, Some((b.at[k] as u32, b.floor[k])))))
        {
            let at = ((a.x[k] + b.x[k]) / 2.0, (a.y[k] + b.y[k]) / 2.0);
            let e = |t: f32| Eye { lasts, ppm: 10.0, ..eye(at.0, at.1, 4.0, t) };
            let mut live = new(0);
            live.chosen = Some((Kind::Person, k as i64));
            live.inside.open(&map, &lands[0], open);
            let mut time = 0.0;
            for s in w {
                live.take(s.clone());
                for _ in 0..if s.tick == w[0].tick { 30 } else { 180 } {
                    time += 1.0 / 30.0;
                    live.frame(e(time));
                }
            }
            let trip = |l: &Live| match open {
                None => l.trip(Kind::Person, k as u32),
                Some(_) => l
                    .inside
                    .guests
                    .iter()
                    .find(|g| g.m.id == k as u32 && g.kind == Kind::Person)?
                    .m
                    .trip
                    .as_ref()
                    .map(|t| (t.t0, t.t1)),
            };
            let (Some(was), marks) = (trip(&live), live.shown_marks()) else { continue };
            if was.0 > time || was.1 < time + 0.5 {
                continue;
            }
            // to the refined look and back, standing still all the while
            let (from, cars) = (live.place(Kind::Person, k as i64), stand(&live));
            let everybody = live.seen_at();
            for refined in [1, 0, 1, 0] {
                let mut other = new(refined);
                other.go_on(live.between());
                other.inside.open(&map, &lands[refined], open);
                other.frame(e(time));
                // whoever is on their way is where they were, and back in the first look all of them are
                let near = |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).hypot(p.1 - q.1);
                let here = other.place(Kind::Person, k as i64).unwrap().0;
                if open.is_none() {
                    let off = near(here, from.unwrap().0);
                    assert!(off < 1e-3, "{k} went {off} m in the other look");
                }
                if refined == 0 {
                    for (who, at) in other.seen_at() {
                        assert!(everybody.get(&who).is_some_and(|q| near(at, *q) < 1e-3), "{who:?} is at {at:?}");
                    }
                    assert_eq!(other.seen_at().len(), everybody.len());
                }
                let now = trip(&other);
                assert!(
                    now.is_some_and(|n| n.0 <= time && n.1 > time),
                    "{k} in {open:?}, at {time}: {was:?}, now {now:?}"
                );
                assert_eq!(other.chosen, live.chosen);
                assert_eq!(other.shown_marks(), marks, "tick {}", w[1].tick);
                live = other;
            }
            assert_eq!(stand(&live), cars, "every car where it stood");
            early += usize::from(marks < w[1].marks.len());
            if open.is_some() {
                indoors += 1;
                continue;
            }
            // and then they go on, in the other look as in this one, as fast as before
            let trip = live.trip(Kind::Person, k as u32).unwrap();
            let mut steps: Vec<f32> = vec![];
            for refined in [0, 1] {
                if refined == 1 {
                    let mut other = new(1);
                    other.go_on(live.between());
                    live = other;
                    live.frame(e(time));
                }
                let mut at = live.place(Kind::Person, k as i64).unwrap().0;
                let mut gone = 0.0;
                for _ in 0..7 {
                    time += 1.0 / 30.0;
                    live.frame(e(time));
                    let now = live.place(Kind::Person, k as i64).unwrap().0;
                    let step = (now.0 - at.0).hypot(now.1 - at.1);
                    steps.push(step);
                    (at, gone) = (now, gone + step);
                }
                assert!(gone > 0.05 || trip.0 > time - 0.3, "{k} stands, {gone} m");
            }
            // (some go a long way round by road: each has their own speed, and no step is a leap)
            let mut order = steps.clone();
            order.sort_by(f32::total_cmp);
            assert!(order[13] < 2.0 * order[7] + 0.3, "{k} leaps: {steps:?}");
            strides += 1;
        }
    }
    assert!(strides > 5 && indoors > 0 && early > 0, "{strides} strides, {indoors} indoors, {early} before the marks");
}

/// Whoever is followed and is in one house before a tick and in another far off after it went there by car: that car
/// is seen on its way, with them, until it stands before the other house.
#[test]
fn whoever_is_followed_on_a_drive_is_seen_in_their_car() {
    let d = Dir::new("drive");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::of(&map, true));
    let near = |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).hypot(p.1 - q.1);
    let lasts = 10.0;
    let (mut drives, mut parted) = (0, 0);
    for w in ticks(&mut h, 60, TICKS).windows(2) {
        let (a, b) = (&w[0].people, &w[1].people);
        let gone = state::DEAD | state::GONE;
        let ends = |k: usize| ((a.x[k], a.y[k]), (b.x[k], b.y[k]));
        let far = |k: &usize| {
            (a.s[*k] | b.s[*k]) & gone == 0 && a.at[*k] >= 0 && b.at[*k] >= 0 && near(ends(*k).0, ends(*k).1) > 400.0
        };
        let Some(k) = (0..a.x.len()).find(far) else { continue };
        let (from, to) = ends(k);
        let mut live = Live::new(map.clone(), land.clone());
        live.chosen = Some((Kind::Person, k as i64));
        let (mut time, mut at, mut seen, mut last, mut bare) = (0.0, from, vec![], None, 0);
        for s in w {
            live.take(s.clone());
            for _ in 0..if s.tick == w[0].tick { 30 } else { 420 } {
                time += 1.0 / 30.0;
                live.frame(Eye { lasts, ppm: 14.0, ..eye(at.0, at.1, 14.0, time) });
                let p = live.place(Kind::Person, k as i64).unwrap();
                at = p.0;
                bare += usize::from(p.1 == -2);
                if p.1 < -2 {
                    let car = i64::from(-2 - p.1);
                    let theirs = live.place(Kind::Car, car).expect("their car is in the picture").0;
                    assert!(near(theirs, at) < 0.1, "{k} is {} m from car {car}", near(theirs, at));
                    seen.push(at);
                    last = Some(car);
                }
            }
        }
        // (somebody may also have been let out by a car that went on to somewhere else)
        let Some(car) = last else {
            parted += 1;
            continue;
        };
        drives += 1;
        println!("{k}, tick {}: {} frames in car {car}, {bare} without", w[1].tick, seen.len());
        assert!(bare < 10, "{k} goes {bare} frames without the car");
        assert!(near(seen[0], from) < 150.0, "{k} is first seen {} m from the house", near(seen[0], from));
        assert!(near(*seen.last().unwrap(), to) < 150.0, "{k} is last seen {} m off", near(*seen.last().unwrap(), to));
        assert!(near(at, to) < 60.0, "{k}, by car {car}, ends {} m from where they are", near(at, to));
        if drives >= 12 {
            break;
        }
    }
    println!("{drives} drives, {parted} without a car");
    assert!(drives >= 5 && parted <= drives, "{drives} drives, {parted} without a car");
}
