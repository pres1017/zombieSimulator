//! C4c: ordinary routines, sleep and wake, and the start of trips, on the native start with its
//! weekly plans (the companion). Expected outcomes are the plans' own: who should be where, with
//! whom, at what time; not the Python engine's generic workday. The CLI checks (companion
//! resolution, refusals, trace on/off) are in tests/test_phase3_c4c.py.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::cast::{self, CastProfile, Scenario};
use sim_core::pop::sched::{self, SchedProfile};
use sim_core::pop::{self, NameTables, Profile};
use sim_core::start;
use sim_core::state::Snapshot;
use sim_core::tick::routine::{seats, Loc, Plans, FETCH_M, MIN_FUEL, WALK_MAX_M};
use sim_core::tick::{Run, StageReport};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The small county's start with these overrides (an ordinary week: no outbreak) and its
/// companion, as `zsim start -o --native` writes them.
fn start_with(sets: &[&str]) -> (Snapshot, Vec<u8>) {
    let mut sets: Vec<String> = sets.iter().map(|s| s.to_string()).collect();
    sets.push("run.outbreak=false".into());
    start_from("configs/small.yaml", &sets)
}

/// A start from `config` with these overrides, and its companion.
fn start_from(config: &str, sets: &[String]) -> (Snapshot, Vec<u8>) {
    let st = stage::run(&root(), Some(Path::new(config)), sets).unwrap();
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

fn change(reps: &[StageReport], tick: i64, key: &str) -> u64 {
    reps.iter()
        .filter(|r| r.tick == tick && r.stage == "routine")
        .flat_map(|r| r.changes.iter())
        .filter_map(|c| c.strip_prefix(&format!("routine.{key}: ")))
        .map(|n| n.parse::<u64>().unwrap())
        .sum()
}

const ADULT: i16 = 18;

/// Where everyone is is consistent: inside one building or on the road, never both; occupancy
/// counts the people inside; a traveler is at neither end; a driver drives a car of their own
/// household, one driver per car; a passenger rides in the car of the adult they travel with;
/// no child who needs supervision is somewhere without an adult.
fn consistent(r: &mut Run) {
    consistent_since(r, None)
}

/// Where everyone was before a tick: who was on a routine trip, and in which building.
struct Before {
    traveling: Vec<bool>,
    b: Vec<i32>,
}

/// [`consistent`], given where everyone was before this tick. With no movement stage, trips
/// never end: a teenager who left by day with an older sibling is still on the road at 21:00,
/// and a parent who left at 07:00 is not home when the nights rule starts to want an adult
/// with their 13-year-old. What the routine stage answers for is that nobody *leaves* a child
/// alone and no trip *starts* without the adult it needs; under-12s need an adult at any time,
/// so for them both checks hold whatever the tick.
fn consistent_since(r: &mut Run, before: Option<&Before>) {
    let plans_hh: Vec<u32> = r.plans().unwrap().pop.people.iter().map(|p| p.household).collect();
    let tick = r.sim().tick;
    let sup: Vec<bool> = {
        let pl = r.plans().unwrap();
        let sp = SchedProfile::default();
        let m = pl.native.week_minute_at(tick);
        pl.pop.people.iter().map(|p| sched::needs_supervision(&sp, p.age, m)).collect()
    };
    let s = r.sim();
    let h = &s.H;
    let n = h.n as usize;
    let mut occ = vec![0i32; s.world.n_b as usize];
    let mut drivers: BTreeMap<i32, usize> = BTreeMap::new();
    let mut adults_at: BTreeSet<i32> = BTreeSet::new();
    for p in 0..n {
        if !h.alive.data[p] {
            continue;
        }
        let inside = h.mode.data[p] == 0;
        assert_eq!(inside, h.b.data[p] >= 0, "person {p}: mode {} with building {}", h.mode.data[p], h.b.data[p]);
        if inside {
            occ[h.b.data[p] as usize] += 1;
            assert!(!h.moving.data[p], "person {p} is inside and moving");
            if h.age.data[p] >= ADULT {
                adults_at.insert(h.b.data[p]);
            }
        }
        let traveling = h.moving.data[p] && s.actions.commute.data[p];
        if traveling {
            assert_eq!(h.b.data[p], -1, "a traveler is counted at a building");
            let tow = s.actions.tow.data[p];
            let v = h.rode.data[p];
            if tow >= 0 {
                let a = tow as usize;
                assert!(h.moving.data[a] && s.actions.commute.data[a], "{p} travels with {a}, who is not traveling");
                let new = before.is_none_or(|b| !b.traveling[p]) || h.age.data[p] < 12;
                assert!(h.age.data[a] >= ADULT || !sup[p] || !new, "{p} travels with {a}, not an adult");
                assert_eq!(v, h.rode.data[a], "{p} rides in another vehicle than {a}");
            } else if v >= 0 {
                assert_eq!(s.V.hh.data[v as usize], plans_hh[p] as i32, "{p} drives another household's car");
                assert!(drivers.insert(v, p).is_none(), "two drivers for car {v}");
            }
        }
    }
    assert_eq!(occ, s.b_occ.data, "occupancy is the count of the people inside");
    // no car carries more than its seats, and none sets off without fuel
    let mut riders: BTreeMap<i32, usize> = BTreeMap::new();
    for p in 0..n {
        if h.alive.data[p] && h.moving.data[p] && s.actions.commute.data[p] && h.rode.data[p] >= 0 {
            *riders.entry(h.rode.data[p]).or_insert(0) += 1;
        }
    }
    for (&v, &k) in &riders {
        let cap = seats(s.V.kind.data[v as usize]);
        assert!(k <= cap, "car {v}: {k} riders, {cap} seats");
        assert!(s.V.fuel.data[v as usize] >= MIN_FUEL, "car {v} set off without fuel");
    }
    // nobody aware is on a routine trip they did not start before they knew
    for p in 0..n {
        if h.alive.data[p] && h.moving.data[p] && s.actions.commute.data[p] && h.aware.data[p] {
            assert!(h.aware_tick.data[p] >= 0, "aware traveler {p}");
        }
    }
    // nobody sets off on foot for a place more than WALK_MAX_M away, or FETCH_M if it is home or where
    // a child of theirs waits (no movement stage runs in
    // these tests, so a traveler is still where they set off); 0.01 m covers the f32 storage of
    // positions, the check itself being made in f64
    for p in 0..n {
        if h.alive.data[p] && h.moving.data[p] && s.actions.commute.data[p] && h.rode.data[p] < 0 {
            let d = f64::from(h.dest_x.data[p] - h.x.data[p]).hypot(f64::from(h.dest_y.data[p] - h.y.data[p]));
            // (whoever is led goes as far as the one who leads)
            let a = if s.actions.tow.data[p] >= 0 { s.actions.tow.data[p] as usize } else { p };
            let to = h.target_b.data[a];
            let theirs = |&k: &i64| h.age.data[k as usize] < 16 && h.b.data[k as usize] == to;
            let far = to == h.home.data[a] || to >= 0 && h.hh_members[h.hh.data[a] as usize].iter().any(theirs);
            let most = if far { FETCH_M } else { WALK_MAX_M };
            assert!(d <= most + 0.01, "{p} walks {d:.0} m to {to}");
        }
    }
    // who looks after a child: any adult present at a school, a centre or a hospital; at a
    // home, an adult of their household or a carer their plan names (never a neighbour)
    let pl = r.plans().unwrap();
    let adults_in = |b: &[i32]| -> BTreeMap<i32, Vec<usize>> {
        let mut m: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
        for o in 0..n {
            if h.alive.data[o] && h.age.data[o] >= ADULT && b[o] >= 0 {
                m.entry(b[o]).or_default().push(o);
            }
        }
        m
    };
    let now = adults_in(&h.b.data);
    let then = before.map(|bf| adults_in(&bf.b));
    let covered = |m: &BTreeMap<i32, Vec<usize>>, p: usize, b: i32| {
        m.get(&b).is_some_and(|v| {
            !pl.is_home(b) || v.iter().any(|&o| (1..=2).any(|d| pl.responsible_for(o, p, tick - d + 1)))
        })
    };
    for p in 0..n {
        let b = h.b.data[p];
        if h.alive.data[p] && sup[p] && h.mode.data[p] == 0 && !covered(&now, p, b) {
            let left_this_tick = then.as_ref().is_none_or(|m| covered(m, p, b));
            // alone only when nobody left them: a 12-15-year-old the nights rule now covers,
            // whose adults set off earlier and are still on the road
            assert!(!left_this_tick && h.age.data[p] >= 12, "child {p} without their adults in building {b}");
        }
    }
    let _ = adults_at;
}

/// Monday 06:30 to 08:30: everyone with a plan away from home sets off when their block begins.
#[test]
fn an_ordinary_school_and_work_morning() {
    let (snap, native) = start_with(&MONDAY_0630);
    let mut r = attached(snap, &native);
    consistent(&mut r);
    let mut reps: Vec<StageReport> = vec![];
    for _ in 0..24 {
        reps.extend(r.run_ticks(1, "routine").unwrap());
        consistent(&mut r);
    }
    // 07:00 is tick 6: the first wave
    assert!(change(&reps, 6, "departed_driving") > 0);
    assert!(change(&reps, 6, "woke") > 0, "people wake at 06:00-07:00 by their own nights");
    assert_eq!(change(&reps, 1, "departed_driving") + change(&reps, 1, "departed_walking"), 0, "06:35: nobody due");
    assert!(change(&reps, 15, "children_escorted") > 0, "07:45: children go to school with an adult");
    // every adult on a routine trip is going where their plan says, or taking a child there
    let pl = r.plans().unwrap();
    let s = r.sim();
    let h = &s.H;
    let tick = s.tick;
    let mut trips = 0;
    for p in 0..h.n as usize {
        if !(h.moving.data[p] && s.actions.commute.data[p]) || s.actions.tow.data[p] >= 0 {
            continue;
        }
        trips += 1;
        let target = h.target_b.data[p];
        let own = match pl.want(p, tick).0 {
            Loc::In(b) => b,
            Loc::Road => -1,
        };
        let towed: Vec<i32> =
            (0..h.n as usize).filter(|&k| s.actions.tow.data[k] == p as i32).map(|k| h.target_b.data[k]).collect();
        // a plan may have moved on since they left (a short block), never to nowhere
        let planned_some_time = (tick - 24..=tick).any(|t| match pl.want(p, t).0 {
            Loc::In(b) => b == target,
            Loc::Road => target == -1,
        });
        // or fetching a child from where the child is
        let fetching = events(&reps, "fetch_child").iter().any(|e| e["a"] == p as i64 && e["bld"] == target);
        assert!(target == own || towed.contains(&target) || planned_some_time || fetching, "{p} heads for {target}");
    }
    assert!(trips > 100, "{trips} trips");
    // nobody is put back to bed by the routine in the morning, and nobody is asleep on a trip
    for p in 0..h.n as usize {
        if h.moving.data[p] {
            assert!(!h.asleep.data[p], "{p} asleep while traveling");
        }
    }
}

/// Two adults of one household whose plans both take them out at 07:00: the one who knows of
/// the outbreak is left to their own decisions, the other goes to work.
#[test]
fn an_aware_resident_stays_beside_an_unaware_one() {
    let (snap, native) = start_with(&MONDAY_0630);
    let mut r = attached(snap, &native);
    let pl = r.plans().unwrap();
    let h = &r.sim().H;
    let pair = pl
        .pop
        .households
        .iter()
        .find_map(|hh| {
            let leave: Vec<usize> = hh
                .members
                .iter()
                .map(|&m| m as usize)
                .filter(|&m| {
                    h.age.data[m] >= ADULT
                        && h.b.data[m] == hh.home
                        && pl.licensed[m]
                        && matches!(pl.want(m, 6).0, Loc::In(b) if b != hh.home)
                        && pl.want(m, 5).0 == Loc::In(hh.home)
                })
                .collect();
            let kids = hh.members.iter().any(|&m| h.age.data[m as usize] < 16);
            (leave.len() >= 2 && !kids).then(|| (leave[0], leave[1]))
        })
        .expect("a household of two commuters");
    let (aw, un) = pair;
    r.snap.sim.H.aware.data[aw] = true;
    r.snap.sim.H.aware_tick.data[aw] = 0;
    r.run_ticks(7, "routine").unwrap();
    let h = &r.sim().H;
    assert_eq!(h.b.data[aw], pl_home(&r, aw), "the aware one is left to decide");
    assert!(h.b.data[un] != pl_home(&r, un), "the unaware one went to work");
    consistent(&mut r);
}

fn pl_home(r: &Run, p: usize) -> i32 {
    r.plans().unwrap().pop.people[p].home
}

/// A child whose plan takes them to school leaves with the adult responsible for them at home,
/// in the same car, to the school; the carer named by the plan changes from the household to
/// the school only when the child gets there.
#[test]
fn a_child_goes_to_school_with_their_carer() {
    let (snap, native) = start_with(&MONDAY_0630);
    let mut r = attached(snap, &native);
    let mut seen = 0;
    let mut first = BTreeSet::new();
    for _ in 0..24 {
        r.run_ticks(1, "routine").unwrap();
        let tick = r.sim().tick - 1;
        let pl = r.plans().unwrap();
        let s = r.sim();
        let h = &s.H;
        for p in 0..h.n as usize {
            let a = s.actions.tow.data[p];
            if a < 0 || h.age.data[p] >= 12 || !first.insert(p) {
                continue;
            }
            let a = a as usize;
            // the adult is of the household or the carer the plan named a moment before
            let named = [pl.carer_at(p, tick - 1).map(|x| x.0), pl.carer_at(p, tick).map(|x| x.0)];
            let same_hh = pl.pop.people[a].household == pl.pop.people[p].household;
            assert!(same_hh || named.contains(&Some(a)), "child {p} left with {a}, neither household nor carer");
            assert!(h.age.data[a] >= ADULT);
            assert_eq!(h.rode.data[p], h.rode.data[a]);
            seen += 1;
        }
    }
    assert!(seen > 0);
}

/// A hospital stay ends: the patient is discharged at the stay's end and goes home; a week
/// later, at the time of the admission, nobody sends them back to the hospital.
#[test]
fn discharge_and_the_same_time_next_week() {
    let (snap, native) = start_with(&MONDAY_0630);
    let mut r = attached(snap, &native);
    let pl = r.plans().unwrap();
    let st = *pl
        .native
        .stays
        .iter()
        .find(|s| {
            s.discharged > 1
                && !r.sim().H.infected.data[s.person as usize]
                && pl.pop.people[s.person as usize].age >= ADULT as u16
        })
        .expect("an adult hospital stay that ends after the start");
    let p = st.person as usize;
    let home = pl.pop.people[p].home;
    assert!(r.sim().H.patient.data[p]);
    r.snap.sim.tick = st.discharged - 1;
    let reps = r.run_ticks(2, "routine").unwrap();
    let ev = events(&reps, "discharged");
    assert!(ev.iter().any(|e| e["a"] == p as i64), "discharged: {ev:?}");
    let h = &r.sim().H;
    assert!(!h.patient.data[p]);
    let plan_now = r.plans().unwrap().want(p, r.sim().tick - 1).0;
    // they leave, unless the plan keeps them there (they work there) or they have no way to go
    // (no car of theirs at the hospital and too far to walk: recorded, never invented)
    let stuck = events(&reps, "routine_no_ride").iter().any(|e| e["a"] == p as i64)
        || reps.iter().any(|x| x.changes.iter().any(|c| c.starts_with("routine.no_ride")));
    assert!(
        h.b.data[p] != st.building || plan_now == Loc::In(st.building) || stuck,
        "{p} still in the hospital with no reason (plan {plan_now:?})"
    );
    // a week after admission (in ticks of the week), at home: the plan does not say hospital
    let week = (7 * 1440) as f64 / r.sim().dt_min;
    let t = st.admitted + week as i64;
    assert!(t > st.discharged);
    let (want, src) = r.plans().unwrap().want(p, t);
    assert!(
        want != Loc::In(st.building) || src != sim_core::start::week::Source::Stay,
        "the stay recurs: {want:?} {src:?}"
    );
    let s = &mut r.snap.sim;
    s.tick = t - 1;
    s.H.b.data[p] = home;
    s.H.mode.data[p] = 0;
    s.H.moving.data[p] = false;
    s.H.target_b.data[p] = -1;
    s.actions.tow.data[p] = -1;
    r.run_ticks(1, "routine").unwrap();
    let h = &r.sim().H;
    assert!(h.target_b.data[p] != st.building || want == Loc::In(st.building), "sent back to hospital");
    assert!(!h.patient.data[p]);
}

/// Sunday 22:00 to Monday 01:00: adults at home fall asleep when their night begins; nobody
/// wakes or sets off at midnight or as the week rolls over (minute 10079 -> 0).
#[test]
fn midnight_and_the_week_rollover() {
    let (snap, native) = start_with(&["run.start_day_of_week=6", "run.start_hour=22"]);
    let mut r = attached(snap, &native);
    let reps = r.run_ticks(36, "routine").unwrap();
    let pl = r.plans().unwrap();
    assert_eq!(pl.native.week_minute_at(23), 7 * 1440 - 5);
    assert_eq!(pl.native.week_minute_at(24), 0);
    // adults' nights begin after 22:30 (tick 7, 22:35); young children's at 20:00
    assert!(change(&reps, 7, "fell_asleep") > 0, "22:35: adults go to bed");
    for t in 20..36 {
        assert_eq!(change(&reps, t, "woke"), 0, "tick {t}: woke at night");
    }
    // only people with plans that start in the night leave (night shifts); nobody's plan
    // changes at the week boundary itself
    let movers: u64 = ["departed_driving", "departed_walking", "departed_riding_along", "arrived_short_hop"]
        .iter()
        .map(|k| change(&reps, 24, k))
        .sum();
    let starting: usize = (0..r.sim().H.n as usize).filter(|&p| pl.want(p, 24).0 != pl.want(p, 23).0).count();
    assert!(movers as usize <= starting, "{movers} set off at midnight, {starting} plans changed");
    consistent(&mut r);
}

/// 10-minute ticks: the same people set off at 07:00 as with 5-minute ticks.
#[test]
fn a_ten_minute_tick_follows_the_same_clock() {
    let movers = |sets: &[&str], ticks: i64| -> BTreeSet<usize> {
        let (snap, native) = start_with(sets);
        let mut r = attached(snap, &native);
        r.run_ticks(ticks, "routine").unwrap();
        let s = r.sim();
        (0..s.H.n as usize).filter(|&p| s.H.moving.data[p] || s.H.b.data[p] != s.H.home.data[p]).collect()
    };
    let five = movers(&MONDAY_0630, 7); // ticks 0..=6: 06:30..07:00
    let ten = movers(&[MONDAY_0630[0], MONDAY_0630[1], "run.tick_minutes=10"], 4); // 06:30..07:00
    assert!(!five.is_empty());
    assert_eq!(five, ten, "who is away from home by 07:00 does not depend on the tick length");
}

/// Island residents whose plan is on the mainland: no road; they stay, and it is logged once.
#[test]
fn an_unreachable_destination_is_not_reached() {
    let (snap, native) = start_with(&MONDAY_0630);
    let mut r = attached(snap, &native);
    let reps = r.run_ticks(24, "routine").unwrap();
    let ev = events(&reps, "routine_unreachable");
    assert!(!ev.is_empty(), "the small county has island households with mainland plans");
    let mut once = BTreeSet::new();
    for e in &ev {
        assert_eq!(e["why"], "water");
        let p = e["a"].as_u64().unwrap() as usize;
        assert!(once.insert((p, e["t"].as_i64().unwrap())), "logged twice in a tick");
        let h = &r.sim().H;
        assert!(h.b.data[p] == e["from"].as_i64().unwrap() as i32, "{p} reached the unreachable");
    }
}

/// Save at 07:20 (after the first wave left, with trips pending), reload, re-attach, go on:
/// the same as one run, state and events.
#[test]
fn resume_across_departures_is_exact() {
    let (snap, native) = start_with(&MONDAY_0630);
    let mut a = attached(snap.clone(), &native);
    let ra = a.run_ticks(24, "routine").unwrap();
    let mut b = attached(snap, &native);
    let mut rb = b.run_ticks(10, "routine").unwrap();
    let bytes = b.snapshot().encode("t").unwrap();
    let fx = sim_core::fixture::Fixture::parse(bytes).unwrap();
    let mut c = Run::new(Snapshot::from_fixture(&fx).unwrap()).unwrap();
    assert!(c.plans_link().is_some(), "the save names its plans");
    c.attach_plans(Plans::read(native.clone(), "test.native.zsfx").unwrap()).unwrap();
    rb.extend(c.run_ticks(14, "routine").unwrap());
    assert!(c.sim() == a.sim(), "resumed state differs");
    assert_eq!(ra, rb);
    assert_eq!(a.snapshot().meta.events, c.snapshot().meta.events);
}

/// The plans belong to one start: another start's companion is refused, a native run without
/// plans is refused, and a legacy snapshot records that its routines are unknown.
#[test]
fn plans_must_belong_to_the_run() {
    let (snap, native) = start_with(&MONDAY_0630);
    let (_, other) = start_with(&[MONDAY_0630[0], MONDAY_0630[1], "run.seed=2"]);
    let mut r = Run::new(snap.clone()).unwrap();
    let e = r.attach_plans(Plans::read(other, "other.native.zsfx").unwrap()).unwrap_err();
    assert!(e.to_string().contains("another start"), "{e}");
    let mut r = Run::new(snap.clone()).unwrap();
    let e = r.run_ticks(1, "routine").unwrap_err();
    assert!(e.to_string().contains("weekly plans"), "{e}");
    // a legacy snapshot: no start identity
    let mut legacy = snap;
    if let serde_json::Value::Object(m) = &mut legacy.meta.provenance {
        m.remove("start_version");
        m.remove("start_key");
    }
    let mut r = Run::new(legacy).unwrap();
    let reps = r.run_ticks(3, "routine").unwrap();
    assert_eq!(r.deferred.get("routine_plans_unknown"), Some(&3));
    assert!(reps.iter().all(|x| x.stage != "routine" || x.changes.iter().all(|c| c.contains("deferred"))));
    let _ = native;
}

fn run_checked(r: &mut Run, ticks: i64) -> Vec<StageReport> {
    let mut reps = vec![];
    for _ in 0..ticks {
        let before = {
            let s = r.sim();
            let n = s.H.n as usize;
            Before {
                traveling: (0..n).map(|p| s.H.moving.data[p] && s.actions.commute.data[p]).collect(),
                b: s.H.b.data.clone(),
            }
        };
        reps.extend(r.run_ticks(1, "routine").unwrap());
        consistent_since(r, Some(&before));
    }
    reps
}

/// Review case: the 4-year-old's centre is made unreachable (an island); the parent was about to
/// take the 9-year-old to school. Nobody leaves a child who needs supervision without an adult:
/// the whole party waits. Checked after every tick, and across a resume.
#[test]
fn a_failed_sibling_trip_keeps_the_party_together() {
    let (snap, native) = start_with(&MONDAY_0630);
    let mut r = attached(snap.clone(), &native);
    // the household with a 4-year-old bound for a centre while a sibling goes to school at 07:00
    let pl = r.plans().unwrap();
    let mut found = None;
    for hh in &pl.pop.households {
        let kids: Vec<usize> = hh.members.iter().map(|&m| m as usize).filter(|&m| pl.pop.people[m].age < 12).collect();
        let adults = hh.members.iter().filter(|&&m| pl.pop.people[m as usize].age >= 18).count();
        if adults != 1 || kids.len() < 2 {
            continue;
        }
        let dest: Vec<(usize, i32)> = kids
            .iter()
            .filter_map(|&k| match pl.want(k, 6).0 {
                Loc::In(b) if b != hh.home && pl.want(k, 5).0 == Loc::In(hh.home) => Some((k, b)),
                _ => None,
            })
            .collect();
        if dest.len() >= 2 && dest[0].1 != dest[1].1 && r.sim().H.b.data[kids[0]] == hh.home {
            found = Some(dest[1].1);
            break;
        }
    }
    let island = found.expect("a single-adult household with two children leaving for two places at 07:00");
    r.snap.sim.world.b.island.data[island as usize] = true;
    let mut cut = r.snapshot().clone();
    cut.sim.world.b.island.data[island as usize] = true;
    let reps = run_checked(&mut r, 12);
    assert!(!events(&reps, "routine_unreachable").is_empty());
    // resumed half way: still nobody alone
    let mut s = attached(cut, &native);
    run_checked(&mut s, 6);
    let bytes = s.snapshot().encode("t").unwrap();
    let fx = sim_core::fixture::Fixture::parse(bytes).unwrap();
    let mut t = attached(Snapshot::from_fixture(&fx).unwrap(), &native);
    run_checked(&mut t, 6);
    let _ = snap;
}

/// Seats: with every vehicle a two-seater, a car never carries more than two; with three seats,
/// some car is exactly full; with no fuel, nobody drives. Reservations made before a save hold
/// after the resume (checked by `consistent`).
#[test]
fn cars_have_seats_and_need_fuel() {
    let (snap, native) = start_with(&MONDAY_0630);
    for kind in [2i8, 1] {
        let mut s = snap.clone();
        s.sim.V.kind.data.iter_mut().for_each(|k| *k = kind);
        let mut r = attached(s, &native);
        run_checked(&mut r, 10);
        let bytes = r.snapshot().encode("t").unwrap();
        let fx = sim_core::fixture::Fixture::parse(bytes).unwrap();
        let mut r = attached(Snapshot::from_fixture(&fx).unwrap(), &native);
        run_checked(&mut r, 14);
        let h = &r.sim().H;
        let mut riders: BTreeMap<i32, usize> = BTreeMap::new();
        for p in 0..h.n as usize {
            if h.moving.data[p] && h.rode.data[p] >= 0 {
                *riders.entry(h.rode.data[p]).or_insert(0) += 1;
            }
        }
        let full = riders.values().filter(|&&k| k == seats(kind)).count();
        assert!(full > 0, "kind {kind}: no car filled to its {} seats", seats(kind));
    }
    let mut s = snap;
    s.sim.V.fuel.data.iter_mut().for_each(|f| *f = 0.0);
    let mut r = attached(s, &native);
    let reps = run_checked(&mut r, 24);
    let h = &r.sim().H;
    assert!((0..h.n as usize).all(|p| !(h.moving.data[p] && h.rode.data[p] >= 0)), "a car set off with no fuel");
    assert!((0..24).all(|t| change(&reps, t, "departed_driving") == 0));
}

/// Children routines do not move (aware, or unable to walk with no car) are never put on a trip,
/// as the one going or as a sibling; nobody is left without an adult because of them.
#[test]
fn aware_and_immobile_children_are_not_taken_on_routine_trips() {
    let (snap, native) = start_with(&MONDAY_0630);
    let mut s = snap.clone();
    s.sim.V.fuel.data.iter_mut().for_each(|f| *f = 0.0);
    let n = s.sim.H.n as usize;
    let kids: Vec<usize> = (0..n).filter(|&p| s.sim.H.age.data[p] < 12).collect();
    let (immobile, aware): (Vec<usize>, Vec<usize>) = kids.iter().partition(|&&p| p % 2 == 0);
    for &p in &immobile {
        s.sim.H.mobile.data[p] = false;
    }
    for &p in &aware {
        s.sim.H.aware.data[p] = true;
        s.sim.H.aware_tick.data[p] = 0;
    }
    let start: Vec<i32> = kids.iter().map(|&p| s.sim.H.b.data[p]).collect();
    let mut r = attached(s, &native);
    run_checked(&mut r, 24);
    let h = &r.sim().H;
    for (i, &p) in kids.iter().enumerate() {
        assert!(!h.moving.data[p], "child {p} (immobile or aware) set off");
        assert_eq!(h.b.data[p], start[i], "child {p} (immobile or aware) changed place");
    }
}

/// Review case: a child who cannot walk, going with their adult to a place under 150 m away,
/// with no usable car: the short hop is on foot, so neither leaves (the child stays home with
/// the adult). A child who can walk, the control, arrives at once.
#[test]
fn an_immobile_child_does_not_hop() {
    let (snap, native) = start_with(&MONDAY_0630);
    let r = attached(snap.clone(), &native);
    let pl = r.plans().unwrap();
    let h = &r.sim().H;
    // one adult and one young child at home; the child's plan moves at 07:00 (tick 6)
    let (adult, child, home, dest) = pl
        .pop
        .households
        .iter()
        .find_map(|hh| {
            let m: Vec<usize> = hh.members.iter().map(|&m| m as usize).collect();
            let kids: Vec<usize> = m.iter().copied().filter(|&k| pl.pop.people[k].age < 12).collect();
            let adults: Vec<usize> = m.iter().copied().filter(|&k| pl.pop.people[k].age >= 18).collect();
            if kids.len() != 1 || adults.is_empty() || m.len() != kids.len() + adults.len() {
                return None;
            }
            let k = kids[0];
            let all_home = m.iter().all(|&x| h.b.data[x] == hh.home && !h.patient.data[x]);
            match (pl.want(k, 5).0, pl.want(k, 6).0) {
                (Loc::In(a), Loc::In(b)) if a == hh.home && b != hh.home && all_home => {
                    Some((adults[0], k, hh.home, b))
                }
                _ => None,
            }
        })
        .expect("a one-child household whose child leaves home at 07:00");
    let near = |mut s: Snapshot, mobile: bool| -> Run {
        let w = &mut s.sim.world.b;
        w.x.data[dest as usize] = w.x.data[home as usize] + 60.0;
        w.y.data[dest as usize] = w.y.data[home as usize];
        w.island.data[dest as usize] = w.island.data[home as usize];
        s.sim.V.fuel.data.iter_mut().for_each(|f| *f = 0.0);
        s.sim.H.mobile.data[child] = mobile;
        attached(s, &native)
    };
    let mut r = near(snap.clone(), false);
    run_checked(&mut r, 7);
    let h = &r.sim().H;
    assert_eq!(h.b.data[child], home, "the child who cannot walk stays home");
    assert!(!h.moving.data[child]);
    let with = (0..h.n as usize).any(|o| h.age.data[o] >= ADULT && h.b.data[o] == home && h.mode.data[o] == 0);
    assert!(with, "an adult stays with them");
    let _ = adult;
    let mut r = near(snap, true);
    run_checked(&mut r, 7);
    assert_eq!(r.sim().H.b.data[child], dest, "the control walks the 60 m and arrives");
}

/// Review case (round 3): with no usable car, an adult whose trip with the far child fails must
/// not take that child (or a sibling going there) along on a nearer sibling's walk. Two children
/// of one household leave home at the same tick for different places: one 300 m away, the other
/// at 4.9 km (walkable: both go, each to their own place) or 5.1 km (not: that child stays home
/// with an adult; nobody walks over 5 km). Both children in each role; checked right after the
/// tick, and a resume across it gives the same state and events.
#[test]
fn a_near_sibling_does_not_take_a_far_one_on_foot() {
    let (snap, native) = start_with(&MONDAY_0630);
    let r = attached(snap.clone(), &native);
    let pl = r.plans().unwrap();
    let h = &r.sim().H;
    let sp = SchedProfile::default();
    // a household whose children who need supervision all leave home at tick `t`, for two
    // different places between them; everyone is at home at the start
    let (kids, home, wants, places, t) = (1..12)
        .find_map(|t| {
            let m = pl.native.week_minute_at(t);
            pl.pop.households.iter().find_map(|hh| {
                let mem: Vec<usize> = hh.members.iter().map(|&m| m as usize).collect();
                let kids: Vec<usize> =
                    mem.iter().copied().filter(|&k| sched::needs_supervision(&sp, pl.pop.people[k].age, m)).collect();
                if kids.len() < 2 || !mem.iter().all(|&x| h.b.data[x] == hh.home && !h.patient.data[x]) {
                    return None;
                }
                let w: Vec<i32> = kids
                    .iter()
                    .filter_map(|&k| match (pl.want(k, t - 1).0, pl.want(k, t).0) {
                        (Loc::In(a), Loc::In(b)) if a == hh.home && b != hh.home => Some(b),
                        _ => None,
                    })
                    .collect();
                let places: BTreeSet<i32> = w.iter().copied().collect();
                (w.len() == kids.len() && places.len() == 2)
                    .then(|| (kids.clone(), hh.home, w, places.into_iter().collect::<Vec<i32>>(), t))
            })
        })
        .expect("a household whose children leave home for two places at once");
    let members = pl.pop.households[pl.pop.people[kids[0]].household as usize].members.clone();
    for far_m in [4900.0f32, 5100.0] {
        // each of the two places in the far role
        for far in [0usize, 1] {
            let (far_b, near_b) = (places[far], places[1 - far]);
            let mut s = snap.clone();
            {
                let (hx, hy) = (s.sim.H.x.data[kids[0]], s.sim.H.y.data[kids[0]]);
                let w = &mut s.sim.world.b;
                for (b, dx) in [(near_b, 300.0f32), (far_b, far_m)] {
                    w.x.data[b as usize] = hx + dx;
                    w.y.data[b as usize] = hy;
                    w.island.data[b as usize] = w.island.data[home as usize];
                }
                s.sim.V.fuel.data.iter_mut().for_each(|f| *f = 0.0);
            }
            let case = format!("children {kids:?} to {wants:?}, {far_b} at {far_m} m");
            let mut r = attached(s.clone(), &native);
            let mut reps = run_checked(&mut r, t);
            let before: Vec<i32> = kids.iter().map(|&k| r.sim().H.b.data[k]).collect();
            assert!(before.iter().all(|&b| b == home), "{case}: all at home before");
            // resume just before the tick: the same state and events after it
            let bytes = r.snapshot().encode("t").unwrap();
            let fx = sim_core::fixture::Fixture::parse(bytes).unwrap();
            let mut resumed = attached(Snapshot::from_fixture(&fx).unwrap(), &native);
            let tick = run_checked(&mut r, 1);
            assert_eq!(run_checked(&mut resumed, 1), tick, "{case}: resumed tick differs");
            assert!(resumed.sim() == r.sim(), "{case}: resumed state differs");
            reps.extend(tick.clone());
            let sim = r.sim();
            let h = &sim.H;
            // this household's events only (the two places are schools others go to as well)
            let ours = |v: &serde_json::Value| {
                ["a", "by"].iter().any(|f| v[f].as_i64().is_some_and(|x| members.contains(&(x as u32))))
            };
            let escorts: Vec<_> = events(&tick, "escort").into_iter().filter(|e| ours(e)).collect();
            let to = |v: &serde_json::Value| v["to"].as_i64().unwrap_or(-9) as i32;
            if far_m < WALK_MAX_M as f32 {
                for (i, &k) in kids.iter().enumerate() {
                    assert!(h.moving.data[k] && h.rode.data[k] < 0, "{case}: {k} walks");
                    assert_eq!(h.target_b.data[k], wants[i], "{case}: {k} goes to their own place");
                    let a = sim.actions.tow.data[k];
                    assert!(a >= 0 && h.age.data[a as usize] >= ADULT, "{case}: {k} goes with an adult");
                    assert!(escorts.iter().any(|e| e["a"] == k as i64 && to(e) == wants[i]), "{case}: escort {k}");
                }
            } else {
                assert!(escorts.iter().all(|e| to(e) != far_b), "{case}: nobody is escorted to the far place");
                let no_ride: Vec<_> = events(&tick, "routine_no_ride").into_iter().filter(|e| ours(e)).collect();
                assert!(
                    no_ride.iter().any(|e| to(e) == far_b && e["why"] == "too_far_to_walk"),
                    "{case}: the far trip is a visible no_ride: {no_ride:?}"
                );
                let adult_home =
                    (0..h.n as usize).any(|o| h.age.data[o] >= ADULT && h.b.data[o] == home && h.mode.data[o] == 0);
                for (i, &k) in kids.iter().enumerate() {
                    if wants[i] == far_b {
                        assert_eq!(h.b.data[k], home, "{case}: {k}, going far, stays home");
                        assert!(!h.moving.data[k] && adult_home, "{case}: {k} stays with an adult");
                    } else if h.moving.data[k] {
                        // the near child walks their 300 m with an adult, or stays with the others
                        assert_eq!(h.target_b.data[k], near_b, "{case}");
                        assert!(sim.actions.tow.data[k] >= 0, "{case}");
                    } else {
                        assert_eq!(h.b.data[k], home, "{case}");
                    }
                }
            }
        }
    }
}

/// The reviewer's small-county case: Monday 07:00, adult 5987's walk with child 5988 to building
/// 56 (5.8 km) has no ride; the children must not set off for it on foot with a nearer trip.
#[test]
fn the_reviewed_household_does_not_walk_its_children_away() {
    let (snap, native) = start_with(&MONDAY_0630);
    let mut r = attached(snap, &native);
    let reps = run_checked(&mut r, 7);
    let h = &r.sim().H;
    for k in 5988..=5990usize {
        assert!(!(h.moving.data[k] && h.target_b.data[k] == 56), "child {k} walks to 56");
    }
    let tick6: Vec<StageReport> = reps.into_iter().filter(|x| x.tick == 6).collect();
    let no_ride = events(&tick6, "routine_no_ride");
    assert!(no_ride.iter().any(|e| e["a"] == 5987 && e["to"] == 56), "{no_ride:?}");
}

/// Review case (round 4): nobody leaves a child who needs supervision without an adult, whoever's
/// child it is (a backup carer's charges, a child waiting at school for a parent). A whole day
/// from 06:30 and from 14:00, checked after every tick (`consistent`), and a resume halfway gives
/// the same state and reports. The reviewed children by name: 894 at 1445 (tick 13), 1686-1687
/// at 884 (tick 24), and the schools 17, 40 and 50 at the end of the day (tick 54).
#[test]
fn no_child_is_left_without_an_adult_all_day() {
    for start in [MONDAY_0630, ["run.start_day_of_week=0", "run.start_hour=14"]] {
        let (snap, native) = start_with(&start);
        let mut a = attached(snap.clone(), &native);
        let ra = run_checked(&mut a, 288);
        let mut b = attached(snap, &native);
        let mut rb = run_checked(&mut b, 144);
        let bytes = b.snapshot().encode("t").unwrap();
        let fx = sim_core::fixture::Fixture::parse(bytes).unwrap();
        let mut c = attached(Snapshot::from_fixture(&fx).unwrap(), &native);
        rb.extend(run_checked(&mut c, 144));
        assert!(c.sim() == a.sim(), "{start:?}: resumed state differs");
        assert_eq!(ra, rb, "{start:?}");
    }
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=14"]);
    let mut r = attached(snap, &native);
    for tick in 0..56 {
        run_checked(&mut r, 1);
        let h = &r.sim().H;
        let adult_in =
            |b: i32| (0..h.n as usize).any(|o| h.alive.data[o] && h.age.data[o] >= ADULT && h.b.data[o] == b);
        for (k, b) in [(894usize, 1445), (1686, 884), (1687, 884)] {
            if h.b.data[k] == b {
                assert!(adult_in(b), "tick {tick}: child {k} alone in {b}");
            }
        }
        for b in [17, 40, 50] {
            let kids = (0..h.n as usize).filter(|&o| h.alive.data[o] && h.age.data[o] < 12 && h.b.data[o] == b).count();
            assert!(kids == 0 || adult_in(b), "tick {tick}: {kids} children alone in {b}");
        }
    }
}

/// Review case (round 4): a child sharing the adult's destination walks from where they stand.
/// Building 47 put 4,999 m east of adult 323 (the child, a few metres away, is farther than
/// 5 km): nobody in the party walks over 5 km, and the trip is a visible no-ride. At 4,994 m
/// (the control) they walk.
#[test]
fn a_shared_destination_measures_each_walker() {
    let (snap, native) = start_with(&MONDAY_0630);
    for (dx, walks) in [(4999.0f32, false), (4994.0, true)] {
        let mut s = snap.clone();
        let (x, y) = (s.sim.H.x.data[323], s.sim.H.y.data[323]);
        s.sim.world.b.x.data[47] = x + dx;
        s.sim.world.b.y.data[47] = y;
        s.sim.V.fuel.data.iter_mut().for_each(|f| *f = 0.0);
        let mut r = attached(s, &native);
        let reps = run_checked(&mut r, 7);
        let h = &r.sim().H;
        let tick6: Vec<StageReport> = reps.into_iter().filter(|x| x.tick == 6).collect();
        let to47 = |k: usize| h.moving.data[k] && h.target_b.data[k] == 47;
        if walks {
            assert!(to47(323) && to47(325), "+{dx} m: they walk");
        } else {
            assert!(!to47(323) && !to47(325), "+{dx} m: nobody walks to 47");
            let nr = events(&tick6, "routine_no_ride");
            assert!(nr.iter().any(|e| e["a"] == 323 && e["to"] == 47 && e["why"] == "too_far_to_walk"), "{nr:?}");
        }
    }
}

/// Resume `snap` at `k` ticks: the run to `k + 1` and the resumed one give the same state and
/// reports for the last tick.
fn resumes_exactly(snap: &Snapshot, native: &[u8], k: i64) -> (Run, Vec<StageReport>) {
    resumes_exactly_as(snap, native, k, true)
}

/// [`resumes_exactly`]; `checked` false skips [`consistent`], for a setup that itself puts a
/// child somewhere the stage never would (among strangers, to test what a carer elsewhere
/// cannot know).
fn resumes_exactly_as(snap: &Snapshot, native: &[u8], k: i64, checked: bool) -> (Run, Vec<StageReport>) {
    let step = |r: &mut Run, n: i64| if checked { run_checked(r, n) } else { r.run_ticks(n, "routine").unwrap() };
    let mut a = attached(snap.clone(), native);
    step(&mut a, k);
    let bytes = a.snapshot().encode("t").unwrap();
    let fx = sim_core::fixture::Fixture::parse(bytes).unwrap();
    let mut b = attached(Snapshot::from_fixture(&fx).unwrap(), native);
    let ra = step(&mut a, 1);
    let rb = step(&mut b, 1);
    assert_eq!(ra, rb, "resumed at {k}: reports differ");
    if a.sim() != b.sim() {
        let (ea, eb) = (a.snapshot().encode("t").unwrap(), b.snapshot().encode("t").unwrap());
        assert!(ea == eb, "resumed at {k}: state differs");
    }
    (a, ra)
}

/// Review case (round 5): staff at a school or centre supervise the children there but never
/// take another family's child anywhere; only the child's household or the household or backup
/// carer the plan names do. Monday 14:00: at tick 12, 300 sets out to fetch 302 from centre 17
/// and 3556 leaves with their own children without 302; at tick 15, school staffer 260 leaves
/// without 7022, who waits for 7021. Over 60 ticks, every escort and every child along for the
/// ride travels with an adult allowed to take them.
#[test]
fn staff_never_take_other_families_children() {
    let start = ["run.start_day_of_week=0", "run.start_hour=14"];
    let (snap, native) = start_with(&start);
    let (r, tick12) = resumes_exactly(&snap, &native, 12);
    let h = &r.sim().H;
    let act = &r.sim().actions;
    assert_ne!(act.tow.data[302], 3556, "3556 took 302");
    if h.b.data[302] == 17 {
        let adult_17 = (0..h.n as usize).any(|o| h.age.data[o] >= ADULT && h.b.data[o] == 17);
        assert!(adult_17, "302 alone at 17 while 300 is on the way");
    }
    let fetch = events(&tick12, "fetch_child");
    assert!(fetch.iter().any(|e| e["a"] == 300 && e["child"] == 302), "{fetch:?}");
    let (r, _) = resumes_exactly(&snap, &native, 15);
    let s = r.sim();
    assert_ne!(s.actions.tow.data[7022], 260, "260 took 7022");
    let mut r = attached(snap, &native);
    let reps = run_checked(&mut r, 60);
    let pl = r.plans().unwrap();
    let may_take = |a: usize, k: usize, t: i64| {
        pl.pop.people[a].household == pl.pop.people[k].household
            || [t - 1, t].iter().any(|&u| {
                pl.carer_at(k, u).is_some_and(|(o, kind)| {
                    o == a && matches!(kind, sched::CareKind::Household | sched::CareKind::Backup)
                })
            })
    };
    let mut n = 0;
    for kind in ["escort", "comes_along"] {
        for e in events(&reps, kind) {
            let (k, a, t) =
                (e["a"].as_u64().unwrap() as usize, e["by"].as_u64().unwrap() as usize, e["t"].as_i64().unwrap());
            n += 1;
            // an escort's sibling travels with the adult the primary child's plan allows
            let ok = may_take(a, k, t)
                || events(&reps, "escort").iter().any(|x| {
                    x["by"] == a as i64
                        && x["t"] == t
                        && pl.pop.people[x["a"].as_u64().unwrap() as usize].household == pl.pop.people[k].household
                        && may_take(a, x["a"].as_u64().unwrap() as usize, t)
                });
            assert!(ok, "tick {t}: {a} took {k} ({kind}), not theirs to take");
        }
    }
    assert!(n > 50, "{n} escorts and children along: the check is not empty");
}

/// Review case (round 5): younger siblings come along on the school run and back. Monday 06:30,
/// household 2: at 07:45 (tick 15) adult 4 drives 5 and 6 to school 37 in a five-seat car,
/// with 4- and 2-year-old 7 and 8 along for the ride and back to 1641. Controls: with no car
/// fuel, 614 m, all five walk; with two-seat cars and the school moved 5.5 km away, nobody goes
/// and the missed trip is logged. Resume one tick before is exact.
#[test]
fn younger_siblings_come_along_on_the_school_run() {
    let (snap, native) = start_with(&MONDAY_0630);
    let check = |s: &Snapshot, car: bool| {
        let (r, tick) = resumes_exactly(s, &native, 15);
        let h = &r.sim().H;
        let act = &r.sim().actions;
        let es = events(&tick, "escort");
        let ca = events(&tick, "comes_along");
        for k in [5usize, 6] {
            assert!(es.iter().any(|e| e["a"] == k as i64 && e["by"] == 4 && e["to"] == 37), "{k}: {es:?}");
            assert_eq!(h.target_b.data[k], 37);
        }
        for k in [7usize, 8] {
            assert!(ca.iter().any(|e| e["a"] == k as i64 && e["by"] == 4 && e["back_to"] == 1641), "{k}: {ca:?}");
            assert_eq!(h.target_b.data[k], 1641, "{k} goes back home");
        }
        for k in 5..=8usize {
            assert!(h.moving.data[k] && act.tow.data[k] == 4, "{k} travels with 4");
            assert_eq!(h.rode.data[k], h.rode.data[4], "{k} rides with 4");
        }
        let v = h.rode.data[4];
        if car {
            assert!(v >= 0 && seats(r.sim().V.kind.data[v as usize]) >= 5, "a five-seat car");
        } else {
            assert_eq!(v, -1, "on foot");
        }
    };
    check(&snap, true);
    let mut s = snap.clone();
    s.sim.V.fuel.data.iter_mut().for_each(|f| *f = 0.0);
    check(&s, false);
    // no seat for everyone, and too far to walk
    let mut s = snap;
    for k in 0..s.sim.V.n as usize {
        if s.sim.V.hh.data[k] == 2 {
            s.sim.V.kind.data[k] = 2;
        }
    }
    let (x, y) = (s.sim.world.b.x.data[1641], s.sim.world.b.y.data[1641]);
    s.sim.world.b.x.data[37] = x + 5500.0;
    s.sim.world.b.y.data[37] = y;
    let (r, tick) = resumes_exactly(&s, &native, 15);
    let h = &r.sim().H;
    for (k, &b) in h.b.data.iter().enumerate().take(9).skip(4) {
        assert_eq!(b, 1641, "{k} stays home");
    }
    let nr = events(&tick, "routine_no_ride");
    assert!(nr.iter().any(|e| e["a"] == 4 && e["to"] == 37 && e["why"] == "too_far_to_walk"), "{nr:?}");
}

/// Review case (round 6): a carer far away knows where the child should be, not where they are.
/// Monday 14:00, 300 fetches one-year-old 302 at tick 12. In the save before it, 302 is put in
/// centre 17 (where the plan says), or in 16 or 31 instead: 300's choice at tick 12 (target,
/// departure, the event) is the same in all three, and names 17. Resume from that save is exact.
#[test]
fn a_remote_carer_goes_to_the_pickup_site() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=14"]);
    let mut r = attached(snap, &native);
    run_checked(&mut r, 12);
    let saved = r.snapshot().encode("t").unwrap();
    let mut seen = vec![];
    for b in [17, 16, 31] {
        let fx = sim_core::fixture::Fixture::parse(saved.clone()).unwrap();
        let mut s = Snapshot::from_fixture(&fx).unwrap();
        let (bx, by) = (s.sim.world.b.x.data[b as usize], s.sim.world.b.y.data[b as usize]);
        let h = &mut s.sim.H;
        h.b.data[302] = b;
        h.x.data[302] = bx;
        h.y.data[302] = by;
        let occ =
            (0..h.n as usize).filter(|&o| h.b.data[o] >= 0).fold(vec![0i32; s.sim.world.n_b as usize], |mut v, o| {
                v[h.b.data[o] as usize] += 1;
                v
            });
        s.sim.b_occ.data = occ;
        let (r, tick) = resumes_exactly(&s, &native, 0);
        let h = &r.sim().H;
        assert_eq!(h.b.data[302], b, "302 stays where they were put");
        let f: Vec<_> = events(&tick, "fetch_child").into_iter().filter(|e| e["a"] == 300).collect();
        seen.push((h.target_b.data[300], h.moving.data[300], h.rode.data[300], f.clone()));
        assert!(f.iter().any(|e| e["child"] == 302 && e["bld"] == 17), "302 at {b}: {f:?}");
    }
    assert!(seen.windows(2).all(|w| w[0] == w[1]), "the carer's choice follows hidden state: {seen:?}");
    assert_eq!(seen[0].0, 17);
}

/// Review case (round 6): the instant short hop needs every walker within 150 m of the place,
/// from where they stand. Building 47 at +149 m from 323 (325 is about 154 m away): a pending
/// trip, nobody arrives at once; at +144 m (both under 150 m) both arrive. No fuel.
#[test]
fn a_short_hop_checks_every_walker() {
    let (snap, native) = start_with(&MONDAY_0630);
    for (dx, instant) in [(149.0f32, false), (144.0, true)] {
        let mut s = snap.clone();
        let (x, y) = (s.sim.H.x.data[323], s.sim.H.y.data[323]);
        let d325 = f64::from(s.sim.H.x.data[325] - (x + dx)).hypot(f64::from(s.sim.H.y.data[325] - y));
        assert_eq!(d325 < 150.0, instant, "the setup: 325 is {d325:.1} m away");
        s.sim.world.b.x.data[47] = x + dx;
        s.sim.world.b.y.data[47] = y;
        s.sim.V.fuel.data.iter_mut().for_each(|f| *f = 0.0);
        let (r, _) = resumes_exactly(&s, &native, 6);
        let h = &r.sim().H;
        for k in [323usize, 325] {
            if instant {
                assert_eq!(h.b.data[k], 47, "+{dx} m: {k} arrives at once");
            } else {
                assert!(h.moving.data[k] && h.target_b.data[k] == 47, "+{dx} m: {k} sets off on foot");
            }
        }
    }
}

/// Review case (round 7): whether a carer sets out to collect a child is the carer's decision,
/// from the plan and their own situation, never from the child's hidden state. Monday 14:00,
/// the plan hands one-year-old 302 from centre 17 to 300 at tick 12. In the save before it,
/// 302 is at 17 (the control), on the island building 3778, or at 17 but aware (they have seen
/// the dead): 300 sets off for 17 and logs the pickup the same way in all three, 302 stays as
/// set up, and the resume is exact.
#[test]
fn a_pickup_does_not_depend_on_the_child() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=14"]);
    let mut r = attached(snap, &native);
    run_checked(&mut r, 12);
    let saved = r.snapshot().encode("t").unwrap();
    assert!(r.sim().world.b.island.data[3778], "3778 is on an island");
    let mut seen = vec![];
    for (b, aware) in [(17, false), (3778, false), (17, true)] {
        let fx = sim_core::fixture::Fixture::parse(saved.clone()).unwrap();
        let mut s = Snapshot::from_fixture(&fx).unwrap();
        let (bx, by) = (s.sim.world.b.x.data[b as usize], s.sim.world.b.y.data[b as usize]);
        let h = &mut s.sim.H;
        h.b.data[302] = b;
        h.x.data[302] = bx;
        h.y.data[302] = by;
        if aware {
            h.aware.data[302] = true;
            h.aware_tick.data[302] = 12;
        }
        let occ =
            (0..h.n as usize).filter(|&o| h.b.data[o] >= 0).fold(vec![0i32; s.sim.world.n_b as usize], |mut v, o| {
                v[h.b.data[o] as usize] += 1;
                v
            });
        s.sim.b_occ.data = occ;
        // 302 on the island is among strangers (the setup's doing, not the stage's)
        let (r, tick) = resumes_exactly_as(&s, &native, 0, b != 3778);
        let h = &r.sim().H;
        assert_eq!(h.b.data[302], b, "302 stays where they were put");
        let f: Vec<_> = events(&tick, "fetch_child").into_iter().filter(|e| e["a"] == 300).collect();
        assert!(f.iter().any(|e| e["child"] == 302 && e["bld"] == 17), "302 at {b}, aware {aware}: {f:?}");
        seen.push((h.target_b.data[300], h.moving.data[300], h.rode.data[300], f));
    }
    assert!(seen.windows(2).all(|w| w[0] == w[1]), "the carer's choice follows the child's state: {seen:?}");
    assert_eq!(seen[0].0, 17);
}

/// Children in the carer's building before the tick, by (carer, child), for the pickups a
/// report logs.
fn fetched_beside(before: &[i32], tick: &[StageReport]) -> Vec<(i64, i64)> {
    events(tick, "fetch_child")
        .iter()
        .map(|e| (e["a"].as_i64().unwrap(), e["child"].as_i64().unwrap()))
        .filter(|&(a, k)| before[a as usize] >= 0 && before[a as usize] == before[k as usize])
        .collect()
}

/// Review case (round 8): a carer does not leave to collect a child who is with them. Small,
/// Monday: starting 15:15, 11 is already home with 9 and nobody is collected (no pickup at
/// all names a child in the carer's building); starting 15:10, 11 is still at school 56 and 9
/// sets off for them at the 15:15 tick. Both resume exactly. Navarro at 15:15 the same.
#[test]
fn a_carer_does_not_collect_a_child_who_is_with_them() {
    for (hour, at_school) in [(15.25, false), (15.17, true)] {
        let (snap, native) = start_with(&["run.start_day_of_week=0", &format!("run.start_hour={hour}")]);
        let k = if at_school { 1 } else { 0 };
        let before = {
            let mut r = attached(snap.clone(), &native);
            run_checked(&mut r, k);
            r.sim().H.b.data.clone()
        };
        let (r, tick) = resumes_exactly(&snap, &native, k);
        assert_eq!(fetched_beside(&before, &tick), vec![], "{hour}: pickups of children beside their carer");
        let f = events(&tick, "fetch_child");
        let nine = f.iter().any(|e| e["a"] == 9 && e["child"] == 11 && e["bld"] == 56);
        assert_eq!(nine, at_school, "{hour}: 11 at {}, pickup by 9: {nine}", before[11]);
        assert_eq!(r.sim().H.moving.data[9], at_school, "{hour}: 9 sets off only to collect");
    }
}

/// Review case (round 8): a family that stayed home after a missed school run is not collected
/// at home. Household 441 from Monday 06:30: 1183 has no ride to 47 at tick 15 and everyone
/// stays at 3485; at tick 105 (the end of school) 1183 does not drive off to collect 1185-1188.
/// A pickup still goes for the child who is away: from 14:00, with 227 moved home to 1402 beside
/// 224 after 12 ticks, 224 sets off for 17 and collects only 228. Each resumes exactly.
#[test]
fn a_pickup_skips_the_children_at_home() {
    let (snap, native) = start_with(&MONDAY_0630);
    let mut r = attached(snap.clone(), &native);
    let early = run_checked(&mut r, 16);
    let nr = events(&early, "routine_no_ride");
    assert!(nr.iter().any(|e| e["a"] == 1183 && e["to"] == 47), "{nr:?}");
    let (r, tick) = resumes_exactly(&snap, &native, 105);
    let h = &r.sim().H;
    for (k, &b) in h.b.data.iter().enumerate().take(1189).skip(1185) {
        assert_eq!(b, 3485, "{k} at home");
    }
    assert_eq!(h.b.data[1183], 3485, "1183 stays home with them");
    assert!(events(&tick, "fetch_child").iter().all(|e| e["a"] != 1183), "1183 collects children at home");

    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=14"]);
    let mut r = attached(snap, &native);
    run_checked(&mut r, 12);
    let fx = sim_core::fixture::Fixture::parse(r.snapshot().encode("t").unwrap()).unwrap();
    let mut s = Snapshot::from_fixture(&fx).unwrap();
    assert_eq!(s.sim.H.b.data[224], 1402, "224 at home");
    let (bx, by) = (s.sim.world.b.x.data[1402], s.sim.world.b.y.data[1402]);
    s.sim.H.b.data[227] = 1402;
    s.sim.H.x.data[227] = bx;
    s.sim.H.y.data[227] = by;
    let occ = (0..s.sim.H.n as usize).filter(|&o| s.sim.H.b.data[o] >= 0).fold(
        vec![0i32; s.sim.world.n_b as usize],
        |mut v, o| {
            v[s.sim.H.b.data[o] as usize] += 1;
            v
        },
    );
    s.sim.b_occ.data = occ;
    let (r, tick) = resumes_exactly(&s, &native, 0);
    let f: Vec<_> = events(&tick, "fetch_child").into_iter().filter(|e| e["a"] == 224).collect();
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(f[0]["child"] == 228 && f[0]["bld"] == 17, "{f:?}");
    assert_eq!(r.sim().H.target_b.data[224], 17);
    assert_eq!(r.sim().H.b.data[227], 1402, "227 stays home");
}

/// Put `p` inside `b` (at its centre) and recount occupancy: a test's own setup.
fn place(s: &mut Snapshot, p: usize, b: i32) {
    s.sim.H.b.data[p] = b;
    s.sim.H.mode.data[p] = 0;
    s.sim.H.moving.data[p] = false;
    s.sim.H.x.data[p] = s.sim.world.b.x.data[b as usize];
    s.sim.H.y.data[p] = s.sim.world.b.y.data[b as usize];
    let h = &s.sim.H;
    let occ = (0..h.n as usize).filter(|&o| h.b.data[o] >= 0).fold(vec![0i32; s.sim.world.n_b as usize], |mut v, o| {
        v[h.b.data[o] as usize] += 1;
        v
    });
    s.sim.b_occ.data = occ;
}

fn save_after(r: &mut Run) -> Snapshot {
    let fx = sim_core::fixture::Fixture::parse(r.snapshot().encode("t").unwrap()).unwrap();
    Snapshot::from_fixture(&fx).unwrap()
}

/// Review case (round 9): at home, a child is looked after by their own household or a carer
/// their plan names, never by a neighbour in another apartment. Small, Monday 06:30, household
/// 1659: at tick 42, after 4592's no-ride to childcare 59, the three children at 65 are not left
/// without one of their adults (`consistent` after every tick); the resume before is exact.
#[test]
fn a_neighbour_does_not_look_after_a_child() {
    let (snap, native) = start_with(&MONDAY_0630);
    let (r, _) = resumes_exactly(&snap, &native, 42);
    let pl = r.plans().unwrap();
    let h = &r.sim().H;
    let kids: Vec<usize> =
        pl.pop.households[1659].members.iter().map(|&m| m as usize).filter(|&k| h.age.data[k] < 12).collect();
    for &k in &kids {
        if h.b.data[k] == 65 {
            let ours = (0..h.n as usize)
                .any(|o| h.age.data[o] >= ADULT && h.b.data[o] == 65 && pl.responsible_for(o, k, r.sim().tick - 1));
            assert!(ours, "{k} at 65 without their adults");
        }
    }
}

/// Review case (round 9): the parent of a child who stays home may leave them with the backup
/// carer the plan names, but not with an unrelated adult. A household whose adult leaves home
/// while a child with a backup that day stays; in the save before, the other adults are moved
/// out and the backup (or, as the control, an unrelated adult) is put in the home. With the
/// backup the parent sets off; with the stranger they wait for a carer. Resumes are exact.
#[test]
fn a_backup_at_home_lets_the_parent_go() {
    let (snap, native) = start_with(&MONDAY_0630);
    let r = attached(snap.clone(), &native);
    let pl = r.plans().unwrap();
    let h = &r.sim().H;
    let sp = SchedProfile::default();
    // (tick, parent, child, backup, home)
    let mut found = None;
    'search: for t in 1..7 * 96i64 {
        let m = pl.native.week_minute_at(t);
        for hh in &pl.pop.households {
            let home = hh.home;
            let mem: Vec<usize> = hh.members.iter().map(|&m| m as usize).collect();
            if mem.iter().any(|&x| h.patient.data[x]) {
                continue;
            }
            for &k in &mem {
                if !sched::needs_supervision(&sp, pl.pop.people[k].age, m) || pl.want(k, t).0 != Loc::In(home) {
                    continue;
                }
                let day = m / sched::DAY;
                let s = pl.care_of(k, t);
                let backup = s.care.iter().find(|l| {
                    l.child == k as u32 && l.kind == sched::CareKind::Backup && u32::from(l.start) / sched::DAY == day
                });
                let Some(bk) = backup.map(|l| l.carer as usize).filter(|b| !mem.contains(b)) else { continue };
                let parent = mem.iter().copied().find(|&a| {
                    pl.pop.people[a].age >= 18
                        && pl.want(a, t - 1).0 == Loc::In(home)
                        && matches!(pl.want(a, t).0, Loc::In(b) if b != home)
                });
                if let Some(a) = parent {
                    found = Some((t, a, k, bk, home, mem.clone()));
                    break 'search;
                }
            }
        }
    }
    let (t, a, k, bk, home, mem) = found.expect("a parent leaving a child who has a backup that day");
    let stranger = (0..h.n as usize)
        .find(|&o| h.age.data[o] >= ADULT && !mem.contains(&o) && !pl.responsible_for(o, k, t) && o != bk)
        .unwrap();
    let mut base = attached(snap, &native);
    base.run_ticks(t, "routine").unwrap();
    let saved = save_after(&mut base);
    for (who, goes) in [(bk, true), (stranger, false)] {
        let mut s = saved.clone();
        let away = if home == 0 { 1 } else { 0 };
        for &o in &mem {
            let there = if o != a && s.sim.H.age.data[o] >= ADULT { away } else { home };
            place(&mut s, o, there);
        }
        if !goes {
            // the backup may live in the same block: out with them for the control
            place(&mut s, bk, away);
        }
        place(&mut s, who, home);
        let (r, tick) = resumes_exactly_as(&s, &native, 0, false);
        let h = &r.sim().H;
        assert_eq!(h.b.data[k], home, "{k} stays home");
        assert_eq!(h.moving.data[a], goes, "parent {a} with {who} at home (backup {bk}): sets off {goes}");
        if !goes {
            let w = events(&tick, "waits_for_carer");
            assert!(w.iter().any(|e| e["a"] == a as i64 && e["bld"] == home), "{w:?}");
        }
    }
}

/// Review case (round 9) on Navarro, with the outbreak: at 07:45 (tick 15) guardian 9822 takes
/// 9825 and 9826 to school 122 and does not leave two-year-old 9827 alone in apartment block
/// 8220 with the neighbours downstairs; with those neighbours moved out of the block, the same
/// choice. Each resumes exactly.
#[test]
fn navarro_neighbours_do_not_look_after_a_toddler() {
    let sets: Vec<String> = MONDAY_0630.iter().map(|s| s.to_string()).collect();
    let (snap, native) = start_from("configs/navarro.yaml", &sets);
    let mut r = attached(snap, &native);
    r.run_ticks(15, "routine").unwrap();
    let saved = save_after(&mut r);
    let mut seen = vec![];
    for moved in [false, true] {
        let mut s = saved.clone();
        if moved {
            for o in [2161usize, 42391, 42392] {
                place(&mut s, o, 8221);
            }
        }
        let (r, _) = resumes_exactly_as(&s, &native, 0, !moved);
        let h = &r.sim().H;
        let act = &r.sim().actions;
        let with = h.b.data[9827] == 8220
            && (0..h.n as usize).any(|o| {
                h.b.data[o] == 8220 && h.age.data[o] >= ADULT && r.plans().unwrap().responsible_for(o, 9827, 15)
            });
        let along = h.moving.data[9827] && act.tow.data[9827] == 9822;
        assert!(with || along, "neighbours moved {moved}: 9827 left at 8220 without their adults");
        seen.push((h.moving.data[9822], h.target_b.data[9822], along, h.b.data[9827]));
    }
    assert_eq!(seen[0], seen[1], "the neighbours decide nothing");
}

/// A pickup that falls through (whoever was to go was still on the road, or had a baby asleep at
/// home) is made up for within the hour or two: a school is not where children spend the evening.
#[test]
fn nobody_is_left_at_school() {
    let (snap, native) = start_with(&["run.start_day_of_week=1", "run.start_hour=6.5"]);
    let mut r = attached(snap, &native);
    let pl = Plans::read(native, "test.native.zsfx").unwrap();
    let mut waiting = |ticks: i64| {
        r.run_ticks(ticks, "day").unwrap();
        let (t, h) = (r.sim().tick, &r.sim().H);
        let away = |p: &usize| h.age.data[*p] < 16 && h.b.data[*p] >= 0 && h.b.data[*p] != h.home.data[*p];
        (0..h.n as usize).filter(away).filter(|&p| pl.want(p, t).0 == Loc::In(h.home.data[p])).count()
    };
    // (at noon they are where they should be; at 20:00 there were 230 of them)
    let (noon, evening) = (waiting(66), waiting(96));
    assert!(noon < 10 && evening < 30, "{noon} at noon, {evening} at 20:00");
}
