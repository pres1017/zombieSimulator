//! B3c: the native start. Positive checks on the small county at night and on a weekday
//! morning, the brief's required cases (no outbreak, no hospital, no eligible patient zero,
//! strain on and off, optional lake POIs, stays across the week boundary, household stocks
//! once, operators not hired twice), round trips of both files, repeatability including the
//! generators' future draws, and negative controls that corrupt one fact each.

use std::path::{Path, PathBuf};

use sim_core::init::stage::{self, Stages};
use sim_core::pop::cast::{self, Cast, CastProfile, Scenario, Why};
use sim_core::pop::sched::Doing;
use sim_core::pop::sched::{self, SchedProfile, Schedule, WEEK};
use sim_core::pop::{self, NameTables, Population, Profile};
use sim_core::rng::Generator;
use sim_core::start::week::Source;
use sim_core::start::{self, check, Start};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn stages(sets: &[&str]) -> Stages {
    let sets: Vec<String> = sets.iter().map(|s| s.to_string()).collect();
    stage::run(&root(), Some(Path::new("configs/small.yaml")), &sets).unwrap()
}

struct Built {
    st: Stages,
    pop: Population,
    ordinary: Schedule,
    sched: Schedule,
    cast: Cast,
    s: Start,
}

fn build_n(st: Stages, n: usize) -> Built {
    let cfg = &st.config_after;
    let pop = pop::generate(
        &st.world,
        &Profile::from_config(cfg).unwrap(),
        &NameTables::bundled().unwrap(),
        st.seed,
        n as i64,
    )
    .unwrap();
    let sp = SchedProfile::from_config(cfg).unwrap();
    let mut sched = sched::generate(&st.world, &pop, &sp, st.seed).unwrap();
    let ordinary = sched.clone();
    let cp = CastProfile::from_config(cfg).unwrap();
    let scen = Scenario::from_config(cfg).unwrap();
    let cast = cast::generate(&st.world, &pop, &mut sched, &sp, &cp, &scen, st.seed).unwrap();
    let s = start::build(&st, &pop, &ordinary, &sched, cast.clone()).unwrap();
    Built { st, pop, ordinary, sched, cast, s }
}

fn build(st: Stages) -> Built {
    build_n(st, 10_000)
}

fn bad(b: &Built) -> Vec<String> {
    check::violations(&b.s, &b.st, &b.pop, &b.sched, &b.cast)
}

fn sound(b: &Built) {
    let v = bad(b);
    assert!(v.is_empty(), "{} violations: {:?}", v.len(), &v[..v.len().min(5)]);
}

fn infected(b: &Built) -> Vec<usize> {
    let h = &b.s.snapshot.sim.H;
    (0..h.n as usize).filter(|&i| h.infected.data[i]).collect()
}

fn kinds(b: &Built) -> Vec<String> {
    b.s.snapshot
        .meta
        .events
        .iter()
        .map(|e| serde_json::from_str::<serde_json::Value>(e).unwrap()["k"].as_str().unwrap().to_string())
        .collect()
}

fn drop_poi(st: &mut Stages, key: &str) {
    st.world.pois.0.retain(|(k, _)| k != key);
}

// ------------------------------------------------------------ the ordinary start

#[test]
fn small_county_night_start_is_sound_with_one_patient_zero() {
    let b = build(stages(&[]));
    sound(&b);
    let sim = &b.s.snapshot.sim;
    let pz = b.cast.hospital.patient_zero.expect("small county has a patient zero");
    assert_eq!(infected(&b), vec![pz as usize]);
    assert_eq!(sim.patient_zero, i64::from(pz));
    assert_eq!(b.s.native.patient_zero, Some(pz));
    // dt 10 min: a 25-minute timer median rounds to tick 3 at most; never tick 0
    assert!(sim.H.turn_tick.data[pz as usize] >= 1);
    assert_eq!(sim.H.bitten_tick.data[pz as usize], 0);
    assert_eq!(kinds(&b), ["start", "strain"]);
    // nobody on the road at night; every resident is in a building and counted once
    assert_eq!(sim.b_occ.data.iter().map(|&x| x as usize).sum::<usize>(), b.pop.n());
    // the stays: one per patient, each covering the start
    assert_eq!(b.s.native.stays.len(), b.cast.hospital.stays.len());
    assert!(b.s.native.stays.iter().all(|s| s.admitted <= 0 && s.discharged > 0));
    // B3b.2 hired the water operators; the start lists them and hires nobody else
    assert_eq!(sim.util.operators.data, start::operators(&b.sched));
    assert!(!sim.util.operators.data.is_empty());
}

#[test]
fn weekday_morning_has_road_occupants_and_roadside_cars() {
    let b = build(stages(&["run.start_day_of_week=2", "run.start_hour=10.5"]));
    sound(&b);
    let sim = &b.s.snapshot.sim;
    let road = start::road_people(&b.cast);
    assert!(!road.is_empty());
    for &p in &road {
        let p = p as usize;
        assert_eq!((sim.H.b.data[p], sim.H.mode.data[p], sim.H.floor.data[p]), (-1, 1, 0));
    }
    let inside: i64 = sim.b_occ.data.iter().map(|&x| i64::from(x)).sum();
    assert_eq!(inside as usize + road.len(), b.pop.n());
    // cars whose driver is on the road are at the roadside, not parked in any building
    let roadside: Vec<usize> = (0..sim.V.n as usize).filter(|&k| sim.V.b.data[k] == -1).collect();
    assert!(!roadside.is_empty());
    for (k, list) in sim.V.parked_at.0.iter() {
        for &v in list {
            assert_eq!(sim.V.b.data[v as usize], *k as i32);
        }
    }
    // the clock follows the start
    let ev: serde_json::Value = serde_json::from_str(&b.s.snapshot.meta.events[0]).unwrap();
    assert_eq!(ev["clock"], "day 0 10:30");
}

// ------------------------------------------------------------ outbreak variants

#[test]
fn no_outbreak_infects_nobody_and_says_so() {
    let b = build(stages(&["run.outbreak=false"]));
    sound(&b);
    assert!(infected(&b).is_empty());
    assert_eq!(b.s.snapshot.sim.patient_zero, -1);
    assert_eq!(b.s.native.patient_zero, None);
    // as in Python, the strain is announced only with an outbreak
    assert_eq!(kinds(&b), ["start"]);
    let ev: serde_json::Value = serde_json::from_str(&b.s.snapshot.meta.events[0]).unwrap();
    assert_eq!(ev["note"], "no outbreak: an ordinary run of days"); // Python's wording
    assert!(ev.get("a").is_none());
}

#[test]
fn no_hospital_falls_back_to_no_outbreak_with_a_note() {
    let mut st = stages(&[]);
    drop_poi(&mut st, "hospital");
    let b = build(st);
    sound(&b);
    assert!(infected(&b).is_empty());
    assert_eq!(b.s.snapshot.sim.patient_zero, -1);
    assert_eq!(b.s.snapshot.sim.hosp.patient_zero, -1);
    assert!(b.s.native.stays.is_empty());
    let ev: serde_json::Value = serde_json::from_str(&b.s.snapshot.meta.events[0]).unwrap();
    assert!(ev["note"].as_str().unwrap().contains("the map has no hospital"), "{ev}");
    assert!(b.s.native.outbreak_note.contains("no hospital"));
}

#[test]
fn no_eligible_man_falls_back_to_no_outbreak_with_a_note() {
    // a handful of residents: find a seed with no man aged 25-60 outside the hospital staff
    let mut found = None;
    for seed in 1..60 {
        let b = build_n(stages(&[&format!("run.seed={seed}")]), 6);
        if b.cast.hospital.patient_zero.is_none() {
            found = Some(b);
            break;
        }
    }
    let b = found.expect("some seed of six residents has no eligible man");
    sound(&b);
    assert!(infected(&b).is_empty());
    assert_eq!(b.s.snapshot.sim.patient_zero, -1);
    let ev: serde_json::Value = serde_json::from_str(&b.s.snapshot.meta.events[0]).unwrap();
    assert!(ev["note"].as_str().unwrap().contains("no man aged 25-60"), "{ev}");
}

#[test]
fn strain_off_logs_no_strain_event_and_keeps_the_outbreak() {
    let on = build(stages(&[]));
    let off = build(stages(&["strain.enabled=false"]));
    sound(&off);
    assert_eq!(kinds(&off), ["start"]);
    assert_eq!(infected(&off).len(), 1);
    // the strain changes the zombies' traits, not who lives where
    assert_eq!(on.s.snapshot.sim.H.b.data, off.s.snapshot.sim.H.b.data);
    // a different strain seed gives a different timer, but the same patient zero
    assert_eq!(on.cast.hospital.patient_zero, off.cast.hospital.patient_zero);
}

#[test]
fn lake_refuge_off_and_missing_lake_pois_still_start() {
    let b = build(stages(&["county.lake_refuge=false"]));
    sound(&b);
    let mut st = stages(&[]);
    for key in ["marina", "island_cabin"] {
        drop_poi(&mut st, key);
    }
    let b = build(st);
    sound(&b);
    assert!(b.cast.known.iter().all(|k| k.1 != -1));
    assert_eq!(b.cast.stats.marina_known, 0);
}

// ------------------------------------------------------------ one-off facts

#[test]
fn stays_cross_the_week_boundary_once() {
    // a Monday 01:00 start: inpatients admitted up to three days ago were admitted last week
    let b = build(stages(&["run.start_day_of_week=0", "run.start_hour=1"]));
    sound(&b);
    let st = &b.s.native.stays;
    let dt = start::pyops::req_f(&b.st.config_after, "run.tick_minutes").unwrap() as i64;
    assert!(st.iter().any(|s| s.admitted < -(60 / dt)), "some stay began well before the start");
    let mut who: Vec<u32> = st.iter().map(|s| s.person).collect();
    who.sort_unstable();
    who.dedup();
    assert_eq!(who.len(), st.len(), "one stay per patient");
    for s in st {
        // a stay is never longer than the cast's cap of a week less an hour (plus tick rounding)
        assert!((s.discharged - s.admitted - 1) * dt <= i64::from(WEEK) - 60, "{s:?}");
    }
    // rebuilt from scratch, the same one-off stays
    let c = build(stages(&["run.start_day_of_week=0", "run.start_hour=1"]));
    assert_eq!(b.s.native, c.s.native);
}

#[test]
fn household_stocks_are_added_once_per_household() {
    let b = build(stages(&[]));
    let map = &b.st.world.b;
    let w = &b.s.snapshot.sim.world.b;
    let guns_map: i64 = map.guns.data.iter().map(|&x| i64::from(x)).sum();
    let guns: i64 = w.guns.data.iter().map(|&x| i64::from(x)).sum();
    let hh_guns: i64 = b.cast.supplies.iter().map(|s| i64::from(s.guns)).sum();
    assert_eq!(guns, guns_map + hh_guns);
    // an apartment block with several households holds each one's stock once
    let mut homes: Vec<i32> = b.cast.supplies.iter().map(|s| s.home).collect();
    homes.sort_unstable();
    let shared = homes.windows(2).filter(|x| x[0] == x[1]).count();
    assert!(shared > 0, "the small county has shared buildings");
}

// ------------------------------------------------------------ files and repeatability

#[test]
fn both_files_round_trip_exactly() {
    let b = build(stages(&["run.start_day_of_week=2", "run.start_hour=10.5"]));
    let bytes = b.s.snapshot.encode("test").unwrap();
    let fx = sim_core::fixture::Fixture::parse(bytes.clone()).unwrap();
    let back = sim_core::state::Snapshot::from_fixture(&fx).unwrap();
    assert!(back.sim == b.s.snapshot.sim);
    assert_eq!(back.meta.events, b.s.snapshot.meta.events);
    assert_eq!(back.encode("test").unwrap(), bytes);
    let sha = sim_core::sha256::hex(&bytes);
    let native = start::file::encode(&b.pop, &b.sched, &b.cast, &b.s.native, &sha);
    let (p, s, c, n) = start::file::decode(native.clone()).unwrap();
    assert_eq!(n, b.s.native);
    assert_eq!(start::file::encode(&p, &s, &c, &n, &sha), native);
    // a corrupted native file is refused
    let mut cut = native.clone();
    cut.truncate(native.len() - 9);
    assert!(start::file::decode(cut).is_err());
}

#[test]
fn same_inputs_same_start_and_same_future_draws() {
    let a = build(stages(&[]));
    let b = build(stages(&[]));
    assert_eq!(a.s.snapshot.encode("t").unwrap(), b.s.snapshot.encode("t").unwrap());
    assert_eq!(a.s.native, b.s.native);
    // every generator continues identically, from the built state and from its file
    let bytes = a.s.snapshot.encode("t").unwrap();
    let back = sim_core::state::Snapshot::from_fixture(&sim_core::fixture::Fixture::parse(bytes).unwrap()).unwrap();
    let (ga, gb) = (a.s.snapshot.generators(), back.generators());
    assert_eq!(ga.len(), gb.len());
    assert_eq!(ga.len(), 8);
    for ((na, sa), (nb, sb)) in ga.into_iter().zip(gb) {
        assert_eq!(na, nb);
        let (mut x, mut y) = (Generator::from_state(sa), Generator::from_state(sb));
        let (mut u, mut v) = (vec![0.0; 16], vec![0.0; 16]);
        x.random_fill(&mut u);
        y.random_fill(&mut v);
        assert_eq!(u, v, "{na} diverges");
    }
    // a different seed is a different start
    let c = build(stages(&["run.seed=2"]));
    assert_ne!(a.s.snapshot.sim.H.b.data, c.s.snapshot.sim.H.b.data);
}

#[test]
fn a_cast_from_another_start_or_with_stays_applied_twice_is_refused() {
    let b = build(stages(&[]));
    // the config asks for a weekday morning; the cast was built for the night
    let other = stages(&["run.start_day_of_week=2", "run.start_hour=10.5"]);
    assert!(start::build(&other, &b.pop, &b.ordinary, &b.sched, b.cast.clone()).is_err());
    // the stays written into the plans twice
    let mut sched = b.sched.clone();
    let extra = sched.overrides[0];
    sched.overrides.push(extra);
    assert!(start::build(&b.st, &b.pop, &b.ordinary, &sched, b.cast.clone()).is_err());
    // a stay shifted by a step, or the ordinary week given with the stays already in it
    let mut sched = b.sched.clone();
    sched.overrides[0].2 = (sched.overrides[0].2 + 15) % WEEK as u16;
    assert!(start::build(&b.st, &b.pop, &b.ordinary, &sched, b.cast.clone()).is_err());
    assert!(start::build(&b.st, &b.pop, &b.sched, &b.sched, b.cast.clone()).is_err());
}

// ------------------------------------------------------------ negative controls

#[test]
fn negative_controls_each_fire() {
    let b = build(stages(&["run.start_day_of_week=2", "run.start_hour=10.5"]));
    sound(&b);
    let fires = |f: &dyn Fn(&mut Start), want: &str| {
        let mut s = clone_start(&b.s);
        f(&mut s);
        let v = check::violations(&s, &b.st, &b.pop, &b.sched, &b.cast);
        assert!(v.iter().any(|x| x.contains(want)), "expected {want:?}, got {:?}", &v[..v.len().min(5)]);
    };
    let pz = b.cast.hospital.patient_zero.unwrap() as usize;
    let other = (pz + 1) % b.pop.n();
    // occupancy not recounted after a move
    fires(&|s| s.snapshot.sim.b_occ.data[0] += 1, "b_occ differs");
    // someone moved without the count
    fires(
        &|s| {
            let i = (0..s.snapshot.sim.H.n as usize).find(|&i| s.snapshot.sim.H.b.data[i] >= 0 && i != pz).unwrap();
            s.snapshot.sim.H.floor.data[i] += 40;
        },
        "floor",
    );
    // a second infected person
    fires(
        &|s| {
            s.snapshot.sim.H.infected.data[other] = true;
            s.snapshot.sim.H.turn_tick.data[other] = 3;
        },
        "infected",
    );
    // the outbreak activated twice
    fires(
        &|s| {
            let e = s.snapshot.meta.events[0].clone();
            s.snapshot.meta.events.insert(0, e);
        },
        "start event",
    );
    // the households' stocks added twice
    fires(
        &|s| {
            let home = b.cast.supplies.iter().find(|x| x.guns > 0).unwrap().home as usize;
            s.snapshot.sim.world.b.guns.data[home] += 1;
        },
        "guns",
    );
    // a tank over full
    fires(&|s| s.snapshot.sim.V.fuel.data[0] = 1000.0, "tank");
    // a parked car missing from its building's list
    fires(
        &|s| {
            let k = s.snapshot.sim.V.parked_at.0.iter().position(|(_, v)| !v.is_empty()).unwrap();
            s.snapshot.sim.V.parked_at.0[k].1.pop();
        },
        "parked",
    );
    // a water operator hired again
    fires(
        &|s| {
            let ops = &mut s.snapshot.sim.util.operators.data;
            let x = ops[0];
            ops.push(x);
        },
        "water",
    );
    // a stay that ended before the start
    fires(&|s| s.native.stays[0].discharged = 0, "stay");
    // a generator that has already drawn
    fires(
        &|s| {
            let mut g = Generator::from_state(s.snapshot.sim.rng.into());
            g.random();
            s.snapshot.sim.rng = g.state().into();
        },
        "sim.rng",
    );
}

fn clone_start(s: &Start) -> Start {
    Start { snapshot: s.snapshot.clone(), native: s.native.clone(), times: s.times.clone() }
}

#[test]
fn road_occupants_are_never_counted_in_a_building() {
    let b = build(stages(&["run.start_day_of_week=2", "run.start_hour=8"]));
    sound(&b);
    let road = start::road_people(&b.cast);
    assert!(!road.is_empty());
    assert!(b.cast.start.iter().filter(|p| p.why == Why::Road).all(|p| p.building == -1));
    let h = &b.s.snapshot.sim.H;
    let mut occ = vec![0i32; b.s.snapshot.sim.world.n_b as usize];
    for i in 0..h.n as usize {
        if h.mode.data[i] == 0 {
            occ[h.b.data[i] as usize] += 1;
        }
    }
    assert_eq!(occ, b.s.snapshot.sim.b_occ.data);
}

// ------------------------------------------------------------ review 6412473251

fn dt_of(b: &Built) -> f64 {
    start::pyops::req_f(&b.st.config_after, "run.tick_minutes").unwrap()
}

fn pz_stay(b: &Built) -> start::Stay {
    let pz = b.cast.hospital.patient_zero.unwrap();
    *b.s.native.stays.iter().find(|s| s.person == pz).unwrap()
}

/// A start off the quarter hour: the cast keeps 10:06 for six hours, the plans hold the stay
/// widened to 10:00-16:15; the start is accepted, patient zero is admitted at tick 0 and
/// discharged after exactly six hours.
#[test]
fn a_start_off_the_quarter_hour_is_accepted() {
    let b = build(stages(&["run.start_day_of_week=2", "run.start_hour=10.1"]));
    sound(&b);
    let dt = dt_of(&b);
    let st = pz_stay(&b);
    assert_eq!(b.s.native.minute, 2 * 1440 + 606);
    assert_eq!((st.admitted, st.discharged), (0, (360.0 / dt).ceil() as i64));
    let pz = st.person;
    let cast_stay = b.cast.hospital.stays.iter().find(|x| x.0 == pz).copied().unwrap();
    assert_eq!((cast_stay.2, cast_stay.3), (2 * 1440 + 606, 360));
    assert!(b.sched.overrides.contains(&(pz, cast_stay.1, 2 * 1440 + 600, 375)));
    assert_eq!(start::projected(cast_stay), (pz, cast_stay.1, 2 * 1440 + 600, 375));
}

/// Sunday 23:59 into Monday: admitted at tick 0, the week minute wraps, discharge six hours on.
#[test]
fn a_sunday_midnight_start_wraps_into_monday() {
    let b = build(stages(&["run.start_day_of_week=6", "run.start_hour=23.99"]));
    sound(&b);
    let dt = dt_of(&b);
    let n = &b.s.native;
    assert_eq!(n.minute, WEEK - 1);
    let st = pz_stay(&b);
    assert_eq!((st.admitted, st.discharged), (0, (360.0 / dt).ceil() as i64));
    assert_eq!(n.week_minute_at(1), (dt as u32) - 1);
    // in hospital until discharge, never again
    let now = |t| n.now(&b.sched, st.person, t);
    assert_eq!(now(st.discharged - 1).source, Source::Stay);
    assert_ne!(now(st.discharged).doing, Some(Doing::Hospital));
    let week = (f64::from(WEEK) / dt) as i64;
    assert_ne!(now(week).doing, Some(Doing::Hospital));
    // shifted or doubled overrides are still refused
    let mut sched = b.sched.clone();
    sched.overrides.retain(|x| x.0 != st.person);
    assert!(start::build(&b.st, &b.pop, &b.ordinary, &sched, b.cast.clone()).is_err());
}

/// The stay is one-off in the companion file: decoded, the start-week plan still has the
/// hospital block at the start minute every week, but the time-aware lookup puts patient zero
/// in hospital only while admitted, back to the ordinary week after discharge and a week later,
/// and restores work and care the admissions displaced.
#[test]
fn decoded_stays_end_and_the_ordinary_week_returns() {
    let b = build(stages(&["run.start_day_of_week=2", "run.start_hour=10.5"]));
    sound(&b);
    let tz = b.s.snapshot.encode("t").unwrap();
    let sha = sim_core::sha256::hex(&tz);
    let bytes = start::file::encode(&b.pop, &b.sched, &b.cast, &b.s.native, &sha);
    let (_, week, _, n) = start::file::decode(bytes).unwrap();
    assert_eq!(n, b.s.native);
    assert_eq!(n.ordinary, b.ordinary);
    let dt = n.dt_min;
    let wk = (f64::from(WEEK) / dt).round() as i64;
    let pz = n.patient_zero.unwrap();
    let st = pz_stay(&b);
    // the old reading: the plan alone repeats the admission next week
    assert_eq!(week.plans[pz as usize].block_at(n.week_minute_at(wk)).unwrap().doing, Doing::Hospital);
    // the time-aware reading
    assert_eq!(n.now(&week, pz, 0).source, Source::Stay);
    assert_eq!(n.now(&week, pz, st.discharged - 1).source, Source::Stay);
    assert_ne!(n.now(&week, pz, st.discharged).doing, Some(Doing::Hospital));
    for t in [wk, wk + st.discharged / 2, wk + st.discharged - 1] {
        let now = n.now(&week, pz, t);
        assert_eq!(now.source, Source::Ordinary, "tick {t}");
        assert_eq!(now.doing, b.ordinary.plans[pz as usize].block_at(n.week_minute_at(t)).map(|x| x.doing));
    }
    // displaced work: an inpatient whose ordinary work overlapped the stay works again a week on
    let mut work_back = 0;
    let mut care_back = 0;
    for s in &n.stays {
        let p = s.person;
        for t in s.admitted.max(0)..s.discharged {
            let m = n.week_minute_at(t);
            let ord = b.ordinary.plans[p as usize].block_at(m).map(|x| x.doing);
            if ord == Some(Doing::Work) {
                assert_eq!(n.now(&week, p, t).doing, Some(Doing::Hospital));
                let later = n.now(&week, p, t + wk);
                assert_eq!((later.doing, later.source), (Some(Doing::Work), Source::Ordinary));
                work_back += 1;
                break;
            }
        }
    }
    // displaced care: a child whose carer was admitted has another carer now, the patient again
    // a week later
    for l in &b.ordinary.care {
        let Some(s) = n.stays.iter().find(|s| s.person == l.carer) else { continue };
        let block = sched::Block { start: l.start, len: l.len, place: sched::Place::Home, doing: Doing::Handoff };
        let Some(t) = (0..s.discharged).find(|&t| block.covers(n.week_minute_at(t))) else { continue };
        let (now, src) = n.carers_at(&week, l.child, t);
        assert_eq!(src, Source::StartWeek);
        assert!(now.iter().all(|x| x.carer != l.carer), "an admitted carer still cares for #{}", l.child);
        let (later, src) = n.carers_at(&week, l.child, t + wk);
        assert_eq!(src, Source::Ordinary);
        assert!(later.iter().any(|x| x.carer == l.carer));
        care_back += 1;
    }
    assert!(work_back > 0 && care_back > 0, "work {work_back} care {care_back}");
    // exceptions end within the stays, and only people the stays touched have one
    let last = n.stays.iter().map(|s| s.discharged).max().unwrap();
    assert!(n.until.iter().all(|&(_, t)| t > 0 && t <= last));
    assert!(n.until.len() < b.pop.n() / 10);
}

/// Stays are checked in minutes: half-minute ticks are fine, an overlong stay is not.
#[test]
fn stay_lengths_are_checked_in_minutes() {
    let b = build(stages(&["run.tick_minutes=0.5"]));
    sound(&b);
    let long = b.s.native.stays.iter().map(|s| s.discharged - s.admitted).max().unwrap();
    assert!(long > 2016, "a four-day stay spans {long} half-minute ticks");
    let b = build(stages(&[]));
    let fires = |f: &dyn Fn(&mut Start), want: &str| {
        let mut s = clone_start(&b.s);
        f(&mut s);
        let v = check::violations(&s, &b.st, &b.pop, &b.sched, &b.cast);
        assert!(v.iter().any(|x| x.contains(want)), "expected {want:?}, got {:?}", &v[..v.len().min(5)]);
    };
    let wk = (f64::from(WEEK) / dt_of(&b)) as i64;
    fires(&|s| s.native.stays[0].discharged += wk, "longer than a week");
    fires(&|s| s.native.stays[0].discharged += 1, "not the cast's in ticks");
    fires(&|s| s.native.until.clear(), "no exception end");
    fires(&|s| s.native.until[0].1 += wk, "exception ends");
}

/// Patient zero's timer with the strain off, at 10-minute ticks: round half to even, never 0.
#[test]
fn patient_zero_timer_rounds_half_to_even_and_never_zero() {
    for (timer, want) in [("25", 2), ("35", 4), ("0", 1), ("15", 2), ("44", 4), ("46", 5)] {
        let t = format!("infection.patient_zero_timer_min={timer}");
        let b = build(stages(&["strain.enabled=false", "run.tick_minutes=10", &t]));
        sound(&b);
        let pz = b.cast.hospital.patient_zero.unwrap() as usize;
        assert_eq!(b.s.snapshot.sim.H.turn_tick.data[pz], want, "timer {timer}");
    }
}
