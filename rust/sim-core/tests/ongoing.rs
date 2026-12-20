//! C4e.3: what people keep doing from tick to tick (window fire, fortifying, foraging,
//! harvesting, deputies at the roadblocks) and rescuers leading a horde away, on the native
//! small-county start. Most tests run the ongoing stage alone on a prepared state
//! ([`Run::ongoing_alone`]) so one action's effect is pinned without decisions changing it;
//! [`the_dead_at_the_walls`] runs whole ticks through every stage and resumes exactly.

use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::cast::{self, CastProfile, Scenario};
use sim_core::pop::sched::{self, SchedProfile};
use sim_core::pop::{self, NameTables, Profile};
use sim_core::start;
use sim_core::state::generated::{SimPostsItem, SimPostsItemEdgesItemUnion};
use sim_core::state::Snapshot;
use sim_core::tick::routine::Plans;
use sim_core::tick::{Run, StageReport};

const M_INSIDE: i8 = 0;
const M_WALK: i8 = 1;
const A_STAY: i8 = 1;
const A_FORTIFY: i8 = 2;
const A_FIGHT: i8 = 6;
const A_FORAGE: i8 = 15;
const A_HARVEST: i8 = 28;
const A_GUARD: i8 = 29;
const A_RESCUE: i8 = 30;
const Z_PRESS: i8 = 4;
const B_HOUSE: i8 = 0;
const B_FARMHOUSE: i8 = 2;
const V_PARKED: i8 = 0;
const V_MOVING: i8 = 1;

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
        .filter(|r| r.stage == "ongoing")
        .flat_map(|r| r.changes.iter())
        .filter_map(|c| c.strip_prefix(&format!("ongoing.{key}: ")))
        .map(|n| n.parse::<u64>().unwrap())
        .sum()
}

fn counter(r: &Run, k: &str) -> i64 {
    r.sim().counters.0.iter().find(|x| x.0 == k).map_or(0, |x| x.1)
}

/// The ongoing stage alone, then the tick closes.
fn step(r: &mut Run) -> StageReport {
    let rep = r.ongoing_alone().unwrap();
    r.close_partial_tick();
    rep
}

/// One of the dead (`Zombies.spawn`) in the street at (x, y).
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

/// `n` of the dead pressing at building `b`'s walls.
fn press(s: &mut Snapshot, b: usize, n: usize) -> Vec<usize> {
    let (x, y) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
    let zs: Vec<usize> = (0..n)
        .map(|k| {
            let z = spawn(s, x + 4.0 + k as f32 * 0.5, y);
            s.sim.Z.state.data[z] = Z_PRESS;
            s.sim.Z.tb.data[z] = b as i32;
            z
        })
        .collect();
    s.sim.b_pressure.data[b] += n as i32;
    zs
}

/// Adults at home in a one-floor house, one per house, the first `take` in id order.
fn at_home(s: &Snapshot, ty: i8, take: usize) -> Vec<usize> {
    let h = &s.sim.H;
    let wb = &s.sim.world.b;
    let mut seen = std::collections::HashSet::new();
    (0..h.n as usize)
        .filter(|&p| {
            let b = h.b.data[p];
            h.alive.data[p]
                && h.age.data[p] >= 25
                && h.mode.data[p] == M_INSIDE
                && b >= 0
                && b == h.home.data[p]
                && wb.r#type.data[b as usize] == ty
                && wb.floors.data[b as usize] == 1
                && seen.insert(b)
        })
        .take(take)
        .collect()
}

/// `p` stands at a window with gun `gun` and `ammo` rounds, firing.
fn shooter(s: &mut Snapshot, p: usize, gun: i8, ammo: i32) {
    let h = &mut s.sim.H;
    h.action.data[p] = A_FIGHT;
    h.gun.data[p] = gun;
    h.ammo.data[p] = ammo;
    h.firearm.data[p] = 6.0;
    h.fear.data[p] = 0.0;
    h.floor.data[p] = 0;
    s.sim.actions.window_tick.data[p] = -1_000_000;
}

/// A rifle at a window, six of the dead at the walls: a volley every third tick (two rounds a
/// volley, from the rounds they carry), a gunshot at the house remembered as theirs, the dead
/// put down counted and logged, until they are all down or the rounds run out; then, with no
/// more in the house, they stop and think again.
#[test]
fn window_fire_at_the_walls() {
    let (snap, native) = start_with(&["run.start_day_of_week=5", "run.start_hour=14"]);
    let p = at_home(&snap, B_HOUSE, 1)[0];
    let mut s = snap.clone();
    let b = s.sim.H.b.data[p] as usize;
    s.sim.world.b.guns.data[b] = 0;
    s.sim.world.b.ammo.data[b] = 0.0;
    shooter(&mut s, p, 2, 9);
    let zs = press(&mut s, b, 6);
    let mut r = attached(s, &native);
    let (mut fired, mut down, mut volley_ticks) = (0i64, 0usize, vec![]);
    for k in 0..40 {
        let t0 = r.sim().tick;
        let (ammo0, alive0) = (r.sim().H.ammo.data[p], zs.iter().filter(|&&z| r.sim().Z.alive.data[z]).count());
        let em0 = r.sim().sound.ex.len();
        let rep = step(&mut r);
        let reps = [rep];
        let st = r.sim();
        let used = i64::from(ammo0 - st.H.ammo.data[p]);
        assert!((0..=2).contains(&used), "tick {k}: {used} rounds in one volley");
        let killed = alive0 - zs.iter().filter(|&&z| st.Z.alive.data[z]).count();
        let ev: u64 = events(&reps, "kill").iter().map(|e| e["n"].as_u64().unwrap()).sum();
        assert_eq!(ev as usize, killed, "tick {k}: kills logged and put down differ");
        if change(&reps, "volleys") > 0 {
            volley_ticks.push(t0);
            let snd = &st.sound;
            let (px, py) = (f64::from(st.H.x.data[p]), f64::from(st.H.y.data[p]));
            assert!(snd.ex.len() > em0 && (snd.ex[em0], snd.ey[em0]) == (px, py), "no gunshot where they stand");
            assert_eq!(snd.eb[em0], b as i64, "the gunshot is not the house's");
            assert_eq!(st.b_noise_tick.data[b], t0 as i32);
            assert_eq!(st.noises.last().map(|n| (n.0, n.4, n.5)), Some((t0, p as i64, b as i64)));
            assert_eq!(st.actions.window_tick.data[p], t0 as i32);
        }
        fired += used;
        down += killed;
        if st.H.action.data[p] != A_FIGHT {
            break;
        }
    }
    eprintln!("volleys at {volley_ticks:?}, {fired} rounds, {down} down");
    assert!(volley_ticks.windows(2).all(|w| w[1] - w[0] >= 3), "fired more often than every third tick");
    assert_eq!(counter(&r, "rounds_fired"), fired);
    assert_eq!(counter(&r, "rounds_window"), fired);
    assert_eq!(counter(&r, "zombies_destroyed"), down as i64);
    assert!(down > 0, "nobody put down with nine rounds from a rifle at the walls");
    let st = r.sim();
    if down < 6 {
        // out of rounds, and none left in the house: they stop and think again
        assert_eq!(fired, 9);
        assert_eq!(st.H.action.data[p], A_STAY);
        assert!(st.H.decide_now.data[p]);
    }
}

/// So many windows a floor (`window.per_floor`): eight shooters in a one-floor house, three
/// volleys a tick. One with no gun takes one from the house (and its rounds) instead of firing.
#[test]
fn windows_and_the_gun_rack() {
    let (snap, native) = start_with(&["run.start_day_of_week=5", "run.start_hour=14"]);
    let p = at_home(&snap, B_HOUSE, 1)[0];
    let mut s = snap.clone();
    let b = s.sim.H.b.data[p] as usize;
    // eight neighbours in the house with rifles
    let h = &s.sim.H;
    let others: Vec<usize> = (0..h.n as usize)
        .filter(|&q| h.alive.data[q] && h.age.data[q] >= 18 && h.mode.data[q] == M_INSIDE && h.b.data[q] >= 0)
        .filter(|&q| h.b.data[q] != b as i32)
        .take(8)
        .collect();
    assert_eq!(others.len(), 8);
    for &q in &others {
        let h = &mut s.sim.H;
        let b0 = h.b.data[q] as usize;
        s.sim.b_occ.data[b0] -= 1;
        s.sim.b_occ.data[b] += 1;
        let h = &mut s.sim.H;
        h.b.data[q] = b as i32;
        h.mode.data[q] = M_INSIDE;
        h.x.data[q] = s.sim.world.b.x.data[b];
        h.y.data[q] = s.sim.world.b.y.data[b];
        shooter(&mut s, q, 2, 20);
    }
    let h = &mut s.sim.H;
    h.action.data[p] = A_FIGHT;
    h.gun.data[p] = 0;
    h.ammo.data[p] = 0;
    s.sim.world.b.guns.data[b] = 1;
    s.sim.world.b.ammo.data[b] = 50.0;
    press(&mut s, b, 30);
    let mut r = attached(s, &native);
    let rep = step(&mut r);
    assert_eq!(change(std::slice::from_ref(&rep), "volleys"), 3, "three windows on one floor");
    assert_eq!(change(&[rep], "rearmed"), 1);
    let st = r.sim();
    assert!(st.H.gun.data[p] > 0 && st.H.ammo.data[p] == 50, "no gun and rounds from the rack");
    assert_eq!((st.world.b.guns.data[b], st.world.b.ammo.data[b]), (0, 0.0));
    assert_eq!(st.H.action.data[p], A_FIGHT, "still at the window");
}

/// The dead out in the street: shot at only within `window.street_m` (less at night), and only
/// with a clear line from the window; those at the walls first are always in reach.
#[test]
fn the_street_from_a_window() {
    for (hour, clutter, far_m, hit_far) in
        [(14.0, "900", 45.0, true), (22.0, "900", 45.0, false), (14.0, "0.001", 45.0, false)]
    {
        let (snap, native) = start_with(&[
            "run.start_day_of_week=5",
            &format!("run.start_hour={hour}"),
            &format!("sight.clutter_m={clutter}"),
        ]);
        let p = at_home(&snap, B_HOUSE, 1)[0];
        let mut s = snap.clone();
        let b = s.sim.H.b.data[p] as usize;
        shooter(&mut s, p, 4, 400);
        s.sim.H.firearm.data[p] = 10.0;
        press(&mut s, b, 1);
        let (x, y) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
        let street: Vec<usize> = (0..12).map(|k| spawn(&mut s, x + far_m, y + k as f32 * 0.3)).collect();
        let mut r = attached(s, &native);
        let mut reps = vec![];
        for _ in 0..12 {
            reps.push(step(&mut r));
        }
        let st = r.sim();
        let hurt = street.iter().filter(|&&z| (0..6).any(|k| st.Z.dmg.data[z * 6 + k] > 0.0)).count();
        eprintln!(
            "hour {hour} clutter {clutter}: street dead hurt {hurt}, no clear shot {}",
            change(&reps, "no_clear_shot")
        );
        assert_eq!(hurt > 0, hit_far, "hour {hour} clutter {clutter}: {hurt} hurt at {far_m} m");
        if clutter != "900" {
            assert!(change(&reps, "no_clear_shot") > 0);
        }
    }
}

/// Fortifying: the walls gain 1.2 + 0.25 x mechanic + 0.1 x fitness a tick, never past 2.5
/// times what they were built with, to hammering; then (built up, or time up) they stop.
#[test]
fn fortifying_a_house() {
    let (snap, native) = start_with(&["run.start_day_of_week=5", "run.start_hour=14"]);
    let p = at_home(&snap, B_HOUSE, 1)[0];
    let mut s = snap.clone();
    let b = s.sim.H.b.data[p] as usize;
    let tick = s.sim.tick;
    s.sim.H.action.data[p] = A_FORTIFY;
    s.sim.H.mechanic.data[p] = 8.0;
    s.sim.H.fitness.data[p] = 5.0;
    s.sim.actions.until.data[p] = (tick + 6) as i32;
    let hp = s.sim.world.b.hp.data[b];
    s.sim.b_hp.data[b] = hp;
    let mut r = attached(s, &native);
    let add = 1.2 + 0.25 * 8.0 + 0.1 * 5.0;
    for k in 0..6 {
        let em0 = r.sim().sound.ex.len();
        let rep = step(&mut r);
        let st = r.sim();
        let want = (f64::from(hp) + add * (k + 1) as f64).min(f64::from(hp) * 2.5);
        assert!((f64::from(st.b_hp.data[b]) - want).abs() < 1e-3, "tick {k}: {} not {want}", st.b_hp.data[b]);
        assert_eq!(change(&[rep], "fortified"), 1);
        assert!(st.sound.ex.len() > em0, "no hammering");
    }
    let rep = step(&mut r);
    assert_eq!(change(&[rep], "fortify_done"), 1);
    assert_eq!(r.sim().H.action.data[p], A_STAY);
}

/// Foraging: food from a farmhouse's land by day, none at night, half as much from a house's
/// yard (`humans.forage_house` 0.5; not on an island or the lake); when the time is up they
/// stop, a little better at it.
#[test]
fn foraging_by_day() {
    for (ty, hour, share) in [(B_FARMHOUSE, 10.0, 1.0), (B_FARMHOUSE, 23.0, 0.0), (B_HOUSE, 10.0, 0.5)] {
        let (snap, native) = start_with(&["run.start_day_of_week=5", &format!("run.start_hour={hour}")]);
        let Some(&p) = at_home(&snap, ty, 1).first() else { panic!("nobody at home in a type-{ty} building") };
        let mut s = snap.clone();
        let b = s.sim.H.b.data[p] as usize;
        let tick = s.sim.tick;
        s.sim.H.action.data[p] = A_FORAGE;
        s.sim.H.survival.data[p] = 6.0;
        s.sim.H.farming.data[p] = 4.0;
        s.sim.actions.until.data[p] = (tick + 1) as i32;
        let food0 = s.sim.world.b.food.data[b];
        let mut r = attached(s, &native);
        step(&mut r);
        let got = f64::from(r.sim().world.b.food.data[b] - food0);
        let want = share * 0.010 * (6.0 + 4.0) / 2.0;
        assert!((got - want).abs() < 1e-4, "type {ty} at {hour}: {got} food");
        assert!((r.sim().forage_total - want).abs() < 1e-9);
        let rep = step(&mut r);
        assert_eq!(change(&[rep], "forage_done"), 1);
        assert_eq!(r.sim().H.action.data[p], A_STAY);
        assert!((r.sim().H.farming.data[p] - 4.03).abs() < 1e-5);
    }
}

/// Harvesting: the standing crop comes in over the time set (into the building's food, all of
/// it, never more), to the combine's noise out in the field; then `harvest_end`.
#[test]
fn bringing_in_the_crop() {
    let (snap, native) = start_with(&["run.start_day_of_week=5", "run.start_hour=10"]);
    let p = at_home(&snap, B_FARMHOUSE, 1)[0];
    let mut s = snap.clone();
    let b = s.sim.H.b.data[p] as usize;
    let tick = s.sim.tick;
    s.sim.H.action.data[p] = A_HARVEST;
    s.sim.actions.until.data[p] = (tick + 4) as i32;
    s.sim.world.b.crop.data[b] = 40.0;
    let food0 = s.sim.world.b.food.data[b];
    let mut r = attached(s, &native);
    let mut reps = vec![];
    for _ in 0..8 {
        reps.push(step(&mut r));
        if r.sim().H.action.data[p] != A_HARVEST {
            break;
        }
    }
    let st = r.sim();
    assert_eq!(st.world.b.crop.data[b], 0.0, "crop left standing");
    assert!((st.world.b.food.data[b] - food0 - 40.0).abs() < 1e-3, "food {} from 40", st.world.b.food.data[b] - food0);
    let end = events(&reps, "harvest_end");
    assert_eq!(end.len(), 1);
    assert_eq!(end[0]["a"], p as u64);
    assert_eq!(st.H.action.data[p], A_STAY);
}

/// A post is closed while a deputy stands at it (on foot, within 80 m, not going anywhere); it
/// opens when they leave, and stays open once the posts were overrun.
#[test]
fn deputies_hold_the_roadblock() {
    let (snap, native) = start_with(&["run.start_day_of_week=5", "run.start_hour=10"]);
    let p = at_home(&snap, B_HOUSE, 1)[0];
    let mut s = snap.clone();
    let w = &s.sim.world;
    let e = 0usize;
    let back = (0..w.e_u.data.len()).find(|&k| w.e_u.data[k] == w.e_v.data[e] && w.e_v.data[k] == w.e_u.data[e]);
    let (x, y) = (f64::from(w.node_x.data[w.e_u.data[e] as usize]), f64::from(w.node_y.data[w.e_u.data[e] as usize]));
    let mut edges = vec![SimPostsItemEdgesItemUnion::V0(e as i64)];
    edges.extend(back.map(|k| SimPostsItemEdgesItemUnion::V1(k as i64)));
    s.sim.posts = vec![SimPostsItem { edges, x, y, staff: 0 }];
    let h = &mut s.sim.H;
    h.action.data[p] = A_GUARD;
    h.mode.data[p] = M_WALK;
    h.b.data[p] = -1;
    h.moving.data[p] = false;
    h.x.data[p] = (x + 30.0) as f32;
    h.y.data[p] = y as f32;
    let road = |r: &Run| r.sim().traffic.roadblock.data[e];
    let mut r = attached(s.clone(), &native);
    step(&mut r);
    assert!(road(&r) && r.sim().posts[0].staff == 1, "a deputy at the post and the road open");
    // moved off 200 m
    let mut s2 = s.clone();
    s2.sim.H.x.data[p] = (x + 200.0) as f32;
    let mut r = attached(s2, &native);
    step(&mut r);
    assert!(!road(&r) && r.sim().posts[0].staff == 0, "closed with nobody there");
    // walking on through
    let mut s3 = s.clone();
    s3.sim.H.moving.data[p] = true;
    let mut r = attached(s3, &native);
    step(&mut r);
    assert!(!road(&r), "closed by a deputy walking past");
    // overrun
    let mut s4 = s.clone();
    s4.sim.posts_overrun = true;
    let mut r = attached(s4, &native);
    step(&mut r);
    assert!(!road(&r), "closed after the posts were overrun");
}

/// A rescuer on the road near the place they came to help, with a big horde about: they lean on
/// the horn and lead it toward the major crossing farthest from there, crawling so the dead keep
/// up; the horn stops when the car does. With no road to that crossing, they keep on.
#[test]
fn a_decoy_leads_them_away() {
    let (snap, native) = start_with(&["run.start_day_of_week=5", "run.start_hour=10"]);
    // a driver and their car, on the road for a building far off (one traffic tick)
    let h = &snap.sim.H;
    let v = &snap.sim.V;
    let (p, c) = (0..h.n as usize)
        .filter(|&p| h.alive.data[p] && h.age.data[p] >= 25 && h.b.data[p] >= 0 && h.b.data[p] == h.home.data[p])
        .find_map(|p| {
            (0..v.n as usize)
                .find(|&c| v.state.data[c] == V_PARKED && v.b.data[c] == h.b.data[p] && v.fuel.data[c] >= 10.0)
                .map(|c| (p, c))
        })
        .unwrap();
    let mut s = snap.clone();
    let home = s.sim.H.b.data[p] as usize;
    let wb = &s.sim.world.b;
    let tb = (0..wb.x.data.len())
        .find(|&k| {
            let d = (wb.x.data[k] - wb.x.data[home]).hypot(wb.y.data[k] - wb.y.data[home]);
            d > 9000.0 && !wb.island.data[k]
        })
        .unwrap();
    {
        let (x, y) = (s.sim.world.b.x.data[tb], s.sim.world.b.y.data[tb]);
        s.sim.b_occ.data[home] -= 1;
        let h = &mut s.sim.H;
        h.mode.data[p] = M_WALK;
        h.b.data[p] = -1;
        h.moving.data[p] = true;
        h.target_b.data[p] = tb as i32;
        h.dest_x.data[p] = x;
        h.dest_y.data[p] = y;
        h.rode.data[p] = c as i32;
        h.floor.data[p] = 0;
        h.speed.data[p] = 11.0;
        h.asleep.data[p] = false;
        h.next_decide.data[p] = i32::MAX;
        h.decide_now.data[p] = false;
        s.sim.actions.tow.data[p] = -1;
        s.sim.actions.commute.data[p] = false;
    }
    let mut r = attached(s, &native);
    r.run_ticks(1, "traffic").unwrap();
    assert_eq!(r.sim().V.state.data[c], V_MOVING, "the rescuer is not on the road");
    let fx = sim_core::fixture::Fixture::parse(r.snapshot().encode("t").unwrap()).unwrap();
    let mut s = Snapshot::from_fixture(&fx).unwrap();
    // the place they answered a call from: a building 1-3 km from where the car is now
    let (cx, cy) = (s.sim.V.x.data[c], s.sim.V.y.data[c]);
    let wb = &s.sim.world.b;
    let tb = (0..wb.x.data.len())
        .find(|&k| (1000.0..3000.0).contains(&(wb.x.data[k] - cx).hypot(wb.y.data[k] - cy)) && !wb.island.data[k])
        .unwrap();
    let far_b = s.sim.V.dest_b.data[c];
    s.sim.H.action.data[p] = A_RESCUE;
    s.sim.H.target_b.data[p] = tb as i32;
    // a big horde in the car's part of the county
    let f = &s.sim.sound;
    let cell = |x: f32, y: f32| {
        let cx = ((x / f.cell as f32) as i64).clamp(0, f.nx - 1);
        let cy = ((y / f.cell as f32) as i64).clamp(0, f.ny - 1);
        (cy * f.nx + cx) as usize
    };
    let k = cell(s.sim.V.x.data[c], s.sim.V.y.data[c]);
    match s.sim.z_far.as_mut() {
        Some(zf) => zf.data[k] = 40.0,
        None => s.sim.z_cnt3.data[k] = 40.0,
    }
    // the far crossing, as the rescuer picks it
    let w = &s.sim.world;
    let (bx, by) = (w.b.x.data[tb], w.b.y.data[tb]);
    let far =
        (0..w.exits.len()).filter(|&k| w.exits[k].minor != Some(true)).fold(None, |best: Option<(usize, f32)>, k| {
            let n = w.exits[k].node as usize;
            let d = (w.node_x.data[n] - bx).hypot(w.node_y.data[n] - by);
            if best.is_none_or(|(_, bd)| d > bd) {
                Some((k, d))
            } else {
                best
            }
        });
    let ex = far.unwrap().0;
    let mut r = attached(s.clone(), &native);
    let rep = step(&mut r);
    let dec = events(&[rep], "decoy");
    assert_eq!(dec.len(), 1, "no decoy");
    assert_eq!(dec[0]["v"], c as u64);
    let st = r.sim();
    assert!(st.V.horn.data[c]);
    assert_eq!((st.V.dest_exit.data[c], st.V.dest_b.data[c]), (ex as i32, -1));
    assert!(st.V.speed.data[c] <= 1.5, "a decoy at {} m/s", st.V.speed.data[c]);
    // a tick of driving on the horn, from a metre short of a junction: the car crosses onto
    // the next road but covers no more than a decoy's crawl (1.4 m/s) for the whole tick
    let fx = sim_core::fixture::Fixture::parse(r.snapshot().encode("t").unwrap()).unwrap();
    let mut sj = Snapshot::from_fixture(&fx).unwrap();
    let e0 = sj.sim.V.edge.data[c] as usize;
    let len = |s: &Snapshot, e: usize| f64::from(s.sim.world.e_len.data[e]);
    sj.sim.V.off.data[c] = (len(&sj, e0) - 1.0) as f32;
    let route: Vec<i64> = sj.sim.V.route.0.iter().find(|x| x.0 == c as i64).unwrap().1.iter().copied().collect();
    let dt = sj.sim.dt_s;
    let mut rj = attached(sj.clone(), &native);
    rj.run_ticks(1, "traffic").unwrap();
    let st = rj.sim();
    assert!(st.V.horn.data[c] && st.V.state.data[c] == V_MOVING, "the decoy stopped");
    let e1 = st.V.edge.data[c] as i64;
    assert_ne!(e1, e0 as i64, "the decoy did not cross the junction");
    let k = route.iter().position(|&e| e == e1).expect("off its route");
    let gone = 1.0 + route[..k].iter().map(|&e| len(&sj, e as usize)).sum::<f64>() + f64::from(st.V.off.data[c]);
    eprintln!("decoy covered {gone:.1} m across {} junctions in {dt} s", k + 1);
    assert!(gone <= 1.4 * dt + 1e-6, "a decoy covered {gone:.0} m in a tick ({:.0} m at a crawl)", 1.4 * dt);
    // the car stops: the horn too
    let fx = sim_core::fixture::Fixture::parse(r.snapshot().encode("t").unwrap()).unwrap();
    let mut s2 = Snapshot::from_fixture(&fx).unwrap();
    s2.sim.V.state.data[c] = V_PARKED;
    let mut r2 = attached(s2, &native);
    let rep = step(&mut r2);
    assert!(!r2.sim().V.horn.data[c]);
    assert_eq!(change(&[rep], "decoys_ended"), 1);
    // no road to the far crossing: no decoy, the car keeps its destination
    let mut s3 = s.clone();
    let node = s3.sim.world.exits[ex].node;
    for e in 0..s3.sim.world.e_v.data.len() {
        if i64::from(s3.sim.world.e_v.data[e]) == node {
            s3.sim.router.blocked.data[e] = true;
        }
    }
    s3.sim.router.version += 1;
    let mut r3 = attached(s3, &native);
    let rep = step(&mut r3);
    assert_eq!(change(&[rep], "decoy_no_route"), 1);
    assert!(!r3.sim().V.horn.data[c]);
    assert_eq!(r3.sim().V.dest_b.data[c], far_b, "the car changed course");
}

/// The dead at the walls of armed households at night, through every stage: whatever residents
/// decide, the dead put down match the counter and the kills logged, and nobody carries
/// negative rounds. Resumes exactly.
#[test]
fn the_dead_at_the_walls() {
    let (snap, native) = start_with(&["run.start_day_of_week=5", "run.start_hour=21"]);
    let ps = at_home(&snap, B_HOUSE, 30);
    let mut s = snap.clone();
    for &p in &ps {
        let b = s.sim.H.b.data[p] as usize;
        shooter(&mut s, p, 1 + (p % 4) as i8, 30);
        s.sim.H.aware.data[p] = true;
        s.sim.H.aware_tick.data[p] = 0;
        s.sim.H.asleep.data[p] = false;
        press(&mut s, b, 4);
    }
    let alive = |r: &Run| r.sim().Z.alive.data[..r.sim().Z.n as usize].iter().filter(|&&a| a).count() as i64;
    let mut r = attached(s.clone(), &native);
    let z0 = alive(&r);
    let mut reps = vec![];
    for _ in 0..12 {
        reps.extend(r.run_ticks(1, "ongoing").unwrap());
        assert!(r.sim().H.ammo.data.iter().all(|&a| a >= 0), "negative rounds");
    }
    let fired = counter(&r, "rounds_fired");
    let down = counter(&r, "zombies_destroyed");
    eprintln!(
        "volleys {} rounds {fired} down {down} rearmed {} out of ammo {}",
        change(&reps, "volleys"),
        change(&reps, "rearmed"),
        change(&reps, "out_of_ammo")
    );
    assert_eq!(z0 - alive(&r), down, "the dead put down and the counter differ");
    let kills: u64 = events(&reps, "kill").iter().map(|e| e["n"].as_u64().unwrap()).sum();
    assert_eq!(kills as i64, down);
    assert!(fired > 0, "nobody fired");
    // resume
    let mut a = attached(s.clone(), &native);
    a.run_ticks(5, "ongoing").unwrap();
    let fx = sim_core::fixture::Fixture::parse(a.snapshot().encode("t").unwrap()).unwrap();
    let mut b = attached(Snapshot::from_fixture(&fx).unwrap(), &native);
    let ra = a.run_ticks(3, "ongoing").unwrap();
    let rb = b.run_ticks(3, "ongoing").unwrap();
    assert_eq!(ra, rb, "reports differ after resume");
    assert!(a.snapshot().encode("t").unwrap() == b.snapshot().encode("t").unwrap(), "state differs after resume");
}
