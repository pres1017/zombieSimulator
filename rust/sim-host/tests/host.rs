//! What an app relies on: a run is the same however it is watched, played, asked about, stopped
//! and carried on, and nothing is left behind.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sim_core::history::record::state;
use sim_core::save::{Policy, Store};
use sim_host::scene::{Level, Window, FLOATS};
use sim_host::{Host, Kind, Phase, Scene, Setup};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("zsim-host-{name}-{}", std::process::id()));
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

/// The small county, a bad strain, an outbreak from the first evening.
fn new_run(d: &Dir, name: &str) -> Setup {
    sim_host::runs::lay_out(&d.0).unwrap();
    Setup::New {
        dir: d.0.join(name),
        root: d.0.clone(),
        config: Some("configs/small.yaml".into()),
        sets: vec!["run.seed=5".into(), "strain.virulence=1".into()],
    }
}

fn wait(h: &Host, what: impl Fn(&Host) -> bool) {
    let t = Instant::now();
    while !what(h) {
        let s = h.status();
        assert!(s.phase != Phase::Failed, "failed: {:?}", s.error);
        assert!(t.elapsed() < Duration::from_secs(300), "nothing came of it: {s:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn started(h: &Host) {
    wait(h, |h| h.status().phase != Phase::Starting);
}

fn ask(h: &mut Host, q: Value) -> Value {
    let n = h.question(q.to_string());
    let t = Instant::now();
    loop {
        if let Some(a) = h.answers().into_iter().find(|a| a.0 == n) {
            return serde_json::from_str(&a.1).unwrap();
        }
        assert!(t.elapsed() < Duration::from_secs(60), "no answer to {q}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn until(h: &Host, tick: i64) {
    h.until(tick);
    wait(h, |h| h.status().tick >= tick && h.status().phase == Phase::Paused);
}

fn digest(h: &mut Host) -> Value {
    ask(h, json!({"do": "digest"}))
}

/// The run without any of this: the engine alone.
fn alone(d: &Dir) -> Value {
    let Setup::New { root, config, sets, .. } = new_run(d, "alone") else { unreachable!() };
    let (snap, native) = sim_core::start::from_config(&root, config.as_deref(), &sets).unwrap();
    let (_store, mut run) = Store::create(&d.0.join("alone"), snap, native).unwrap();
    run.run_ticks(TICKS, "day").unwrap();
    json!({"tick": TICKS, "digest": sim_core::save::digest(run.snapshot()).unwrap(), "log": run.sim().log.n})
}

#[test]
fn a_run_is_the_same_however_it_is_watched() {
    let d = Dir::new("same");
    let alone = alone(&d);

    // nobody looks
    let mut h = Host::start(new_run(&d, "unseen"));
    started(&h);
    until(&h, TICKS);
    assert_eq!(digest(&mut h), alone, "unseen");
    let s = h.status();
    assert!(s.snaps - s.unseen <= 1, "only the newest is kept: {s:?}");
    drop(h);

    // watched each tick from everywhere, asked about, at changing speeds, paused, saved
    let mut h =
        Host::start_with(new_run(&d, "seen"), Policy { every: 30, ..Policy::default() }, Duration::from_millis(200));
    started(&h);
    let map = h.map().unwrap();
    let mut scene = Scene::new(map.clone());
    let (mut buf, mut frame, mut seen) = (vec![], 0usize, 0);
    h.play(200.0);
    while h.status().tick < TICKS - 5 {
        if let Some(s) = h.snap() {
            seen += 1;
            if let Some(old) = scene.take(s) {
                h.done_with(old);
            }
        }
        frame += 1;
        let town = &map.towns[frame % map.towns.len()];
        let ppm = [0.02, 0.1, 0.8, 4.0][frame % 4];
        let r = 400.0 / ppm;
        let w = Window { x0: town.x - r, y0: town.y - r, x1: town.x + r, y1: town.y + r, ppm };
        let drawn = scene.frame(w, (frame % 7) as f32 / 6.0, &mut buf);
        assert_eq!(buf.len(), drawn.total() * FLOATS);
        assert!(buf.iter().all(|x| x.is_finite()));
        match frame % 50 {
            10 => h.play([60.0, 0.0, 500.0][frame / 50 % 3]),
            20 => h.pause(),
            21 => h.play(150.0),
            30 => {
                h.dev(frame % 100 > 50);
                h.question(json!({"do": "person", "id": frame % 1000}).to_string());
            }
            40 => {
                h.save(None);
            }
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(1));
        assert!(h.status().phase != Phase::Failed, "{:?}", h.status().error);
    }
    assert!(seen > 20, "it was watched: {seen}");
    h.pause();
    wait(&h, |h| h.status().phase == Phase::Paused);
    if h.status().tick <= TICKS {
        until(&h, TICKS);
        assert_eq!(digest(&mut h), alone, "watched");
    } else {
        panic!("it ran past the tick to compare at: {}", h.status().tick);
    }
}

#[test]
fn a_run_stopped_and_opened_again_goes_on_as_if_it_had_not_been() {
    let d = Dir::new("again");
    let alone = alone(&d);
    let mut h = Host::start(new_run(&d, "r"));
    started(&h);
    let dir = d.0.join("r");
    let threads = || std::fs::read_dir("/proc/self/task").map_or(0, |d| d.count());
    let before = threads();
    for t in [1, 40, 41, 97, 130] {
        until(&h, t);
        // the app goes out of sight: all is on the disk when `rest` says so
        assert!(h.rest(Duration::from_secs(30)));
        assert_eq!(h.status().phase, Phase::Paused);
        let on_disk = Store::open_read_only(&dir).unwrap().list().unwrap();
        assert_eq!(on_disk.iter().filter_map(|c| c.1.as_ref().ok()).map(|c| c.tick).max(), Some(t));
        h.stop(true);
        wait(&h, Host::ended);
        assert_eq!(h.status().phase, Phase::Stopped);
        drop(h);
        h = Host::start(Setup::Open { dir: dir.clone(), save: None });
        started(&h);
        assert_eq!(h.status().tick, t);
    }
    until(&h, TICKS);
    assert_eq!(digest(&mut h), alone);
    // (other tests come and go beside this one: no more than a few)
    assert!(threads() <= before + 4, "threads left behind: {before} then {}", threads());
    // what happened before the stops is still told (a card has room for the latest, and the hospital sees a lot)
    let c = ask(&mut h, json!({"do": "building", "id": 9}));
    let told = c["events"].as_array().unwrap();
    assert!(told.iter().any(|e| e["tick"].as_i64().unwrap() < 97 && !e["text"].as_str().unwrap().is_empty()));
}

/// An older save is opened and not played on from: measuring, and opening the run anew, are of that moment and
/// not of the newest save (issue 52).
#[test]
fn an_older_save_that_was_opened_is_what_the_run_stands_on() {
    let d = Dir::new("older");
    let mut h = Host::start(new_run(&d, "r"));
    started(&h);
    let dir = d.0.join("r");
    let mut saves = vec![];
    for t in [30, 90] {
        until(&h, t);
        assert!(h.rest(Duration::from_secs(30)));
        saves.push((h.status().save.unwrap(), t, digest(&mut h)));
    }
    let [(a, at, was), (b, ..)] = &saves[..] else { unreachable!() };
    assert_ne!(a, b);
    let open = |save| {
        let h = Host::start(Setup::Open { dir: dir.clone(), save });
        started(&h);
        h
    };
    let close = |h: Host| {
        h.stop(true);
        wait(&h, Host::ended);
    };
    close(h);
    let mut h = open(Some(*a));
    assert_eq!((h.status().save, h.status().tick), (Some(*a), *at));
    // measured: played on, and nothing of it kept
    let n = h.trial();
    wait(&h, |h| h.saves().iter().any(|s| s.0 == n && s.1.is_ok()));
    until(&h, 50);
    let stands = h.status().save;
    close(h);
    h = open(stands);
    assert_eq!((h.status().tick, digest(&mut h)), (*at, was.clone()));
    // looking at it cost nothing of what came after
    close(h);
    let h = open(None);
    assert_eq!((h.status().save, h.status().tick), (Some(*b), 90));
}

#[test]
fn what_cannot_be_opened_says_why_and_a_damaged_save_is_passed_over() {
    let d = Dir::new("bad");
    let h = Host::start(Setup::Open { dir: d.0.join("nothing"), save: None });
    let t = Instant::now();
    while h.status().phase == Phase::Starting && t.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(h.status().phase, Phase::Failed);
    assert!(h.status().error.is_some_and(|e| !e.is_empty()));
    drop(h);

    let h = Host::start(new_run(&d, "r"));
    started(&h);
    for t in [5, 10] {
        until(&h, t);
        assert!(h.rest(Duration::from_secs(30)));
    }
    drop(h);
    let dir = d.0.join("r");
    let newest = std::fs::read_dir(dir.join("ck")).unwrap().map(|f| f.unwrap().path()).max().unwrap();
    let bytes = std::fs::read(&newest).unwrap();
    std::fs::write(&newest, &bytes[..bytes.len() / 2]).unwrap();
    let h = Host::start(Setup::Open { dir, save: None });
    started(&h);
    assert_eq!(h.status().tick, 5);
    assert_eq!(h.status().notices.len(), 1, "{:?}", h.status().notices);
    drop(h);
}

#[test]
fn a_bite_shows_only_once_they_know_of_it() {
    let d = Dir::new("hidden");
    // (by a rule that a scratch can carry it: of a bite everybody knows)
    let mut new = new_run(&d, "r");
    if let Setup::New { sets, .. } = &mut new {
        sets.extend(["infection.scratch_carries=1".into(), "encounter.bite_share=0.2".into()]);
    }
    let mut h = Host::start(new);
    started(&h);
    let map = h.map().unwrap();
    let (mut hidden, mut open) = (0, 0);
    for t in (20..=TICKS).step_by(20) {
        until(&h, t);
        let s = h.snap().unwrap();
        let of = |bit: u8, not: u8| -> Vec<usize> {
            let ok = |&p: &usize| s.people.s[p] & bit == bit && s.people.s[p] & (not | state::DEAD | state::GONE) == 0;
            (0..s.people.x.len()).filter(ok).collect()
        };
        for p in of(state::INFECTED, state::KNOWS_BITTEN).into_iter().take(5) {
            hidden += 1;
            assert_eq!(sim_host::snap::shown(s.people.s[p], false) & state::INFECTED, 0);
            h.dev(false);
            let c = ask(&mut h, json!({"do": "person", "id": p}));
            assert_eq!(c["lines"][0][1], "Alive", "{c}");
            assert!(c.get("raw").is_none());
            h.dev(true);
            let c = ask(&mut h, json!({"do": "person", "id": p}));
            assert!(c["lines"][0][1].as_str().unwrap().contains("does not know"), "{c}");
        }
        for p in of(state::INFECTED | state::KNOWS_BITTEN, 0).into_iter().take(5) {
            open += 1;
            h.dev(false);
            let c = ask(&mut h, json!({"do": "person", "id": p}));
            let said = c["lines"][0][1].as_str().unwrap();
            assert!(said.contains("bitten, and knows") || said.contains("scratched, and knows"), "{said}");
        }
    }
    assert!(open > 0 && hidden > 0, "nothing was tested: {open} know, {hidden} do not");
    drop(map);
}

#[test]
fn people_can_be_found_touched_and_followed() {
    let d = Dir::new("touch");
    let mut h = Host::start(new_run(&d, "r"));
    started(&h);
    until(&h, 60);
    let map = h.map().unwrap();
    let mut scene = Scene::new(map.clone());
    scene.take(h.snap().unwrap());
    until(&h, 61);
    scene.take(h.snap().unwrap());
    let s = scene.now().unwrap().clone();
    let out = |p: &usize| s.people.at[*p] == -1 && s.people.s[*p] & (state::DEAD | state::GONE) == 0;
    let p = (0..s.people.x.len()).find(out).expect("someone is outdoors");
    let (x, y) = scene.place_of(Kind::Person, p as i64, 1.0).unwrap();
    let w = Window { x0: x - 50.0, y0: y - 50.0, x1: x + 50.0, y1: y + 50.0, ppm: 8.0 };
    let mut buf = vec![];
    let drawn = scene.frame(w, 1.0, &mut buf);
    assert_eq!(drawn.level, Level::Street);
    assert!(drawn.people >= 1);
    let (kind, id) = scene.at(x, y, 0.5).unwrap();
    assert_eq!(kind, Kind::Person);
    let (x2, y2) = scene.place_of(kind, id, 1.0).unwrap();
    assert!((x - x2).hypot(y - y2) <= 0.5);
    // a building by its middle, and what it is
    let b = map.houses.iter().position(|h| h.kind == 10).unwrap();
    let k = &map.houses[b];
    assert_eq!(map.house_at(k.x, k.y, 0.0), Some(b as u32));
    let c = ask(&mut h, json!({"do": "building", "id": b}));
    assert!(c["title"].as_str().unwrap().len() > 3);
    // by name, and the family with them
    let c = ask(&mut h, json!({"do": "suggest"}));
    let one = &c[0];
    assert!(one["family"].as_array().unwrap().len() >= 4);
    let all = ask(&mut h, json!({"do": "find", "name": one["name"]}));
    assert!(all.as_array().unwrap().iter().any(|p| p["id"] == one["id"]));
    let card = ask(&mut h, json!({"do": "person", "id": one["id"]}));
    assert!(card["people"].as_array().unwrap().len() >= 3, "{card}");
    let c = ask(&mut h, json!({"do": "town", "id": 0}));
    assert!(c["lines"].as_array().unwrap().len() > 5);
    assert!(ask(&mut h, json!({"do": "person", "id": 1_000_000}))["error"].is_string());
    assert!(ask(&mut h, json!({"do": "nonsense"}))["error"].is_string());
}

/// Every sentence said over two days of a bad outbreak names people and places, not numbers.
#[test]
fn news_reads_as_sentences() {
    let d = Dir::new("news");
    let h = Host::start(new_run(&d, "r"));
    started(&h);
    let mut all = vec![];
    for t in (10..=TICKS * 2).step_by(10) {
        until(&h, t);
        all.extend(h.news());
    }
    if std::env::var_os("SHOW").is_some() {
        all.iter().for_each(|n| println!("{} {}", n.tick, n.text));
    }
    assert!(all.len() > 200, "{}", all.len());
    for n in &all {
        assert!(n.text.ends_with('.'), "{}", n.text);
        assert!(!n.text.contains(['{', '[', '_', '"']) && !n.text.contains("  "), "{}", n.text);
        assert!(!n.text.contains("nobody noted") && !n.text.contains("minutes"), "{}", n.text);
        assert!(n.text.chars().next().is_some_and(|c| !c.is_lowercase()), "{}", n.text);
    }
}
