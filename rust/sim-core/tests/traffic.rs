//! C4e.2: cars on the roads on the native small-county start. Expected outcomes come from what
//! drivers could know and do (docs/rust-migration-priorities.md), not from Python's draws. Each
//! scenario runs whole partial ticks through the traffic stage and checks the invariants after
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

const V_PARKED: i8 = 0;
const V_MOVING: i8 = 1;
const V_STUCK: i8 = 2;
const V_OFFROAD: i8 = 3;
const V_ABANDONED: i8 = 4;
const V_CRASHED: i8 = 5;
const M_INSIDE: i8 = 0;
const M_WALK: i8 = 1;
const M_VEHICLE: i8 = 2;
const M_ESCAPED: i8 = 3;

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
/// think again; what it does to them is counted as deferred work. Resumes exactly after a wreck.
#[test]
fn a_wreck_blocks_the_road() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "traffic.crash_base=0.05"]);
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
        "crashes {} deferred deaths {} injuries {}",
        crashes.len(),
        deferred(&reps, "traffic.crash_death"),
        deferred(&reps, "traffic.crash_injury")
    );
    assert!(!crashes.is_empty(), "no wreck");
    let st = r.sim();
    for c in crashes {
        let v = c["v"].as_u64().unwrap() as usize;
        assert_eq!(st.V.state.data[v], V_CRASHED);
        let e = st.V.edge.data[v] as usize;
        assert!(st.traffic.blocked.data[e] && st.router.blocked.data[e], "the wreck does not block its road");
    }
    assert_eq!(
        r.sim().counters.0.iter().find(|x| x.0 == "crashes").map_or(0, |x| x.1),
        events(&reps, "crash").len() as i64
    );
    // what the wrecks did to their riders waits for outcomes: everyone is still alive, and the
    // wrecks' riders are still in their cars
    assert!(r.sim().H.alive.data.iter().all(|&a| a), "someone died before outcomes exist");
    let in_wrecks: usize =
        r.sim().V.occ.0.iter().filter(|x| r.sim().V.state.data[x.0 as usize] == V_CRASHED).map(|x| x.1.len()).sum();
    let outcomes = deferred(&reps, "traffic.crash_death") + deferred(&reps, "traffic.crash_injury");
    eprintln!("riders still in wrecks {in_wrecks}, outcomes deferred {outcomes}");
    // resumes exactly with wrecks on the road
    let k = reps.iter().position(|x| x.events.iter().any(|e| e.contains("\"crash\""))).unwrap_or(0) as i64;
    resumes_exactly(&s, &native, (k / 9).clamp(3, 25));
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
