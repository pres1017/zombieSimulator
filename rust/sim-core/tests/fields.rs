//! C2: the sound, light and moan fields (`Sim.step` from `_emit` up to `zombies.step`).
//! Field rules (ties, carryover, short ranges, map edges), the stage order, day and night,
//! silence, generators in a power failure, moans every third tick, the dog warning and its
//! saved throttle, and exact save/resume across dusk.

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
fn the_dog_warning_state_is_created_lazily_and_survives_a_save() {
    let mut s = snapshot(&[]);
    s.sim.z_cnt3.data.iter_mut().for_each(|x| *x = 1.0);
    let (mut r, reps) = run(s, 1);
    let warnings = reps.iter().flat_map(|r| &r.events).filter(|e| e.contains("\"k\":\"dog_warning\"")).count();
    assert!(warnings > 0);
    let logged = r.sim().b_dog_logged.as_ref().expect("the throttle exists once a dog warned");
    assert_eq!(logged.0.len(), warnings);
    assert!(r.sim().social.joined.is_some(), "family groups formed");
    assert!(r.sim().H.aware.data.iter().any(|&a| a));
    // the dead never leave, so no warning is fresh again (the repeat is tested below)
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

const M_INSIDE: i8 = 0;
const A_ROUTINE: i8 = 0;
const A_STAY: i8 = 1;
const A_FOLLOW: i8 = 23;

/// A household of exactly two adults, put at home inside, awake, unaware, ungrouped and at their
/// routine, with a dog at home; nobody else in the county is near the dead, and only their house's
/// cell has the dead nearby (set it with [`threat`]). Returns (a, b, building), a < b.
fn two_at_home(s: &mut Snapshot) -> (usize, usize, usize) {
    let h = &s.sim.H;
    let k = h
        .hh_members
        .iter()
        .position(|m| {
            m.len() == 2
                && m.iter().all(|&p| {
                    let p = p as usize;
                    h.alive.data[p] && !h.dependent.data[p] && h.age.data[p] >= 18 && h.home.data[p] >= 0
                })
                && h.home.data[m[0] as usize] == h.home.data[m[1] as usize]
        })
        .expect("a two-adult household");
    let (a, b) = (h.hh_members[k][0] as usize, h.hh_members[k][1] as usize);
    let (a, b) = (a.min(b), a.max(b));
    let home = h.home.data[a] as usize;
    let wb = &mut s.sim.world.b;
    wb.dogs.data[home] = 1;
    let (x, y) = (wb.x.data[home], wb.y.data[home]);
    let h = &mut s.sim.H;
    for p in [a, b] {
        h.b.data[p] = home as i32;
        h.x.data[p] = x;
        h.y.data[p] = y;
        h.mode.data[p] = M_INSIDE;
        h.asleep.data[p] = false;
        h.aware.data[p] = false;
        h.group.data[p] = -1;
        h.action.data[p] = A_ROUTINE;
        h.decide_now.data[p] = false;
        h.knows_sound_rule.data[p] = false;
        h.fear.data[p] = 0.0;
    }
    s.sim.z_cnt3.data.iter_mut().for_each(|z| *z = 0.0);
    (a, b, home)
}

/// The dead near (on) or gone from (off) one building's cell.
fn threat(s: &mut sim_core::state::generated::Sim, home: usize, on: bool) {
    let c = field::cell_of_f32(&s.sound, s.world.b.x.data[home], s.world.b.y.data[home]);
    s.z_cnt3.data[c] = if on { 1.0 } else { 0.0 };
}

fn events_of<'a>(evs: impl IntoIterator<Item = &'a String>, kind: &str) -> Vec<serde_json::Value> {
    evs.into_iter().map(|e| serde_json::from_str::<serde_json::Value>(e).unwrap()).filter(|v| v["k"] == kind).collect()
}

#[test]
fn both_housemates_take_the_dog_warning_whichever_has_the_lower_id() {
    // the leader is the lower id, then the higher: each resident gets the whole direct warning
    for leader_first in [true, false] {
        let mut s = snapshot(&[]);
        let (a, b, home) = two_at_home(&mut s);
        let (lead, follow) = if leader_first { (a, b) } else { (b, a) };
        s.sim.H.leadership.data[lead] = 9.0;
        s.sim.H.leadership.data[follow] = 0.0;
        threat(&mut s.sim, home, true);
        let (r, reps) = run(s, 1);
        let evs: Vec<&String> = reps.iter().flat_map(|r| &r.events).collect();
        let h = &r.sim().H;
        for p in [a, b] {
            assert!(h.aware.data[p] && h.decide_now.data[p] && !h.asleep.data[p], "{p}");
            assert_eq!(h.aware_tick.data[p], 0, "{p}: aware from the warning's tick");
            assert!(r.sim().saw.data[p], "{p}: a witness");
            assert!(h.fear.data[p] >= 3.0, "{p}");
            assert!(r.sim().know.level.data[p] >= 1, "{p}: knows something is wrong");
        }
        let aware: Vec<i64> = events_of(evs.iter().copied(), "aware")
            .iter()
            .filter(|v| v["how"] == "dog" && v["bld"] == home as i64)
            .map(|v| v["a"].as_i64().unwrap())
            .collect();
        assert_eq!(aware, vec![a as i64, b as i64], "one direct warning each, in id order");
        let groups: Vec<_> =
            events_of(evs.iter().copied(), "group_formed").into_iter().filter(|v| v["bld"] == home as i64).collect();
        assert_eq!(groups.len(), 1, "the family bands together once");
        assert_eq!(groups[0]["a"], lead as i64);
        assert_eq!(h.group.data[a], h.group.data[b]);
        assert_eq!(h.action.data[lead], A_STAY, "the leader stays put");
        assert_eq!(h.action.data[follow], A_FOLLOW, "the other follows");
    }
}

#[test]
fn told_by_family_is_not_the_same_as_warned() {
    let mut s = snapshot(&[]);
    let (a, b, _) = two_at_home(&mut s);
    s.sim.H.leadership.data[a] = 9.0;
    s.sim.H.leadership.data[b] = 0.0;
    let mut r = Run::new(s).unwrap();
    r.world_stage().unwrap();
    // a learns directly; b is only told by a
    let evs = r.make_aware(a, "saw").unwrap();
    let h = &r.sim().H;
    assert!(h.aware.data[b] && h.aware_tick.data[b] == 0, "told: aware from now");
    assert!(!r.sim().saw.data[b] && h.fear.data[b] == 0.0 && !h.decide_now.data[b], "but not a witness");
    assert_eq!(h.action.data[b], A_FOLLOW, "and follows the family");
    assert_eq!(events_of(&evs, "aware").len(), 1);
    assert_eq!(events_of(&evs, "group_formed").len(), 1);
    // b then sees for themselves in the same tick: the direct effects, once, and no second group
    let evs = r.make_aware(b, "saw").unwrap();
    let h = &r.sim().H;
    assert!(r.sim().saw.data[b] && h.fear.data[b] >= 3.0 && h.decide_now.data[b]);
    assert_eq!(h.action.data[b], A_FOLLOW, "still following");
    assert_eq!(events_of(&evs, "aware").len(), 1);
    assert!(events_of(&evs, "group_formed").is_empty());
    assert!(r.make_aware(b, "saw").unwrap().is_empty(), "only once");
}

/// Runs n ticks through fields, returning the dog-warning events for `home` and the reports.
fn ticks(r: &mut Run, n: i64) -> Vec<StageReport> {
    let mut out = vec![];
    for _ in 0..n {
        r.world_stage().unwrap();
        out.push(r.fields_stage().unwrap());
        r.close_partial_tick();
    }
    out
}

fn warnings_at(reps: &[StageReport], home: usize) -> Vec<serde_json::Value> {
    events_of(reps.iter().flat_map(|r| &r.events), "dog_warning")
        .into_iter()
        .filter(|v| v["bld"] == home as i64)
        .collect()
}

#[test]
fn a_repeat_warning_wakes_the_house_but_is_logged_once_a_week() {
    // a silent warning: the keeper hushes the dog; the housemate sleeps
    let mut s = snapshot(&["run.start_hour=12"]);
    let (keeper, sleeper, home) = two_at_home(&mut s);
    s.sim.H.knows_sound_rule.data[keeper] = true;
    s.sim.H.survival.data[keeper] = 9.0;
    s.sim.H.asleep.data[sleeper] = true;
    let tpd = s.sim.ticks_per_day;
    threat(&mut s.sim, home, true);
    let mut r = Run::new(s).unwrap();
    let first = ticks(&mut r, 1);
    let w = warnings_at(&first, home);
    assert_eq!(w.len(), 1);
    assert_eq!(w[0]["quiet"], true, "the keeper kept the dog quiet");
    assert_eq!(w[0]["t"], 0);
    assert!(!r.sim().H.asleep.data[sleeper], "the warning woke the sleeper");
    // the dead stay 10 ticks (last seen at tick 10), then go
    ticks(&mut r, 10);
    threat(&mut r.snap.sim, home, false);
    // back at tick 82 (72 ticks after the last sign): not fresh, nobody is woken
    ticks(&mut r, 82 - 11);
    assert_eq!(r.sim().tick, 82);
    r.snap.sim.H.asleep.data[sleeper] = true;
    r.snap.sim.H.decide_now.data[sleeper] = false;
    threat(&mut r.snap.sim, home, true);
    let t82 = ticks(&mut r, 1);
    assert!(warnings_at(&t82, home).is_empty());
    assert!(r.sim().H.asleep.data[sleeper] && !r.sim().H.decide_now.data[sleeper], "72 ticks: still the same threat");
    // gone again after tick 82; back at tick 155 (73 ticks later): a fresh warning, inside the week
    threat(&mut r.snap.sim, home, false);
    ticks(&mut r, 155 - 83);
    r.snap.sim.H.asleep.data[sleeper] = true;
    r.snap.sim.H.decide_now.data[sleeper] = false;
    threat(&mut r.snap.sim, home, true);
    let t155 = ticks(&mut r, 1);
    assert!(warnings_at(&t155, home).is_empty(), "the log keeps quiet within the week");
    assert!(!r.sim().H.asleep.data[sleeper] && r.sim().H.decide_now.data[sleeper], "73 ticks: woken again");
    // one week after the first log (tick 0), each after a fresh gap: a tick short of the week the
    // warning wakes them but is not logged; at the week it is logged. Saved at the week's eve.
    let week = 7 * tpd;
    threat(&mut r.snap.sim, home, false);
    ticks(&mut r, week - 1 - 156);
    assert_eq!(r.sim().tick, week - 1);
    let eve = reload(&mut r);
    let mut short = Run::new(eve.clone()).unwrap();
    short.snap.sim.H.asleep.data[sleeper] = true;
    threat(&mut short.snap.sim, home, true);
    let early = ticks(&mut short, 1);
    assert!(warnings_at(&early, home).is_empty(), "a tick short of the week");
    assert!(!short.sim().H.asleep.data[sleeper], "woken all the same");
    let at_week = |mut r: Run| {
        ticks(&mut r, 1);
        r.snap.sim.H.asleep.data[sleeper] = true;
        threat(&mut r.snap.sim, home, true);
        let reps = ticks(&mut r, 1);
        (r, reps)
    };
    let (r, again) = at_week(r);
    let w = warnings_at(&again, home);
    assert_eq!(w.len(), 1, "a fresh warning a week after the first is logged");
    assert_eq!(w[0]["t"], week);
    assert_eq!(w[0]["quiet"], true);
    assert!(!r.sim().H.asleep.data[sleeper]);
    assert_eq!(r.sim().b_dog_logged.as_ref().unwrap().0.iter().find(|(b, _)| *b == home as i64).unwrap().1, week);
    // and the same from the saved eve, decoded and resumed
    let (back, again2) = at_week(Run::new(eve).unwrap());
    assert_eq!(again2, again);
    assert_eq!(back.sim(), r.sim());
}

#[test]
fn an_audible_warning_is_logged_without_quiet() {
    // every dog with the dead near: some bark, some are hushed; the log says which
    let mut s = snapshot(&[]);
    s.sim.z_cnt3.data.iter_mut().for_each(|x| *x = 1.0);
    let (r, reps) = run(s, 1);
    let w = events_of(reps.iter().flat_map(|r| &r.events), "dog_warning");
    let bark = r.sim().SND.0.iter().find(|(n, _)| n == "dog_bark").unwrap().1;
    let barking: std::collections::HashSet<i64> =
        r.last_sound.iter().filter(|e| e.4 == bark).map(|e| i64::from(e.5)).collect();
    let (mut loud, mut quiet) = (0, 0);
    for v in &w {
        let b = v["bld"].as_i64().unwrap();
        if v["quiet"] == true {
            quiet += 1;
        } else {
            loud += 1;
            assert!(barking.contains(&b), "logged as audible, so the dog barked: {b}");
        }
    }
    assert!(loud > 0 && quiet > 0, "{loud} audible, {quiet} quiet");
}

/// With next to nothing in their tanks some generators run dry, and are silent and dark from then on.
#[test]
fn a_generator_runs_dry() {
    let mut s = snapshot(&["outside.mode=collapse"]);
    (s.sim.power_fail_tick, s.sim.water_fail_tick) = (0, 100_000);
    s.sim.world.b.gen_fuel.data.fill(0.05);
    let (r, reps) = run(s, 24);
    let dry = events_of(reps.iter().flat_map(|r| &r.events), "generator_dry");
    assert!(!dry.is_empty());
    assert!(!dry.iter().any(|e| r.sim().b_gen_on.data[e["bld"].as_u64().unwrap() as usize]));
}

/// The lights go out at dawn: at 06:30, tick 6.
#[test]
fn dawn_puts_the_lights_out() {
    let (r, _) = run(snapshot(&["run.start_hour=6"]), 6);
    assert!(lit(&r.sim().light) > 0);
    let (r, _) = run(snapshot(&["run.start_hour=6"]), 7);
    assert_eq!(lit(&r.sim().light), 0);
}
