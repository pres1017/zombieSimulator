//! Scenes on the small county's native start, shared by the tests of life among the living.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::cast::{self, CastProfile, Scenario};
use sim_core::pop::sched::{self, SchedProfile};
use sim_core::pop::{self, NameTables, Profile};
use sim_core::start;
use sim_core::state::codec::{PyArr, Set};
use sim_core::state::Snapshot;
use sim_core::tick::routine::Plans;
use sim_core::tick::{Run, StageReport};

pub const M_INSIDE: i8 = 0;
pub const M_WALK: i8 = 1;
pub const M_DEAD: i8 = 4;

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The small county's native start (an ordinary week, no patient zero) and its companion.
pub fn start_with(sets: &[&str]) -> (Snapshot, Vec<u8>) {
    start_as(&[sets, &["run.outbreak=false"]].concat())
}

/// The small county's native start as configured, with its patient zero, and its companion.
pub fn start_as(sets: &[&str]) -> (Snapshot, Vec<u8>) {
    start_of("configs/small.yaml", sets)
}

/// The same of any county.
pub fn start_of(config: &str, sets: &[&str]) -> (Snapshot, Vec<u8>) {
    let sets: Vec<String> = sets.iter().map(|s| s.to_string()).collect();
    let st = stage::run(&root(), Some(Path::new(config)), &sets).unwrap();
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

pub fn attached(snap: Snapshot, native: &[u8]) -> Run {
    let mut r = Run::new(snap).unwrap();
    r.attach_plans(Plans::read(native.to_vec(), "test.native.zsfx").unwrap()).unwrap();
    r
}

pub fn parse(evs: &[String], kind: &str) -> Vec<serde_json::Value> {
    evs.iter().map(|e| serde_json::from_str::<serde_json::Value>(e).unwrap()).filter(|v| v["k"] == kind).collect()
}

pub fn events(reps: &[StageReport], kind: &str) -> Vec<serde_json::Value> {
    let all: Vec<String> = reps.iter().flat_map(|r| r.events.iter().cloned()).collect();
    parse(&all, kind)
}

/// One of the dead in the street at (x, y).
pub fn spawn(s: &mut Snapshot, x: f32, y: f32) -> usize {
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
/// fired rounds they did not have; every bite has its clock; nobody follows, straight or through
/// others, someone who follows them.
pub fn consistent(r: &Run) {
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
        assert!(!led_in_a_circle(s, p), "{p} follows someone who follows them");
        if h.infected.data[p] {
            assert!(
                h.bitten_tick.data[p] >= 0 && h.turn_tick.data[p] > h.bitten_tick.data[p],
                "{p}: a bite with no clock"
            );
        }
    }
}

pub fn led_in_a_circle(s: &sim_core::state::generated::Sim, p: usize) -> bool {
    let tow = &s.actions.tow.data;
    let mut q = p;
    for _ in 0..tow.len() {
        if tow[q] < 0 {
            return false;
        }
        q = tow[q] as usize;
        if q == p {
            return true;
        }
    }
    false
}

/// The state written to a file and read back.
pub fn reread(s: &Snapshot) -> Snapshot {
    Snapshot::from_fixture(&sim_core::fixture::Fixture::parse(s.encode("t").unwrap()).unwrap()).unwrap()
}

/// `n` ticks through `stage`, one after the other, and the run is the same, to the byte, as one saved and opened
/// again after each of `at` ticks. (For stages that need no weekly plans.)
pub fn played(s: Snapshot, n: i64, stage: &str, at: &[i64]) -> (Run, Vec<StageReport>) {
    let mut whole = Run::new(s.clone()).unwrap();
    let reps = whole.run_ticks(n, stage).unwrap();
    let want = state(&mut whole);
    for &k in at {
        let mut first = Run::new(s.clone()).unwrap();
        first.run_ticks(k, stage).unwrap();
        let mut rest = Run::new(reread(first.snapshot())).unwrap();
        rest.run_ticks(n - k, stage).unwrap();
        assert!(state(&mut rest) == want, "saved after {k} ticks of {n}, it is another run");
    }
    (whole, reps)
}

/// The ticks an event of this kind is logged in.
pub fn when(reps: &[StageReport], kind: &str) -> Vec<i64> {
    events(reps, kind).iter().map(|e| e["t"].as_i64().unwrap()).collect()
}

/// `n` places within `r` m of (x, y), spread evenly.
pub fn around(x: f32, y: f32, n: usize, r: f32) -> Vec<(f32, f32)> {
    (0..n)
        .map(|k| {
            let (a, d) = (k as f32 * 2.399_963, r * (0.05 + 0.95 * (k as f32 + 0.5) / n as f32).sqrt());
            (x + d * a.cos(), y + d * a.sin())
        })
        .collect()
}

pub fn middle(s: &Snapshot, b: usize) -> (f32, f32) {
    (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b])
}

/// Is building `b` at least `m` m from the edge of the map?
pub fn inland(s: &Snapshot, b: usize, m: f32) -> bool {
    let ((x, y), w) = (middle(s, b), &s.sim.world);
    x > m && y > m && x < w.width as f32 - m && y < w.height as f32 - m
}

pub fn inside_of(s: &Snapshot, b: usize) -> Vec<usize> {
    let h = &s.sim.H;
    (0..h.n as usize).filter(|&p| h.alive.data[p] && h.mode.data[p] == M_INSIDE && h.b.data[p] == b as i32).collect()
}

pub fn no_dogs(s: &mut Snapshot) {
    s.sim.world.b.dogs.data.fill(0);
}

/// Everyone asleep, and no dogs: nothing to be heard or seen of the living.
pub fn still(s: &mut Snapshot) {
    no_dogs(s);
    s.sim.H.asleep.data.fill(true);
}

/// The grid down from the first tick; the water stays.
pub fn dark_town(s: &mut Snapshot) {
    (s.sim.power_fail_tick, s.sim.water_fail_tick) = (0, 100_000);
}

/// One of the dead at the walls of `b` (or inside it), at (x, y).
pub fn at_the_walls(s: &mut Snapshot, b: usize, (x, y): (f32, f32)) -> usize {
    let z = spawn(s, x, y);
    (s.sim.Z.state.data[z], s.sim.Z.tb.data[z]) = (4, b as i32);
    (s.sim.Z.tx.data[z], s.sim.Z.ty.data[z]) = (x, y);
    z
}

pub fn dead_inside(s: &mut Snapshot, b: usize, floor: i8) -> usize {
    let (x, y) = middle(s, b);
    let z = spawn(s, x, y);
    (s.sim.Z.state.data[z], s.sim.Z.b.data[z], s.sim.Z.floor.data[z]) = (5, b as i32, floor);
    z
}

/// (ties up to here are of kin; then come housemates, and somebody one is named after)
pub const STEP_SIBLING: i8 = 6;
pub const GUARDIAN: i8 = 2;
pub const HOUSEMATE: i8 = 7;

/// No official word can reach anybody: no grid (so no television), no phones, no battery radios. Nor do dogs bark.
pub fn cut_off(s: &mut Snapshot) {
    let u = &mut s.sim.util;
    (u.grid_up, u.grid_down_tick) = (false, Some(-100));
    u.b_power.data.fill(false);
    s.sim.H.radio.data.fill(0);
    no_dogs(s);
}

/// Awake, on this floor of `b`.
pub fn awake_in(s: &mut Snapshot, p: usize, b: usize, floor: i8) {
    put_in(s, p, b);
    (s.sim.H.floor.data[p], s.sim.H.asleep.data[p]) = (floor, false);
}

/// Grown-ups at home by themselves, on the ground floor.
pub fn alone(s: &Snapshot) -> Vec<usize> {
    let h = &s.sim.H;
    let ok = |&p: &usize| {
        let b = h.b.data[p];
        h.alive.data[p]
            && h.mode.data[p] == M_INSIDE
            && b >= 0
            && b == h.home.data[p]
            && !h.dependent.data[p]
            && h.floor.data[p] == 0
            && s.sim.b_occ.data[b as usize] == 1
            && inland(s, b as usize, 1500.0)
    };
    (0..h.n as usize).filter(ok).collect()
}

/// Of those, the ones more than 600 m from `p`.
pub fn alone_far_from(s: &Snapshot, p: usize) -> Vec<usize> {
    let h = &s.sim.H;
    let far = |&u: &usize| (h.x.data[u] - h.x.data[p]).hypot(h.y.data[u] - h.y.data[p]) > 600.0;
    alone(s).into_iter().filter(far).collect()
}

/// Grown-ups who live and are somewhere else than `p`.
pub fn others(s: &Snapshot, p: usize) -> Vec<usize> {
    let h = &s.sim.H;
    let ok = |&q: &usize| {
        h.alive.data[q] && !h.dependent.data[q] && h.b.data[q] != h.b.data[p] && h.hh.data[q] != h.hh.data[p]
    };
    (0..h.n as usize).filter(ok).collect()
}

pub fn empty(s: &Snapshot, n: usize) -> Vec<usize> {
    (0..s.sim.world.n_b as usize).filter(|&b| s.sim.b_occ.data[b] == 0 && inland(s, b, 1500.0)).take(n).collect()
}

pub fn ties(s: &Snapshot, kind: i8) -> Vec<(usize, usize)> {
    let (a, b, k) = s.sim.ties.as_ref().unwrap();
    let of = |i: usize| (a.data[i] as usize, b.data[i] as usize);
    (0..k.data.len()).filter(|&i| k.data[i] == kind).map(of).collect()
}

pub fn are_kin(s: &Snapshot, p: usize, q: usize) -> bool {
    (0..=STEP_SIBLING).any(|k| ties(s, k).iter().any(|&t| t == (p, q) || t == (q, p)))
}

/// Somebody grown up and the child in their care.
pub fn guardian(s: &Snapshot) -> (usize, usize) {
    let h = &s.sim.H;
    let ok = |&(g, c): &(usize, usize)| h.alive.data[g] && h.alive.data[c] && !h.dependent.data[g];
    ties(s, GUARDIAN).into_iter().find(ok).unwrap()
}

/// Two who share a home and are no relation.
pub fn housemates(s: &Snapshot) -> (usize, usize) {
    let h = &s.sim.H;
    let ok = |&(u, v): &(usize, usize)| {
        h.alive.data[u] && h.alive.data[v] && !h.dependent.data[u] && h.hh.data[u] == h.hh.data[v] && !are_kin(s, u, v)
    };
    ties(s, HOUSEMATE).into_iter().find(ok).unwrap()
}

pub fn resumed(r: &mut Run, native: &[u8]) -> Run {
    let fx = sim_core::fixture::Fixture::parse(r.snapshot().encode("t").unwrap()).unwrap();
    attached(Snapshot::from_fixture(&fx).unwrap(), native)
}

pub fn state(r: &mut Run) -> Vec<u8> {
    r.snapshot().encode("t").unwrap()
}

/// The run with its state changed by hand between stages.
pub fn edit(r: &mut Run, f: impl FnOnce(&mut Snapshot)) {
    let mut s = r.snapshot().clone();
    f(&mut s);
    *r = Run::new(s).unwrap();
}

/// Everyone fed and watered.
pub fn sated(s: &mut Snapshot) {
    let h = &mut s.sim.H;
    h.hunger.data.iter_mut().chain(h.thirst.data.iter_mut()).for_each(|x| *x = 0.0);
}

// ------------------------------------------------------------------ scenes

/// Day 11, 06:00 or so: old enough for every plan an enclave makes.
pub const DAY11: i64 = 10 * 288 + 120;

/// Someone ordinary in every way.
pub fn plain(s: &mut Snapshot, p: usize) {
    let h = &mut s.sim.H;
    for a in [
        &mut h.compassion,
        &mut h.nerve,
        &mut h.leadership,
        &mut h.sociability,
        &mut h.independence,
        &mut h.medical,
        &mut h.mechanic,
        &mut h.farming,
        &mut h.firearm,
        &mut h.melee,
    ] {
        a.data[p] = 5.0;
    }
    h.violence.data[p] = 3.0;
    h.fitness.data[p] = 7.0;
    h.trust_rate.data[p] = 1.0;
    h.job.data[p] = 0;
    h.aware.data[p] = true;
    h.asleep.data[p] = false;
    h.knows_sound_rule.data[p] = false;
    (h.fear.data[p], h.hunger.data[p], h.thirst.data[p], h.injury.data[p]) = (0.0, 0.0, 0.0, 0.0);
    (h.food.data[p], h.water.data[p], h.gun.data[p], h.ammo.data[p], h.radio.data[p]) = (0.0, 0.0, 0, 0, 0);
    (h.action.data[p], h.action_tick.data[p]) = (1, 0);
    h.next_decide.data[p] = 1_000_000;
    h.decide_now.data[p] = false;
}

pub fn put_in(s: &mut Snapshot, p: usize, b: usize) {
    let (x, y) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
    let sim = &mut s.sim;
    if sim.H.mode.data[p] == M_INSIDE && sim.H.b.data[p] >= 0 {
        sim.b_occ.data[sim.H.b.data[p] as usize] -= 1;
    }
    sim.b_occ.data[b] += 1;
    let h = &mut sim.H;
    (h.mode.data[p], h.b.data[p], h.floor.data[p]) = (M_INSIDE, b as i32, 0);
    (h.x.data[p], h.y.data[p]) = (x, y);
    (h.moving.data[p], h.target_b.data[p], h.veh.data[p], h.rode.data[p]) = (false, -1, -1, -1);
    sim.actions.tow.data[p] = -1;
}

pub fn put_out(s: &mut Snapshot, p: usize, x: f32, y: f32) {
    let sim = &mut s.sim;
    if sim.H.mode.data[p] == M_INSIDE && sim.H.b.data[p] >= 0 {
        sim.b_occ.data[sim.H.b.data[p] as usize] -= 1;
    }
    let h = &mut sim.H;
    (h.mode.data[p], h.b.data[p], h.x.data[p], h.y.data[p]) = (M_WALK, -1, x, y);
    (h.moving.data[p], h.target_b.data[p]) = (false, -1);
    sim.actions.tow.data[p] = -1;
}

/// `n` grown-ups of as many households, nobody's work or home at stake, `skip` passed over.
pub fn strangers(s: &Snapshot, skip: usize, n: usize) -> Vec<usize> {
    let h = &s.sim.H;
    let mut seen = std::collections::BTreeSet::new();
    (0..h.n as usize)
        .filter(|&p| {
            h.alive.data[p]
                && h.mobile.data[p]
                && !h.dependent.data[p]
                && (25..60).contains(&h.age.data[p])
                && h.mode.data[p] == M_INSIDE
                && seen.insert(h.hh.data[p])
        })
        .skip(skip)
        .take(n)
        .collect()
}

/// The `k`-th building an enclave can hold (a church, a school...), emptied of people and food.
pub fn stronghold(s: &mut Snapshot, k: usize) -> usize {
    let types = s.sim.social._enclave_types.0.clone();
    let wb = &s.sim.world.b;
    let b = (0..s.sim.world.n_b as usize)
        .filter(|&b| types.contains(&i64::from(wb.r#type.data[b])) && !wb.island.data[b] && wb.cap.data[b] >= 20)
        .nth(k)
        .unwrap();
    let home = (0..s.sim.world.n_b as usize).find(|&q| q != b && s.sim.world.b.r#type.data[q] == 0).unwrap();
    for p in 0..s.sim.H.n as usize {
        if s.sim.H.b.data[p] == b as i32 && s.sim.H.mode.data[p] == M_INSIDE {
            put_in(s, p, home);
        }
    }
    let wb = &mut s.sim.world.b;
    (wb.food.data[b], wb.ammo.data[b], wb.meds.data[b], wb.chronic.data[b]) = (0.0, 0.0, 0.0, 0.0);
    wb.hens.data[b] = 0;
    b
}

/// `ppl` sheltering at `b` with `food` person-days on the shelves; the first the natural leader.
pub fn shelter(s: &mut Snapshot, b: usize, ppl: &[usize], food: f32) {
    for &p in ppl {
        plain(s, p);
        put_in(s, p, b);
    }
    s.sim.H.leadership.data[ppl[0]] = 8.0;
    s.sim.world.b.food.data[b] = food;
}

pub fn tick_to(s: &mut Snapshot, tick: i64) {
    s.sim.tick = tick;
    s.meta.tick = tick;
}

pub fn enclave_at(r: &Run, b: usize) -> sim_core::state::generated::Group {
    let so = &r.sim().social;
    let gid = so.safe_places.0.iter().find(|x| x.0 == b as i64).expect("an enclave").1.gid;
    so.groups.0.iter().find(|x| x.0 == gid).unwrap().1.clone()
}

/// Groups agree with their members, enclaves with their places, and parties out with their loads.
pub fn groups_agree(r: &Run) {
    let s = r.sim();
    let mut of = vec![-1i64; s.H.n as usize];
    for (gid, g) in &s.social.groups.0 {
        assert!(g.members.contains(&g.leader), "group {gid} has no leader among its own");
        for &m in &g.members {
            assert_eq!(of[m as usize], -1, "{m} is in two groups");
            of[m as usize] = *gid;
            assert!(s.H.alive.data[m as usize], "{m} is dead and in group {gid}");
        }
        if g.kind == "raid" {
            assert!(g.raid_state == "out" || g.raid_state == "returning", "a party that ended is still about");
        }
    }
    for p in 0..s.H.n as usize {
        assert_eq!(i64::from(s.H.group.data[p]), of[p], "{p} and their group disagree");
    }
    for (b, x) in &s.social.safe_places.0 {
        assert!(s.social.groups.0.iter().any(|(gid, g)| *gid == x.gid && g.base_b == *b));
    }
    for (gid, _) in s.social.raid_loads.iter().flat_map(|d| &d.0) {
        assert!(s.social.groups.0.iter().any(|x| x.0 == *gid), "a load with nobody carrying it");
    }
}

/// All the food there is: shelves, packs, what parties carry, hens left alone.
pub fn food(r: &Run) -> f64 {
    let s = r.sim();
    let loads: f64 = s.social.raid_loads.iter().flat_map(|d| &d.0).map(|x| x.1 .0).sum();
    loads
        + s.world.b.food.data.iter().map(|&f| f64::from(f)).sum::<f64>()
        + s.H.food.data.iter().map(|&f| f64::from(f)).sum::<f64>()
}

pub fn set_trust(s: &mut Snapshot, i: usize, j: usize, v: f64) {
    let rows = &mut s.sim.social.trust.rows.0;
    let k = rows.iter().position(|x| x.0 == i as i64).unwrap_or_else(|| {
        rows.push((i as i64, (PyArr(vec![]), PyArr(vec![]))));
        rows.len() - 1
    });
    let (js, vs) = &mut rows[k].1;
    match js.0.binary_search(&(j as i32)) {
        Ok(at) => vs.0[at] = v,
        Err(at) => {
            js.0.insert(at, j as i32);
            vs.0.insert(at, v);
        }
    }
}

pub fn know(s: &mut Snapshot, p: usize, b: usize) {
    let known = &mut s.sim.H.known.0;
    match known.iter_mut().find(|x| x.0 == p as i64) {
        Some(x) => {
            if let Err(at) = x.1 .0.binary_search(&(b as i64)) {
                x.1 .0.insert(at, b as i64);
            }
        }
        None => {
            known.push((p as i64, Set(vec![b as i64])));
        }
    }
}

pub fn dist(s: &sim_core::state::generated::Sim, a: usize, b: usize) -> f64 {
    let wb = &s.world.b;
    f64::from(wb.x.data[a] - wb.x.data[b]).hypot(f64::from(wb.y.data[a] - wb.y.data[b]))
}

/// An enclave with `food` days a head, formed, on day 11.
pub fn enclave(sets: &[&str], n: usize, food: f32) -> (Run, Vec<u8>, usize, Vec<usize>) {
    let (mut s, native) = start_with(sets);
    let b = stronghold(&mut s, 0);
    let ppl = strangers(&s, 0, n);
    shelter(&mut s, b, &ppl, 400.0);
    tick_to(&mut s, 3 * 288);
    let mut r = attached(s, &native);
    r.social_daily_alone().unwrap();
    edit(&mut r, |s| {
        s.sim.world.b.food.data[b] = food * n as f32;
        tick_to(s, DAY11);
    });
    assert_eq!(enclave_at(&r, b).members.len(), n);
    (r, native, b, ppl)
}

/// Two enclaves (the second at a place the first has heard of), a kilometre or so apart: the
/// first hungry, with a leader who will send a raid.
pub fn two_enclaves(sets: &[&str]) -> (Run, Vec<u8>, [usize; 2], [Vec<usize>; 2]) {
    let mut all =
        vec!["scarcity.enabled=false", "social.clearing=false", "rule.enabled=false", "supplies.enabled=false"];
    all.extend(sets);
    let (mut s, native) = start_with(&all);
    let a = stronghold(&mut s, 0);
    let mut near: Vec<(f64, usize)> = (1..12)
        .map(|k| {
            let b = stronghold(&mut s.clone(), k);
            (dist(&s.sim, a, b), b)
        })
        .collect();
    near.sort_by(|x, y| x.0.total_cmp(&y.0));
    let b = near.iter().find(|x| x.0 > 300.0).unwrap().1;
    let k = (1..12).find(|&k| stronghold(&mut s.clone(), k) == b).unwrap();
    assert_eq!(stronghold(&mut s, k), b);
    let pa = strangers(&s, 0, 16);
    let pb = strangers(&s, 40, 16);
    shelter(&mut s, a, &pa, 400.0);
    shelter(&mut s, b, &pb, 400.0);
    tick_to(&mut s, 3 * 288);
    let mut r = attached(s, &native);
    r.social_daily_alone().unwrap();
    edit(&mut r, |s| {
        s.sim.world.b.food.data[a] = 16.0;
        s.sim.H.violence.data[pa[0]] = 6.0;
        s.sim.H.compassion.data[pa[0]] = 0.0;
        for &p in &pa {
            set_trust(s, p, pa[0], 9.0);
        }
        know(s, pa[3], b);
        tick_to(s, DAY11);
        // (nobody thinks of anything else: the party goes and comes)
        s.sim.H.next_decide.data.iter_mut().for_each(|x| *x = 1_000_000);
        s.sim.H.decide_now.data.iter_mut().for_each(|x| *x = false);
    });
    (r, native, [a, b], [pa, pb])
}

/// Movement and the social stage, tick by tick, until the party is home (or `n` ticks).
pub fn go_on(r: &mut Run, native: &[u8], n: i64, stop: impl Fn(&Run) -> bool) -> Vec<StageReport> {
    *r = attached(r.snapshot().clone(), native);
    let mut reps = vec![];
    for _ in 0..n {
        reps.extend(r.run_ticks(1, "interiors").unwrap());
        consistent(r);
        groups_agree(r);
        if stop(r) {
            break;
        }
    }
    reps
}

pub fn group(gid: i64, leader: usize, b: usize) -> sim_core::state::generated::Group {
    let (mut s, native) = start_with(&["mood.break_prob_per_hour=0"]);
    // (any group as the engine makes one, to fill in)
    let ppl = strangers(&s, 0, 16);
    let at = stronghold(&mut s, 0);
    shelter(&mut s, at, &ppl, 400.0);
    tick_to(&mut s, 3 * 288);
    let mut r = attached(s, &native);
    r.social_daily_alone().unwrap();
    let mut g = enclave_at(&r, at);
    (g.gid, g.kind, g.leader, g.base_b, g.name) = (gid, "family".into(), leader as i64, b as i64, String::new());
    g
}
