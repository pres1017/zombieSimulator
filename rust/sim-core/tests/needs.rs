//! Phase 3 C5.3: those who got out (`Evacuation.step`), hunger and thirst, and the 06:00 upkeep
//! (`Sim._needs`): scenarios on the small county's native start (tick/evacuation.rs,
//! tick/needs.rs). The door fight's tests are in tests/encounters.rs and tests/decide.rs.

use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::cast::{self, CastProfile, Scenario};
use sim_core::pop::sched::{self, SchedProfile};
use sim_core::pop::{self, NameTables, Profile};
use sim_core::start;
use sim_core::state::Snapshot;
use sim_core::tick::routine::Plans;
use sim_core::tick::{Run, StageReport};

const M_INSIDE: i8 = 0;
const M_WALK: i8 = 1;
const M_DEAD: i8 = 4;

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

fn parse(evs: &[String], kind: &str) -> Vec<serde_json::Value> {
    evs.iter().map(|e| serde_json::from_str::<serde_json::Value>(e).unwrap()).filter(|v| v["k"] == kind).collect()
}

fn events(reps: &[StageReport], kind: &str) -> Vec<serde_json::Value> {
    let all: Vec<String> = reps.iter().flat_map(|r| r.events.iter().cloned()).collect();
    parse(&all, kind)
}

fn counter(r: &Run, k: &str) -> i64 {
    r.sim().counters.0.iter().find(|x| x.0 == k).map_or(0, |x| x.1)
}

/// One of the dead in the street at (x, y).
fn spawn(s: &mut Snapshot, x: f32, y: f32) -> usize {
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
    for k in 0..6 {
        z.dmg.data[i * 6 + k] = 0.0;
    }
    i
}

/// The world as it should be after any stage: the dead are dead everywhere (no car, no group,
/// counted nowhere); no one of the undead is left marked as in this tick's fight; nobody has
/// fired rounds they did not have; every bite has its clock.
fn consistent(r: &Run) {
    let s = r.sim();
    let h = &s.H;
    let n = h.n as usize;
    let mut occ = vec![0i32; s.world.n_b as usize];
    for p in 0..n {
        if h.alive.data[p] && h.mode.data[p] == M_INSIDE && h.b.data[p] >= 0 {
            occ[h.b.data[p] as usize] += 1;
        }
    }
    assert_eq!(occ, s.b_occ.data, "occupancy is not a recount");
    assert!(s.scratch_used.data.iter().all(|&u| !u), "one of the dead is still marked as in a fight");
    for p in 0..n {
        assert!(h.ammo.data[p] >= 0, "{p} has {} rounds", h.ammo.data[p]);
        if !h.alive.data[p] {
            if h.mode.data[p] != 3 {
                assert_eq!(h.mode.data[p], M_DEAD, "{p} is dead in mode {}", h.mode.data[p]);
                assert!(h.veh.data[p] < 0 && h.group.data[p] < 0, "{p} is dead and still in a car or a group");
            }
            continue;
        }
        if h.infected.data[p] {
            assert!(
                h.bitten_tick.data[p] >= 0 && h.turn_tick.data[p] > h.bitten_tick.data[p],
                "{p}: a bite with no clock"
            );
        }
    }
}

fn resumed(r: &mut Run, native: &[u8]) -> Run {
    let fx = sim_core::fixture::Fixture::parse(r.snapshot().encode("t").unwrap()).unwrap();
    attached(Snapshot::from_fixture(&fx).unwrap(), native)
}

fn state(r: &mut Run) -> Vec<u8> {
    r.snapshot().encode("t").unwrap()
}

/// The run with its state changed by hand between stages.
fn edit(r: &mut Run, f: impl FnOnce(&mut Snapshot)) {
    let mut s = r.snapshot().clone();
    f(&mut s);
    *r = Run::new(s).unwrap();
}

fn at_tick(r: &mut Run, tick: i64) {
    edit(r, |s| {
        s.sim.tick = tick;
        s.meta.tick = tick;
    });
}

/// Everyone fed and watered.
fn sated(s: &mut Snapshot) {
    let h = &mut s.sim.H;
    h.hunger.data.iter_mut().chain(h.thirst.data.iter_mut()).for_each(|x| *x = 0.0);
}

/// 06:00 on a Tuesday: a mealtime and the day's upkeep both.
const MORNING: [&str; 2] = ["run.start_day_of_week=1", "run.start_hour=6"];
const M_ESCAPED: i8 = 3;

// ------------------------------------------------------------------ those who got out

/// `party` left the county by the first exit, all on this tick.
fn got_out(s: &mut Snapshot, party: &[usize]) -> String {
    let name = s.sim.world.exits[0].name.clone();
    let tick = s.sim.tick;
    let all: Vec<i64> = party.iter().map(|&p| p as i64).collect();
    for &p in party {
        let sim = &mut s.sim;
        if sim.H.mode.data[p] == M_INSIDE {
            sim.b_occ.data[sim.H.b.data[p] as usize] -= 1;
        }
        sim.H.mode.data[p] = M_ESCAPED;
        sim.H.b.data[p] = -1;
        sim.H.escaped_tick.data[p] = tick as i32;
        sim.evacuation.departures.0.push((p as i64, (tick, name.clone(), all.clone())));
        if sim.H.infected.data[p] {
            sim.evacuation.queue.push((i64::from(sim.H.turn_tick.data[p]), "turn".into(), p as i64, tick));
        }
    }
    name
}

/// The first household at home with a grown-up (first in the list) and a child, skipping `skip`.
fn family(s: &Snapshot, skip: usize) -> Vec<usize> {
    let h = &s.sim.H;
    let mut out: Vec<usize> = h
        .hh_members
        .iter()
        .map(|m| m.iter().map(|&p| p as usize).collect::<Vec<_>>())
        .filter(|m| {
            m.iter().all(|&p| h.alive.data[p] && h.mode.data[p] == M_INSIDE && h.b.data[p] == h.home.data[p])
                && m.iter().any(|&p| h.age.data[p] >= 25 && !h.dependent.data[p])
                && m.iter().any(|&p| h.age.data[p] < 12)
        })
        .nth(skip)
        .unwrap();
    out.sort_by_key(|&p| (h.dependent.data[p] || h.age.data[p] < 25, p));
    out
}

/// Someone gets out with a bite and turns an hour down the road, and the child beside them is
/// bitten (every chance set to certain). Six hours after the turning the county hears: that way
/// out closes, the others screen, and a healthy family that left by it is sent back to the
/// line, together, the child with its parent, and not again. Nobody rises on the map.
#[test]
fn a_bite_carried_out() {
    let mut sets = MORNING.to_vec();
    sets.extend(["evacuation.companion_chance=1", "evacuation.incident_chance=1", "evacuation.return_chance=1"]);
    let (snap, native) = start_with(&sets);
    let mut s = snap.clone();
    let (sick, well) = (family(&snap, 0), family(&snap, 1));
    let p = sick[0];
    s.sim.H.infected.data[p] = true;
    s.sim.H.bitten_tick.data[p] = 0;
    s.sim.H.turn_tick.data[p] = 12;
    got_out(&mut s, &sick);
    let name = got_out(&mut s, &well);
    let mut r = attached(s, &native);
    let zombies = r.sim().Z.n;
    let mut seen: Vec<StageReport> = vec![];
    let mut half = None;
    for tick in 0..400 {
        at_tick(&mut r, tick);
        seen.push(r.evacuation_alone().unwrap());
        if tick == 60 {
            half = Some(resumed(&mut r, &native));
        }
    }
    let turned = events(&seen, "turned_outside");
    assert_eq!((turned[0]["t"].as_i64(), turned[0]["a"].as_u64()), (Some(12), Some(p as u64)));
    assert_eq!(turned[0]["travelling"], true);
    assert_eq!(events(&seen, "bitten_outside").len(), sick.len() - 1, "the rest of the car");
    let inc = events(&seen, "route_incident");
    assert_eq!(inc[0]["t"], 12 + 72, "heard six hours on");
    assert_eq!(inc[0]["exit"], name.as_str());
    let back = events(&seen, "returned");
    assert_eq!(back.len(), well.len(), "the healthy family, once");
    assert!(back.iter().all(|e| e["t"] == 12 + 72 + 48 && well.contains(&(e["a"].as_u64().unwrap() as usize))));
    let st = r.sim();
    assert_eq!(st.Z.n, zombies, "a body rose on the map");
    assert!(!st.H.alive.data[p] && st.H.mode.data[p] == M_ESCAPED);
    for &q in &well {
        assert_eq!((st.H.mode.data[q], st.H.b.data[q]), (M_WALK, -1));
        assert_eq!((st.H.x.data[q], st.H.y.data[q]), (st.H.x.data[well[0]], st.H.y.data[well[0]]));
        if st.H.dependent.data[q] {
            assert_eq!(st.actions.tow.data[q], well[0] as i32, "child {q} on their own");
        }
    }
    assert!(st.evacuation.pressure > 0.0 && st.evacuation.incidents >= 1);
    // resumed from the save in the middle: the same
    let mut r2 = half.unwrap();
    for tick in 61..400 {
        at_tick(&mut r2, tick);
        r2.evacuation_alone().unwrap();
    }
    assert!(state(&mut r) == state(&mut r2), "resumed: a different outside");
}

/// The run's own odds of a bite carrying it hold on the road too: with none, whoever turns there passes
/// it to nobody, whatever they do to the others in the car, and the county still hears of it.
#[test]
fn a_bite_on_the_road_carries_what_the_run_says() {
    let car = |bite: &str| {
        let mut sets = MORNING.to_vec();
        sets.extend(["evacuation.companion_chance=1", "evacuation.incident_chance=1", bite]);
        let (snap, native) = start_with(&sets);
        let mut s = snap.clone();
        let sick = family(&snap, 0);
        let h = &mut s.sim.H;
        h.infected.data[sick[0]] = true;
        (h.bitten_tick.data[sick[0]], h.turn_tick.data[sick[0]]) = (0, 12);
        got_out(&mut s, &sick);
        let mut r = attached(s, &native);
        let mut seen: Vec<StageReport> = vec![];
        for tick in 0..400 {
            at_tick(&mut r, tick);
            seen.push(r.evacuation_alone().unwrap());
        }
        assert!(!events(&seen, "route_incident").is_empty());
        let h = &r.sim().H;
        let well = sick.iter().filter(|&&p| h.alive.data[p] && !h.infected.data[p]).count();
        (sick.len(), events(&seen, "bitten_outside").len(), events(&seen, "turned_outside").len(), well)
    };
    let (n, bitten, turned, well) = car("infection.bite_infect_prob=0");
    assert_eq!((bitten, turned, well), (0, 1, n - 1), "a bite that carries nothing");
    let (n, bitten, turned, well) = car("infection.bite_infect_prob=1");
    assert_eq!((bitten, turned, well), (n - 1, n, 0), "one that always does");
}

/// With `evacuation.consequences` off the bitten still turn out there, and nothing comes of it.
/// One who came home before the timer ran out is not turned by the old trip.
#[test]
fn no_consequences_and_a_void_trip() {
    let mut sets = MORNING.to_vec();
    sets.push("evacuation.consequences=false");
    let (snap, native) = start_with(&sets);
    let mut s = snap.clone();
    let (a, b) = (family(&snap, 0), family(&snap, 1));
    for f in [&a, &b] {
        s.sim.H.infected.data[f[0]] = true;
        s.sim.H.bitten_tick.data[f[0]] = 0;
        s.sim.H.turn_tick.data[f[0]] = 5;
        got_out(&mut s, f);
    }
    // the second left again later: the first trip's timer is void
    s.sim.evacuation.departures.0.iter_mut().find(|x| x.0 == b[0] as i64).unwrap().1 .0 = 3;
    let mut r = attached(s, &native);
    let mut seen = vec![];
    for tick in 0..300 {
        at_tick(&mut r, tick);
        seen.push(r.evacuation_alone().unwrap());
    }
    assert_eq!(events(&seen, "turned_outside").len(), 1);
    assert!(r.sim().H.alive.data[b[0]]);
    assert!(events(&seen, "bitten_outside").is_empty() && events(&seen, "route_incident").is_empty());
}

// ------------------------------------------------------------------ meals

/// All the food there is, on shelves, in packs, and owed to stomachs.
fn food(s: &sim_core::state::generated::Sim) -> f64 {
    let h = &s.H;
    let owed: f64 = (0..h.n as usize).map(|p| f64::from(h.food.data[p]) - f64::from(h.hunger.data[p])).sum();
    owed + s.world.b.food.data.iter().map(|&f| f64::from(f)).sum::<f64>()
}

/// Four people under one roof with the pantry bare: two of one household, one with plenty; a
/// neighbour from another household, grown, hungry; and a neighbour's child. The one with
/// plenty feeds their own and any child, not the grown neighbour; a hoarder feeds nobody, but
/// for water. Nothing is made from nothing.
#[test]
fn who_shares_with_whom() {
    // (noon: a meal with no 06:00 upkeep in it)
    let (snap, native) = start_with(&["run.start_day_of_week=5", "run.start_hour=12", "supplies.enabled=false"]);
    let (own, other) = (family(&snap, 0), family(&snap, 1));
    let (giver, kid) = (own[0], own[own.len() - 1]);
    let grown = other[0];
    let other_kid = *other.iter().find(|&&p| snap.sim.H.age.data[p] < 12).unwrap();
    let run = |hoard: bool| {
        let mut s = snap.clone();
        let b = s.sim.H.b.data[giver];
        s.sim.world.b.food.data[b as usize] = 0.0;
        for p in [giver, kid, grown, other_kid] {
            let h = &mut s.sim.H;
            s.sim.b_occ.data[h.b.data[p] as usize] -= 1;
            s.sim.b_occ.data[b as usize] += 1;
            h.b.data[p] = b;
            h.food.data[p] = 0.0;
            h.hunger.data[p] = 0.5;
        }
        s.sim.H.food.data[giver] = 5.0;
        // (everyone knows: on an ordinary day a bare pantry means lunch from somewhere else)
        s.sim.H.aware.data.iter_mut().for_each(|a| *a = true);
        if hoard {
            s.sim.scarcity.hoard_until.data[giver] = 1_000_000;
        }
        let before = food(&s.sim);
        let n = (0..s.sim.H.n as usize).filter(|&p| s.sim.H.alive.data[p]).count() as f64;
        let mut r = attached(s, &native);
        r.needs_alone().unwrap();
        consistent(&r);
        // everyone is one tick hungrier, and that is all that changed (nobody eats past full)
        let drift = before - food(r.sim());
        assert!(drift >= -1e-2 && drift <= n * 0.25 + n / 288.0, "{drift} days of food went somewhere");
        let hg = r.sim().H.hunger.data.clone();
        [giver, kid, grown, other_kid].map(|p| hg[p] < 0.4)
    };
    assert_eq!(run(false), [true, true, false, true], "(giver, own child, grown neighbour, neighbour's child)");
    assert_eq!(run(true), [true, false, false, false], "a hoarder");
}

/// Short stores are split evenly, a rationed group takes its share, and a dry tap means the
/// jugs: nobody's store goes below nothing.
#[test]
fn short_commons() {
    let (snap, native) = start_with(&["run.start_day_of_week=5", "run.start_hour=12", "supplies.enabled=false"]);
    let (a, b) = (family(&snap, 0), family(&snap, 1));
    let mut s = snap.clone();
    s.sim.util.water_on = false;
    for (f, days) in [(&a, 0.125 * a.len() as f32), (&b, 100.0)] {
        let bu = s.sim.H.b.data[f[0]] as usize;
        let wb = &mut s.sim.world.b;
        wb.food.data[bu] = days;
        wb.water.data[bu] = days;
        (wb.well.data[bu], wb.lakeside.data[bu]) = (false, false);
        s.sim.b_near_water.data[bu] = false;
        for &p in f.iter() {
            let h = &mut s.sim.H;
            (h.food.data[p], h.water.data[p]) = (0.0, 0.0);
            (h.hunger.data[p], h.thirst.data[p]) = (1.0, 1.0);
        }
    }
    if snap.sim.world.b.town.data[snap.sim.H.b.data[a[0]] as usize] < 0 {
        s.sim.util.b_power.data[snap.sim.H.b.data[a[0]] as usize] = false;
    }
    // the second family is on half rations
    for &p in &b {
        s.sim.scarcity.ration.data[p] = 0.5;
        s.sim.scarcity.ration_g.data[p] = s.sim.H.group.data[p];
        s.sim.scarcity.ration_b.data[p] = s.sim.H.b.data[p];
    }
    let mut r = attached(s, &native);
    r.needs_alone().unwrap();
    let st = r.sim();
    let up = 1.0 / 288.0;
    for &p in &a {
        assert!((st.H.hunger.data[p] - (0.875 + up)).abs() < 1e-3, "{p}: {}", st.H.hunger.data[p]);
        assert!((st.H.thirst.data[p] - (0.5 + up)).abs() < 1e-3, "{p}: {}", st.H.thirst.data[p]);
    }
    for &p in &b {
        assert!((st.H.hunger.data[p] - (0.875 + up)).abs() < 1e-3, "{p} rationed: {}", st.H.hunger.data[p]);
    }
    let bu = st.H.b.data[a[0]] as usize;
    assert!(st.world.b.food.data[bu].abs() < 1e-5 && st.world.b.water.data[bu].abs() < 1e-5);
    assert!(st.world.b.food.data.iter().chain(&st.world.b.water.data).all(|&x| x >= 0.0));
}

/// Too little to go round: one of four has three quarters of a day's food and water, the others
/// nothing, no stores and no tap. Each gets a sixth of a day and has the good of it at once;
/// without the aid they get none. With a crumb in the building the meal is topped up, never
/// eaten twice; and what is eaten and drunk is what is gone.
#[test]
fn a_share_of_too_little() {
    let (snap, native) = start_with(&["run.start_day_of_week=5", "run.start_hour=12", "supplies.enabled=false"]);
    let hh = snap
        .sim
        .H
        .hh_members
        .iter()
        .map(|m| m.iter().map(|&p| p as usize).collect::<Vec<_>>())
        .find(|m| m.len() >= 4)
        .expect("a household of four");
    let (giver, takers) = (hh[0], [hh[1], hh[2], hh[3]]);
    let run = |aid: bool, stores: f32| {
        let mut s = snap.clone();
        let b = (0..s.sim.world.n_b as usize)
            .find(|&b| s.sim.b_occ.data[b] == 0 && s.sim.world.b.r#type.data[b] == 0)
            .expect("an empty house");
        s.sim.util.water_on = false;
        s.sim.b_near_water.data[b] = false;
        let wb = &mut s.sim.world.b;
        (wb.well.data[b], wb.lakeside.data[b]) = (false, false);
        (wb.food.data[b], wb.water.data[b]) = (stores, stores);
        for &p in &hh[..4] {
            let h = &mut s.sim.H;
            if h.mode.data[p] == 0 {
                s.sim.b_occ.data[h.b.data[p] as usize] -= 1;
            }
            s.sim.b_occ.data[b] += 1;
            (h.mode.data[p], h.b.data[p], h.group.data[p]) = (0, b as i32, -1);
            (h.x.data[p], h.y.data[p]) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
            (h.aware.data[p], h.age.data[p]) = (true, 30);
            (h.food.data[p], h.water.data[p]) = (0.0, 0.0);
            (h.hunger.data[p], h.thirst.data[p]) = (1.0, 1.0);
        }
        if aid {
            (s.sim.H.food.data[giver], s.sim.H.water.data[giver]) = (0.75, 0.75);
        }
        let mut r = attached(s, &native);
        r.needs_alone().unwrap();
        let (h, wb) = (&r.sim().H, &r.sim().world.b);
        let up = 1.0 / 288.0;
        let packs = [&h.food.data, &h.water.data].map(|have| hh[..4].iter().map(|&p| have[p]).sum::<f32>());
        let eaten = hh[..4].iter().map(|&p| 1.0 + up - h.hunger.data[p]).sum::<f32>();
        (
            takers.map(|p| (h.hunger.data[p] - up, h.thirst.data[p])),
            (h.hunger.data[giver] - up, h.thirst.data[giver]),
            packs,
            (wb.food.data[b], wb.water.data[b]),
            eaten,
        )
    };
    let near = |a: f32, b: f32| (a - b).abs() < 5e-3;
    // nobody helps: as hungry and thirsty as before
    let (t, _, _, _, eaten) = run(false, 0.0);
    assert!(t.iter().all(|x| near(x.0, 1.0) && near(x.1, 1.0)) && near(eaten, 0.0), "{t:?}");
    // a sixth of a day each: that much less hunger, two thirds of a drink; the packs are empty
    let (t, g, packs, _, eaten) = run(true, 0.0);
    assert!(t.iter().all(|x| near(x.0, 1.0 - 1.0 / 6.0) && near(x.1, 1.0 / 3.0)), "{t:?}");
    assert!(near(g.0, 0.75) && near(g.1, 0.0), "the giver: {g:?}");
    assert!(near(packs[0], 0.0) && near(packs[1], 0.0), "left in the packs: {packs:?}");
    assert!(near(eaten, 0.75), "ate {eaten} of 0.75");
    // a full pantry tops the share up to one meal: a day's food in all, 0.25 from the shelf
    let (t, _, packs, left, eaten) = run(true, 10.0);
    assert!(t.iter().all(|x| near(x.0, 0.75)), "more or less than a meal: {t:?}");
    assert!(near(eaten, 1.0) && near(packs[0], 0.0) && near(left.0, 9.75), "ate {eaten}, {packs:?}, {left:?}");
    // the shelf's water first (a full drink each), and the packs keep theirs
    assert!(near(left.1, 9.0) && near(packs[1], 0.75), "drank {left:?}, {packs:?}");
    // half a drink each on the shelf: the pack gives the other half at most
    let (_, _, packs, left, eaten) = run(true, 0.5);
    assert!(near(left.1, 0.0) && near(packs[1], 0.75 - 0.125 - 3.0 * 0.125), "{packs:?} {left:?}");
    assert!(near(left.0, 0.25) && near(eaten, 1.0), "ate {eaten}, {left:?}");
}

/// A limb long gone needs no more care: the morning it comes off counts, the next does not.
#[test]
fn an_old_loss_is_no_care() {
    let (snap, native) = start_with(&[MORNING[0], MORNING[1], "wounds.amputation_death=0"]);
    let a = family(&snap, 0);
    let (medic, p) = (a[0], a[1]);
    let mut s = snap.clone();
    let h = &mut s.sim.H;
    for &x in &a {
        h.medical.data[x] = 0.0;
    }
    (h.medical.data[medic], h.aware.data[medic]) = (8.0, true);
    (h.part.data[p * 6 + 4], h.pstage.data[p * 6 + 4]) = (0.9, 3);
    h.injury.data[p] = 10.0 * 0.22 * 0.9 + 2.5;
    let mut r = attached(s, &native);
    let first = r.needs_alone().unwrap();
    assert_eq!(events(&[first], "amputation").len(), 1);
    let after = |r: &Run| (r.sim().H.medical.data[medic], r.sim().last_treated.data[p]);
    let one = after(&r);
    assert!(one.0 > 8.0, "no credit for the care given");
    assert!(r.sim().H.pstage.data[p * 6..p * 6 + 6].iter().all(|&k| k == 0 || k == 4), "other wounds in the setup");
    edit(&mut r, sated);
    let next = r.sim().tick + 288;
    at_tick(&mut r, next);
    let second = r.needs_alone().unwrap();
    assert_eq!(after(&r), one, "credited again for a limb long gone");
    assert!(!second.changes.iter().any(|c| c.starts_with("needs.treated")), "{:?}", second.changes);
}

/// No food or water at all: thirst kills after three and a half days, hunger after twenty-four,
/// at the tick each runs out, and the dead are off the building's count.
#[test]
fn thirst_and_hunger_kill() {
    let (snap, native) = start_with(&["run.start_day_of_week=5", "run.start_hour=13"]);
    let f = family(&snap, 0);
    let g = family(&snap, 1);
    let mut s = snap.clone();
    s.sim.H.thirst.data[f[0]] = 3.4999;
    s.sim.H.hunger.data[g[0]] = 23.9999;
    s.sim.H.thirst.data[f[1]] = 3.0;
    let mut r = attached(s, &native);
    let rep = [r.needs_alone().unwrap()];
    consistent(&r);
    let d = events(&rep, "death");
    let mut got: Vec<(u64, String)> =
        d.iter().map(|e| (e["a"].as_u64().unwrap(), e["cause"].as_str().unwrap().to_string())).collect();
    got.sort();
    let mut want = vec![(f[0] as u64, "dehydration".to_string()), (g[0] as u64, "starved".to_string())];
    want.sort();
    assert_eq!(got, want);
}

/// Caught out in a calm street, hungry and thirsty, by a grocery: a drink and a bite off the
/// shelf. With one of the dead about, no stopping.
#[test]
fn stopping_in() {
    let (snap, native) = start_with(&["run.start_day_of_week=5", "run.start_hour=12"]);
    let p = family(&snap, 0)[0];
    let shop = (0..snap.sim.world.n_b as usize)
        .find(|&b| snap.sim.world.b.r#type.data[b] == 4 && snap.sim.world.b.food.data[b] > 100.0)
        .unwrap();
    // none of the dead; all about; only where they stand, 300 m from the shop
    for (dead, off) in [(None, 20.0f32), (Some(false), 20.0), (Some(true), 300.0), (None, 300.0)] {
        let mut s = snap.clone();
        let sim = &mut s.sim;
        sim.b_occ.data[sim.H.b.data[p] as usize] -= 1;
        let h = &mut sim.H;
        (h.mode.data[p], h.b.data[p]) = (M_WALK, -1);
        (h.x.data[p], h.y.data[p]) = (sim.world.b.x.data[shop] + off, sim.world.b.y.data[shop]);
        h.aware.data[p] = true; // (an ordinary day would bring its own lunch)
        (h.food.data[p], h.water.data[p]) = (0.0, 0.0);
        (h.hunger.data[p], h.thirst.data[p]) = (2.0, 1.5);
        if let Some(only_here) = dead {
            let far = sim.z_cnt3.data.len();
            let mut z = sim_core::state::codec::Nd { shape: [far], data: vec![1.0f32; far] };
            if only_here {
                let cell = |x: f32, y: f32| {
                    let c = sim.sound.cell as f32;
                    ((y / c) as i64 * sim.sound.nx + (x / c) as i64) as usize
                };
                let (here, there) =
                    (cell(sim.H.x.data[p], sim.H.y.data[p]), cell(sim.world.b.x.data[shop], sim.world.b.y.data[shop]));
                assert_ne!(here, there, "the setup: one cell");
                z.data.fill(0.0);
                z.data[here] = 1.0;
            }
            sim.z_far = Some(z);
        }
        let mut r = attached(s, &native);
        let rep = r.needs_alone().unwrap();
        let (hungry, thirsty) = (r.sim().H.hunger.data[p], r.sim().H.thirst.data[p]);
        if dead.is_some() {
            assert!(hungry > 2.0 && thirsty > 1.5, "{:?}", rep.changes);
        } else {
            assert!(hungry < 0.1 && thirsty == 0.0, "hunger {hungry} thirst {thirsty}: {:?}", rep.changes);
        }
    }
}

// ------------------------------------------------------------------ 06:00

/// Wounds over a day: beside a medic with medicine, infections are beaten back and a leg gone
/// black comes off (they are grateful for it); alone, an infection worsens, goes black after six
/// days and gets into the blood in the end.
#[test]
fn a_wound_and_a_medic() {
    let (snap, native) = start_with(&[MORNING[0], MORNING[1], "wounds.fight_off_per_day=0"]);
    let (a, b) = (family(&snap, 0), family(&snap, 1));
    let mut s = snap.clone();
    let medic = a[0];
    let p = a[1];
    let q = b[0];
    for &x in a.iter().chain(&b) {
        s.sim.H.medical.data[x] = 0.0;
        s.sim.H.meds.data[x] = 0;
    }
    let h = &mut s.sim.H;
    (h.medical.data[medic], h.aware.data[medic], h.meds.data[medic]) = (9.0, true, 3);
    for x in [p, q] {
        // an infected arm; and for the one with the medic, a leg gone black
        h.part.data[x * 6 + 2] = 0.9;
        h.pstage.data[x * 6 + 2] = 2;
        h.wound_inf.data[x] = true;
        h.injury.data[x] = 10.0 * 0.22 * 0.9 + 1.2;
    }
    h.part.data[p * 6 + 4] = 0.9;
    h.pstage.data[p * 6 + 4] = 3;
    h.injury.data[p] += 10.0 * 0.22 * 0.9 + 2.5;
    s.sim.world.b.meds.data[s.sim.H.b.data[q] as usize] = 0.0;
    let mut r = attached(s, &native);
    let mut reps = vec![r.needs_alone().unwrap()];
    consistent(&r);
    let amp = events(&reps, "amputation");
    assert_eq!(amp.len(), 1);
    assert_eq!((amp[0]["b"].as_u64(), &amp[0]["part"]), (Some(p as u64), &"left leg".into()));
    {
        let h = &r.sim().H;
        assert_eq!(h.pstage.data[p * 6 + 4], 4, "the leg is gone");
        assert!(h.meds.data[medic] == 2 && !h.wound_inf.data[p], "still infected after treatment");
        assert!(h.injury.data[p] < 5.0, "injury {}", h.injury.data[p]);
    }
    // the other, with nobody to see to it: day after day
    let mut stages = vec![];
    for _ in 0..60 {
        reps.push(r.needs_alone().unwrap());
        stages.push(r.sim().H.pstage.data[q * 6 + 2]);
        if !r.sim().H.alive.data[q] {
            break;
        }
        edit(&mut r, sated);
    }
    stages.dedup();
    eprintln!("left alone, the arm went {stages:?}, alive {}", r.sim().H.alive.data[q]);
    // (no fighting it off here: it runs its whole course)
    assert!(stages.contains(&3), "never went black: {stages:?}");
    let d = events(&reps, "death");
    assert!(d.iter().any(|e| e["a"] == q as u64 && e["cause"] == "infected wound"), "{d:?}");
}

/// The dead rot: half their condition a month (each at its own rate); some lose their legs,
/// and in the end every one gives out. The state calls it over once the county has been calm
/// for three mornings, and not while the dead walk; then the Guard puts down who is left.
#[test]
fn rot_and_all_clear() {
    let (snap, native) =
        start_with(&[MORNING[0], MORNING[1], "strain.enabled=false", "zombies.decay_halflife_days=30"]);
    let mut s = snap.clone();
    let b = s.sim.H.home.data[family(&snap, 0)[0]] as usize;
    let (x, y) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
    for k in 0..100 {
        let z = spawn(&mut s, x + k as f32, y);
        s.sim.Z.frail.data[z] = 1.0;
        s.sim.Z._legs_u.data[z] = k as f32 / 100.0;
    }
    s.sim.alert_tick = 0;
    s.sim.H.fear.data.iter_mut().for_each(|f| *f = 9.0);
    let mut r = attached(s, &native);
    let mut reps = vec![];
    let mut clear = None;
    for day in 0..120 {
        at_tick(&mut r, day * 288);
        let rep = r.needs_alone().unwrap();
        let alive = r.sim().Z.alive.data[..100].iter().filter(|&&a| a).count();
        if day == 30 {
            assert!((r.sim().Z.cond.data[0] - 0.5).abs() < 1e-3, "{}", r.sim().Z.cond.data[0]);
        }
        if rep.events.iter().any(|e| e.contains("\"all_clear\"")) {
            clear = Some((day, alive));
        }
        reps.push(rep);
        edit(&mut r, sated);
    }
    let crawl = r.sim().Z.crawl.data[..100].iter().filter(|&&c| c).count();
    assert!((38..=42).contains(&crawl), "{crawl} lost their legs (40% do)");
    let rotted: i64 = events(&reps, "rotted").iter().map(|e| e["n"].as_i64().unwrap()).sum();
    assert_eq!(rotted, 100, "every body gives out");
    let (day, _) = clear.expect("never over");
    // condition 0.12 at half a month's life of 30 days: day 92; three calm mornings from there
    assert_eq!(day, 94);
    assert!(r.sim().H.fear.data[..].iter().all(|&f| f <= 4.0));
}

/// Relief at work: the all clear given, the Guard sweeps the streets and the houses a few at a
/// time, antibiotics reach the sick, an enclave stands down and its place is nobody's.
#[test]
fn the_guard_comes_in() {
    let mut sets = MORNING.to_vec();
    sets.extend(["recovery.stand_down_p=1", "recovery.treat_p=1", "zombies.decay_halflife_days=0"]);
    let (snap, native) = start_with(&sets);
    let mut s = snap.clone();
    let p = family(&snap, 0)[0];
    let b = s.sim.H.b.data[p] as usize;
    let (x, y) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
    for k in 0..60 {
        spawn(&mut s, x + 5000.0 + k as f32, y);
    }
    s.sim.recovery.on_tick = 0;
    s.sim.H.pstage.data[p * 6 + 2] = 2;
    s.sim.H.part.data[p * 6 + 2] = 0.2;
    s.sim.H.wound_inf.data[p] = true;
    let mut r = attached(s, &native);
    let rep = [r.needs_alone().unwrap()];
    let sw = events(&rep, "sweep");
    assert_eq!((sw[0]["streets"].as_i64(), sw[0]["left"].as_i64()), (Some(40), Some(20)));
    assert_eq!(counter(&r, "zombies_destroyed"), 40);
    assert_eq!(r.sim().recovery.treated, 1);
    r.needs_alone().unwrap();
    assert_eq!(r.sim().Z.alive.data[..60].iter().filter(|&&a| a).count(), 0);
}

/// The power fails: radios run on what is in them, and one by one go quiet; a house with a
/// generator keeps its own going. What is left in each battery is in the save.
#[test]
fn batteries() {
    let (snap, native) = start_with(&MORNING);
    let mut s = snap.clone();
    let f = family(&snap, 0);
    let (dark, lit) = (family(&snap, 1)[0], f[0]);
    s.sim.H.radio.data.iter_mut().for_each(|x| *x = 0);
    (s.sim.H.radio.data[dark], s.sim.H.radio.data[lit]) = (2, 2);
    s.sim.util.grid_up = false;
    s.sim.util.b_power.data.iter_mut().for_each(|x| *x = false);
    let b = s.sim.H.b.data[lit] as usize;
    s.sim.b_gen_on.data[b] = true;
    let mut r = attached(s, &native);
    assert!(r.sim().radio_batt.is_none());
    let mut reps = vec![r.needs_alone().unwrap()];
    let mut r2 = resumed(&mut r, &native);
    for run in [&mut r, &mut r2] {
        for _ in 0..13 {
            reps.push(run.needs_alone().unwrap());
            edit(run, sated);
        }
    }
    assert!(state(&mut r) == state(&mut r2), "resumed: other batteries");
    assert_eq!((r.sim().H.radio.data[dark], r.sim().H.radio.data[lit]), (0, 2));
    assert!(events(&reps, "radio_dead").iter().all(|e| e["a"] == dark as u64));
}

// ------------------------------------------------------------------ whole ticks

/// An ordinary week through every stage: people eat and drink, the shops restock and sell, and
/// nobody goes hungry, dries out or dies of anything; a save in the middle changes nothing.
#[test]
fn an_ordinary_week() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=5"]);
    let mut r = attached(snap, &native);
    let mut reps = r.run_ticks(3 * 288 + 20, "needs").unwrap();
    let mut r2 = resumed(&mut r, &native);
    for d in 3..7 {
        reps.extend(r.run_ticks(288, "needs").unwrap());
        let h = &r.sim().H;
        let live = (0..h.n as usize).filter(|&p| h.alive.data[p]);
        let worst = live.clone().map(|p| h.hunger.data[p]).fold(0.0f32, f32::max);
        let driest = live.map(|p| h.thirst.data[p]).fold(0.0f32, f32::max);
        eprintln!("day {d}: hungriest {worst:.2}, driest {driest:.2}");
        // before seven in the morning nobody is left in the street outside a door, and nobody
        // has sat in a car all night
        let sim = r.sim();
        let stranded: Vec<usize> = (0..h.n as usize)
            .filter(|&p| h.mode.data[p] == M_WALK && !h.moving.data[p] && h.target_b.data[p] >= 0)
            .collect();
        assert!(stranded.is_empty(), "day {d}: {stranded:?} stand in the street");
        let sat: Vec<i64> =
            sim.traffic.active.0.iter().copied().filter(|&v| sim.V.stuck.data[v as usize] > 72).collect();
        assert!(sat.is_empty(), "day {d}: cars {sat:?} have not moved in six hours");
        assert!(worst < 2.0 && driest < 1.5, "day {d}: hungriest {worst} days, driest {driest}");
    }
    consistent(&r);
    let dead = events(&reps, "death");
    let ill = dead.iter().filter(|e| e["cause"] == "untreated illness").count();
    assert_eq!(dead.len(), ill, "{dead:?}");
    assert!(ill <= 3, "{ill} died for want of their pills in an ordinary week");
    let sup = events(&reps, "supply");
    assert_eq!(sup.len(), 8, "one 06:00 a day");
    assert!(sup.iter().all(|e| e["level"] == 1.0), "{sup:?}");
    assert!(sup.iter().map(|e| e["bought"].as_i64().unwrap()).sum::<i64>() > 0, "nobody shopped");
    r2.run_ticks(4 * 288, "needs").unwrap();
    assert!(state(&mut r) == state(&mut r2), "resumed on the third day: a different week");
}
