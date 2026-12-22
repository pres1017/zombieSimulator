//! Phase 3 C5.4, first half: enclaves and how they are run, raids and clearing parties, trade,
//! rations and splits, and the hourly life of the living (tick/social.rs, enclave.rs, rule.rs,
//! scarcity.rs, raids.rs, gunfight.rs): scenarios on the small county's native start.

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

/// Everyone fed and watered.
fn sated(s: &mut Snapshot) {
    let h = &mut s.sim.H;
    h.hunger.data.iter_mut().chain(h.thirst.data.iter_mut()).for_each(|x| *x = 0.0);
}

// ------------------------------------------------------------------ scenes

/// Day 11, 06:00 or so: old enough for every plan an enclave makes.
const DAY11: i64 = 10 * 288 + 120;

/// Someone ordinary in every way.
fn plain(s: &mut Snapshot, p: usize) {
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

fn put_in(s: &mut Snapshot, p: usize, b: usize) {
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

fn put_out(s: &mut Snapshot, p: usize, x: f32, y: f32) {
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
fn strangers(s: &Snapshot, skip: usize, n: usize) -> Vec<usize> {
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
fn stronghold(s: &mut Snapshot, k: usize) -> usize {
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
fn shelter(s: &mut Snapshot, b: usize, ppl: &[usize], food: f32) {
    for &p in ppl {
        plain(s, p);
        put_in(s, p, b);
    }
    s.sim.H.leadership.data[ppl[0]] = 8.0;
    s.sim.world.b.food.data[b] = food;
}

fn tick_to(s: &mut Snapshot, tick: i64) {
    s.sim.tick = tick;
    s.meta.tick = tick;
}

fn enclave_at(r: &Run, b: usize) -> sim_core::state::generated::Group {
    let so = &r.sim().social;
    let gid = so.safe_places.0.iter().find(|x| x.0 == b as i64).expect("an enclave").1.gid;
    so.groups.0.iter().find(|x| x.0 == gid).unwrap().1.clone()
}

/// Groups agree with their members, enclaves with their places, and parties out with their loads.
fn groups_agree(r: &Run) {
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
fn food(r: &Run) -> f64 {
    let s = r.sim();
    let loads: f64 = s.social.raid_loads.iter().flat_map(|d| &d.0).map(|x| x.1 .0).sum();
    loads
        + s.world.b.food.data.iter().map(|&f| f64::from(f)).sum::<f64>()
        + s.H.food.data.iter().map(|&f| f64::from(f)).sum::<f64>()
}

fn set_trust(s: &mut Snapshot, i: usize, j: usize, v: f64) {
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

fn know(s: &mut Snapshot, p: usize, b: usize) {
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

fn dist(s: &sim_core::state::generated::Sim, a: usize, b: usize) -> f64 {
    let wb = &s.world.b;
    f64::from(wb.x.data[a] - wb.x.data[b]).hypot(f64::from(wb.y.data[a] - wb.y.data[b]))
}

// ------------------------------------------------------------------ enclaves

/// Sixteen strangers settled in a building that can be held, with food to stay on, become an
/// enclave under the natural leader, once. Too little food, a broken door, one household, or
/// people who only got there this morning: no enclave.
#[test]
fn an_enclave_forms_when_staying_is_a_plan() {
    let (snap, native) = start_with(&[]);
    let mut base = snap.clone();
    let b = stronghold(&mut base, 0);
    let ppl = strangers(&base, 0, 16);
    shelter(&mut base, b, &ppl, 400.0);
    tick_to(&mut base, 3 * 288);
    let run = |f: &dyn Fn(&mut Snapshot)| {
        let mut s = base.clone();
        f(&mut s);
        let mut r = attached(s, &native);
        let rep = r.social_daily_alone().unwrap();
        consistent(&r);
        groups_agree(&r);
        (r, rep)
    };
    let (mut r, rep) = run(&|_| {});
    assert_eq!(events(&[rep], "enclave").len(), 1);
    let g = enclave_at(&r, b);
    assert_eq!((g.leader, g.members.len()), (ppl[0] as i64, 16));
    let again = r.social_daily_alone().unwrap();
    assert!(events(&[again], "enclave").is_empty(), "the same people settled twice");
    for (what, f) in [
        ("little food", &(|s: &mut Snapshot| s.sim.world.b.food.data[b] = 40.0) as &dyn Fn(&mut Snapshot)),
        ("a broken door", &|s| s.sim.b_breached.data[b] = true),
        ("just got here", &|s| ppl.iter().for_each(|&p| s.sim.H.action_tick.data[p] = 3 * 288 - 5)),
        ("nobody aware", &|s| ppl.iter().for_each(|&p| s.sim.H.aware.data[p] = false)),
        ("the trucks are back", &|s| s.sim.recovery.on_tick = 10),
    ] {
        let (r, rep) = run(f);
        assert!(events(&[rep], "enclave").is_empty() && r.sim().social.safe_places.0.is_empty(), "{what}");
    }
}

/// When most of an enclave is somewhere else that can be held, that is where the enclave is.
#[test]
fn an_enclave_moves_with_its_people() {
    let (snap, native) = start_with(&[]);
    let mut s = snap;
    let (a, b) = (stronghold(&mut s, 0), stronghold(&mut s, 1));
    let ppl = strangers(&s, 0, 16);
    shelter(&mut s, a, &ppl, 400.0);
    tick_to(&mut s, 3 * 288);
    let mut r = attached(s, &native);
    r.social_daily_alone().unwrap();
    let gid = enclave_at(&r, a).gid;
    edit(&mut r, |s| {
        s.sim.b_breached.data[a] = true;
        for &p in &ppl {
            put_in(s, p, b);
            s.sim.H.action_tick.data[p] = 0;
        }
        s.sim.world.b.food.data[b] = 100.0;
    });
    r.social_daily_alone().unwrap();
    groups_agree(&r);
    assert_eq!(enclave_at(&r, b).gid, gid, "a new enclave of the same people");
    assert_eq!(r.sim().social.safe_places.0.len(), 1, "the old place is still theirs");
}

// ------------------------------------------------------------------ hunger

/// An enclave with `food` days a head, formed, on day 11.
fn enclave(sets: &[&str], n: usize, food: f32) -> (Run, Vec<u8>, usize, Vec<usize>) {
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

/// Short of food, a group goes on half rations; a kind leader eats half of that again and is
/// thought better of for it; the hungry lose trust in a leader who isn't hungry.
#[test]
fn rations_and_who_eats_last() {
    let quiet = ["scarcity.theft_base=0", "scarcity.split_prob=0", "social.clearing=false", "rule.enabled=false"];
    let level = |kind: f32| {
        let (mut r, _, b, ppl) = enclave(&quiet, 16, 3.0);
        edit(&mut r, |s| {
            s.sim.H.compassion.data[ppl[0]] = kind;
            ppl[1..].iter().for_each(|&p| s.sim.H.hunger.data[p] = 1.5);
        });
        let before = r.trust(ppl[1], ppl[0]);
        let rep = r.social_daily_alone().unwrap();
        let ev = events(&[rep], "rations");
        assert_eq!(ev[0]["level"], 0.5);
        let g = enclave_at(&r, b);
        let sc = &r.sim().scarcity.ration;
        ((g.eats_last, sc.data[ppl[0]], sc.data[ppl[1]]), r.trust(ppl[1], ppl[0]) - before)
    };
    let (hard, soft) = (level(4.0), level(8.0));
    assert_eq!(hard.0, (false, 0.5, 0.5));
    assert_eq!(soft.0, (true, 0.25, 0.5));
    assert!(hard.1 < 0.0 && soft.1 > 0.0, "{} {}", hard.1, soft.1);
}

/// Food helped to goes into somebody's pack and nowhere else, the hoarder keeps it to
/// themselves, and what is missed is blamed on someone.
#[test]
fn stolen_food_is_somewhere() {
    let sets = ["scarcity.theft_base=1", "scarcity.notice_prob=5", "scarcity.split_prob=0", "social.clearing=false"];
    let (mut r, _, b, ppl) = enclave(&sets, 16, 5.0);
    let (total, shelf) = (food(&r), r.sim().world.b.food.data[b]);
    let rep = r.social_daily_alone().unwrap();
    consistent(&r);
    groups_agree(&r);
    assert!((food(&r) - total).abs() < 0.05, "food made or lost: {total} {}", food(&r));
    assert!(r.sim().world.b.food.data[b] < shelf - 2.0);
    let st = events(std::slice::from_ref(&rep), "stole_food");
    assert_eq!(st.len(), 2);
    let thief = st[0]["a"].as_u64().unwrap() as usize;
    assert!(ppl.contains(&thief) && i64::from(r.sim().scarcity.hoard_until.data[thief]) > r.sim().tick);
    let ev = events(&[rep], "food_missing");
    assert!(ev.len() == 1 && ev[0]["b"] != ev[0]["a"]);
}

/// A hard leader with nothing left turns out the two they think least of: they are outside the
/// door (or gone), in no group of the enclave, and the gate stays shut to them for a month.
#[test]
fn turned_out_and_kept_out() {
    let sets = ["scarcity.theft_base=0", "scarcity.split_prob=0", "social.clearing=false", "social.raid_gap_days=9"];
    let (mut r, _, b, ppl) = enclave(&sets, 16, 2.0);
    edit(&mut r, |s| s.sim.H.compassion.data[ppl[0]] = 1.0);
    let gid = enclave_at(&r, b).gid;
    let rep = r.social_daily_alone().unwrap();
    consistent(&r);
    groups_agree(&r);
    let ev = events(&[rep], "cast_out");
    assert_eq!((ev.len(), ev[0]["why"].as_str()), (1, Some("mouths")));
    let s = r.sim();
    let out: Vec<usize> = ppl.iter().copied().filter(|&p| i64::from(s.H.group.data[p]) != gid).collect();
    assert_eq!(out.len(), 2);
    for &p in &out {
        assert!(s.H.b.data[p] < 0, "{p} is still inside");
        let until = s.scarcity.barred.0.iter().find(|x| x.0 == p as i64).unwrap().1 .0[0];
        assert_eq!(until, (b as i64, DAY11 + 30 * 288));
        assert!(s.intents.shut_out.0.iter().any(|x| x.0 == p as i64 && x.1 .1 == ppl[0] as i64));
    }
}

/// A leader who has lost the room loses the ones who trust somebody else more: they go
/// together, with a share of the food and no more than there was, and the two groups are whole.
#[test]
fn a_split_takes_its_share() {
    let sets = ["scarcity.theft_base=0", "scarcity.split_prob=50", "social.clearing=false", "rule.enabled=false"];
    let (mut r, _, b, ppl) = enclave(&sets, 16, 6.0);
    let (l, rv, core) = (ppl[0], ppl[5], &ppl[6..11]);
    edit(&mut r, |s| {
        for &m in core {
            set_trust(s, m, l, 1.8);
            set_trust(s, m, rv, 8.0);
        }
        set_trust(s, rv, l, 2.0);
    });
    let (total, shelf) = (food(&r), f64::from(r.sim().world.b.food.data[b]));
    let rep = r.social_daily_alone().unwrap();
    consistent(&r);
    groups_agree(&r);
    let ev = events(&[rep], "split");
    assert_eq!((ev.len(), ev[0]["a"].as_u64(), ev[0]["n"].as_i64()), (1, Some(rv as u64), Some(6)));
    let s = r.sim();
    let band = s.H.group.data[rv];
    assert!(core.iter().all(|&m| s.H.group.data[m] == band && s.H.b.data[m] < 0), "not all of them went");
    assert!((food(&r) - total).abs() < 0.05);
    let took = shelf - f64::from(s.world.b.food.data[b]);
    assert!(took > 1.0 && took <= shelf * 6.0 / 16.0 + 0.01, "took {took} of {shelf}");
}

// ------------------------------------------------------------------ who leads

/// Two near-equal heirs, each with backers, when a leader dies: the group takes sides, one of
/// the two leads, it is said once, and the loser's people may follow them out. With one plain
/// heir there is no contest.
#[test]
fn a_contested_succession() {
    let sets = ["rule.loser_leaves_prob=1", "scarcity.enabled=false", "social.clearing=false"];
    let run = |contest: bool| {
        let (mut r, _, b, ppl) = enclave(&sets, 16, 60.0);
        let (x, y) = (ppl[1], ppl[2]);
        edit(&mut r, |s| {
            s.sim.H.leadership.data[x] = 7.0;
            s.sim.H.leadership.data[y] = if contest { 7.0 } else { 3.0 };
            for (k, &m) in ppl[3..].iter().enumerate() {
                let (up, down) = if k % 2 == 0 { (x, y) } else { (y, x) };
                set_trust(s, m, up, 7.0);
                set_trust(s, m, down, 4.0);
            }
        });
        let evs = r.kill(ppl[0], 2).unwrap();
        groups_agree(&r);
        let lead = enclave_at(&r, b).leader as usize;
        let next = r.social_daily_alone().unwrap();
        consistent(&r);
        groups_agree(&r);
        (evs, lead, x, y, next)
    };
    let (evs, lead, x, y, next) = run(true);
    let su = parse(&evs, "succession");
    assert_eq!((su.len(), parse(&evs, "new_leader").len()), (1, 0));
    assert_eq!(su[0]["a"].as_u64(), Some(lead as u64));
    assert!(lead == x || lead == y);
    let sp = events(&[next], "split");
    assert_eq!(sp[0]["a"], su[0]["b"], "the loser leads those who go");
    let (evs, lead, x, ..) = run(false);
    assert_eq!((parse(&evs, "succession").len(), parse(&evs, "new_leader").len(), lead), (0, 1, x));
}

/// Someone more trusted than a shaken leader, in a hungry group, challenges them once they have
/// had time to win people over; one of the five things that can come of it does, and the leader
/// after it is alive and one of them.
#[test]
fn a_challenge_settles_who_leads() {
    let sets = ["rule.challenge_prob=1", "scarcity.enabled=false", "social.clearing=false", "rule.kill_prob=1"];
    for hot in [false, true] {
        let (mut r, _, b, ppl) = enclave(&sets, 16, 60.0);
        let (l, rv) = (ppl[0], ppl[1]);
        edit(&mut r, |s| {
            s.sim.H.nerve.data[l] = 3.0;
            s.sim.H.leadership.data[rv] = 9.0;
            s.sim.H.violence.data[rv] = if hot { 10.0 } else { 2.0 };
            for &m in &ppl[2..] {
                set_trust(s, m, l, 2.5);
                set_trust(s, m, rv, 7.5);
            }
        });
        let mut reps = vec![];
        for d in 0..8 {
            edit(&mut r, |s| {
                tick_to(s, DAY11 + d * 288);
                sated(s);
            });
            reps.push(r.social_daily_alone().unwrap());
            consistent(&r);
            groups_agree(&r);
        }
        assert!(!events(&reps, "courting").is_empty(), "nobody noticed");
        let ch = events(&reps, "challenge");
        assert_eq!(ch[0]["a"].as_u64(), Some(rv as u64));
        let killed = ch[0]["outcome"].as_str().unwrap().starts_with("killed");
        assert_eq!(killed, hot, "{}", ch[0]);
        assert_eq!(r.sim().H.alive.data[l] && r.sim().H.alive.data[rv], !hot);
        assert!(r.sim().H.alive.data[enclave_at(&r, b).leader as usize]);
    }
}

// ------------------------------------------------------------------ raids

/// Two enclaves (the second at a place the first has heard of), a kilometre or so apart: the
/// first hungry, with a leader who will send a raid.
fn two_enclaves(sets: &[&str]) -> (Run, Vec<u8>, [usize; 2], [Vec<usize>; 2]) {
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
fn go_on(r: &mut Run, native: &[u8], n: i64, stop: impl Fn(&Run) -> bool) -> Vec<StageReport> {
    *r = attached(r.snapshot().clone(), native);
    let mut reps = vec![];
    for _ in 0..n {
        reps.extend(r.run_ticks(1, "social").unwrap());
        consistent(r);
        groups_agree(r);
        if stop(r) {
            break;
        }
    }
    reps
}

fn no_party(r: &Run) -> bool {
    !r.sim().social.groups.0.iter().any(|x| x.1.kind == "raid")
}

/// A hungry enclave raids one it has heard of: the party goes there, takes no more than it can
/// carry, and the food is on nobody's shelves until they are home. The leader leads again. What
/// the raid took is what it brought back; one end; the raided never trust them again. Saved
/// with the party on the road and resumed, the same to the byte.
#[test]
fn a_raid_there_and_back() {
    let (mut r, native, [a, b], [pa, pb]) = two_enclaves(&[]);
    let mut reps = vec![];
    for d in 0..20 {
        edit(&mut r, |s| tick_to(s, DAY11 + d * 288));
        reps.push(r.social_daily_alone().unwrap());
        if !no_party(&r) {
            break;
        }
    }
    let plan = events(&reps, "raid_planned");
    assert_eq!(plan.last().unwrap()["bld"].as_u64(), Some(b as u64));
    assert!(events(&reps, "new_leader").is_empty(), "who minds the place is no news");
    let home = enclave_at(&r, a);
    assert!(home.away_leader == pa[0] as i64 && home.leader != pa[0] as i64);
    let hens = r.sim().world.b.hens.data[b];
    let before = [r.sim().world.b.food.data[a], r.sim().world.b.food.data[b]];
    let mut out = go_on(&mut r, &native, 100, |r| r.sim().social.raid_loads.as_ref().is_some_and(|x| !x.0.is_empty()));
    let ev = events(&out, "raid");
    assert_eq!(ev.len(), 1, "no raid: {:?}", events(&out, "raid_end"));
    let taken = f64::from(before[1]) - f64::from(r.sim().world.b.food.data[b]);
    assert!(taken > 5.0, "took {taken}");
    let carried = r.sim().social.raid_loads.as_ref().unwrap().0[0].1 .0;
    // (the raided eat too: a meal at most)
    assert!(carried <= taken + 0.01 && taken - carried < 20.0, "{carried} of {taken}");
    // (someone may have fetched a bag of groceries meanwhile)
    assert!(
        f64::from(r.sim().world.b.food.data[a]) < f64::from(before[0]) + 0.2 * carried,
        "the haul is home before the party"
    );
    assert!(r.trust(pb[0], pa[0]) <= 1.0);
    let mut r2 = resumed(&mut r, &native);
    out.extend(go_on(&mut r, &native, 200, no_party));
    let ends = events(&out, "raid_end");
    assert_eq!((ends.len(), ends[0]["outcome"].as_str()), (1, Some("home")));
    let s = r.sim();
    assert!(f64::from(s.world.b.food.data[a]) > carried - 20.0, "the haul never got home");
    assert!(s.world.b.hens.data[b] <= hens && s.social.raid_loads.as_ref().unwrap().0.is_empty());
    let home = enclave_at(&r, a);
    assert_eq!((home.leader, home.away_leader), (pa[0] as i64, -1));
    go_on(&mut r2, &native, 200, no_party);
    assert!(state(&mut r) == state(&mut r2), "resumed on the road: a different raid");
}

/// Plan a raid, a day at a time, till a party is out.
fn send_a_raid(r: &mut Run) {
    for d in 0..20 {
        edit(r, |s| tick_to(s, DAY11 + d * 288));
        r.social_daily_alone().unwrap();
        if !no_party(r) {
            return;
        }
    }
    panic!("no raid in twenty days");
}

/// Eight people, every one of them fit to go: one stays. The enclave is the same enclave at the
/// same place while the party is out and after they are all home.
#[test]
fn someone_always_stays_home() {
    let (mut r, native, [a, _], [pa, _]) = two_enclaves(&[]);
    let gid = enclave_at(&r, a).gid;
    edit(&mut r, |s| {
        // (half of them have moved out)
        let elsewhere = (0..s.sim.world.n_b as usize).find(|&q| s.sim.world.b.r#type.data[q] == 0).unwrap();
        for &p in &pa[8..] {
            put_in(s, p, elsewhere);
            s.sim.H.group.data[p] = -1;
        }
        let g = &mut s.sim.social.groups.0.iter_mut().find(|x| x.0 == gid).unwrap().1;
        g.members.retain(|&m| pa[..8].contains(&(m as usize)));
    });
    send_a_raid(&mut r);
    groups_agree(&r);
    let home = enclave_at(&r, a);
    assert_eq!((home.gid, home.members.len()), (gid, 1));
    let ends = events(&go_on(&mut r, &native, 300, no_party), "raid_end");
    assert_eq!((ends.len(), ends[0]["outcome"].as_str()), (1, Some("home")));
    assert!(ends[0].get("home_gone").is_none());
    let home = enclave_at(&r, a);
    let mut back: Vec<usize> = home.members.iter().map(|&m| m as usize).filter(|m| pa.contains(m)).collect();
    back.sort_unstable();
    let mut all = pa[..8].to_vec();
    all.sort_unstable();
    assert_eq!((home.gid, home.leader, back), (gid, pa[0] as i64, all));
}

/// The leader is out with a raid over several mornings, with everything ripe for another party,
/// a trade, and shorter rations: whoever minds the place decides none of it, and the leader
/// leads again on coming home.
#[test]
fn nobody_rules_for_a_leader_who_is_out() {
    let sets = ["scarcity.enabled=true", "social.clearing=true", "social.raid_gap_days=0", "scarcity.theft_base=0"];
    let (mut r, native, [a, b], [pa, pb]) = two_enclaves(&sets);
    edit(&mut r, |s| {
        for &p in &pa {
            let h = &mut s.sim.H;
            (h.nerve.data[p], h.violence.data[p], h.compassion.data[p]) = (9.0, 6.0, 0.0);
            (h.gun.data[p], h.ammo.data[p]) = (3, 60);
        }
        // the others are bare-handed and few by the time anyone gets there
        pb.iter().for_each(|&p| s.sim.H.nerve.data[p] = 1.0);
    });
    send_a_raid(&mut r);
    let before = enclave_at(&r, a);
    assert_eq!(before.away_leader, pa[0] as i64);
    let (x, y) = (r.sim().world.b.x.data[a], r.sim().world.b.y.data[a]);
    let t0 = r.sim().tick;
    let mut later = Run::new(r.snapshot().clone()).unwrap();
    let mut reps = vec![];
    for d in 1..6 {
        edit(&mut later, |s| {
            tick_to(s, t0 + d * 288);
            if d == 1 {
                (0..15).for_each(|k| {
                    spawn(s, x + 400.0, y + k as f32);
                });
            }
            s.sim.world.b.food.data[a] = 1.0;
        });
        reps.push(later.social_daily_alone().unwrap());
        groups_agree(&later);
    }
    for k in ["raid_planned", "clear_planned", "errand", "rations", "cast_out", "split", "vote", "gate_policy"] {
        let of_them: Vec<_> = events(&reps, k).into_iter().filter(|e| e["bld"].as_u64() != Some(b as u64)).collect();
        assert!(of_them.is_empty(), "{of_them:?}");
    }
    let now = enclave_at(&later, a);
    assert_eq!((now.away_leader, now.leader, now.ration), (before.away_leader, before.leader, before.ration));
    // and home again
    go_on(&mut r, &native, 300, no_party);
    let home = enclave_at(&r, a);
    assert!(home.away_leader == -1);
    if r.sim().H.alive.data[pa[0]] {
        assert_eq!(home.leader, pa[0] as i64);
    }
}

/// Met at the door by steady people with guns: the raiders break or are killed, nothing is
/// taken, and a party with nobody left ends once all the same.
#[test]
fn a_raid_fought_off() {
    let (mut r, native, [_, b], [pa, pb]) = two_enclaves(&[]);
    edit(&mut r, |s| {
        s.sim.H.violence.data[pa[0]] = 9.0;
        for &p in &pb {
            let h = &mut s.sim.H;
            (h.gun.data[p], h.ammo.data[p], h.firearm.data[p], h.nerve.data[p]) = (3, 200, 10.0, 10.0);
        }
    });
    for d in 0..20 {
        edit(&mut r, |s| tick_to(s, DAY11 + d * 288));
        r.social_daily_alone().unwrap();
        if !no_party(&r) {
            break;
        }
    }
    let shelf = r.sim().world.b.food.data[b];
    let reps = go_on(&mut r, &native, 300, no_party);
    let ev = events(&reps, "raid_repelled");
    assert_eq!((ev.len(), events(&reps, "raid").len(), events(&reps, "raid_end").len()), (1, 0, 1));
    assert!(ev[0]["shots"].as_i64().unwrap() > 0);
    assert!(shelf - r.sim().world.b.food.data[b] < 20.0, "robbed all the same");
    assert!(r.sim().social.raid_loads.as_ref().is_none_or(|x| x.0.is_empty()));
}

/// The whole party dies on the way: one end ("wiped_out"), and the enclave has a leader.
#[test]
fn a_party_that_never_comes_home() {
    let (mut r, _, [a, _], [pa, _]) = two_enclaves(&[]);
    for d in 0..20 {
        edit(&mut r, |s| tick_to(s, DAY11 + d * 288));
        r.social_daily_alone().unwrap();
        if !no_party(&r) {
            break;
        }
    }
    let party = r.sim().social.groups.0.iter().find(|x| x.1.kind == "raid").unwrap().1.party0.clone();
    let mut evs = vec![];
    for p in party {
        evs.extend(r.kill(p as usize, 2).unwrap());
        groups_agree(&r);
    }
    let ends = parse(&evs, "raid_end");
    assert_eq!((ends.len(), ends[0]["outcome"].as_str()), (1, Some("wiped_out")));
    let rep = r.social_daily_alone().unwrap();
    groups_agree(&r);
    let home = enclave_at(&r, a);
    assert!(home.away_leader == -1 && home.leader != pa[0] as i64);
    assert!(events(&[rep], "raid_end").is_empty());
}

/// Fifteen of the dead in the open within sight of a bold, armed enclave: a party goes out for
/// them. The same fifteen three kilometres off, which nobody inside could know of: no party.
#[test]
fn a_clearing_party_goes_for_what_it_can_see() {
    let sets = ["scarcity.enabled=false", "rule.enabled=false"];
    let (r0, native, b, ppl) = enclave(&sets, 16, 100.0);
    let mut r0 = r0;
    let (x, y) = (r0.sim().world.b.x.data[b], r0.sim().world.b.y.data[b]);
    let planned = |off: f32, r0: &mut Run| {
        let mut s = r0.snapshot().clone();
        for k in 0..15 {
            spawn(&mut s, x + off, y + k as f32);
        }
        for &p in &ppl {
            let h = &mut s.sim.H;
            (h.gun.data[p], h.ammo.data[p], h.nerve.data[p]) = (3, 60, 9.0);
        }
        let mut r = attached(s, &native);
        let mut reps = vec![];
        for d in 0..25 {
            edit(&mut r, |s| tick_to(s, DAY11 + d * 288));
            reps.push(r.social_daily_alone().unwrap());
            groups_agree(&r);
        }
        events(&reps, "clear_planned").len()
    };
    assert!(planned(400.0, &mut r0) > 0);
    assert_eq!(planned(3000.0, &mut r0), 0);
}

// ------------------------------------------------------------------ trade

/// A runner takes medicine to another enclave: it leaves the shelf with them. Nobody there who
/// can speak for the place, or no deal: it comes home with them. A deal: it is on the others'
/// shelves, and food comes back. The runner joins nobody.
#[test]
fn trade_goods_are_carried() {
    // (a deal, with a runner who can't carry another bag: no deal)
    for (deal, stock, full) in [(true, 60_000.0f32, false), (false, 100.0, false), (false, 60_000.0, true)] {
        let (mut r, native, [a, b], [pa, pb]) = two_enclaves(&["social.raid_food_days_threshold=0"]);
        edit(&mut r, |s| {
            s.sim.H.compassion.data[pa[0]] = 8.0;
            s.sim.H.compassion.data[pb[0]] = 10.0;
            s.sim.world.b.meds.data[a] = 10.0;
            s.sim.world.b.food.data[b] = stock;
            set_trust(s, pb[0], pa[1], 10.0);
            // (the one who goes is the best talker)
            s.sim.H.sociability.data[pa[1]] = 10.0;
            if full {
                s.sim.H.food.data[pa[1]] = 100.0;
                s.sim.V.fuel.data.iter_mut().for_each(|f| *f = 0.0); // on foot
            }
        });
        let (pack, sold) = (r.sim().H.food.data[pa[1]], r.sim().world.b.food.data[b]);
        let trust = r.trust(pb[0], pa[1]);
        let rep = r.social_daily_alone().unwrap();
        let ev = events(&[rep], "errand");
        assert_eq!((ev.len(), ev[0]["what"].as_str(), ev[0]["to"].as_u64()), (1, Some("trade"), Some(b as u64)));
        assert_eq!(r.sim().world.b.meds.data[a], 4.0, "the medicine never left");
        let shelf = r.sim().world.b.food.data[a];
        let reps = go_on(&mut r, &native, 300, |r| r.sim().intents.of.0.is_empty());
        let tr = events(&reps, "trade");
        let got = tr[0]["outcome"].as_str().unwrap();
        let s = r.sim();
        assert_eq!(i64::from(s.H.group.data[pa[1]]), enclave_at(&r, a).gid);
        if deal {
            assert_eq!(got, "traded");
            assert_eq!((s.world.b.meds.data[a], s.world.b.meds.data[b]), (4.0, 6.0));
            assert!(s.world.b.food.data[a] > shelf - 20.0 + 10.0, "nothing came back");
        } else if full {
            assert_eq!(got, "no_room");
            assert_eq!((s.world.b.meds.data[a], s.world.b.meds.data[b]), (10.0, 0.0), "gave it away for nothing");
            assert!(r.trust(pb[0], pa[1]) <= trust && s.H.food.data[pa[1]] <= pack);
            assert!(sold - s.world.b.food.data[b] < 40.0, "food gone from the seller");
        // (they eat)
        } else {
            assert_eq!(got, "turned_down");
            assert_eq!((s.world.b.meds.data[a], s.world.b.meds.data[b]), (10.0, 0.0));
            // and they don't ask the same people again within the fortnight
            for d in [6, 20] {
                edit(&mut r, |s| {
                    tick_to(s, DAY11 + d * 288);
                    s.sim.H.compassion.data[pa[0]] = 8.0;
                    s.sim.world.b.food.data[a] = 16.0;
                });
                let rep = r.social_daily_alone().unwrap();
                assert_eq!(events(&[rep], "errand").len(), usize::from(d == 20), "day {d}");
            }
        }
    }
}

// ------------------------------------------------------------------ talk and radio

/// People under one roof tell each other of places; what they say is the same whether or not
/// the place has been emptied since, which none of them could know.
#[test]
fn gossip_is_what_they_have_heard() {
    let (mut s, native) = start_with(&["social.gossip_prob_per_hour=1"]);
    let b = stronghold(&mut s, 0);
    let far = s.sim.supplies.shops.data.iter().copied().max_by_key(|&q| dist(&s.sim, b, q as usize) as i64).unwrap();
    let ppl = strangers(&s, 0, 10);
    shelter(&mut s, b, &ppl, 100.0);
    know(&mut s, ppl[0], far as usize);
    tick_to(&mut s, 12);
    let run = |empty: bool| {
        let mut s = s.clone();
        if empty {
            s.sim.world.b.food.data[far as usize] = 0.0;
        }
        let mut r = attached(s, &native);
        for k in 1..12 {
            r.social_alone().unwrap();
            edit(&mut r, |s| tick_to(s, 12 * (k + 1)));
        }
        let known = &r.sim().H.known.0;
        ppl.iter()
            .filter(|&&p| known.iter().any(|x| x.0 == p as i64 && x.1 .0.contains(&far)))
            .copied()
            .collect::<Vec<_>>()
    };
    let told = run(false);
    assert!(told.len() > 2, "nobody talks");
    assert_eq!(told, run(true));
}

/// At eight an enclave with power and someone at the set is heard by those tuned in; with the
/// set dead it says so once and is off the air. Family with two-way radios check in; when one
/// dies the other hears static, once.
#[test]
fn the_radio_at_eight() {
    let (mut r, _, b, ppl) = enclave(&["scarcity.enabled=false"], 16, 100.0);
    let eight = (0..288).find(|t| (r.sim().start_min + *t as f64 * 5.0) % 1440.0 == 1200.0).unwrap() + 11 * 288;
    let (x, y) = {
        let s = r.sim();
        let fam = (0..s.H.n as usize).find(|&p| !ppl.contains(&p) && s.H.hh_members[s.H.hh.data[p] as usize].len() > 1);
        let hh = &s.H.hh_members[s.H.hh.data[fam.unwrap()] as usize];
        (hh[0] as usize, hh[1] as usize)
    };
    edit(&mut r, |s| {
        tick_to(s, eight);
        s.sim.world.b.radio.data[b] = 2;
        s.sim.util.b_power.data[b] = true;
        s.sim.social.groups.0.iter_mut().find(|g| g.1.base_b == b as i64).unwrap().1.broadcast = true;
        for p in [x, y] {
            (s.sim.H.radio.data[p], s.sim.H.aware.data[p]) = (2, true);
        }
        s.sim.social.radio_pairs.0 = vec![(x.min(y) as i64, x.max(y) as i64)];
    });
    let before = r.trust(x, y);
    let mut other = Run::new(r.snapshot().clone()).unwrap();
    let rep = [r.social_alone().unwrap()];
    assert_eq!(events(&rep, "radio_silent").len(), 0);
    assert!(events(&rep, "broadcast").len() <= 1 && r.trust(x, y) >= before);
    assert!(r.sim().H.known.0.iter().any(|k| k.1 .0.contains(&(b as i64))), "nobody heard");
    edit(&mut other, |s| s.sim.util.b_power.data[b] = false);
    other.kill(y, 2).unwrap();
    let rep = [other.social_alone().unwrap()];
    assert_eq!(events(&rep, "broadcast_lost").len(), 1);
    let st = events(&rep, "radio_silent");
    assert_eq!((st.len(), st[0]["a"].as_u64(), st[0]["why"].as_str()), (1, Some(x as u64), Some("dead")));
    edit(&mut other, |s| tick_to(s, eight + 288));
    let rep = [other.social_alone().unwrap()];
    assert!(events(&rep, "broadcast_lost").is_empty() && events(&rep, "radio_silent").is_empty(), "said twice");
}

/// A leader with a two-way radio and hundreds of the dead closing in calls for help: once, then
/// not for three days, then again, and says it is again. Without a radio, nobody hears.
#[test]
fn calls_for_help() {
    let (mut r, _, b, ppl) = enclave(&["scarcity.enabled=false"], 16, 100.0);
    let (x, y) = (r.sim().world.b.x.data[b], r.sim().world.b.y.data[b]);
    edit(&mut r, |s| {
        s.sim.world.b.radio.data[b] = 0;
        for k in 0..400 {
            spawn(s, x + 40.0 + (k % 20) as f32, y + (k / 20) as f32);
        }
    });
    r.run_ticks(1, "undead").unwrap();
    let t0 = (DAY11 / 12) * 12 + 6;
    let mut call = |radio: i8, tick: i64| {
        edit(&mut r, |s| {
            s.sim.H.radio.data[ppl[0]] = radio;
            s.sim.H.asleep.data[ppl[0]] = false;
            tick_to(s, tick);
        });
        events(&[r.social_alone().unwrap()], "radio_help")
    };
    assert!(call(0, t0).is_empty());
    assert_eq!(call(2, t0).len(), 1);
    assert!(call(2, t0 + 288).is_empty());
    let ev = call(2, t0 + 4 * 288);
    assert_eq!((ev.len(), ev[0]["again"].as_i64()), (1, Some(2)));
}

// ------------------------------------------------------------------ children, cars, doors

/// A small child alone in the street goes with a grown-up close by, and with their own before a
/// nearer stranger; with nobody about they make for a door.
#[test]
fn a_child_alone_is_found() {
    let (snap, native) = start_with(&[]);
    let h = &snap.sim.H;
    let kid = (0..h.n as usize)
        .find(|&p| {
            h.dependent.data[p]
                && h.mobile.data[p]
                && (4..10).contains(&h.age.data[p])
                && h.hh_members[h.hh.data[p] as usize].iter().any(|&q| h.age.data[q as usize] >= 25)
        })
        .unwrap();
    let own = *h.hh_members[h.hh.data[kid] as usize].iter().find(|&&q| h.age.data[q as usize] >= 25).unwrap() as usize;
    let other = strangers(&snap, 0, 50).into_iter().find(|&p| h.hh.data[p] != h.hh.data[kid]).unwrap();
    let hb = h.home.data[kid] as usize;
    let (x, y) = (snap.sim.world.b.x.data[hb], snap.sim.world.b.y.data[hb]);
    let run = |about: &[(usize, f32)]| {
        let mut s = snap.clone();
        tick_to(&mut s, 289);
        plain(&mut s, kid);
        put_out(&mut s, kid, x, y);
        for &(p, d) in about {
            plain(&mut s, p);
            put_out(&mut s, p, x + d, y);
        }
        let mut r = attached(s, &native);
        let rep = r.social_alone().unwrap();
        consistent(&r);
        groups_agree(&r);
        assert_eq!(events(&[rep], "stranded").len(), 1);
        (r.sim().actions.tow.data[kid], r.sim().H.target_b.data[kid], r.sim().H.moving.data[kid])
    };
    assert_eq!(run(&[(other, 20.0)]).0, other as i32);
    assert_eq!(run(&[(other, 20.0), (own, 200.0)]).0, own as i32);
    assert_eq!(run(&[(other, 500.0)]).0, -1, "taken along by someone half a kilometre off");
    let (_, to, moving) = run(&[]);
    assert!(to >= 0 && moving, "left standing in the street");
}

/// Children sheltering with a group and nobody of their own are taken in by it; one whose
/// parent is there is in the parent's group, whichever is bigger. A child who knows nothing of
/// any of this (at school with their teachers) is nobody's foundling.
#[test]
fn children_belong_to_someone() {
    let (mut r, _, b, ppl) = enclave(&["scarcity.enabled=false"], 16, 100.0);
    let gid = enclave_at(&r, b).gid;
    let kids: Vec<usize> = {
        let h = &r.sim().H;
        (0..h.n as usize)
            .filter(|&p| h.age.data[p] < 10 && !ppl.iter().any(|&q| h.hh.data[q] == h.hh.data[p]))
            .take(2)
            .collect()
    };
    edit(&mut r, |s| {
        for &k in &kids {
            plain(s, k);
            put_in(s, k, b);
        }
        s.sim.H.aware.data[kids[1]] = false;
        tick_to(s, 11 * 288 + 2);
    });
    let rep = r.social_alone().unwrap();
    groups_agree(&r);
    assert_eq!(i64::from(r.sim().H.group.data[kids[0]]), gid);
    assert_eq!(r.sim().H.group.data[kids[1]], -1);
    let ev = events(&[rep], "took_in");
    assert_eq!((ev.len(), ev[0]["b"].as_u64()), (1, Some(kids[0] as u64)));
}

/// Night, turned away from every door they tried, and a car left on the road close by: they
/// spend it in the car, those they lead with them, and no more than it seats.
#[test]
fn a_night_in_a_car() {
    let (mut s, native) = start_with(&[]);
    let ppl = strangers(&s, 0, 7);
    let night = (0..288)
        .find(|t| {
            t % 12 == 7 && {
                let hr = (s.sim.start_min + *t as f64 * 5.0) / 60.0 % 24.0;
                !(5.0..22.0).contains(&hr)
            }
        })
        .unwrap()
        + 288;
    tick_to(&mut s, night);
    let b = 0;
    let (x, y) = (s.sim.world.b.x.data[b] + 30.0, s.sim.world.b.y.data[b]);
    let v = (0..s.sim.V.n as usize).find(|&v| s.sim.V.kind.data[v] == 0).unwrap();
    s.sim.V.state.data[v] = 4;
    s.sim.V.b.data[v] = -1;
    s.sim.V.parked_at.0.iter_mut().for_each(|x| x.1.retain(|&q| q != v as i64));
    (s.sim.V.x.data[v], s.sim.V.y.data[v]) = (x + 50.0, y);
    for &p in &ppl {
        plain(&mut s, p);
        put_out(&mut s, p, x, y);
    }
    let run = |n: usize, refused: usize| {
        let mut s = s.clone();
        for &p in &ppl[1..n] {
            s.sim.actions.tow.data[p] = ppl[0] as i32;
        }
        let doors = (0..refused as i64).map(|b| (b, 1_000_000)).collect();
        s.sim._shun.0.push((ppl[0] as i64, sim_core::state::codec::Dict(doors)));
        for &p in &ppl[n..] {
            put_in(&mut s, p, b);
        }
        let mut r = attached(s, &native);
        r.social_alone().unwrap();
        consistent(&r);
        ppl[..n].iter().filter(|&&p| r.sim().H.veh.data[p] == v as i32).count()
    };
    assert_eq!(run(3, 5), 3);
    assert_eq!(run(7, 5), 0, "seven in a five-seat car");
    assert_eq!(run(3, 0), 0, "there was a door to knock on");
}

/// Someone with their back to a broken door stays there until their time is up: then it costs
/// them, or not; with none of the dead there any more it costs them nothing. Those they saved
/// owe them.
#[test]
fn whoever_holds_the_door() {
    let (mut s, native) = start_with(&[]);
    let b = stronghold(&mut s, 0);
    let ppl = strangers(&s, 0, 2);
    shelter(&mut s, b, &ppl, 10.0);
    let (p, q) = (ppl[0], ppl[1]);
    let (x, y) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
    put_out(&mut s, q, x + 300.0, y);
    let dead_at_door = |seed: i64, dead: bool| {
        let mut s = s.clone();
        tick_to(&mut s, 300);
        s.sim.H.decide_now.data[p] = true;
        s.sim.b_breached.data[b] = true;
        s.sim.b_hold_until.data[b] = 303;
        s.sim.door_holders.0 = vec![(b as i64, (p as i64, 298, vec![q as i64]))];
        for _ in 0..seed {
            s.sim.rng = {
                let mut g = sim_core::rng::Generator::from_state(s.sim.rng.into());
                g.random();
                g.state().into()
            };
        }
        if dead {
            let z = spawn(&mut s, x, y);
            s.sim.Z.b.data[z] = b as i32;
            s.sim.Z.state.data[z] = 5;
        }
        let mut r = attached(s, &native);
        let early = r.social_alone().unwrap();
        assert!(events(&[early], "held_door_end").is_empty(), "before time");
        edit(&mut r, |s| tick_to(s, 303));
        let rep = r.social_alone().unwrap();
        consistent(&r);
        assert!(r.sim().door_holders.0.is_empty());
        assert!(r.sim().intents.debt.0.iter().any(|d| d.0 == q as i64 && d.1 .0[0].0 == p as i64));
        let ev = events(&[rep], "held_door_end");
        let out = ev[0]["outcome"].as_str().unwrap().to_string();
        let h = &r.sim().H;
        assert_eq!(out == "died", !h.alive.data[p]);
        assert_eq!(out == "bitten", h.alive.data[p] && h.infected.data[p]);
        out
    };
    // called on to think again, they don't: not till it is over
    for held in [true, false] {
        let mut s = s.clone();
        tick_to(&mut s, 300);
        s.sim.H.decide_now.data[p] = true;
        if held {
            s.sim.b_hold_until.data[b] = 303;
            s.sim.door_holders.0 = vec![(b as i64, (p as i64, 298, vec![q as i64]))];
        }
        let mut r = attached(s, &native);
        r.run_ticks(1, "decide").unwrap();
        assert_eq!(r.sim().H.next_decide.data[p] == 1_000_000, held, "holding: {held}");
    }
    let seen: std::collections::BTreeSet<String> = (0..12).map(|k| dead_at_door(k, true)).collect();
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), ["bitten", "died", "lived"]);
    assert!((0..6).all(|k| dead_at_door(k, false) == "lived"));
}

/// Opt-in: a crew back inside a broken building works four hours by day and makes it whole, or
/// fails and waits a day; its dice are its own.
#[test]
fn a_door_rehung() {
    for (p, whole) in [("restore.p_base=1", true), ("restore.p_base=-5", false)] {
        // (a chance is never under 0.1 or over 0.95: a few buildings settle it)
        let (mut s, native) = start_with(&["restore.on=true", p]);
        let mut places = vec![];
        for k in 0..6 {
            let b = stronghold(&mut s, k);
            let ppl = strangers(&s, k * 3, 3);
            shelter(&mut s, b, &ppl, 100.0);
            s.sim.H.mechanic.data[ppl[1]] = 9.0;
            s.sim.b_breached.data[b] = true;
            places.push(b);
        }
        let day = (0..288).find(|t| (s.sim.start_min + *t as f64 * 5.0) % 1440.0 == 505.0).unwrap();
        let main = s.sim.rng;
        let mut r = attached(s, &native);
        let mut reps = vec![];
        for k in 0..6 {
            edit(&mut r, |s| tick_to(s, day + 12 * k));
            reps.push(r.social_alone().unwrap());
        }
        assert_eq!(events(&reps, "restore_start").len(), 6);
        let done = places.iter().filter(|&&b| !r.sim().b_breached.data[b]).count();
        assert_eq!((events(&reps, "restored").len(), events(&reps, "restore_failed").len()), (done, 6 - done));
        assert!(if whole { done >= 4 } else { done <= 2 }, "{done} of 6");
        assert!(r.sim().rng == main, "restoring moved everyone else's dice");
    }
}

// ------------------------------------------------------------------ an ordinary day

/// Two ordinary days through every stage: nobody gossips of refuges, joins, follows, raids or
/// calls for help, because there is nothing to know.
#[test]
fn nothing_happens_on_an_ordinary_day() {
    let (snap, native) = start_with(&["run.start_day_of_week=1"]);
    let mut r = attached(snap, &native);
    let mut kinds = std::collections::BTreeMap::new();
    for _ in 0..576 {
        for rep in r.run_ticks(1, "social").unwrap() {
            if rep.stage == "social" {
                for e in &rep.events {
                    let v: serde_json::Value = serde_json::from_str(e).unwrap();
                    *kinds.entry(v["k"].as_str().unwrap().to_string()).or_insert(0) += 1;
                }
            }
        }
    }
    consistent(&r);
    assert!(kinds.is_empty(), "{kinds:?}");
    assert!(r.sim().social.groups.0.is_empty());
}
