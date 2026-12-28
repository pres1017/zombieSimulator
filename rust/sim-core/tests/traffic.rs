//! C4e.2: cars on the roads on the native small-county start. Expected outcomes come from what
//! drivers could know and do (docs/rust-migration-priorities.md), not from Python's draws. Each
//! scenario runs whole partial ticks through the traffic stage and checks the invariants after
//! every tick ([`consistent`]).

mod common;

use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::cast::{self, CastProfile, Scenario};
use sim_core::pop::sched::{self, SchedProfile};
use sim_core::pop::{self, NameTables, Profile};
use sim_core::start;
use sim_core::state::Snapshot;
use sim_core::tick::routine::Plans;
use sim_core::tick::{Run, StageReport};

const V_PARKED: i8 = 0;
const V_MOVING: i8 = 1;
const V_STUCK: i8 = 2;
const V_OFFROAD: i8 = 3;
const V_ABANDONED: i8 = 4;
const V_CRASHED: i8 = 5;
const V_EXITED: i8 = 6;
const M_INSIDE: i8 = 0;
const M_WALK: i8 = 1;
const M_VEHICLE: i8 = 2;
const M_ESCAPED: i8 = 3;
const A_FOLLOW: i8 = 23;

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
        .filter(|r| r.stage == "traffic")
        .flat_map(|r| r.changes.iter())
        .filter_map(|c| c.strip_prefix(&format!("traffic.{key}: ")))
        .map(|n| n.split_whitespace().next().unwrap().parse::<u64>().unwrap())
        .sum()
}

fn deferred(reps: &[StageReport], kind: &str) -> u64 {
    reps.iter()
        .flat_map(|r| r.changes.iter())
        .filter_map(|c| c.strip_prefix(&format!("deferred {kind}: ")))
        .map(|n| n.split_whitespace().next().unwrap().parse::<u64>().unwrap())
        .sum()
}

/// After every tick:
/// - a car's riders are alive, in it (`veh`, mode vehicle) and stand where it is; everyone in a
///   car is among its riders, in one car only;
/// - a car on an edge is in that edge's queue exactly once; queues hold only cars on that edge
///   that are on the road (moving, stuck, wrecked or left there), never more than the edge's
///   capacity of cars that drove onto it;
/// - parked cars are in `parked_at` at their building exactly once, and no other car is there;
/// - fuel is never below empty; parked, left, wrecked and gone cars have speed 0;
/// - the active set is sorted and holds the cars on the road, every moving or off-road one;
/// - no trip is left waiting for its car after the traffic stage;
/// - occupancy is a recount.
#[allow(clippy::needless_range_loop)]
fn consistent(r: &Run) {
    let s = r.sim();
    let h = &s.H;
    let v = &s.V;
    let n = h.n as usize;
    let nv = v.n as usize;
    let mut occ = vec![0i32; s.world.n_b as usize];
    for p in 0..n {
        if h.alive.data[p] && h.mode.data[p] == M_INSIDE && h.b.data[p] >= 0 {
            occ[h.b.data[p] as usize] += 1;
        }
    }
    assert_eq!(occ, s.b_occ.data, "occupancy is not a recount");
    let mut seat = vec![-1i64; n];
    for (k, riders) in &v.occ.0 {
        let k = *k as usize;
        assert!(!riders.is_empty(), "car {k} has an empty rider list");
        for &p in riders {
            let p = p as usize;
            assert!(seat[p] < 0, "{p} rides in two cars");
            seat[p] = k as i64;
            if !h.alive.data[p] {
                continue;
            }
            assert_eq!(h.veh.data[p], k as i32, "{p} rides car {k} but veh is {}", h.veh.data[p]);
            assert_eq!(h.mode.data[p], M_VEHICLE, "{p} rides car {k} but is not in vehicle mode");
            assert!((h.x.data[p], h.y.data[p]) == (v.x.data[k], v.y.data[k]), "{p} is not where their car {k} is");
        }
    }
    for p in 0..n {
        if h.alive.data[p] && (h.veh.data[p] >= 0 || h.mode.data[p] == M_VEHICLE) {
            assert_eq!(i64::from(h.veh.data[p]), seat[p], "{p} in car {} is not among its riders", h.veh.data[p]);
        }
        assert!(
            !(h.alive.data[p]
                && h.mode.data[p] == M_WALK
                && h.b.data[p] < 0
                && h.moving.data[p]
                && h.rode.data[p] >= 0),
            "{p} still waits for car {} after the traffic stage",
            h.rode.data[p]
        );
    }
    let mut queued = vec![0u32; nv];
    for (e, q) in &s.traffic.q.0 {
        let eu = *e as usize;
        assert!(q.len() <= s.traffic.cap.data[eu] as usize, "{} cars on road {e}", q.len());
        let flow = s.traffic.flow_used.data[eu];
        assert!(flow <= 140 * i32::from(s.world.e_lanes.data[eu]), "{flow} cars through road {e} in a tick");
        for &c in q {
            let c = c as usize;
            queued[c] += 1;
            assert_eq!(i64::from(v.edge.data[c]), *e, "car {c} queued on {e} but is on edge {}", v.edge.data[c]);
            let st = v.state.data[c];
            assert!(
                [V_MOVING, V_STUCK, V_CRASHED, V_ABANDONED].contains(&st),
                "car {c} in state {st} is queued on {e}"
            );
        }
    }
    for c in 0..nv {
        let on_road = v.edge.data[c] >= 0 && [V_MOVING, V_STUCK, V_CRASHED, V_ABANDONED].contains(&v.state.data[c]);
        assert_eq!(
            queued[c],
            u32::from(on_road),
            "car {c} (edge {}, state {}) queued {} times",
            v.edge.data[c],
            v.state.data[c],
            queued[c]
        );
    }
    let mut parked = vec![0u32; nv];
    for (b, cars) in &v.parked_at.0 {
        for &c in cars {
            let c = c as usize;
            parked[c] += 1;
            assert_eq!(v.state.data[c], V_PARKED, "car {c} in parked_at is in state {}", v.state.data[c]);
            assert_eq!(i64::from(v.b.data[c]), *b, "car {c} parked at {} is listed at {b}", v.b.data[c]);
        }
    }
    // (a car left at the roadside at the start, `b` -1, is parked but not at a building)
    for c in 0..nv {
        let at_b = v.state.data[c] == V_PARKED && v.b.data[c] >= 0;
        assert_eq!(parked[c], u32::from(at_b), "car {c} (b {}) listed {} times as parked", v.b.data[c], parked[c]);
    }
    // fuel is never below empty, and a car that is not driving stands still
    for c in 0..nv {
        assert!(v.fuel.data[c] >= 0.0, "car {c} has {} litres", v.fuel.data[c]);
        if [V_PARKED, V_ABANDONED, V_CRASHED, V_EXITED].contains(&v.state.data[c]) {
            assert_eq!(v.speed.data[c], 0.0, "car {c} in state {} moves at {}", v.state.data[c], v.speed.data[c]);
        }
    }
    let a = &s.traffic.active.0;
    assert!(a.windows(2).all(|w| w[0] < w[1]), "the active set is not sorted");
    for &c in a {
        let st = v.state.data[c as usize];
        assert!([V_MOVING, V_STUCK, V_OFFROAD, V_CRASHED].contains(&st), "active car {c} in state {st}");
    }
    for c in 0..nv {
        if [V_MOVING, V_OFFROAD].contains(&v.state.data[c]) {
            assert!(a.binary_search(&(c as i64)).is_ok(), "car {c} on the road is not active");
        }
    }
}

fn run_checked(r: &mut Run, n: i64) -> Vec<StageReport> {
    let mut out = vec![];
    for _ in 0..n {
        out.extend(r.run_ticks(1, "traffic").unwrap());
        consistent(r);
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

/// Adults at home with a car of their household parked there, with enough fuel.
fn drivers(s: &Snapshot, take: usize) -> Vec<(usize, usize)> {
    let h = &s.sim.H;
    let v = &s.sim.V;
    let mut out = vec![];
    for p in 0..h.n as usize {
        if !(h.alive.data[p]
            && h.age.data[p] >= 25
            && h.mobile.data[p]
            && h.b.data[p] >= 0
            && h.b.data[p] == h.home.data[p])
        {
            continue;
        }
        let car = (0..v.n as usize).find(|&c| {
            v.state.data[c] == V_PARKED
                && v.b.data[c] == h.b.data[p]
                && v.hh.data[c] == h.hh.data[p]
                && v.fuel.data[c] >= 10.0
        });
        if let Some(c) = car {
            if out.iter().all(|&(_, c2)| c2 != c) {
                out.push((p, c));
            }
        }
        if out.len() >= take {
            break;
        }
    }
    out
}

/// `p` steps out to car `c` to drive to building `b` (or, `b < 0`, to `(x, y)`): a pending car
/// trip as routines and decisions leave one.
fn drive(s: &mut Snapshot, p: usize, c: usize, b: i32, xy: Option<(f32, f32)>) {
    let h = &mut s.sim.H;
    let b0 = h.b.data[p];
    if b0 >= 0 && h.mode.data[p] == M_INSIDE {
        s.sim.b_occ.data[b0 as usize] -= 1;
    }
    let (x, y) = xy.unwrap_or_else(|| (s.sim.world.b.x.data[b as usize], s.sim.world.b.y.data[b as usize]));
    h.mode.data[p] = M_WALK;
    h.b.data[p] = -1;
    h.floor.data[p] = 0;
    h.moving.data[p] = true;
    h.target_b.data[p] = b;
    h.dest_x.data[p] = x;
    h.dest_y.data[p] = y;
    h.speed.data[p] = 11.0;
    h.rode.data[p] = c as i32;
    h.decide_now.data[p] = false;
    h.next_decide.data[p] = i32::MAX;
    h.asleep.data[p] = false;
    s.sim.actions.commute.data[p] = false;
    s.sim.actions.tow.data[p] = -1;
}

/// A building at least `min_m` from `b` (by straight line), the first in id order.
fn far_from(s: &Snapshot, b: i32, min_m: f32) -> i32 {
    let wb = &s.sim.world.b;
    let (x, y) = (wb.x.data[b as usize], wb.y.data[b as usize]);
    (0..wb.x.data.len())
        .find(|&k| (wb.x.data[k] - x).hypot(wb.y.data[k] - y) > min_m && !wb.island.data[k])
        .expect("a far building") as i32
}

/// Monday morning: the routine drives to work and school board and pull out, queue at the
/// lights, park, and go in; nobody waits in the street for a car that never comes; riders sit
/// where their car is. Resumes exactly mid-drive.
#[test]
fn the_morning_drive() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=6.5"]);
    resumes_exactly(&snap, &native, 7);
    let mut r = attached(snap, &native);
    let reps = run_checked(&mut r, 24);
    let ch = |k: &str| change(&reps, k);
    eprintln!(
        "boarded {} riders {} entered {} moved on {} parked {} commuted in {} held at entry {}",
        ch("boarded"),
        ch("riders"),
        ch("entered"),
        ch("moved_on"),
        ch("parked"),
        ch("commuted_in"),
        ch("held_at_entry")
    );
    assert!(ch("boarded") > 20, "nobody drove to work");
    assert!(ch("parked") > 20, "nobody got there");
    assert!(ch("commuted_in") > 20, "nobody went in to work");
    // a commute is not an outbreak: nobody became aware by going to work or school (by car, or
    // a child walked in by a commuting parent)
    let aware = r.sim().H.aware.data.iter().filter(|&&a| a).count();
    assert_eq!(aware, 0, "the morning commute made {aware} people aware");
    assert!(events(&reps, "group_formed").is_empty(), "a commute formed a family group");
    // nobody leaves the county on an ordinary morning (a job out on the road by a crossing)
    assert!(events(&reps, "escaped").is_empty(), "a commuter drove out of the county");
}

/// Families drive for the county line together: the riders leave with the car (an "escaped"
/// each, the car exits, the crossing's count), the road fills behind the first cars and never
/// over capacity. With the cordon up, nobody gets out: the cars wait at the line.
#[test]
fn the_road_out() {
    let (snap, native) = start_with(&["run.start_day_of_week=6", "run.start_hour=10"]);
    let ex = 0usize;
    let node = snap.sim.world.exits[ex].node as usize;
    let xy = (snap.sim.world.node_x.data[node], snap.sim.world.node_y.data[node]);
    let ds = drivers(&snap, 1000);
    assert!(ds.len() >= 300, "only {} drivers", ds.len());
    let mut s = snap.clone();
    for &(p, c) in &ds {
        drive(&mut s, p, c, -1, Some(xy));
    }
    resumes_exactly(&s, &native, 6);
    // the open line
    let mut r = attached(s.clone(), &native);
    let (mut reps, mut longest, mut waited) = (vec![], 0usize, 0i32);
    for _ in 0..40 {
        reps.extend(run_checked(&mut r, 1));
        let st = r.sim();
        longest = longest.max(st.traffic.q.0.iter().map(|x| x.1.len()).max().unwrap_or(0));
        waited = waited.max(st.traffic.active.0.iter().map(|&c| st.V.stuck.data[c as usize]).max().unwrap_or(0));
    }
    let esc = events(&reps, "escaped");
    eprintln!("longest queue {longest} cars, longest wait {waited} ticks");
    assert!(longest >= 10 && waited >= 2, "no jam on the road out ({longest} cars, {waited} ticks)");
    eprintln!(
        "boarded {} exited {} escaped {} held at entry {} moved on {}",
        change(&reps, "boarded"),
        change(&reps, "exited"),
        esc.len(),
        change(&reps, "held_at_entry"),
        change(&reps, "moved_on")
    );
    assert!(change(&reps, "exited") > 10, "nobody drove out");
    assert_eq!(esc.len() as i64, r.sim().traffic.exited, "escapes and the crossing's count differ");
    for &(p, _) in &ds {
        let h = &r.sim().H;
        assert!(
            [M_ESCAPED, M_VEHICLE, M_WALK].contains(&h.mode.data[p]),
            "{p} set out for the line and is in mode {} at {}",
            h.mode.data[p],
            h.b.data[p]
        );
    }
    // the cordon: held at the line, not out
    let mut s2 = s.clone();
    s2.sim.traffic.cordon = true;
    s2.sim.cordon_tick = 0;
    s2.sim.cordon_end_tick = i64::MAX / 2;
    let mut r2 = attached(s2, &native);
    let reps2 = run_checked(&mut r2, 40);
    assert_eq!(events(&reps2, "escaped").len(), 0, "a car crossed the cordon");
    assert!(change(&reps2, "held_at_line") > 0, "nobody reached the cordon");
}

/// Reckless, panicked drivers in heavy traffic: wrecks happen. A wreck blocks its edge (the
/// traffic's and the router's), sounds a car alarm and is logged; the people inside are told to
/// think again, and some are hurt or killed there (C5.1: no longer deferred). Resumes exactly
/// after a wreck.
#[test]
fn a_wreck_blocks_the_road() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "traffic.crash_base=0.5"]);
    let ds = drivers(&snap, 80);
    let mut s = snap.clone();
    s.sim.panic_level = 1.0;
    let town = s.sim.world.towns.iter().max_by(|a, b| a.r.partial_cmp(&b.r).unwrap()).unwrap().clone();
    let dest = s.sim.world.b.x.data.iter().enumerate().map(|(k, &x)| {
        let y = s.sim.world.b.y.data[k];
        (k, (f64::from(x) - town.x).hypot(f64::from(y) - town.y))
    });
    let dest = dest.min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).unwrap().0 as i32;
    for &(p, c) in &ds {
        s.sim.H.driving.data[p] = 0.0;
        drive(&mut s, p, c, dest, None);
    }
    let mut r = attached(s.clone(), &native);
    let reps = run_checked(&mut r, 30);
    let crashes = events(&reps, "crash");
    eprintln!(
        "crashes {} deaths {} injuries {}",
        crashes.len(),
        change(&reps, "crash_deaths"),
        change(&reps, "crash_injuries")
    );
    assert!(!crashes.is_empty(), "no wreck");
    let st = r.sim();
    for c in &crashes {
        let v = c["v"].as_u64().unwrap() as usize;
        assert_eq!(st.V.state.data[v], V_CRASHED);
        let e = st.V.edge.data[v] as usize;
        assert!(st.traffic.blocked.data[e] && st.router.blocked.data[e], "the wreck does not block its road");
    }
    assert_eq!(
        r.sim().counters.0.iter().find(|x| x.0 == "crashes").map_or(0, |x| x.1),
        events(&reps, "crash").len() as i64
    );
    // what the wrecks did to their riders happens there: the dead died in a crash, are out of
    // their cars and were drivers or riders of one; nothing is deferred any more
    assert_eq!(deferred(&reps, "traffic.crash_death") + deferred(&reps, "traffic.crash_injury"), 0);
    let deaths = events(&reps, "death");
    assert_eq!(deaths.len() as u64, change(&reps, "crash_deaths"), "deaths and the tally differ");
    let riders: std::collections::HashSet<usize> = ds.iter().map(|x| x.0).collect();
    for d in &deaths {
        let p = d["a"].as_u64().unwrap() as usize;
        assert_eq!(d["cause"], "car crash");
        assert!(riders.contains(&p), "{p} died in a crash without driving");
        assert!(!st.H.alive.data[p] && st.H.veh.data[p] < 0 && st.H.mode.data[p] == 4, "{p} is half dead");
        assert!(st.V.occ.0.iter().all(|x| !x.1.contains(&(p as i64))), "{p} still rides dead");
    }
    let hurt = (0..st.H.n as usize).filter(|&p| st.H.alive.data[p] && st.H.injury.data[p] > 0.0).count() as u64;
    assert!(hurt >= change(&reps, "crash_injuries"), "fewer hurt ({hurt}) than injured in wrecks");
    // resumes exactly with wrecks on the road
    let k = reps.iter().position(|x| x.events.iter().any(|e| e.contains("\"crash\""))).unwrap_or(0) as i64;
    resumes_exactly(&s, &native, (k / 9).clamp(3, 25));
}

/// Every car on the road wrecks: some of those inside die there (a car crash), more are hurt
/// (an injury on one part of the body), and everyone else is still where their car is; a car
/// whose only rider died is no longer among the occupied. The invariants hold every tick.
#[test]
fn wrecks_kill_and_hurt() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "traffic.crash_base=1000000"]);
    let ds = drivers(&snap, 120);
    let mut s = snap.clone();
    s.sim.panic_level = 1.0;
    for &(p, c) in &ds {
        let far = far_from(&s, s.sim.H.b.data[p], 3000.0);
        drive(&mut s, p, c, far, None);
    }
    let injury0: Vec<f32> = s.sim.H.injury.data.clone();
    let mut r = attached(s, &native);
    let reps = run_checked(&mut r, 6);
    let deaths = events(&reps, "death");
    let (nd, ni) = (change(&reps, "crash_deaths"), change(&reps, "crash_injuries"));
    eprintln!("crashes {} deaths {nd} injuries {ni}", events(&reps, "crash").len());
    assert!(nd > 0 && ni > 0, "no one hurt or killed in {} wrecks", events(&reps, "crash").len());
    assert_eq!(deaths.len() as u64, nd);
    let st = r.sim();
    let rd = |f: f32| sim_core::init::py::py_round(f64::from(f), 0) as i64;
    let mut at_wreck = 0;
    for d in &deaths {
        let p = d["a"].as_u64().unwrap() as usize;
        assert_eq!(d["cause"], "car crash");
        assert!(!st.H.alive.data[p] && st.H.veh.data[p] < 0);
        // a driver died in their wreck, not back where they set off
        if let Some(&(_, c)) = ds.iter().find(|x| x.0 == p) {
            let (cx, cy) = (st.V.x.data[c], st.V.y.data[c]);
            assert_eq!((st.H.x.data[p], st.H.y.data[p]), (cx, cy), "{p} died away from their wreck");
            assert_eq!((d["x"].as_i64().unwrap(), d["y"].as_i64().unwrap()), (rd(cx), rd(cy)), "logged away from it");
            let home = st.world.b.x.data[snap.sim.H.b.data[p] as usize];
            assert_ne!(cx, home, "the wreck is at home");
            at_wreck += 1;
        }
    }
    assert!(at_wreck > 0, "no driver among the dead");
    // (every car on the road wrecks: theirs, their passengers' and everyone else's)
    let hurt = (0..st.H.n as usize).filter(|&p| st.H.alive.data[p] && st.H.injury.data[p] > injury0[p]).count() as u64;
    assert_eq!(hurt, ni, "the hurt and the tally differ");
    for (v, riders) in &st.V.occ.0 {
        for &p in riders {
            assert!(st.H.alive.data[p as usize], "car {v} carries the dead {p}");
        }
    }
}

/// Deputies at a roadblock find a bite: the car is pulled over, everyone gets out on foot and
/// thinks again (no longer a trip waiting for its car).
#[test]
fn a_roadblock_finds_the_bite() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let ds = drivers(&snap, 30);
    let mut s = snap.clone();
    for e in 0..s.sim.traffic.roadblock.data.len() {
        s.sim.traffic.roadblock.data[e] = true;
    }
    for &(p, c) in &ds {
        let far = far_from(&s, s.sim.H.b.data[p], 3000.0);
        s.sim.H.infected.data[p] = true;
        drive(&mut s, p, c, far, None);
    }
    let mut r = attached(s, &native);
    let reps = run_checked(&mut r, 20);
    let tb = events(&reps, "turned_back");
    assert!(!tb.is_empty(), "no bite found");
    let st = r.sim();
    for e in tb {
        let (p, v) = (e["a"].as_u64().unwrap() as usize, e["v"].as_u64().unwrap() as usize);
        assert_eq!(st.V.state.data[v], V_ABANDONED, "the car was not left at the roadblock");
        assert!(st.H.veh.data[p] < 0 && st.H.rode.data[p] < 0, "{p} still counts as riding");
    }
}

/// Out of gas on the road: the engine dies and is logged; a driver who knows how siphons from a
/// car left nearby (that car has less, theirs more, the engine runs again).
#[test]
fn out_of_gas() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let ds = drivers(&snap, 40);
    let mut s = snap.clone();
    for &(p, c) in &ds {
        let far = far_from(&s, s.sim.H.b.data[p], 4000.0);
        s.sim.V.fuel.data[c] = 0.05;
        s.sim.H.mechanic.data[p] = 8.0;
        s.sim.H.survival.data[p] = 8.0;
        drive(&mut s, p, c, far, None);
    }
    let mut r = attached(s, &native);
    let reps = run_checked(&mut r, 6);
    let dry = events(&reps, "out_of_fuel");
    let sip = events(&reps, "siphon");
    eprintln!("out of fuel {} siphoned {}", dry.len(), sip.len());
    assert!(!dry.is_empty(), "nobody ran dry");
    assert!(!sip.is_empty(), "nobody siphoned");
    for e in sip {
        let (v, frm, l) =
            (e["v"].as_u64().unwrap() as usize, e["frm"].as_u64().unwrap() as usize, e["liters"].as_f64().unwrap());
        assert!((4.5..=30.0).contains(&l), "siphoned {l} litres");
        assert!(r.sim().V.fuel.data[frm] >= 0.0 && frm != v);
    }
}

/// On an ordinary day an empty tank does not shut the road: the party push the car out of the
/// lane and go on on foot together, and get there. Those who know of the dead keep their place
/// in the lane until they decide for themselves.
#[test]
fn an_ordinary_breakdown_clears_the_lane() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let h = &snap.sim.H;
    let (p, c, f) = drivers(&snap, 400)
        .into_iter()
        .find_map(|(p, c)| {
            h.hh_members[h.hh.data[p] as usize]
                .iter()
                .map(|&m| m as usize)
                .find(|&m| m != p && h.alive.data[m] && h.b.data[m] == h.b.data[p] && h.mobile.data[m])
                .map(|m| (p, c, m))
        })
        .expect("a driver with someone at home");
    for aware in [false, true] {
        let mut s = snap.clone();
        let far = far_from(&s, s.sim.H.b.data[p], 9000.0);
        // (enough for a few ticks: the walk stage lets go of a rider's hand meanwhile)
        s.sim.V.fuel.data[c] = 0.7;
        for q in [p, f] {
            drive(&mut s, q, c, far, None);
            s.sim.actions.commute.data[q] = true;
            s.sim.H.mechanic.data[q] = 0.0;
            s.sim.H.survival.data[q] = 0.0;
            s.sim.H.aware.data[q] = aware;
        }
        s.sim.actions.tow.data[f] = p as i32;
        let mut r = attached(s.clone(), &native);
        let mut reps = vec![];
        while events(&reps, "out_of_fuel").is_empty() && reps.len() < 200 {
            reps.extend(run_checked(&mut r, 1));
        }
        assert_eq!(events(&reps, "out_of_fuel").len(), 1);
        assert!(r.sim().tick >= s.sim.tick + 2, "dry at once");
        let q_has = |r: &Run| r.sim().traffic.q.0.iter().any(|x| x.1.contains(&(c as i64)));
        if aware {
            assert_eq!(change(&reps, "pulled_over"), 0);
            assert!(q_has(&r) && r.sim().H.veh.data[p] == c as i32);
            continue;
        }
        assert_eq!(change(&reps, "pulled_over"), 1);
        assert!(!q_has(&r), "still in the lane");
        assert_eq!(r.sim().V.state.data[c], V_ABANDONED);
        assert_eq!((r.sim().V.edge.data[c], r.sim().V.engine.data[c]), (-1, false));
        let h = &r.sim().H;
        assert!(h.mode.data[p] == M_WALK && h.moving.data[p] && h.target_b.data[p] == far);
        assert_eq!(r.sim().actions.tow.data[f], p as i32, "the passenger is left behind");
        let mut together = false;
        for _ in 0..60 {
            run_checked(&mut r, 1);
            let h = &r.sim().H;
            together |= h.b.data[p] == far && h.b.data[f] == far;
        }
        assert!(together, "they never got there");
        resumes_exactly(&s, &native, 2);
    }
}

/// `p` at the wheel of `c`, `off` along road `e`, on an ordinary trip by `route` to building `to`
/// (the road's queue is the caller's).
fn put_on_road(
    s: &mut Snapshot,
    (p, c): (usize, usize),
    e: usize,
    off: f32,
    route: std::collections::VecDeque<i64>,
    to: i32,
) {
    drive(s, p, c, to, None);
    let sim = &mut s.sim;
    sim.actions.commute.data[p] = true;
    for (_, l) in sim.V.parked_at.0.iter_mut() {
        l.retain(|&x| x != c as i64);
    }
    sim.V.state.data[c] = V_MOVING;
    sim.V.engine.data[c] = true;
    sim.V.fuel.data[c] = 40.0;
    sim.V.b.data[c] = -1;
    sim.V.edge.data[c] = e as i32;
    sim.V.off.data[c] = off.max(0.0);
    sim.V.dest_b.data[c] = to;
    sim.V.dest_exit.data[c] = -1;
    sim.V.occ.0.push((c as i64, vec![p as i64]));
    match sim.V.route.0.iter_mut().find(|x| x.0 == c as i64) {
        Some(x) => x.1 = route,
        None => sim.V.route.0.push((c as i64, route)),
    }
    let h = &mut sim.H;
    (h.mode.data[p], h.veh.data[p]) = (M_VEHICLE, c as i32);
    sim.traffic.active.0.push(c as i64);
    sim.traffic.active.0.sort_unstable();
}

/// A queue of cars at a short block: in five minutes many times what the block holds goes
/// through it, not one blockful, and never more than its lanes carry. With a wreck at the front of
/// their own road, ordinary drivers walk after two hours.
#[test]
fn a_short_block_passes_a_queue() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "traffic.crash_base=0"]);
    let mut s = snap.clone();
    let w = &s.sim.world;
    let cap = &s.sim.traffic.cap.data;
    let ne = w.e_u.data.len();
    let on = |e: usize| (0..ne).filter(move |&x| w.e_u.data[x] == w.e_v.data[e] && w.e_v.data[x] != w.e_u.data[e]);
    let (long, short, next) = (0..ne)
        .filter(|&a| cap[a] >= 40)
        .find_map(|a| {
            // (the roads take their turns in order: the long one comes first and finds it full)
            let b = on(a).find(|&b| b > a && (5..=14).contains(&cap[b]) && w.e_lanes.data[b] == 1)?;
            let c = on(b).find(|&c| cap[c] >= 40)?;
            Some((a, b, c))
        })
        .expect("a short block between two longer roads");
    let to = (0..s.sim.world.b.x.data.len())
        .find(|&b| s.sim.world.b.node.data[b] == s.sim.world.e_v.data[next])
        .map_or(0, |b| b as i32);
    let len = s.sim.world.e_len.data[long];
    let hold = s.sim.traffic.cap.data[short] as usize;
    let cars = drivers(&snap, 38);
    for (j, &d) in cars.iter().enumerate() {
        put_on_road(&mut s, d, long, len - 7.5 * j as f32, vec![short as i64, next as i64].into(), to);
    }
    let q: std::collections::VecDeque<i64> = cars.iter().map(|x| x.1 as i64).collect();
    s.sim.traffic.q.0.retain(|x| x.0 != long as i64 && x.0 != short as i64);
    s.sim.traffic.q.0.push((long as i64, q));
    let mut wreck = s.clone();
    // the block is full to begin with
    let full: Vec<(usize, usize)> = drivers(&snap, 38 + hold).split_off(38);
    let len = s.sim.world.e_len.data[short];
    for (j, &d) in full.iter().enumerate() {
        put_on_road(&mut s, d, short, len - 7.5 * j as f32, vec![next as i64].into(), to);
    }
    s.sim.traffic.q.0.push((short as i64, full.iter().map(|x| x.1 as i64).collect()));
    let mut r = attached(s, &native);
    run_checked(&mut r, 1);
    let used = r.sim().traffic.flow_used.data[short];
    assert!(used as usize >= 2 * hold, "{used} cars through a block that holds {hold}");
    let front = cars[0].1;
    wreck.sim.V.state.data[front] = V_CRASHED;
    wreck.sim.V.engine.data[front] = false;
    wreck.sim.traffic.blocked.data[long] = true;
    wreck.sim.router.blocked.data[long] = true;
    wreck.sim.router.version += 1;
    let mut r = attached(wreck, &native);
    let behind = |r: &Run| cars[1..].iter().filter(|x| r.sim().V.edge.data[x.1] == long as i32).count();
    run_checked(&mut r, 20);
    assert_eq!(behind(&r), cars.len() - 1, "went through the wreck");
    run_checked(&mut r, 8);
    assert_eq!(behind(&r), 0, "still at the wheel behind the wreck");
}

/// A long queue on a one-lane road with an open road ahead: as many go through in five minutes as a
/// lane carries, and no more.
#[test]
fn a_lane_carries_what_it_carries() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "traffic.crash_base=0"]);
    let mut s = snap.clone();
    let w = &s.sim.world;
    let cap = &s.sim.traffic.cap.data;
    let ne = w.e_u.data.len();
    let (road, next) = (0..ne)
        .filter(|&a| cap[a] >= 200 && w.e_lanes.data[a] == 1)
        .find_map(|a| {
            let ahead = |&b: &usize| w.e_u.data[b] == w.e_v.data[a] && w.e_v.data[b] != w.e_u.data[a] && cap[b] >= 200;
            (0..ne).find(ahead).map(|b| (a, b))
        })
        .expect("a long one-lane road into another long road");
    let len = w.e_len.data[road];
    let to = w.b.node.data.iter().position(|&n| n == w.e_v.data[next]).unwrap_or(0) as i32;
    let cars = drivers(&snap, 190);
    for (j, &d) in cars.iter().enumerate() {
        put_on_road(&mut s, d, road, len - 7.5 * j as f32, vec![next as i64].into(), to);
    }
    let q: std::collections::VecDeque<i64> = cars.iter().map(|x| x.1 as i64).collect();
    s.sim.traffic.q.0.retain(|x| x.0 != road as i64);
    s.sim.traffic.q.0.push((road as i64, q));
    let mut r = attached(s, &native);
    run_checked(&mut r, 1);
    assert_eq!(r.sim().traffic.flow_used.data[road], 140);
}

/// Someone left their car in the lane and is gone. A driver on an ordinary day, held up behind it,
/// pushes it onto the shoulder and drives on; one in the middle of the outbreak doesn't get out.
#[test]
fn an_empty_car_is_pushed_aside() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "traffic.crash_base=0"]);
    for (aware, clears) in [(false, true), (true, false)] {
        let mut s = snap.clone();
        let w = &s.sim.world;
        let road = (0..w.e_u.data.len()).find(|&e| w.e_len.data[e] > 600.0).expect("a long road");
        let to = w.b.node.data.iter().position(|&n| n == w.e_v.data[road]);
        let cars = drivers(&snap, 2);
        let len = w.e_len.data[road];
        let to = to.map_or(s.sim.H.b.data[cars[1].0], |b| b as i32);
        for (j, &d) in cars.iter().enumerate() {
            put_on_road(&mut s, d, road, len / 2.0 - 7.5 * j as f32, vec![].into(), to);
        }
        let (gone, left) = cars[0];
        s.sim.V.occ.0.retain(|x| x.0 != left as i64);
        s.sim.V.state.data[left] = 4;
        s.sim.V.engine.data[left] = false;
        s.sim.traffic.active.0.retain(|&v| v != left as i64);
        let h = &mut s.sim.H;
        (h.alive.data[gone], h.mode.data[gone], h.veh.data[gone]) = (false, 4, -1);
        h.aware.data[cars[1].0] = aware;
        h.next_decide.data[cars[1].0] = 1_000_000;
        s.sim.traffic.q.0.retain(|x| x.0 != road as i64);
        s.sim.traffic.q.0.push((road as i64, cars.iter().map(|x| x.1 as i64).collect()));
        let mut r = attached(s, &native);
        run_checked(&mut r, 9);
        let in_lane = r.sim().traffic.q.0.iter().any(|q| q.1.contains(&(left as i64)));
        assert_eq!(!in_lane, clears, "aware {aware}");
        let there = (r.sim().V.state.data[cars[1].1], r.sim().V.edge.data[cars[1].1]);
        assert_eq!(there != (1, road as i32), clears, "aware {aware}: {there:?}");
    }
}

/// Three roads in a ring, each full, each front car wanting the next: nobody could ever move.
/// They inch round it, and every car gets out to where it was going. Exact on resume.
#[test]
fn a_ring_of_full_roads_comes_undone() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "traffic.crash_base=0"]);
    let mut s = snap.clone();
    let w = &s.sim.world;
    let ne = w.e_u.data.len();
    let cap = s.sim.traffic.cap.data.clone();
    let mut out: std::collections::HashMap<i32, Vec<usize>> = Default::default();
    for (e, &u) in w.e_u.data.iter().enumerate() {
        out.entry(u).or_default().push(e);
    }
    let none = vec![];
    let from = |n: i32| out.get(&n).unwrap_or(&none);
    // a block: e0 -> e1 -> e2 -> e3 -> e0, no turning back on the same road
    let ring = (0..ne)
        .find_map(|a| {
            let (n0, n1) = (w.e_u.data[a], w.e_v.data[a]);
            for &b in from(n1).iter().filter(|&&b| w.e_v.data[b] != n0) {
                for &c in from(w.e_v.data[b]).iter().filter(|&&c| w.e_v.data[c] != n1 && w.e_v.data[c] != n0) {
                    for &d in from(w.e_v.data[c]).iter().filter(|&&d| w.e_v.data[d] == n0) {
                        let r = [a, b, c, d];
                        if r.iter().map(|&e| cap[e]).sum::<i32>() <= 80 {
                            return Some(r);
                        }
                    }
                }
            }
            None
        })
        .expect("a block to drive round");
    let need: usize = ring.iter().map(|&e| cap[e] as usize).sum();
    let mut ds = drivers(&snap, need).into_iter();
    let mut cars = vec![];
    for (k, &e) in ring.iter().enumerate() {
        let len = s.sim.world.e_len.data[e];
        let mut q = std::collections::VecDeque::new();
        for j in 0..cap[e] {
            let (p, c) = ds.next().expect("enough drivers");
            let b0 = s.sim.H.b.data[p];
            // to a building by the road three on, all the way round the ring
            let route: std::collections::VecDeque<i64> = (1..4).map(|m| ring[(k + m) % 4] as i64).collect();
            let dest = s.sim.world.e_v.data[ring[(k + 3) % 4]];
            let bs = &s.sim.world.b;
            let home = (0..bs.x.data.len()).find(|&b| i64::from(bs.node.data[b]) == i64::from(dest));
            let home = home.unwrap_or(b0 as usize) as i32;
            put_on_road(&mut s, (p, c), e, len - 7.5 * j as f32, route, home);
            q.push_back(c as i64);
            cars.push(c);
        }
        match s.sim.traffic.q.0.iter_mut().find(|x| x.0 == e as i64) {
            Some(x) => x.1 = q,
            None => s.sim.traffic.q.0.push((e as i64, q)),
        }
    }
    s.sim.traffic.active.0.sort_unstable();
    let mut r = attached(s.clone(), &native);
    let reps = run_checked(&mut r, 1);
    assert_eq!(change(&reps, "gridlocks"), 1, "no gridlock to undo");
    // every turn round the ring is a car through each junction, in the road's flow
    let used = ring.map(|e| r.sim().traffic.flow_used.data[e]);
    assert!(used[0] > 0 && used.iter().all(|&u| u == used[0]), "the ring's flow: {used:?}");
    run_checked(&mut r, 23);
    let left: Vec<usize> = cars.iter().copied().filter(|&c| r.sim().V.edge.data[c] >= 0).collect();
    assert!(left.is_empty(), "{} of {} cars still in the ring after two hours", left.len(), cars.len());
    resumes_exactly(&s, &native, 1);
}

/// A wreck on the way: an ordinary driver goes round it and gets there; with no way round, they
/// leave the car after two hours and walk.
#[test]
fn going_round_a_wreck() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "traffic.crash_base=0"]);
    let (p, c) = drivers(&snap, 1)[0];
    for way_round in [true, false] {
        let mut s = snap.clone();
        let far = far_from(&s, s.sim.H.b.data[p], 6000.0);
        drive(&mut s, p, c, far, None);
        s.sim.actions.commute.data[p] = true;
        let mut r = attached(s, &native);
        run_checked(&mut r, 1);
        // the road three ahead closes (and, with no way round, every road into its far end)
        let route = route_of(&r, c);
        assert!(route.len() > 4, "nearly there already");
        let shut = if way_round { route[2] } else { *route.last().unwrap() } as usize;
        let mut s = r.snapshot().clone();
        let into = s.sim.world.e_v.data[shut];
        for e in 0..s.sim.world.e_v.data.len() {
            if e == shut || !way_round && s.sim.world.e_v.data[e] == into {
                s.sim.traffic.blocked.data[e] = true;
                s.sim.router.blocked.data[e] = true;
            }
        }
        s.sim.router.version += 1;
        let mut r = attached(s, &native);
        let t0 = r.sim().tick;
        let reps = until_stopped(&mut r, c, 60);
        let took = r.sim().tick - t0;
        let (round, over) = (change(&reps, "turned_around"), change(&reps, "pulled_over"));
        if way_round {
            assert!(round >= 1 && over == 0, "round {round}, over {over}");
            assert_eq!((r.sim().V.state.data[c], r.sim().V.b.data[c]), (V_PARKED, far));
        } else {
            assert!(over == 1 && took >= 24, "round {round}, over {over}, {took} ticks");
            assert_eq!(r.sim().V.state.data[c], V_ABANDONED);
            assert!(r.sim().H.moving.data[p] && r.sim().H.target_b.data[p] == far);
        }
    }
}

/// An ordinary driver who parks low on fuel has filled up on the way; with the stations dark,
/// or knowing of the dead, nobody has.
#[test]
fn filling_up() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let (p, c) = drivers(&snap, 1)[0];
    for (aware, dark, filled) in [(false, false, true), (true, false, false), (false, true, false)] {
        let mut s = snap.clone();
        let far = far_from(&s, s.sim.H.b.data[p], 2500.0);
        s.sim.V.fuel.data[c] = 6.0;
        s.sim.H.aware.data[p] = aware;
        drive(&mut s, p, c, far, None);
        s.sim.actions.commute.data[p] = true;
        if dark {
            s.sim.util.grid_up = false;
        }
        let mut r = attached(s, &native);
        until_stopped(&mut r, c, 40);
        let fuel = r.sim().V.fuel.data[c];
        assert_eq!(fuel > 40.0, filled, "aware {aware} dark {dark}: {fuel} litres");
    }
}

/// No road for the car (every road from home closed): the trip goes on foot, at walking pace,
/// and the walk stage routes it.
#[test]
fn no_road_for_the_car() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let (p, c) = drivers(&snap, 1)[0];
    let mut s = snap.clone();
    let far = far_from(&s, s.sim.H.b.data[p], 3000.0);
    let node = s.sim.world.b.node.data[s.sim.H.b.data[p] as usize];
    for e in 0..s.sim.world.e_u.data.len() {
        if s.sim.world.e_u.data[e] == node {
            s.sim.router.blocked.data[e] = true;
        }
    }
    s.sim.router.version += 1;
    drive(&mut s, p, c, far, None);
    let mut r = attached(s, &native);
    let reps = run_checked(&mut r, 1);
    assert_eq!(change(&reps, "no_drive_route"), 1);
    let h = &r.sim().H;
    assert_eq!(h.rode.data[p], -1);
    assert_eq!(h.mode.data[p], M_WALK);
    assert!(h.speed.data[p] < 3.0, "walks at {} m/s", h.speed.data[p]);
    assert_eq!(r.sim().V.state.data[c], V_PARKED, "the car left without them");
    let reps = run_checked(&mut r, 1);
    assert!(reps.iter().any(|x| x.stage == "walk" && x.changes.iter().any(|c| c.starts_with("walk.routed"))));
}

/// A party of two in one car: they board together (driver first), the car parks at the
/// destination and the passenger comes in with the driver.
#[test]
fn a_party_rides_together() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let h = &snap.sim.H;
    let (p, c, f) = drivers(&snap, 400)
        .into_iter()
        .find_map(|(p, c)| {
            h.hh_members[h.hh.data[p] as usize]
                .iter()
                .map(|&m| m as usize)
                .find(|&m| m != p && h.alive.data[m] && h.b.data[m] == h.b.data[p] && h.mobile.data[m])
                .map(|m| (p, c, m))
        })
        .expect("a driver with someone at home");
    let mut s = snap.clone();
    let far = far_from(&s, s.sim.H.b.data[p], 2500.0);
    drive(&mut s, p, c, far, None);
    drive(&mut s, f, c, far, None);
    s.sim.actions.tow.data[f] = p as i32;
    let mut r = attached(s, &native);
    run_checked(&mut r, 1);
    assert_eq!(r.sim().V.occ.0.iter().find(|x| x.0 == c as i64).map(|x| x.1.clone()), Some(vec![p as i64, f as i64]));
    assert_eq!(r.sim().V.dest_b.data[c], far);
    // (after they get there, their day goes on: stop at the arrival)
    for _ in 0..30 {
        run_checked(&mut r, 1);
        if r.sim().V.state.data[c] == V_PARKED {
            break;
        }
    }
    let h = &r.sim().H;
    assert_eq!(r.sim().V.state.data[c], V_PARKED, "never got there");
    assert_eq!(r.sim().V.b.data[c], far);
    assert_eq!(h.b.data[p], far);
    assert_eq!(h.b.data[f], far, "the passenger did not come in");
}

/// A family comes by car to a place that has no room. They are asked at the door one by one, and whoever leads
/// them may set off at once: the others go along, or after them, and nobody stays standing there "following".
/// (Before, they still counted as sitting in the car at that moment, and stood in the road for twelve hours.)
#[test]
fn turned_away_together() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let h = &snap.sim.H;
    let mut taken = std::collections::BTreeSet::new();
    let pairs: Vec<(usize, usize, usize)> = drivers(&snap, 400)
        .into_iter()
        .filter_map(|(p, c)| {
            let of = h.hh_members[h.hh.data[p] as usize].iter().map(|&m| m as usize);
            let f = of.into_iter().find(|&m| {
                m != p && h.alive.data[m] && h.b.data[m] == h.b.data[p] && h.mobile.data[m] && h.age.data[m] >= 10
            })?;
            taken.insert(h.hh.data[p]).then_some((p, c, f))
        })
        .take(40)
        .collect();
    assert!(pairs.len() >= 20, "{} families with a car at home", pairs.len());
    let mut s = snap.clone();
    s.sim.social.groups.0.clear();
    s.sim.H.group.data.fill(-1);
    s.sim.social.next_gid = pairs.len() as i64 + 1;
    let mut full = std::collections::BTreeSet::new();
    for (k, &(p, c, f)) in pairs.iter().enumerate() {
        let far = far_from(&s, s.sim.H.b.data[p], 2500.0 + 20.0 * k as f32);
        full.insert(far);
        let gid = k as i64 + 1;
        let mut g = common::group(gid, p, 0);
        g.members = vec![p as i64, f as i64];
        g.base_b = i64::from(s.sim.H.home.data[p]);
        s.sim.social.groups.0.push((gid, g));
        for q in [p, f] {
            drive(&mut s, q, c, far, None);
            s.sim.H.group.data[q] = gid as i32;
            s.sim.H.aware.data[q] = true;
        }
        // (the one who leads has reason to go on at once: there is nothing to eat)
        (s.sim.H.hunger.data[p], s.sim.H.food.data[p]) = (4.0, 0.0);
        s.sim.H.action.data[f] = A_FOLLOW;
        s.sim.actions.tow.data[f] = p as i32;
    }
    for b in full {
        s.sim.world.b.cap.data[b as usize] = 0;
    }
    let mut r = attached(s, &native);
    let (mut turned, mut left) = (vec![None; pairs.len()], 0);
    for t in 0..50 {
        let reps = run_checked(&mut r, 1);
        for e in events(&reps, "no_room") {
            if let Some(k) = pairs.iter().position(|x| x.0 as u64 == e["a"]) {
                turned[k].get_or_insert(t);
            }
        }
        let (h, tow) = (&r.sim().H, &r.sim().actions.tow.data);
        for (k, &(p, _, f)) in pairs.iter().enumerate() {
            let away = (h.x.data[p] - h.x.data[f]).hypot(h.y.data[p] - h.y.data[f]) > 100.0;
            if turned[k].is_some_and(|n: i64| t > n) && away && h.group.data[f] == k as i32 + 1 {
                left += 1;
                let stands = h.mode.data[f] == M_WALK && h.b.data[f] < 0 && !h.moving.data[f] && tow[f] < 0;
                assert!(!stands, "{f} stands in the road while {p}, whom they follow, walks away");
            }
        }
    }
    let turned = turned.iter().flatten().count();
    assert!(turned >= 20 && left > 0, "{turned} were turned away, and nobody went on");
}

fn route_of(r: &Run, v: usize) -> Vec<i64> {
    r.sim().V.route.0.iter().find(|x| x.0 == v as i64).map(|x| x.1.iter().copied().collect()).unwrap_or_default()
}

/// Close every road into `node` for route finding.
fn close_roads_into(s: &mut Snapshot, node: i64) {
    for e in 0..s.sim.world.e_v.data.len() {
        if i64::from(s.sim.world.e_v.data[e]) == node {
            s.sim.router.blocked.data[e] = true;
        }
    }
    s.sim.router.version += 1;
}

/// Drive cars until `c` stops driving (parked or gone), at most `n` ticks.
fn until_stopped(r: &mut Run, c: usize, n: usize) -> Vec<StageReport> {
    let mut reps = vec![];
    for _ in 0..n {
        reps.extend(run_checked(r, 1));
        if ![V_MOVING, V_STUCK].contains(&r.sim().V.state.data[c]) {
            break;
        }
    }
    reps
}

/// A rider changes their mind mid-trip to somewhere the car cannot get to: the car keeps its
/// destination and its route together, nothing counts as rerouted, and it gets where it was
/// going (a car for a building does not leave the county from a house; a car for the line does
/// not park at a building it has no route to).
#[test]
fn a_failed_reroute_keeps_the_trip() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let (p, c) = drivers(&snap, 1)[0];
    // (the crossing farthest from them: more than a tick's drive)
    let w = &snap.sim.world;
    let far_off = |n: i64| {
        let (x, y) = (w.node_x.data[n as usize], w.node_y.data[n as usize]);
        (x - snap.sim.H.x.data[p]).hypot(y - snap.sim.H.y.data[p])
    };
    let ex = (0..w.exits.len()).max_by(|&a, &b| far_off(w.exits[a].node).total_cmp(&far_off(w.exits[b].node))).unwrap();
    let exit_node = w.exits[ex].node;
    // to a building, then (unreachable) to the line
    let mut s = snap.clone();
    let far = far_from(&s, s.sim.H.b.data[p], 3000.0);
    assert_ne!(i64::from(s.sim.world.b.node.data[far as usize]), exit_node);
    drive(&mut s, p, c, far, None);
    let mut r = attached(s, &native);
    run_checked(&mut r, 1);
    assert_eq!(r.sim().V.state.data[c], V_MOVING, "not on the road after a tick");
    let mut s2 = roundtrip(&mut r);
    close_roads_into(&mut s2, exit_node);
    let mut r = attached(s2, &native);
    let before = route_of(&r, c);
    assert!(!r.reroute_car(c, -1, ex as i32).unwrap(), "a route to a closed crossing");
    assert_eq!((r.sim().V.dest_b.data[c], r.sim().V.dest_exit.data[c]), (far, -1), "the destination changed");
    assert_eq!(route_of(&r, c), before, "the route changed");
    let reps = until_stopped(&mut r, c, 40);
    assert_eq!(r.sim().V.state.data[c], V_PARKED, "never got there");
    assert_eq!(r.sim().V.b.data[c], far, "parked somewhere else");
    assert!(events(&reps, "escaped").is_empty(), "left the county");
    assert_eq!(r.sim().traffic.exited, 0);
    // to the line, then (unreachable) to a building
    let node = snap.sim.world.exits[ex].node as usize;
    let xy = (snap.sim.world.node_x.data[node], snap.sim.world.node_y.data[node]);
    let mut s = snap.clone();
    drive(&mut s, p, c, -1, Some(xy));
    let mut r = attached(s, &native);
    run_checked(&mut r, 1);
    assert_eq!(r.sim().V.dest_exit.data[c], ex as i32);
    let mut s2 = roundtrip(&mut r);
    let far_node = i64::from(s2.sim.world.b.node.data[far as usize]);
    close_roads_into(&mut s2, far_node);
    let mut r = attached(s2, &native);
    let before = route_of(&r, c);
    assert!(!r.reroute_car(c, far, -1).unwrap(), "a route to a building behind closed roads");
    assert_eq!((r.sim().V.dest_b.data[c], r.sim().V.dest_exit.data[c]), (-1, ex as i32), "the destination changed");
    assert_eq!(route_of(&r, c), before, "the route changed");
    let reps = until_stopped(&mut r, c, 60);
    assert_eq!(events(&reps, "escaped").len(), 1, "the driver did not leave the county");
    assert_ne!(r.sim().V.state.data[c], V_PARKED, "parked instead of crossing");
}

/// A wreck happens where the car got to this tick, not where it started it: the car, its
/// riders, the logged wreck and the car alarm are all at the point on the road.
#[test]
fn a_wreck_happens_where_the_car_is() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "traffic.crash_base=1000000"]);
    let (p, c) = drivers(&snap, 1)[0];
    let mut s = snap.clone();
    s.sim.panic_level = 1.0;
    let far = far_from(&s, s.sim.H.b.data[p], 4000.0);
    let start = (s.sim.V.x.data[c], s.sim.V.y.data[c]);
    drive(&mut s, p, c, far, None);
    let mut r = attached(s, &native);
    let reps = until_stopped(&mut r, c, 10);
    // (every car on the road wrecks at this rate: this one's)
    let crash: Vec<_> = events(&reps, "crash").into_iter().filter(|e| e["v"] == c as u64).collect();
    assert_eq!(crash.len(), 1, "no wreck");
    let st = r.sim();
    assert_eq!(st.V.state.data[c], V_CRASHED);
    let (e, off) = (st.V.edge.data[c] as usize, f64::from(st.V.off.data[c]));
    let w = &st.world;
    let (u, v) = (w.e_u.data[e] as usize, w.e_v.data[e] as usize);
    let t = (off / f64::from(w.e_len.data[e])).clamp(0.0, 1.0) as f32;
    let at = (
        w.node_x.data[u] + (w.node_x.data[v] - w.node_x.data[u]) * t,
        w.node_y.data[u] + (w.node_y.data[v] - w.node_y.data[u]) * t,
    );
    assert!(off > 0.0, "wrecked at the start of its road");
    assert_eq!((st.V.x.data[c], st.V.y.data[c]), at, "the wreck is not where the car got to");
    assert_ne!((st.V.x.data[c], st.V.y.data[c]), start, "the wreck is at home");
    assert_eq!((st.H.x.data[p], st.H.y.data[p]), at, "the driver is not in the wreck");
    let rd = |f: f32| sim_core::init::py::py_round(f64::from(f), 0) as i64;
    assert_eq!(
        (crash[0]["x"].as_i64().unwrap(), crash[0]["y"].as_i64().unwrap()),
        (rd(at.0), rd(at.1)),
        "the wreck is logged somewhere else"
    );
    let snd = &st.sound;
    let alarms: Vec<(f64, f64)> =
        (0..snd.ex.len()).filter(|&k| snd.er[k] == 500.0).map(|k| (snd.ex[k], snd.ey[k])).collect();
    assert!(alarms.contains(&(f64::from(at.0), f64::from(at.1))), "the alarm sounds somewhere else: {alarms:?}");
}

/// A car held at the line tries once a tick and waits one tick a tick: pulling out from a house
/// on the line (the route is empty from the start) and at the front of the queue.
#[test]
fn one_try_at_the_line_a_tick() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let (p, c) = drivers(&snap, 1)[0];
    let cordon = |s: &mut Snapshot| {
        s.sim.traffic.cordon = true;
        s.sim.cordon_tick = 0;
        s.sim.cordon_end_tick = i64::MAX / 2;
    };
    // a house on the line
    let mut s = snap.clone();
    let home_node = s.sim.world.b.node.data[s.sim.H.b.data[p] as usize];
    s.sim.world.exits[0].node = i64::from(home_node);
    let xy = (s.sim.world.node_x.data[home_node as usize], s.sim.world.node_y.data[home_node as usize]);
    cordon(&mut s);
    drive(&mut s, p, c, -1, Some(xy));
    let mut r = attached(s, &native);
    for k in 1..=3 {
        let reps = run_checked(&mut r, 1);
        assert_eq!(change(&reps, "held_at_line"), 1, "tick {k}: held {} times", change(&reps, "held_at_line"));
        assert_eq!(r.sim().V.stuck.data[c], k, "tick {k}: waited {} ticks", r.sim().V.stuck.data[c]);
    }
    // the front of the queue
    let mut s = snap.clone();
    let node = s.sim.world.exits[0].node as usize;
    let xy = (s.sim.world.node_x.data[node], s.sim.world.node_y.data[node]);
    cordon(&mut s);
    drive(&mut s, p, c, -1, Some(xy));
    let mut r = attached(s, &native);
    let mut first = None;
    for k in 0..60 {
        let reps = run_checked(&mut r, 1);
        if change(&reps, "held_at_line") > 0 {
            first = Some(k);
            break;
        }
    }
    assert!(first.is_some(), "never reached the line");
    let w0 = r.sim().V.stuck.data[c];
    for k in 1..=3 {
        let reps = run_checked(&mut r, 1);
        assert_eq!(change(&reps, "held_at_line"), 1, "held {} times in a tick", change(&reps, "held_at_line"));
        assert_eq!(r.sim().V.stuck.data[c], w0 + k, "waited {} ticks in {k}", r.sim().V.stuck.data[c] - w0);
        assert_eq!(r.sim().V.speed.data[c], 0.0);
    }
}

/// A car with a few drops of fuel gets where it was going on its last tick (a car on the road
/// finishes its tick): parked, standing still, an empty tank (not a negative one).
#[test]
fn a_low_fuel_arrival_stops() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let (p, c) = drivers(&snap, 1)[0];
    let mut s = snap.clone();
    // a building down the road, reached in the first tick
    let home = s.sim.H.b.data[p] as usize;
    let wb = &s.sim.world.b;
    let far = (0..wb.x.data.len())
        .find(|&k| {
            let d = (wb.x.data[k] - wb.x.data[home]).hypot(wb.y.data[k] - wb.y.data[home]);
            (400.0..800.0).contains(&d) && !wb.island.data[k] && wb.node.data[k] != wb.node.data[home]
        })
        .expect("a building down the road") as i32;
    s.sim.V.fuel.data[c] = 0.01;
    // (an ordinary driver would have filled up on the way)
    s.sim.H.aware.data[p] = true;
    // (nobody in the car can siphon)
    s.sim.H.mechanic.data[p] = 0.0;
    s.sim.H.survival.data[p] = 0.0;
    drive(&mut s, p, c, far, None);
    let mut r = attached(s, &native);
    run_checked(&mut r, 1);
    let v = &r.sim().V;
    assert_eq!(v.state.data[c], V_PARKED, "never got there");
    assert_eq!(v.b.data[c], far);
    assert_eq!(v.speed.data[c], 0.0, "parked at {} m/s", v.speed.data[c]);
    assert_eq!(v.fuel.data[c], 0.0, "{} litres left", v.fuel.data[c]);
}

/// Off the road with almost nothing in the tank and nobody who can siphon: the car goes as far
/// as its fuel takes it, the engine dies once, and it does not move again.
#[test]
fn an_offroad_car_runs_dry() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let (p, c) = drivers(&snap, 1)[0];
    let mut s = snap.clone();
    let far = far_from(&s, s.sim.H.b.data[p], 3000.0);
    s.sim.H.mechanic.data[p] = 0.0;
    s.sim.H.survival.data[p] = 0.0;
    drive(&mut s, p, c, far, None);
    let mut r = attached(s, &native);
    run_checked(&mut r, 1);
    assert_eq!(r.sim().V.state.data[c], V_MOVING, "not on the road after a tick");
    // into the fields, as a driver's decision takes it, toward a road 10 km off
    let mut s = roundtrip(&mut r);
    let e = s.sim.V.edge.data[c];
    for q in s.sim.traffic.q.0.iter_mut().filter(|x| x.0 == i64::from(e)) {
        q.1.retain(|&x| x != c as i64);
    }
    let v = &mut s.sim.V;
    v.edge.data[c] = -1;
    v.state.data[c] = V_OFFROAD;
    v.ox.data[c] = v.x.data[c] + 10_000.0;
    v.oy.data[c] = v.y.data[c];
    v.fuel.data[c] = 0.05;
    v.engine.data[c] = true;
    for x in v.route.0.iter_mut().filter(|x| x.0 == c as i64) {
        x.1.clear();
    }
    let (x0, y0) = (v.x.data[c], v.y.data[c]);
    let mut r = attached(s, &native);
    let reps = run_checked(&mut r, 1);
    let v = &r.sim().V;
    let gone = f64::from(v.x.data[c] - x0).hypot(f64::from(v.y.data[c] - y0));
    // 0.05 litres at twice the road burn (car 0.08, pickup 0.12, other 0.35 litres a km)
    let burn = [0.08, 0.12, 0.35][(v.kind.data[c].max(0) as usize).min(2)] * 2.0;
    let range = 0.05 * 1000.0 / burn;
    assert!((gone - range).abs() < 1.0, "went {gone:.0} m on 0.05 litres (range {range:.0} m)");
    assert_eq!(v.fuel.data[c], 0.0);
    assert!(!v.engine.data[c], "the engine still runs");
    assert_eq!(events(&reps, "out_of_fuel").len(), 1);
    let at = (v.x.data[c], v.y.data[c]);
    let reps = run_checked(&mut r, 3);
    let v = &r.sim().V;
    assert_eq!((v.x.data[c], v.y.data[c]), at, "drove on an empty tank");
    assert_eq!(v.speed.data[c], 0.0);
    assert_eq!(v.fuel.data[c], 0.0);
    assert!(events(&reps, "out_of_fuel").is_empty(), "ran dry again");
    assert_eq!((r.sim().H.x.data[p], r.sim().H.y.data[p]), at, "the driver is not in the car");
}
