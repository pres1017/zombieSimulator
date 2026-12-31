//! C1: the world stage (clock and world updates up to field emission) on the native start.
//! Repeatability, exact save/resume, the clock advancing only where `Sim.step` advances it, a
//! forced utility failure before, at and after its hourly check, the alert and the cordon, a
//! non-default step, disabled events, and when a change becomes visible to the next stage.

use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::cast::{self, CastProfile, Scenario};
use sim_core::pop::sched::{self, SchedProfile};
use sim_core::pop::{self, NameTables, Profile};
use sim_core::start;
use sim_core::state::Snapshot;
use sim_core::tick::{Run, StageReport};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The small county's tick-zero snapshot with these overrides, as `zsim start` builds it.
fn snapshot(sets: &[&str]) -> Snapshot {
    let sets: Vec<String> = sets.iter().map(|s| s.to_string()).collect();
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
    start::build(&st, &pop, &ordinary, &sc, c).unwrap().snapshot
}

const FAST_ALERT: [&str; 2] = ["time.broadcast_after_infected=1", "time.alert_delay_hours=0.5"];

fn run(snap: Snapshot, n: i64) -> (Run, Vec<StageReport>) {
    let mut r = Run::new(snap).unwrap();
    let reps = r.run_world_ticks(n).unwrap();
    (r, reps)
}

/// (tick, kind) of every event the reports carry
fn kinds(reps: &[StageReport]) -> Vec<(i64, String)> {
    reps.iter()
        .flat_map(|r| r.events.iter().map(move |e| (r.tick, serde_json::from_str::<serde_json::Value>(e).unwrap())))
        .map(|(t, v)| {
            assert_eq!(v["t"], t, "an event carries the tick it was logged in");
            (t, v["k"].as_str().unwrap().to_string())
        })
        .collect()
}

fn at(reps: &[StageReport], kind: &str) -> Vec<i64> {
    kinds(reps).into_iter().filter(|(_, k)| k == kind).map(|(t, _)| t).collect()
}

#[test]
fn friday_evening_to_midnight_is_quiet_and_repeatable() {
    let s = snapshot(&[]);
    assert_eq!(s.sim.tick, 0);
    let (mut a, ra) = run(s.clone(), 48);
    let (mut b, rb) = run(s, 48);
    // Friday 20:00 + 48 five-minute ticks = Saturday 00:00
    assert_eq!(a.sim().tick, 48);
    assert_eq!(a.minute(), a.sim().start_min + 48.0 * 5.0);
    assert_eq!(a.hour(), 0.0);
    assert!(kinds(&ra).is_empty(), "nothing is due on the first evening: {:?}", kinds(&ra));
    assert_eq!(ra, rb);
    let (ea, eb) = (a.snapshot().encode("t").unwrap(), b.snapshot().encode("t").unwrap());
    assert_eq!(ea, eb, "two runs from the same snapshot write the same bytes");
}

#[test]
fn the_stage_does_not_advance_the_clock_and_partial_ticks_are_recorded() {
    let s = snapshot(&[]);
    let mut r = Run::new(s).unwrap();
    let rep = r.world_stage().unwrap();
    assert_eq!(rep.tick, 0);
    assert_eq!(r.sim().tick, 0, "the world stage runs before Sim.step advances the clock");
    assert!(r.partial.is_empty());
    r.close_partial_tick();
    assert_eq!(r.sim().tick, 1);
    assert_eq!(r.snap.meta.tick, 1);
    assert_eq!(r.partial, vec![(0, vec!["world"])]);
    let p = &r.snapshot().meta.provenance["partial_ticks"];
    assert_eq!(p["count"], 1);
    assert_eq!(p["stages"], serde_json::json!(["world"]));
    // no daily summary from a partial tick: _record_day belongs to the whole step
    assert!(r.sim().curve.is_empty());
}

fn reload(r: &mut Run) -> Snapshot {
    let bytes = r.snapshot().encode("t").unwrap();
    Snapshot::from_fixture(&sim_core::fixture::Fixture::parse(bytes).unwrap()).unwrap()
}

#[test]
fn save_and_resume_is_exact() {
    let s = snapshot(&FAST_ALERT);
    let (mut whole, rw) = run(s.clone(), 120);
    let (mut first, r1) = run(s, 50);
    let back = reload(&mut first);
    let (mut rest, r2) = run(back, 70);
    assert_eq!(rest.sim(), whole.sim());
    assert_eq!(rest.snapshot().meta.events, whole.snapshot().meta.events);
    let joined: Vec<_> = r1.into_iter().chain(r2).collect();
    assert_eq!(joined, rw);
    // the partial-tick record counts every harness tick since tick zero, resumed or not
    let (a, b) = (reload(&mut whole), reload(&mut rest));
    let (pa, pb) = (&a.meta.provenance["partial_ticks"], &b.meta.provenance["partial_ticks"]);
    assert_eq!(pa, pb);
    assert_eq!(pa["count"], 120);
    assert_eq!(pb["count"], 120);
    assert_eq!(pb["stages"], serde_json::json!(["world"]));
    assert_eq!(rest.partial.len(), 70, "this run's own ticks");
    assert_eq!(rest.partial_total(), 120);
    // a zero-tick re-save keeps the record, and saving twice writes the same record
    let (mut again, none) = run(b.clone(), 0);
    assert!(none.is_empty());
    let c = reload(&mut again);
    assert_eq!(c.meta.provenance["partial_ticks"], *pa);
    let c2 = reload(&mut again);
    assert_eq!(c2.meta.provenance["partial_ticks"], *pa);
    assert_eq!(again.snapshot().encode("t").unwrap(), again.snapshot().encode("t").unwrap());
    // and a resume after the zero-tick re-save still counts from 120
    let (mut more, _) = run(c, 5);
    assert_eq!(reload(&mut more).meta.provenance["partial_ticks"]["count"], 125);
    // a tick-zero start has no record until a tick is run
    let (mut zero, _) = run(snapshot(&[]), 0);
    assert!(zero.snapshot().meta.provenance.get("partial_ticks").is_none());
}

#[test]
fn a_malformed_partial_tick_record_is_refused() {
    let mut s = snapshot(&[]);
    s.meta.provenance["partial_ticks"] = serde_json::json!({"count": "many", "stages": ["world"]});
    assert!(Run::new(s).is_err_and(|e| e.to_string().contains("partial_ticks")));
}

/// collapse mode: the grid fails at the first hourly check at or after power_fail_tick
fn collapse(fail: i64) -> Vec<StageReport> {
    let mut s = snapshot(&["outside.mode=collapse"]);
    s.sim.power_fail_tick = fail;
    s.sim.water_fail_tick = 100_000;
    run(s, 48).1
}

#[test]
fn a_forced_power_failure_before_at_and_after_its_hourly_check() {
    assert_eq!(at(&collapse(23), "power_out"), vec![24]);
    assert_eq!(at(&collapse(24), "power_out"), vec![24]);
    assert_eq!(at(&collapse(25), "power_out"), vec![36]);
    // no failure inside the window: the deadline after it
    assert!(at(&collapse(49), "power_out").is_empty());
}

#[test]
fn a_power_failure_is_visible_to_the_next_stage_in_the_same_tick() {
    let mut s = snapshot(&["outside.mode=collapse"]);
    s.sim.power_fail_tick = 24;
    s.sim.water_fail_tick = 100_000;
    let mut r = Run::new(s).unwrap();
    for _ in 0..24 {
        r.world_stage().unwrap();
        r.close_partial_tick();
    }
    assert!(r.sim().util.b_power.data.iter().any(|&x| x));
    let rep = r.world_stage().unwrap();
    // still tick 24: the field emission that follows in the same Sim.step reads the dark town
    assert_eq!(rep.tick, 24);
    assert!(!r.sim().util.grid_up);
    assert!(r.sim().util.b_power.data.iter().all(|&x| !x));
    assert!(rep.changes.iter().any(|c| c.starts_with("util.buildings_powered:") && c.ends_with("-> 0")));
    assert!(rep.changes.iter().any(|c| c.starts_with("util.grid_up: true -> false")));
}

#[test]
fn the_alert_roadblocks_and_cordon_follow_the_clock() {
    let (r, reps) =
        run(snapshot(&[&FAST_ALERT[..], &["traffic.cordon_delay_hours=1", "traffic.cordon_days=0.05"]].concat()), 48);
    assert_eq!(at(&reps, "reports"), vec![0]);
    // int(0.5 * 60 / 5) = 6 ticks
    assert_eq!(at(&reps, "alert"), vec![6]);
    assert_eq!(at(&reps, "roadblocks"), vec![6]);
    // int(1 * 60 / 5) = 12 ticks after the alert, then int(0.05 * 288) = 14 ticks
    assert_eq!(at(&reps, "cordon"), vec![18]);
    assert_eq!(at(&reps, "cordon_lifted"), vec![32]);
    let s = r.sim();
    assert_eq!(s.alert_tick, 6);
    assert!(!s.traffic.cordon);
    // the sheriff's posts exist from the alert tick, one per bridge (both directions), but no
    // road is closed yet: `update_roadblocks` closes a post's edges once deputies stand there,
    // a later stage of the step (routine/decide), not the world stage
    assert!(!s.posts.is_empty());
    for p in &s.posts {
        assert_eq!(p.edges.len(), 2);
    }
    assert_eq!(s.traffic.roadblock.data.iter().filter(|&&x| x).count(), 0);
    // panic is set to 1 at the alert and decays once a tick from then on (0.999 a tick)
    assert!(s.panic_level < 1.0 && s.panic_level > 0.95);
}

#[test]
fn a_ten_minute_step_keeps_hours_and_delays_in_minutes() {
    let (r, reps) = run(snapshot(&[&FAST_ALERT[..], &["run.tick_minutes=10"]].concat()), 48);
    assert_eq!(r.sim().dt_min, 10.0);
    assert_eq!(r.sim().util.tph, 6);
    // half an hour = 3 ticks; the cordon six hours (36 ticks) after the alert
    assert_eq!(at(&reps, "alert"), vec![3]);
    assert_eq!(at(&reps, "cordon"), vec![39]);
    // the first hourly work after the alert: tick 6
    assert_eq!(at(&reps, "outside"), vec![6]);
}

#[test]
fn disabled_events_stay_off() {
    let (_, reps) = run(snapshot(&[&FAST_ALERT[..], &["traffic.cordon=false"]].concat()), 120);
    assert_eq!(at(&reps, "alert"), vec![6]);
    assert!(at(&reps, "cordon").is_empty());
    let (r, reps) = run(snapshot(&[&FAST_ALERT[..], &["run.outbreak=false"]].concat()), 120);
    assert!(kinds(&reps).is_empty(), "no outbreak, no reports: {:?}", kinds(&reps));
    assert_eq!(r.sim().alert_tick, -1);
}

#[test]
fn a_forced_storm_draws_from_the_utilities_generator_only() {
    let mut s = snapshot(&[]);
    s.sim.util.next_storm = 12;
    let (r0, _) = run(snapshot(&[]), 11);
    let (r, reps) = run(s, 13);
    assert_eq!(at(&reps, "storm"), vec![12]);
    assert!(r.sim().util.next_storm > 12);
    assert!(r.sim().util.faults > 0);
    // the shared generator and every other stream are untouched by the world stage
    assert_eq!(r.sim().rng, r0.sim().rng);
    assert_ne!(r.sim().util.rng, r0.sim().util.rng);
}

#[test]
fn a_broken_outage_ledger_is_an_error_not_a_panic() {
    let mut s = snapshot(&["outside.mode=collapse"]);
    s.sim.power_fail_tick = 0;
    // a feeder recorded as down whose outage is not open: closing it is Python's KeyError
    s.sim.util.f_on.data[0] = false;
    s.sim.util._open.0.clear();
    let mut r = Run::new(s).unwrap();
    // the grid going down closes only open outages; the ledger is consistent again after it
    assert!(r.world_stage().is_ok());
    let mut s = snapshot(&[]);
    s.sim.util.f_on.data[0] = false;
    s.sim.util.f_ready.data[0] = 0;
    s.sim.util._open.0.clear();
    s.sim.util.next_storm = 1_000_000;
    let mut r = Run::new(s).unwrap();
    // a repair crew finds a feeder with no open outage
    let mut err = None;
    for _ in 0..288 {
        if let Err(e) = r.world_stage() {
            err = Some(e.to_string());
            break;
        }
        r.close_partial_tick();
    }
    assert!(err.is_some_and(|e| e.contains("no open outage")));
}

#[test]
fn the_alert_changes_the_world_not_what_residents_know() {
    let s = snapshot(&FAST_ALERT);
    let h0 = s.sim.H.clone();
    let mut r = Run::new(s).unwrap();
    for _ in 0..6 {
        r.world_stage().unwrap();
        r.close_partial_tick();
    }
    let rep = r.world_stage().unwrap();
    assert!(rep.events.iter().any(|e| e.contains("\"k\":\"alert\"")));
    assert_eq!(r.sim().alert_tick, 6);
    // the world changed this tick; no resident did: learning it is _perceive's and know's work
    assert_eq!(r.sim().H, h0);
    let reach = r.alert_reach();
    assert_eq!(reach["alert_tick"], 6);
    assert_eq!(reach["residents"]["aware"], 0);
    let res = &reach["residents"];
    let awake = res["unaware"].as_u64().unwrap() - res["asleep"].as_u64().unwrap();
    assert_eq!(
        res["awake_indoors_with_power"].as_u64().unwrap() + res["awake_word_of_mouth_only"].as_u64().unwrap(),
        awake
    );
    // with the grid down before the alert, nobody indoors has a working TV
    let mut s = snapshot(&[&FAST_ALERT[..], &["outside.mode=collapse"]].concat());
    s.sim.power_fail_tick = 0;
    s.sim.water_fail_tick = 100_000;
    let mut r = Run::new(s).unwrap();
    for _ in 0..7 {
        r.world_stage().unwrap();
        if r.sim().alert_tick == r.sim().tick {
            break;
        }
        r.close_partial_tick();
    }
    let reach = r.alert_reach();
    assert_eq!(reach["residents"]["awake_indoors_with_power"], 0);
    assert_eq!(reach["world"]["phones_ok"], false, "the phone network follows the grid 6 ticks later");
}

/// A storm once the county knows: lines come down and are told of, and crews put them up again within the day.
#[test]
fn what_a_storm_brings_down_is_put_up_again() {
    let mut s = snapshot(&FAST_ALERT);
    s.sim.util.next_storm = 12;
    let (_, reps) = run(s, 288);
    assert_eq!(at(&reps, "storm")[0], 12);
    let (down, up) = (at(&reps, "power_fault"), at(&reps, "power_restored"));
    assert!(!down.is_empty() && !up.is_empty() && down[0] >= 12 && up[0] > down[0], "{down:?} {up:?}");
}

/// The water plant is low on diesel and nobody is left to run it: a tanker comes at the first hour, and the state's
/// own people at the first hour after the alert.
#[test]
fn the_state_looks_after_the_water_plant() {
    let mut s = snapshot(&FAST_ALERT);
    let u = &mut s.sim.util;
    (u.plant_fuel, u.last_delivery) = (10.0, -1000);
    u.op_quit.data.fill(true);
    let (_, reps) = run(s, 48);
    assert_eq!((at(&reps, "fuel_delivery"), at(&reps, "outside_staff")), (vec![0], vec![12]));
}

#[test]
fn the_radio_station_goes_silent() {
    let mut s = snapshot(&[]);
    (s.sim.alert_tick, s.sim.radio_off_tick) = (0, 7);
    assert_eq!(at(&run(s, 48).1, "radio_station_silent"), vec![7]);
}

/// The grid fails with no diesel at the plant, and it stops. What is in the towers lasts two hours, no longer.
#[test]
fn the_water_towers_run_dry() {
    let mut s = snapshot(&["outside.mode=collapse"]);
    (s.sim.power_fail_tick, s.sim.water_fail_tick) = (0, 100_000);
    (s.sim.util.storage, s.sim.util.plant_fuel) = (2.0, 0.0);
    let (_, reps) = run(s, 48);
    assert_eq!([at(&reps, "power_out"), at(&reps, "plant_off"), at(&reps, "water_out")], [vec![0], vec![0], vec![12]]);
}

/// The world outside is going the same way. Under some strain there are blackouts in the evening and the grid
/// holds; under all of it, it fails for good.
#[test]
fn blackouts_and_then_no_grid() {
    let outside = [&FAST_ALERT[..], &["outside.loss_for_collapse=0.000001", "outside.follow_days_up=0.05"]].concat();
    let mut s = snapshot(&outside);
    s.sim.util.presence = 0.45;
    let (r, reps) = run(s, 288);
    assert!(!at(&reps, "blackouts").is_empty() && at(&reps, "power_out").is_empty() && r.sim().util.grid_up);
    let mut s = snapshot(&[&outside[..], &["outside.grid_fail_hold_days=0.25"]].concat());
    s.sim.util.presence = 1.0;
    let (r, reps) = run(s, 2 * 288);
    // (a quarter of a day over the limit: 72 ticks)
    assert_eq!((at(&reps, "blackouts")[0], at(&reps, "power_out")), (0, vec![72]));
    assert!(!r.sim().util.grid_up && !at(&reps, "outside").is_empty());
}
