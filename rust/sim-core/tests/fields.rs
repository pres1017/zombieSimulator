//! C2: the sound, light and moan fields (`Sim.step` from `_emit` up to `zombies.step`).
//! Field rules (ties, carryover, short ranges, map edges), the stage order, day and night,
//! silence, generators in a power failure, moans every third tick, the dog warning and its
//! saved throttle, and exact save/resume across dusk. The Python comparisons are in
//! tests/test_phase3_c2.py (tools/phase3/c2_scenarios.py).

use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::cast::{self, CastProfile, Scenario};
use sim_core::pop::sched::{self, SchedProfile};
use sim_core::pop::{self, NameTables, Profile};
use sim_core::start;
use sim_core::state::codec::{Dict, Nd};
use sim_core::state::generated::Field;
use sim_core::state::Snapshot;
use sim_core::tick::field::{self, Louds};
use sim_core::tick::{Run, StageReport};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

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

fn run(snap: Snapshot, n: i64) -> (Run, Vec<StageReport>) {
    let mut r = Run::new(snap).unwrap();
    let reps = r.run_ticks(n, "fields").unwrap();
    (r, reps)
}

fn reload(r: &mut Run) -> Snapshot {
    let bytes = r.snapshot().encode("t").unwrap();
    Snapshot::from_fixture(&sim_core::fixture::Fixture::parse(bytes).unwrap()).unwrap()
}

fn lit(f: &Field) -> usize {
    f.level.data.iter().filter(|&&x| x > 0.0).count()
}

fn nd<T>(v: Vec<T>) -> Nd<T, 1> {
    Nd { shape: [v.len()], data: v }
}

/// An empty 10 x 10 field of 100 m cells.
fn field(falloff: f64) -> Field {
    let n = 100;
    Field {
        cell: 100,
        record_min_range: 0.0,
        recorded: vec![],
        falloff,
        nx: 10,
        ny: 10,
        level: nd(vec![0.0; n]),
        sx: nd(vec![0.0; n]),
        sy: nd(vec![0.0; n]),
        sb: nd(vec![-1; n]),
        kind: nd(vec![0; n]),
        _offsets: Dict(vec![]),
        _touched: nd(vec![]),
        ex: vec![],
        ey: vec![],
        er: vec![],
        el: vec![],
        eb: vec![],
        ek: vec![],
        batches: vec![],
    }
}

#[test]
fn field_rules_ties_short_ranges_edges_and_carryover() {
    let mut f = field(0.8);
    // two equal emitters in one cell: the later one wins the cell
    field::emit(&mut f, 450.0, 450.0, 300.0, 0.5, 1, 7);
    field::emit(&mut f, 460.0, 460.0, 300.0, 0.5, 2, 8);
    assert_eq!(field::build(&mut f), 2);
    let c = 4 * 10 + 4;
    assert_eq!((f.sb.data[c], f.kind.data[c]), (8, 2));
    assert_eq!(f.level.data[c], 0.5);
    // a range under 0.75 of a cell reaches its own cell only, at max(0.15, 1 - cell/2/r)
    field::emit(&mut f, 50.0, 50.0, 30.0, 0.4, 3, -1);
    field::build(&mut f);
    assert_eq!(lit(&f), 1);
    assert_eq!(f.level.data[0], 0.4 * 0.15);
    // the previous build's cells are cleared; sx, sy and kind stay where nothing is heard now
    assert_eq!(f.level.data[c], 0.0);
    assert_eq!(f.sb.data[c], -1);
    assert_eq!(f.kind.data[c], 2);
    // at the map's corner the disk is clipped to the grid
    field::emit_many(&mut f, vec![10.0], vec![10.0], 250.0, Louds::One(1.0), 4, None);
    field::build(&mut f);
    let full = f._offsets.0.iter().find(|(k, _)| *k == 3).unwrap().1 .0.data.len();
    assert!(lit(&f) < full && lit(&f) > 0, "{} of {full}", lit(&f));
    assert!(f.level.data.iter().all(|&x| (0.0..=1.0).contains(&x)));
    // silence: a build with no emitters leaves an empty field
    assert_eq!(field::build(&mut f), 0);
    assert_eq!(lit(&f), 0);
    assert!(f._touched.data.is_empty());
}

#[test]
fn the_fields_stage_follows_the_world_stage_and_is_recorded() {
    let mut r = Run::new(snapshot(&[])).unwrap();
    assert!(r.fields_stage().is_err(), "fields before the world stage of the tick");
    r.world_stage().unwrap();
    let rep = r.fields_stage().unwrap();
    assert_eq!(rep.tick, 0);
    assert_eq!(r.sim().tick, 0, "the clock does not move between stages");
    assert!(r.fields_stage().is_err(), "the fields stage runs once a tick");
    r.close_partial_tick();
    assert_eq!(r.partial, vec![(0, vec!["world", "fields"])]);
    assert_eq!(r.snapshot().meta.provenance["partial_ticks"]["stages"], serde_json::json!(["world", "fields"]));
}

#[test]
fn friday_night_is_repeatable_and_lit() {
    let s = snapshot(&[]);
    let (mut a, ra) = run(s.clone(), 12);
    let (mut b, rb) = run(s, 12);
    assert_eq!(ra, rb);
    assert_eq!(a.snapshot().encode("t").unwrap(), b.snapshot().encode("t").unwrap());
    // 21:00 on a Friday: people talking indoors, house lights on
    assert!(lit(&a.sim().sound) > 0);
    assert!(lit(&a.sim().light) > 0);
    // the night lights draw from the shared generator
    assert_ne!(a.sim().rng, snapshot(&[]).sim.rng);
}

#[test]
fn day_clears_the_light_and_dusk_lights_it() {
    let (r, _) = run(snapshot(&["run.start_hour=10"]), 6);
    assert_eq!(lit(&r.sim().light), 0);
    let mut r = Run::new(snapshot(&["run.start_hour=18.5"])).unwrap();
    for t in 0..8 {
        r.world_stage().unwrap();
        r.fields_stage().unwrap();
        // 19:00 is tick 6
        assert_eq!(lit(&r.sim().light) > 0, t >= 6, "tick {t}");
        r.close_partial_tick();
    }
}

#[test]
fn silence_when_everyone_sleeps() {
    let mut s = snapshot(&[]);
    s.sim.H.asleep.data.iter_mut().for_each(|x| *x = true);
    let (r, _) = run(s, 6);
    assert_eq!(lit(&r.sim().sound), 0);
    assert_eq!(lit(&r.sim().light), 0);
}

#[test]
fn generators_start_when_the_power_fails() {
    let mut s = snapshot(&["outside.mode=collapse"]);
    s.sim.power_fail_tick = 0;
    s.sim.water_fail_tick = 100_000;
    let fuel0: f32 = s.sim.world.b.gen_fuel.data.iter().sum();
    let (r, reps) = run(s, 3);
    let sim = r.sim();
    assert!(!sim.util.grid_up);
    assert!(sim.b_gen_on.data.iter().any(|&x| x), "some generators run in the dark");
    let fuel1: f32 = sim.world.b.gen_fuel.data.iter().sum();
    assert!(fuel1 < fuel0);
    // the generators are heard: some cell's loudest sound is a generator
    let g = sim.SND.0.iter().find(|(k, _)| k == "generator").unwrap().1 as i16;
    assert!(sim.sound.level.data.iter().zip(&sim.sound.kind.data).any(|(&l, &k)| l > 0.0 && k == g));
    assert!(reps.iter().any(|r| r.stage == "fields" && r.changes.iter().any(|c| c.starts_with("b_gen_on:"))));
}

#[test]
fn moans_build_every_third_tick() {
    let mut s = snapshot(&[]);
    let n = 40;
    s.sim.Z.n = n;
    for i in 0..n as usize {
        s.sim.Z.alive.data[i] = true;
        s.sim.Z.x.data[i] = 2200.0 + (i % 8) as f32 * 10.0;
        s.sim.Z.y.data[i] = 2200.0 + (i / 8) as f32 * 10.0;
        s.sim.Z.b.data[i] = -1;
        s.sim.Z.state.data[i] = 0;
        s.sim.Z.fed_t.data[i] = 0;
    }
    let mut r = Run::new(s).unwrap();
    let mut levels = vec![];
    for _ in 0..7 {
        r.world_stage().unwrap();
        r.fields_stage().unwrap();
        levels.push(r.sim().moan.level.data.iter().fold(0.0f32, |a, &b| a.max(b)));
        r.close_partial_tick();
    }
    assert!(levels[0] > 0.0);
    // the field stands between builds, and fades as the crowd's last sign of the living ages
    assert_eq!(levels[1], levels[0]);
    assert_eq!(levels[2], levels[0]);
    assert!(levels[3] < levels[0]);
    assert_eq!(levels[4], levels[3]);
    assert!(levels[6] < levels[3]);
}

#[test]
fn the_dog_warning_wakes_the_house_once_and_is_logged_once_a_week() {
    let mut s = snapshot(&[]);
    s.sim.z_cnt3.data.iter_mut().for_each(|x| *x = 1.0);
    let (mut r, reps) = run(s, 1);
    let warnings = reps.iter().flat_map(|r| &r.events).filter(|e| e.contains("\"k\":\"dog_warning\"")).count();
    assert!(warnings > 0);
    let logged = r.sim().b_dog_logged.as_ref().expect("the throttle exists once a dog warned");
    assert_eq!(logged.0.len(), warnings);
    assert!(r.sim().social.joined.is_some(), "family groups formed");
    assert!(r.sim().H.aware.data.iter().any(|&a| a));
    // 73 ticks later the dogs warn again, but within a week the log stays quiet
    let more = r.run_ticks(80, "fields").unwrap();
    assert!(!more.iter().flat_map(|r| &r.events).any(|e| e.contains("\"k\":\"dog_warning\"")));
    // the throttle and the join times survive a save
    let back = reload(&mut r);
    assert_eq!(back.sim.b_dog_logged, r.sim().b_dog_logged);
    assert_eq!(back.sim.social.joined, r.sim().social.joined);
}

#[test]
fn save_and_resume_across_dusk_is_exact() {
    let mut s = snapshot(&["run.start_hour=18.5"]);
    s.sim.z_cnt3.data.iter_mut().for_each(|x| *x = 1.0);
    let (mut whole, rw) = run(s.clone(), 12);
    let (mut first, r1) = run(s, 4);
    let back = reload(&mut first);
    let (mut rest, r2) = run(back, 8);
    assert_eq!(rest.sim(), whole.sim());
    let joined: Vec<_> = r1.into_iter().chain(r2).collect();
    assert_eq!(joined, rw);
    let (a, b) = (reload(&mut whole), reload(&mut rest));
    assert_eq!(a.meta.events, b.meta.events);
    assert_eq!(a.meta.provenance["partial_ticks"], b.meta.provenance["partial_ticks"]);
    assert_eq!(a.meta.provenance["partial_ticks"]["count"], 12);
}
