//! Phase 3 D3: watching a run changes nothing in it; what is played back is what was to be seen
//! live; and a moment is the same however one came to it.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use common::start_as;
use serde_json::{json, Value};
use sim_core::history::record::{state, CELL_M};
use sim_core::history::{History, What};
use sim_core::observe::play::{population, Find};
use sim_core::observe::{weight, Area, Census, Figure, Lens, Observer, Player, Scope, Session, Update, Weight};
use sim_core::save::{digest, Policy, Store};
use sim_core::state::Snapshot;
use sim_core::tick::Run;

const TICKS: i64 = 420;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("zsim-observe-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The small county on a bad night: sixty of the dead already in its streets.
fn county() -> (Snapshot, Vec<u8>) {
    static C: OnceLock<(Snapshot, Vec<u8>)> = OnceLock::new();
    C.get_or_init(|| {
        let (mut snap, native) = start_as(&[]);
        let h = &snap.sim.H;
        let doors: Vec<_> = (0..60).map(|k| k * 157).map(|p| (h.x.data[p] + 25.0, h.y.data[p] + 25.0)).collect();
        doors.iter().for_each(|&(x, y)| {
            common::spawn(&mut snap, x, y);
        });
        (snap, native)
    })
    .clone()
}

/// What someone who draws the world has, kept up from one update to the next.
#[derive(Debug, Clone, Default, PartialEq)]
struct Drawn {
    tick: i64,
    census: Census,
    people: BTreeMap<i32, Figure>,
    undead: BTreeMap<i32, Figure>,
    houses: BTreeMap<i32, (u8, i32, i32)>,
}

impl Drawn {
    fn take(&mut self, u: &Update) {
        assert!(!u.blank);
        if u.whole {
            *self = Drawn::default();
        }
        (self.tick, self.census) = (u.tick, u.census);
        for p in &u.people_left {
            assert!(self.people.remove(p).is_some(), "{p} left without having been there");
        }
        for z in &u.undead_left {
            assert!(self.undead.remove(z).is_some(), "undead {z} left without having been there");
        }
        for b in &u.houses_left {
            assert!(self.houses.remove(b).is_some(), "building {b} left without having been there");
        }
        self.people.extend(u.people.iter().map(|f| (f.who, *f)));
        self.undead.extend(u.undead.iter().map(|f| (f.who, *f)));
        self.houses.extend(u.houses.iter().map(|h| (h.b, (h.s, h.living, h.undead))));
    }
}

/// As the past would have it: to the square, and without what it does not note.
fn as_noted(d: &Drawn) -> Drawn {
    let square = |v: f32, side: f64| ((f64::from(v) / side).floor() * side + side / 2.0) as f32;
    let one = |f: &Figure, side: f64, places: bool| {
        let (x, y) = if f.at >= 0 && places { (0.0, 0.0) } else { (square(f.x, side), square(f.y, side)) };
        let s = f.s & !(state::ROUND | if places { 0 } else { sim_core::observe::CRAWLS });
        Figure {
            x: if f.at >= 0 { 0.0 } else { x },
            y: if f.at >= 0 { 0.0 } else { y },
            s,
            act: -1,
            floor: -1,
            room: -1,
            ..*f
        }
    };
    let mut d = d.clone();
    d.people.values_mut().for_each(|f| *f = one(f, CELL_M, true));
    d.undead.values_mut().for_each(|f| *f = one(f, 5.0 * CELL_M, false));
    d
}

struct Watched {
    past: Arc<History>,
    /// what was drawn live, every 7 ticks
    live: BTreeMap<i64, Drawn>,
    updates: Vec<Update>,
    log: Vec<String>,
    digest: String,
    /// someone who went about, and the lens that went with them
    near: Vec<(i64, Drawn)>,
    who: i32,
    _dir: Dir,
}

fn detail(every: i64, scope: Scope) -> Lens {
    Lens { every, scope, events: Some(Weight::Detail), ..Lens::default() }
}

/// Two nights and a day, with a crowd watching, each in their own way, and someone reading up on
/// the past meanwhile.
fn watched() -> &'static Watched {
    static W: OnceLock<Watched> = OnceLock::new();
    W.get_or_init(|| {
        let d = Dir::new("watched");
        let (snap, native) = county();
        // (someone grown who gets about in this outbreak, and is alive and in the county at tick 300: the same is played
        // to there once before)
        let who = {
            let d = Dir::new("who-goes");
            let (snap, native) = county();
            let was = snap.sim.H.b.data.clone();
            let mut run = Store::create(&d.0.join("run"), snap, native).unwrap().1;
            run.run_ticks(300, "day").unwrap();
            let h = &run.sim().H;
            let goes =
                |p: &usize| h.alive.data[*p] && h.age.data[*p] > 25 && h.b.data[*p] >= 0 && h.b.data[*p] != was[*p];
            (20..h.n as usize).find(goes).unwrap() as i32
        };
        let (mut store, mut run) = Store::create(&d.0.join("run"), snap, native).unwrap();
        store.policy = Policy { every: 50, ..Policy::default() };
        let circle = Area { x: 3000.0, y: 3000.0, r: 900.0 };
        let mut all = Observer::new(&run, detail(7, Scope::All));
        let mut near = Observer::new(&run, detail(7, Scope::Around(who, 400.0)));
        let everything = Lens { sounds: Some(0.0), corners: true, ..detail(1, Scope::Area(circle)) };
        let mut others =
            [Observer::new(&run, everything), Observer::new(&run, detail(13, Scope::People([1, 2, 3].into())))];
        let mut w = Watched {
            past: Arc::new(store.history_of(&run).unwrap()),
            live: BTreeMap::new(),
            updates: vec![],
            log: vec![],
            digest: String::new(),
            near: vec![],
            who,
            _dir: d,
        };
        let (mut drawn, mut drawn_near) = (Drawn::default(), Drawn::default());
        let (mut corners, mut sounds) = (0, 0);
        for _ in 0..TICKS {
            run.run_ticks(1, "day").unwrap();
            if let Some(u) = all.after_tick(&run) {
                drawn.take(&u);
                w.live.insert(u.tick, drawn.clone());
                w.updates.push(u);
            }
            if let Some(u) = near.after_tick(&run) {
                drawn_near.take(&u);
                w.near.push((u.tick, drawn_near.clone()));
            }
            for u in others.iter_mut().filter_map(|o| o.after_tick(&run)) {
                (corners, sounds) = (corners + u.corners.len(), sounds + u.sounds.len());
            }
            if run.sim().tick % 90 == 0 {
                let mut p = Player::new(Arc::new(store.history_of(&run).unwrap()), Lens::default()).unwrap();
                p.seek(run.sim().tick / 2).unwrap();
                p.view().beliefs(who.into()).unwrap();
            }
            store.after_tick(&mut run).unwrap();
        }
        assert!(corners > 100 && sounds > 100, "{corners} corners, {sounds} sounds");
        store.checkpoint(&mut run, None).unwrap();
        w.past = Arc::new(store.history(store.head().unwrap()).unwrap());
        w.log = store.log(store.head().unwrap(), 0, i64::MAX).unwrap();
        w.digest = digest(run.snapshot()).unwrap();
        w
    })
}

/// The same county with nobody there to see it: no recorder, no saves, no observer.
#[test]
fn a_run_is_the_same_unseen() {
    let (snap, native) = county();
    let mut run: Run = common::attached(snap, &native);
    run.run_ticks(TICKS, "day").unwrap();
    assert!(run.recorder.is_none());
    let w = watched();
    assert!(run.snap.meta.events == w.log);
    assert_eq!(digest(run.snapshot()).unwrap(), w.digest);
}

#[test]
fn played_back_it_is_what_was_seen_live() {
    let w = watched();
    let mut p = Player::new(w.past.clone(), detail(7, Scope::All)).unwrap();
    p.speed = 14.0;
    let mut drawn = Drawn::default();
    let mut n = 0;
    drawn.take(&p.seek(0).unwrap());
    // half a second of watching at a time: seven ticks
    while let Some(u) = p.play(0.5).unwrap() {
        drawn.take(&u);
        let live = &w.live[&u.tick];
        assert!(as_noted(live) == as_noted(&drawn), "at tick {}", u.tick);
        assert!(u.events == w.updates[n].events, "what happened up to tick {}", u.tick);
        n += 1;
    }
    assert_eq!((n, p.tick(), p.speed), (w.updates.len(), TICKS, 0.0));
    let last = &drawn.census;
    assert!(last.undead > 30 && last.dead > 0 && last.infected > 0 && last.gone + last.dead < last.healthy, "{last:?}");
    // everything the log has, once
    let told: Vec<i64> = w.updates.iter().flat_map(|u| &u.events).map(|e| e.n as i64).collect();
    assert_eq!(told, (0..w.log.len() as i64).collect::<Vec<_>>());
    assert!(w.updates.iter().all(|u| u.missed == 0));
}

#[test]
fn a_moment_is_the_same_however_one_came_to_it() {
    let w = watched();
    let lens = detail(1, Scope::Around(w.who, 600.0));
    let mut p = Player::new(w.past.clone(), lens.clone()).unwrap();
    let mut jump = Player::new(w.past.clone(), lens).unwrap();
    let mut drawn = Drawn::default();
    drawn.take(&p.seek(0).unwrap());
    // on, back over a midnight, to the end, past it, all the way back
    for n in [3, 60, -20, 1, 250, -247, 90, 500, -1, -200, 1, -5000, 288, 1] {
        drawn.take(&p.step(n).unwrap());
        let mut there = Drawn::default();
        there.take(&jump.seek(p.tick()).unwrap());
        assert!(drawn == there, "{n} ticks on, at {}", p.tick());
    }
}

fn movers(w: &Watched) -> Vec<i64> {
    let went = |p: &i64| {
        w.past
            .now()
            .path(*p, 0)
            .unwrap()
            .iter()
            .filter(|s| s.place != w.past.at(0).standing(*p).unwrap().unwrap().place)
            .count()
            > 2
    };
    (0..500).filter(went).take(10).collect()
}

#[test]
fn a_lens_shows_its_part_of_the_world() {
    let w = watched();
    let at = |scope: Scope, t: i64| {
        let mut p = Player::new(w.past.clone(), detail(1, scope)).unwrap();
        let mut d = Drawn::default();
        d.take(&p.seek(t).unwrap());
        d
    };
    let t = 300;
    let all = at(Scope::All, t);
    // someone and what is near them
    let me = all.people[&w.who];
    let near = at(Scope::Around(w.who, 400.0), t);
    let within = |f: &&Figure| f.s & state::GONE == 0 && (f.x - me.x).hypot(f.y - me.y) <= 400.0;
    let want: Vec<Figure> = all.people.values().filter(within).copied().collect();
    assert!(want.len() > 5 && want.len() < all.people.len());
    assert_eq!(near.people.values().copied().collect::<Vec<_>>(), want);
    assert_eq!(near.census, all.census);
    // it goes along with them
    let places: BTreeSet<i32> = w.near.iter().map(|(_, d)| d.people[&w.who].at).collect();
    assert!(places.len() > 1, "they never went anywhere: {:?}", movers(w));
    // a few people, and what they became
    let (z, was) = w
        .past
        .now()
        .frame()
        .unwrap()
        .unwrap()
        .was
        .iter()
        .enumerate()
        .find_map(|(z, &p)| (p >= 0).then_some((z as i32, p)))
        .unwrap();
    let rose = w.past.now().undead_of(was.into()).unwrap().unwrap().1;
    let of = Scope::People([w.who, was].into());
    let (before, after) = (at(of.clone(), rose), at(of, rose + 1));
    assert_eq!(before.people.keys().copied().collect::<BTreeSet<_>>(), [w.who, was].into());
    assert!(before.undead.is_empty() && before.houses.is_empty());
    assert_eq!(after.undead.keys().copied().collect::<Vec<_>>(), [z]);
    // houses with whom they hold
    let full: i32 = all.houses.values().map(|h| h.1).sum();
    let c = all.census;
    assert_eq!(i64::from(full), c.healthy + c.infected - c.on_foot - c.driving);
}

#[test]
fn the_count_is_the_engines_own() {
    let w = watched();
    let days: Vec<Value> =
        w.log.iter().filter(|l| l.contains("\"k\":\"day\"")).map(|l| serde_json::from_str(l).unwrap()).collect();
    assert!(!days.is_empty());
    let all = population(&w.past, 0, TICKS, 6).unwrap();
    assert_eq!((all[0].tick, all.last().unwrap().tick, all.len()), (0, TICKS, 71));
    for d in days {
        let c = all.iter().find(|c| Some(c.tick) == d["tick"].as_i64()).unwrap();
        let want = ["living", "infected", "dead", "escaped", "zombies", "aware"].map(|k| d[k].as_i64().unwrap());
        assert_eq!([c.healthy, c.infected, c.dead, c.gone, c.undead, c.aware], want);
    }
}

#[test]
fn nothing_past_the_limit_is_shown_or_found() {
    let w = watched();
    let bitten = |find: &Option<sim_core::observe::Event>| find.as_ref().map(|e| e.t);
    let mut p = Player::new(w.past.clone(), detail(1, Scope::All)).unwrap();
    let bites = Find { kinds: vec!["bitten".into()], ..Find::default() };
    // all of them, one by one, on and back
    let want: Vec<u64> =
        w.log.iter().enumerate().filter(|l| l.1.contains("\"k\":\"bitten\"")).map(|l| l.0 as u64).collect();
    let mut found = vec![];
    while let Some(e) = p.find(&bites, false).unwrap() {
        p.seek(e.t + 1).unwrap();
        found.push(e.t);
    }
    let ticks: BTreeSet<i64> = found.iter().copied().collect();
    assert_eq!(ticks.len(), found.len());
    let of = |n: u64| sim_core::save::store::tick_of(&w.log[n as usize]).unwrap();
    assert_eq!(ticks, want.iter().map(|&n| of(n)).collect());
    assert_eq!(p.find(&bites, true).unwrap().map(|e| e.n), want.last().copied());
    // nothing after a limit
    let third = found[2];
    let victim = want.iter().find(|&&n| of(n) == third).map(|&n| w.log[n as usize].clone()).unwrap();
    let victim = serde_json::from_str::<Value>(&victim).unwrap()["a"].as_i64().unwrap();
    p.stop_at(third).unwrap();
    assert_eq!(p.tick(), third);
    assert_eq!(bitten(&p.find(&bites, false).unwrap()), None);
    assert_eq!(p.seek(TICKS).unwrap().tick, third);
    let them = Find { about: Some((What::Person, victim)), ..bites.clone() };
    p.seek(0).unwrap();
    assert_eq!(bitten(&p.find(&them, false).unwrap()), None);
    p.stop_at(third + 1).unwrap();
    assert_eq!(bitten(&p.find(&them, false).unwrap()), Some(third));
    // and the lines of midnight belong to the moment before it
    let day = Find { kinds: vec!["day".into()], ..Find::default() };
    p.stop_at(TICKS).unwrap();
    p.seek(288).unwrap();
    assert_eq!(bitten(&p.find(&day, false).unwrap()), None);
    assert_eq!(bitten(&p.find(&day, true).unwrap()), Some(288));
    p.seek(287).unwrap();
    assert_eq!(bitten(&p.find(&day, false).unwrap()), Some(288));
    assert_eq!(p.step(1).unwrap().events.iter().filter(|e| e.kind == "day").count(), 1);
    assert_eq!(p.step(1).unwrap().events.iter().filter(|e| e.kind == "day").count(), 0);
}

#[test]
fn whoever_is_not_rust_gets_the_same() {
    let w = watched();
    let mut s = Session::new(w.past.clone()).unwrap();
    let mut ask = |q: Value| serde_json::from_str::<Value>(&s.answer(&q.to_string())).unwrap();
    let i = ask(json!({"do": "info"}));
    assert_eq!((i["limit"].as_i64(), &i["recorded"]), (Some(TICKS), &json!([[0, TICKS]])));
    let town = i["towns"][0]["area"].clone();
    let u = ask(json!({"do": "lens", "every": 12, "around": [w.who, 400], "events": "county"}));
    assert_eq!((u["whole"].as_bool(), u["tick"].as_i64()), (Some(true), Some(0)));
    let u = ask(json!({"do": "seek", "tick": 200}));
    let me = u["people"].as_array().unwrap().iter().find(|f| f[0] == w.who).unwrap().clone();
    assert_eq!(me[1], w.past.at(200).frame().unwrap().unwrap().people[w.who as usize].at);
    ask(json!({"do": "speed", "ticks_per_s": -24}));
    assert_eq!(ask(json!({"do": "play", "seconds": 0.25})), Value::Null);
    assert_eq!(ask(json!({"do": "play", "seconds": 0.25}))["tick"], 188);
    // every question has an answer, and it is as of now
    for q in ["person", "household", "building", "group", "undead", "area", "population"] {
        let a = ask(json!({"do": q, "id": 1, "area": town}));
        assert!(a["error"].is_null(), "{q}: {a}");
        assert!(!a.to_string().is_empty());
        for e in a["events"].as_array().into_iter().flatten() {
            assert!(e["t"].as_i64().unwrap() <= 188, "{q} tells of what is to come: {e}");
        }
    }
    let e = ask(json!({"do": "next", "weight": "county"}));
    assert!(e["t"].as_i64().unwrap() >= 188 && weight(e["kind"].as_str().unwrap()) == Weight::County);
    // and what makes no sense is said to
    for q in [
        json!({"do": "dance"}),
        json!({"do": "seek"}),
        json!({"do": "person", "id": -1}),
        json!([]),
        json!({"do": "person", "id": 10_000_000}),
        json!({"do": "lens", "evry": 3}),
        json!({"do": "area", "area": [1]}),
        json!({"do": "lens", "around": [99999999999i64, 1]}),
        json!({"do": "lens", "around": [-1, 500]}),
        json!({"do": "lens", "people": [7, -1]}),
        json!({"do": "group", "id": -1}),
    ] {
        assert!(ask(q.clone())["error"].is_string(), "{q}");
    }
    assert!(s.answer("{").contains("not JSON"));
    // near nobody, asked from Rust, is nowhere
    let u = s.player.turn(Lens { scope: Scope::Around(-1, 1e9), ..Lens::default() }).unwrap();
    assert!(u.people.is_empty() && u.houses.is_empty());
}

/// Who asks for updates only now and then is told what they missed.
#[test]
fn lines_gone_unseen_are_counted() {
    let d = Dir::new("missed");
    let (snap, native) = county();
    let (mut store, mut run) = Store::create(&d.0.join("run"), snap, native).unwrap();
    let mut o = Observer::new(&run, detail(1, Scope::All));
    let n0 = run.sim().log.n;
    run.run_ticks(5, "day").unwrap();
    let gone = run.sim().log.n;
    store.checkpoint(&mut run, None).unwrap();
    run.run_ticks(5, "day").unwrap();
    o.note(&run);
    let u = o.look(&run);
    assert!(gone > n0 && u.missed == gone as u64);
    assert_eq!(u.events.len() as i64, run.sim().log.n - gone);
    // turned to something else, it begins anew
    assert!(!o.look(&run).whole);
    o.turn(detail(1, Scope::Area(Area { x: 0.0, y: 0.0, r: 1.0 })));
    let u = o.look(&run);
    assert!(u.whole && u.people.is_empty() && u.census.healthy > 0);
}

/// Going along with someone who drives across the county, what happens near them is told by where
/// they were at the time: in one step of an hour as in twelve, and as it was live.
#[test]
fn along_with_someone_it_is_what_happened_near_them_then() {
    const NEAR: f64 = 500.0;
    let w = watched();
    // someone who goes far within an hour, with things happening near both ends
    let mut p = Player::new(w.past.clone(), detail(1, Scope::All)).unwrap();
    let mut was = Drawn::default();
    was.take(&p.seek(0).unwrap());
    let mut trips = vec![];
    while p.tick() + 12 <= TICKS {
        let mut now = was.clone();
        now.take(&p.step(12).unwrap());
        let far = |f: &&Figure| (f.x - was.people[&f.who].x).hypot(f.y - was.people[&f.who].y) > 5000.0;
        let went = now.people.values().filter(|f| f.s & (state::DEAD | state::GONE) == 0).filter(far);
        trips.extend(went.map(|f| (now.tick, f.who)));
        was = now;
    }
    let xy = |e: &sim_core::observe::Event| {
        let f = &w.past.facts;
        let b = e.says["bld"].as_u64().map(|b| (f64::from(f.b_x[b as usize]), f64::from(f.b_y[b as usize])));
        e.says["x"].as_f64().zip(e.says["y"].as_f64()).or(b)
    };
    let numbers = |v: &[sim_core::observe::Event]| v.iter().map(|e| e.n).collect::<Vec<_>>();
    // by the end of the hour some of it is out of reach, and at its start some was
    let (mut gone, mut ahead, mut checked) = (0, 0, vec![]);
    for (to, who) in trips {
        if checked.len() == 12 {
            break;
        }
        let mut p = Player::new(w.past.clone(), detail(1, Scope::Around(who, NEAR))).unwrap();
        let mut places = BTreeMap::new();
        p.seek(to - 12).unwrap();
        let mut singly = vec![];
        let place = |u: &Update| u.people.iter().find(|f| f.who == who).map(|f| (f64::from(f.x), f64::from(f.y)));
        for _ in 0..12 {
            singly.extend(p.step(1).unwrap().events);
            places.insert(p.tick(), place(&p.seek(p.tick()).unwrap()).unwrap());
        }
        p.seek(to - 12).unwrap();
        let u = p.step(12).unwrap();
        assert_eq!(numbers(&u.events), numbers(&singly), "with {who} up to {to}");
        assert_eq!(u.tick, to);
        let off = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
        let others = |e: &&sim_core::observe::Event| !e.names(&[(What::Person, who.into())]) && xy(e).is_some();
        let (first, last) = (places[&(to - 11)], places[&to]);
        let told: Vec<_> = u.events.iter().filter(others).collect();
        assert!(told.iter().all(|e| off(xy(e).unwrap(), places[&(e.t + 1)]) <= NEAR), "{who} up to {to}");
        let lost = told.iter().filter(|e| off(xy(e).unwrap(), last) > 2.0 * NEAR).count();
        // what the end alone would have shown, and was not near them at its time
        p.turn(detail(1, Scope::All)).unwrap();
        p.seek(to - 12).unwrap();
        let all = p.step(12).unwrap().events;
        let early = |e: &&sim_core::observe::Event| {
            off(xy(e).unwrap(), last) <= NEAR && off(xy(e).unwrap(), places[&(e.t + 1)]) > 2.0 * NEAR
        };
        let early: Vec<u64> = all.iter().filter(others).filter(early).map(|e| e.n).collect();
        assert!(early.iter().all(|n| !numbers(&u.events).contains(n)), "{who} up to {to}");
        if lost > 0 && !early.is_empty() && off(first, last) > 2.0 * NEAR {
            (gone, ahead) = (gone + lost, ahead + early.len());
            checked.push((to, who, u.events));
        }
    }
    assert!(gone > 0 && ahead > 0, "nobody went from one thing to another");
    // and live, on the same run played once more, but for what is at the very edge (a place played
    // back is known to 10 m)
    let (to, who, told) = checked.iter().min_by_key(|c| c.0).unwrap();
    let (snap, native) = county();
    let mut run: Run = common::attached(snap, &native);
    run.run_ticks(to - 12, "day").unwrap();
    let mut eyes = Observer::new(&run, detail(12, Scope::Around(*who, NEAR)));
    let mut seen = vec![];
    let mut edge = BTreeSet::new();
    for _ in 0..12 {
        run.run_ticks(1, "day").unwrap();
        eyes.note(&run);
        let h = &run.sim().H;
        let me = (f64::from(h.x.data[*who as usize]), f64::from(h.y.data[*who as usize]));
        let l = &run.snap.meta.events;
        let first = run.sim().log.n - l.len() as i64;
        for (k, l) in l.iter().enumerate() {
            let e = sim_core::observe::Event::read((first + k as i64) as u64, l).unwrap();
            if e.t == run.sim().tick - 1
                && xy(&e).is_some_and(|(x, y)| ((x - me.0).hypot(y - me.1) - NEAR).abs() < 20.0)
            {
                edge.insert(e.n);
            }
        }
    }
    seen.extend(numbers(&eyes.look(&run).events));
    let inner = |v: Vec<u64>| v.into_iter().filter(|n| !edge.contains(n)).collect::<Vec<_>>();
    assert_eq!(inner(seen), inner(numbers(told)), "with {who} up to {to}");
}

/// Of a run that was played without noting places there is still what happened.
#[test]
fn what_happened_is_told_where_nobody_was_noted() {
    let d = Dir::new("unnoted");
    let (snap, native) = county();
    let (mut store, mut run) = Store::create(&d.0.join("run"), snap, native).unwrap();
    run.recorder = None;
    run.run_ticks(24, "day").unwrap();
    store.checkpoint(&mut run, None).unwrap();
    let past = Arc::new(store.history(store.head().unwrap()).unwrap());
    let log = store.log(store.head().unwrap(), 0, i64::MAX).unwrap();
    let mut p = Player::new(past.clone(), detail(1, Scope::All)).unwrap();
    let e = p.find(&Find { kinds: vec!["bitten".into()], ..Find::default() }, false).unwrap().unwrap();
    let u = p.step(e.t + 1).unwrap();
    assert!(u.blank && u.people.is_empty() && u.events.contains(&e));
    let u = p.step(100).unwrap();
    assert_eq!(p.tick(), 24);
    let start = log.iter().filter(|l| sim_core::save::store::tick_of(l).unwrap() <= e.t).count();
    assert_eq!(start + u.events.len(), log.len());
    // near a place, and near someone (of whom only what names them can be told)
    let (x, y) = (e.says["x"].as_f64().unwrap(), e.says["y"].as_f64().unwrap());
    let who = e.says["a"].as_i64().unwrap() as i32;
    for scope in [Scope::Area(Area { x, y, r: 50.0 }), Scope::Around(who, 50.0), Scope::People([who].into())] {
        let mut p = Player::new(past.clone(), detail(1, scope)).unwrap();
        assert!(p.step(24).unwrap().events.contains(&e));
    }
}
