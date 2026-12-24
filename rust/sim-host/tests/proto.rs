//! The prototype's town (Phase 3F): the same square of the county is always the same, whoever is
//! drawn can be touched and found again, and none of it makes any difference to the run.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sim_host::proto::chunk::{make, Grain, Key, WIDTH};
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::proto::mesh::Mesh;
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
                assert!((again.0 - at.0).hypot(again.1 - at.1) <= 0.5);
                touched += 1;
            }
        }
        assert_eq!(live.states(20.0).len(), map.houses.len() * 4);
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

/// Whoever is in view walks as legs do, at every speed the run may have, and through no wall.
#[test]
fn nobody_darts_about_or_goes_through_walls() {
    let d = Dir::new("gait");
    let mut h = begin(&d, "run");
    let map = h.map().unwrap();
    let land = Arc::new(Land::new(&map));
    let snaps = ticks(&mut h, 100, TICKS);
    let t = &map.towns[0];
    let dt = 1.0 / 30.0;
    for lasts in [25.0, 5.0, 1.0, 1.0 / 6.0, 0.03] {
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
                // 2.7 m/s, by a fifth more for the quick, and half as much again for those who flee
                assert!(
                    v < if kind == Kind::Undead { 1.9 } else { 5.4 },
                    "{kind:?} {id} at {v} m/s, {lasts} s a tick, {was:?} {at:?} {time}"
                );
            }
            last = now;
        }
        assert!(shown > 0 && walked > 0, "{lasts}: {shown} {walked}");
    }
}
