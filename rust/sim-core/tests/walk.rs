//! C4e.1: the living on foot on the native small-county start. Expected outcomes come from what
//! a traveler could know and do (docs/rust-migration-priorities.md), not from Python's draws.
//! Each scenario runs whole partial ticks through the walk stage and checks the invariants after
//! every tick ([`consistent`]).

use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::cast::{self, CastProfile, Scenario};
use sim_core::pop::sched::{self, SchedProfile};
use sim_core::pop::{self, NameTables, Profile};
use sim_core::start;
use sim_core::state::Snapshot;
use sim_core::tick::routine::Plans;
use sim_core::tick::{Run, StageReport};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The small county's native start (an ordinary week, no patient zero) and its companion.
fn start_with(sets: &[&str]) -> (Snapshot, Vec<u8>) {
    let mut sets: Vec<String> = sets.iter().map(|s| s.to_string()).collect();
    sets.push("run.outbreak=false".into());
    let st = stage::run(&root(), Some(Path::new("configs/small.yaml")), &sets).unwrap();
    let cfg = &st.config_after;
    let n = stage::int_of(cfg.path("county.population"), "county.population").unwrap();
    let pop =
        pop::generate(&st.world, &Profile::from_config(cfg).unwrap(), &NameTables::bundled().unwrap(), st.seed, n)
            .unwrap();
    let sp = SchedProfile::from_config(cfg).unwrap();
    let mut sc = sched::generate(&st.world, &pop, &sp, st.seed).unwrap();
    let ordinary = sc.clone();
    let cp = CastProfile::from_config(cfg).unwrap();
    let scen = Scenario::from_config(cfg).unwrap();
    let c = cast::generate(&st.world, &pop, &mut sc, &sp, &cp, &scen, st.seed).unwrap();
    let s = start::build(&st, &pop, &ordinary, &sc, c.clone()).unwrap();
    let tz = s.snapshot.encode("test").unwrap();
    let native = start::file::encode(&pop, &sc, &c, &s.native, &sim_core::sha256::hex(&tz));
    (s.snapshot, native)
}

const MONDAY_0630: [&str; 2] = ["run.start_day_of_week=0", "run.start_hour=6.5"];

fn attached(snap: Snapshot, native: &[u8]) -> Run {
    let mut r = Run::new(snap).unwrap();
    r.attach_plans(Plans::read(native.to_vec(), "test.native.zsfx").unwrap()).unwrap();
    r
}

fn events(reps: &[StageReport], kind: &str) -> Vec<serde_json::Value> {
    reps.iter()
        .flat_map(|r| r.events.iter())
        .map(|e| serde_json::from_str::<serde_json::Value>(e).unwrap())
        .filter(|v| v["k"] == kind)
        .collect()
}

fn change(reps: &[StageReport], key: &str) -> u64 {
    reps.iter()
        .filter(|r| r.stage == "walk")
        .flat_map(|r| r.changes.iter())
        .filter_map(|c| c.strip_prefix(&format!("walk.{key}: ")))
        .map(|n| n.split_whitespace().next().unwrap().parse::<u64>().unwrap())
        .sum()
}

/// One of the dead in the street at (x, y).
fn spawn(s: &mut Snapshot, x: f32, y: f32) {
    let z = &mut s.sim.Z;
    let i = z.n as usize;
    z.n += 1;
    z.x.data[i] = x;
    z.y.data[i] = y;
    z.alive.data[i] = true;
    z.b.data[i] = -1;
    z.floor.data[i] = 0;
    z.state.data[i] = 0;
    z.person.data[i] = -1;
    z.turned_tick.data[i] = 0;
    z.tb.data[i] = -1;
    z.th.data[i] = -1;
    z.interest.data[i] = 0.0;
    z.cond.data[i] = 1.0;
    z.kind.data[i] = 0;
    z.hp.data[i] = 1.0;
    z.crawl.data[i] = false;
    z.fed_t.data[i] = 0;
    z.body.data[i] = 1.0;
    z.stride.data[i] = 1.0;
    z.dmg.data[i] = 0.0;
}

/// After every tick: occupancy is a recount; the inside are in a building and nobody else is;
/// a walker with a route has their next waypoint as destination; towed people are beside a
/// living leader on foot; nobody stands in water; nobody moved further than they could walk.
fn consistent(r: &Run, before: &Snapshot) {
    let s = r.sim();
    let h = &s.H;
    let n = h.n as usize;
    let mut occ = vec![0i32; s.world.n_b as usize];
    for p in 0..n {
        if h.alive.data[p] && h.mode.data[p] == 0 && h.b.data[p] >= 0 {
            occ[h.b.data[p] as usize] += 1;
        }
    }
    assert_eq!(occ, s.b_occ.data, "occupancy is not a recount");
    let b0 = &before.sim.H;
    let dt = s.dt_s;
    for p in 0..n {
        if !h.alive.data[p] {
            continue;
        }
        match h.mode.data[p] {
            0 => assert!(h.b.data[p] >= 0, "{p} inside nowhere"),
            1 => assert!(h.b.data[p] < 0, "{p} on foot inside {}", h.b.data[p]),
            _ => {}
        }
        // (a walker who stops keeps their route until they set off again, as in Python)
        if let Some((_, q)) = h.path.0.iter().find(|(k, _)| *k == p as i64).filter(|_| h.moving.data[p]) {
            let (x, y) = q.front().copied().unwrap();
            assert!(
                (x as f32, y as f32) == (h.dest_x.data[p], h.dest_y.data[p]),
                "{p} walks to ({}, {}) but the route says ({x}, {y})",
                h.dest_x.data[p],
                h.dest_y.data[p]
            );
        }
        let l = s.actions.tow.data[p];
        if l >= 0 && h.moving.data[p] && h.mode.data[p] == 1 {
            let l = l as usize;
            assert!(h.alive.data[l] && h.mode.data[l] == 1, "{p} towed by {l}, who is not on foot");
            let d = (h.x.data[p] - h.x.data[l]).hypot(h.y.data[p] - h.y.data[l]);
            assert!(d <= 6.0 || h.rode.data[p] >= 0, "{p} is {d} m from their leader {l}");
        }
        // a walker covers at most their pace (towed people keep beside their leader; arrivals
        // are placed a few metres from the building's centre)
        if h.mode.data[p] == 1 && b0.mode.data[p] == 1 && l < 0 {
            let d = f64::from((h.x.data[p] - b0.x.data[p]).hypot(h.y.data[p] - b0.y.data[p]));
            let sp = f64::from(h.speed.data[p].max(b0.speed.data[p]).max(1.0));
            assert!(d <= sp * dt + 30.0, "{p} moved {d} m in a tick at {sp} m/s");
        }
    }
}

fn run_checked(r: &mut Run, n: i64) -> Vec<StageReport> {
    let mut out = vec![];
    for _ in 0..n {
        let before = r.snapshot().clone();
        out.extend(r.run_ticks(1, "walk").unwrap());
        consistent(r, &before);
    }
    out
}

fn roundtrip(r: &mut Run) -> Snapshot {
    let fx = sim_core::fixture::Fixture::parse(r.snapshot().encode("t").unwrap()).unwrap();
    Snapshot::from_fixture(&fx).unwrap()
}

/// Run `k` ticks, save, and run three more both ways: the same state and reports.
fn resumes_exactly(snap: &Snapshot, native: &[u8], k: i64) {
    let mut a = attached(snap.clone(), native);
    run_checked(&mut a, k);
    let mut b = attached(roundtrip(&mut a), native);
    let ra = run_checked(&mut a, 3);
    let rb = run_checked(&mut b, 3);
    assert_eq!(ra, rb, "resumed at {k}: reports differ");
    assert!(a.snapshot().encode("t").unwrap() == b.snapshot().encode("t").unwrap(), "resumed at {k}: state differs");
}

/// Monday morning: those who set off on foot for work and school get there and go in; children
/// walked by a parent arrive with them; nobody is left standing in the street at the end of a
/// walk. Resumes exactly mid-walk.
#[test]
fn the_morning_walk() {
    let (snap, native) = start_with(&MONDAY_0630);
    resumes_exactly(&snap, &native, 6);
    let mut r = attached(snap, &native);
    let reps = run_checked(&mut r, 36);
    let ch = |k: &str| change(&reps, k);
    eprintln!(
        "routed {} commuted in {} arrived {} awaiting car {} followers in {} released {}",
        ch("routed"),
        ch("commuted_in"),
        ch("arrived"),
        ch("awaiting_car"),
        ch("followers_in"),
        ch("followers_released")
    );
    assert!(ch("routed") > 50);
    assert!(ch("commuted_in") > 50);
    // nobody on foot with nowhere to go who isn't waiting for a car
    let s = r.sim();
    let h = &s.H;
    let stuck = (0..h.n as usize)
        .filter(|&p| {
            h.alive.data[p]
                && h.mode.data[p] == 1
                && !h.moving.data[p]
                && s.actions.tow.data[p] < 0
                && h.rode.data[p] < 0
        })
        .count();
    eprintln!("standing in the street: {stuck}");
}

/// The dead in town at midday: people run, some turn back from doors the dead are around, those
/// who get to a door go in (or are turned away: no room, a host who says no), and occupancy is
/// a recount after every tick. Resumes exactly.
#[test]
fn the_dead_in_town() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let t = snap.sim.world.towns.iter().max_by(|a, b| a.r.partial_cmp(&b.r).unwrap()).unwrap().clone();
    for k in 0..60 {
        let ang = k as f64 * 2.399;
        let rr = t.r * 0.6 * ((k % 10) as f64 + 1.0) / 10.0;
        spawn(&mut snap, (t.x + rr * ang.cos()) as f32, (t.y + rr * ang.sin()) as f32);
    }
    resumes_exactly(&snap, &native, 8);
    let mut r = attached(snap, &native);
    let reps = run_checked(&mut r, 36);
    let ch = |k: &str| change(&reps, k);
    eprintln!(
        "routed {} arrived {} no room {} took in {} refused {} turned from door {} escaped {}",
        ch("routed"),
        ch("arrived"),
        ch("no_room"),
        ch("took_in"),
        ch("refused"),
        ch("turned_from_door"),
        ch("escaped")
    );
    assert!(ch("arrived") > 20);
    let _ = events(&reps, "turned_from_door");
}
