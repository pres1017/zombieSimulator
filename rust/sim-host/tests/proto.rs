//! The prototype's town (Phase 3F): the same square of the county is always the same, whoever is
//! drawn can be touched and found again, and none of it makes any difference to the run.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sim_core::history::record::{house, state};
use sim_host::proto::chunk::{make, Grain, Key, WIDTH};
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::proto::mesh::Mesh;
use sim_host::proto::parking::Paving;
use sim_host::snap::DARK;
use sim_host::{Host, Kind, Phase, Setup};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("zsim-proto-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const TICKS: i64 = 160;

fn begin(d: &Dir, name: &str) -> Host {
    begin_in(d, name, "configs/small.yaml")
}

fn begin_in(d: &Dir, name: &str, config: &str) -> Host {
    sim_host::runs::lay_out(&d.0).unwrap();
    let h = Host::start(Setup::New {
        dir: d.0.join(name),
        root: d.0.clone(),
        config: Some(config.into()),
        sets: vec!["run.seed=3".into(), "strain.virulence=1".into()],
    });
    wait(&h, |h| h.status().phase != Phase::Starting);
    h
}

fn wait(h: &Host, what: impl Fn(&Host) -> bool) {
    let t = Instant::now();
    while !what(h) {
        let s = h.status();
        assert!(s.phase != Phase::Failed && t.elapsed() < Duration::from_secs(300), "{s:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn digest(h: &mut Host) -> Value {
    h.until(TICKS);
    wait(h, |h| h.status().tick >= TICKS && h.status().phase == Phase::Paused);
    let n = h.question(json!({"do": "digest"}).to_string());
    loop {
        if let Some(a) = h.answers().into_iter().find(|a| a.0 == n) {
            return serde_json::from_str(&a.1).unwrap();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn eye(x: f32, y: f32, ppm: f32, time: f32) -> Eye {
    let r = 500.0 / ppm;
    Eye { x0: x - r, y0: y - r, x1: x + r, y1: y + r, ppm, yaw: -0.6, time, lasts: 0.2, night: 0.7, hour: 20.0 }
}

/// The last ticks of a run, kept to be shown at different speeds.
fn ticks(h: &mut Host, from: i64, to: i64) -> Vec<Arc<sim_host::Snap>> {
    (from..to)
        .map(|t| {
            h.until(t);
            loop {
                if let Some(s) = h.snap().filter(|s| s.tick == t) {
                    return s;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        })
        .collect()
}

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
    let (land, again) = (Land::new(&map), Land::new(&map));
    assert_eq!(land.cover, again.cover);
    let (mut faces, mut lamps, mut houses) = (0, 0, 0);
    for t in &map.towns {
        for grain in [Grain::Far, Grain::Near] {
            let k = Key { i: (t.x / grain.size()) as i32, j: (t.y / grain.size()) as i32, grain };
            let (a, b) = (make(&map, &land, &map.floors, k), make(&map, &again, &map.floors, k));
            for (m, n) in [(&a.ground, &b.ground), (&a.solid, &b.solid)] {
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
    let d = Dir::new("street");
    let alone = digest(&mut begin(&d, "unseen"));

    let mut h = begin(&d, "seen");
    let map = h.map().unwrap();
    let mut live = Live::new(map.clone(), Arc::new(Land::new(&map)));
    let (mut frame, mut people, mut undead, mut touched) = (0usize, 0, 0, 0);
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
        let p = out.map_or((map.towns[0].x, map.towns[0].y), at);
        live.frame(eye(p.0, p.1, [0.03, 0.3, 4.0, 20.0][frame / 24 % 4], frame as f32 * 0.03));
        assert!(live.figures.iter().chain(&live.lights).all(|v| v.is_finite()));
        (people, undead) = (people + live.shown.people, undead + live.shown.undead);
        if frame / 24 % 4 >= 2 && live.shown.people > 0 {
            // whoever is touched is where they are said to be
            let found = (0..now.people.x.len() as i64)
                .find_map(|id| live.place(Kind::Person, id).filter(|p| p.1 == -1 && live.touch(p.0, 0.5).is_some()));
            if let Some((at, _)) = found {
                let (kind, id) = live.touch(at, 0.5).unwrap();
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
    assert!(people > 0 && undead > 0 && touched > 0, "{people} {undead} {touched}");
    assert_eq!(digest(&mut h), alone);
}

#[test]
fn no_building_stands_in_another_or_in_a_road() {
    let d = Dir::new("lots");
    let map = begin_in(&d, "run", "configs/navarro_east.yaml").map().unwrap();
    let land = Land::new(&map);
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

/// Lots, drives and walks end where the roads begin and lie under no building, and cars stand where
/// places for them are painted, or in a lane, and not in each other.
#[test]
fn what_is_paved_and_parked_keeps_clear_of_roads_walls_and_cars() {
    let d = Dir::new("paved");
    let mut h = begin_in(&d, "run", "configs/navarro_east.yaml");
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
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
    for s in ticks(&mut h, 1, 40) {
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

/// Whoever is in view goes all of their way in sight, at every speed the run may have: through no
/// wall, without a jump, and gone from sight only through a door, into a car or by dying.
#[test]
fn nobody_darts_about_vanishes_or_goes_through_walls() {
    let d = Dir::new("gait");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    let snaps = ticks(&mut h, 100, TICKS);
    let t = &map.towns[0];
    let dt = 1.0 / 30.0;
    for lasts in [75.0, 25.0, 5.0, 1.0, 1.0 / 6.0, 0.03] {
        let mut live = Live::new(map.clone(), land.clone());
        let (mut next, mut shown, mut walked) = (0, 0, 0);
        let mut last: Vec<(Kind, u32, (f32, f32))> = vec![];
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
                // (as far as anyone goes in a tick, in the time that it is shown; when ticks are quicker
                // than anyone can be shown to walk, several at once: 2100 m as the crow flies, more by road)
                let far = if lasts > 0.8 { 1500.0 } else { 3150.0 };
                let most = 12.0 + far / f32::max(lasts, 0.5);
                assert!(v < most, "{kind:?} {id} at {v} m/s, {lasts} s a tick, {was:?} {at:?} {time}");
            }
            // in the open, nobody is gone from one frame to the next while the run has them out there
            for &(kind, id, at) in &last {
                let inner = (at.0 - t.x).abs().max((at.1 - t.y).abs()) < 350.0;
                if !inner || now.iter().any(|n| (n.0, n.1) == (kind, id)) {
                    continue;
                }
                let out = |s: &sim_host::Snap| {
                    let f = if kind == Kind::Person { &s.people } else { &s.undead };
                    f.at.get(id as usize) == Some(&-1) && f.s[id as usize] & (state::DEAD | state::GONE) == 0
                };
                let recent = &snaps[next.saturating_sub(1 + (3.0 / lasts) as usize)..next];
                assert!(!recent.iter().all(|s| out(s)), "{kind:?} {id} vanishes at {at:?}, {lasts} s a tick, {time}");
            }
            last = now;
        }
        assert!(shown > 0 && walked > 0, "{lasts}: {shown} {walked}");
    }
}

/// Nobody in the run knows of the map's edge, but whoever looks does: no highway ends in a field.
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
