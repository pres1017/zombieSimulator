//! C5.1: deaths and turning, on the native small-county start. Most tests run the turning stage
//! alone on a prepared state ([`Run::turning_alone`]) or call [`Run::kill`] and [`Run::hurt`]
//! directly, so one outcome is pinned without decisions changing it; [`bites_run_their_course`]
//! runs whole ticks through every stage with the invariants checked after each, and resumes
//! exactly.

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
const M_VEHICLE: i8 = 2;
const M_DEAD: i8 = 4;
const V_MOVING: i8 = 1;
const V_ABANDONED: i8 = 4;
const Z_IDLE: i8 = 0;
const Z_INSIDE: i8 = 5;
const Z_CONTAINED: i8 = 6;
const D_TURNED: i8 = 1;
const D_KILLED: i8 = 2;
const D_STARVED: i8 = 3;
const B_HOUSE: i8 = 0;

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

fn deferred(reps: &[StageReport], kind: &str) -> u64 {
    reps.iter()
        .flat_map(|r| r.changes.iter())
        .filter_map(|c| c.strip_prefix(&format!("deferred {kind}: ")))
        .map(|n| n.split_whitespace().next().unwrap().parse::<u64>().unwrap())
        .sum()
}

/// Households at home in one-floor houses, with every member inside and on the ground floor:
/// (the house, its members), the first `take` by id.
fn homes(s: &Snapshot, take: usize, min_size: usize) -> Vec<(usize, Vec<usize>)> {
    let h = &s.sim.H;
    let wb = &s.sim.world.b;
    let mut out = vec![];
    for (hh, mem) in h.hh_members.iter().enumerate() {
        let mem: Vec<usize> = mem.iter().map(|&m| m as usize).collect();
        if mem.len() < min_size {
            continue;
        }
        let b = h.b.data[mem[0]];
        let ok = b >= 0
            && wb.r#type.data[b as usize] == B_HOUSE
            && wb.floors.data[b as usize] == 1
            && mem.iter().all(|&m| {
                h.alive.data[m] && h.mode.data[m] == M_INSIDE && h.b.data[m] == b && h.hh.data[m] == hh as i32
            })
            && mem.iter().filter(|&&m| h.age.data[m] >= 18).count() >= 2;
        if ok {
            out.push((b as usize, mem));
            if out.len() == take {
                break;
            }
        }
    }
    out
}

/// `p` was bitten at tick 0 and turns at `t`; awake, everyone in the house awake and aware.
fn bitten(s: &mut Snapshot, p: usize, t: i32) {
    let h = &mut s.sim.H;
    h.infected.data[p] = true;
    h.bitten_tick.data[p] = 0;
    h.turn_tick.data[p] = t;
}

fn wake(s: &mut Snapshot, ppl: &[usize]) {
    for &q in ppl {
        let h = &mut s.sim.H;
        h.asleep.data[q] = false;
        h.aware.data[q] = true;
        h.aware_tick.data[q] = 0;
        h.floor.data[q] = 0;
    }
}

/// The world as it should be after any stage: the dead are dead everywhere (no car, no group,
/// no tow, not counted inside); the counts are a recount; every one of the dead who turned is
/// one of the undead, made from them.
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
    let mut members = vec![false; n];
    for (_, g) in &s.social.groups.0 {
        for &m in &g.members {
            members[m as usize] = true;
        }
    }
    let zn = s.Z.n as usize;
    let mut risen = vec![0u32; n];
    for z in 0..zn {
        if s.Z.person.data[z] >= 0 {
            risen[s.Z.person.data[z] as usize] += 1;
        }
    }
    for p in 0..n {
        if h.alive.data[p] {
            assert_ne!(h.mode.data[p], M_DEAD, "{p} is alive in dead mode");
            continue;
        }
        if h.mode.data[p] == 3 {
            continue; // out of the county
        }
        assert_eq!(h.mode.data[p], M_DEAD, "{p} is dead in mode {}", h.mode.data[p]);
        assert!(h.veh.data[p] < 0 && !h.moving.data[p], "{p} is dead and still moving or in a car");
        assert!(s.actions.tow.data[p] < 0, "{p} is dead and still towed");
        assert!(h.group.data[p] < 0 && !members[p], "{p} is dead and still in a group");
        assert!(s.V.occ.0.iter().all(|x| !x.1.contains(&(p as i64))), "{p} is dead and still rides");
        assert!(h.death_tick.data[p] >= 0 && i64::from(h.death_tick.data[p]) <= s.tick, "{p} died when?");
        let due = s.reanimate.iter().filter(|x| x.1 == p as i64).count() as u32;
        assert!(risen[p] + due <= 1, "{p} rose {} times, {due} more to come", risen[p]);
        if h.death.data[p] == D_TURNED {
            assert_eq!(risen[p], 1, "{p} turned and is not one of the undead");
        }
    }
    for (_, riders) in &s.V.occ.0 {
        assert!(!riders.is_empty(), "a car with an empty rider list");
    }
    for &v in &s.traffic.active.0 {
        let st = s.V.state.data[v as usize];
        assert!(st != V_ABANDONED, "abandoned car {v} still active");
    }
    let partner = &s.mood.partner.data;
    for p in 0..n {
        let q = partner[p];
        if q >= 0 {
            assert!(h.alive.data[p] && h.alive.data[q as usize], "{p}'s partner {q}: a partner is a partner no more");
            assert_eq!(partner[q as usize], p as i32, "partners {p} and {q} disagree");
        }
    }
}

/// One of a household turns at home with the others awake around them: they die (turned),
/// get up in the house as one of the undead made from them, everyone there sees it (aware,
/// saw a turn) and grieves now (news: those there know at once), and the count of the living
/// inside drops. No body is queued to rise again.
#[test]
fn a_bite_runs_its_course() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=19"]);
    let (b, mem) = homes(&snap, 1, 3).remove(0);
    let p = mem[0];
    let mut s = snap.clone();
    wake(&mut s, &mem);
    bitten(&mut s, p, 0);
    let mut r = attached(s.clone(), &native);
    let occ0 = r.sim().b_occ.data[b];
    let z0 = r.sim().Z.n as usize;
    let rep = r.turning_alone().unwrap();
    consistent(&r);
    let st = r.sim();
    assert!(!st.H.alive.data[p] && st.H.death.data[p] == D_TURNED && st.H.mode.data[p] == M_DEAD);
    assert_eq!(st.Z.n as usize, z0 + 1, "nobody got up");
    let z = z0;
    assert!(st.Z.alive.data[z] && st.Z.person.data[z] == p as i32);
    assert_eq!((st.Z.b.data[z], st.Z.state.data[z], st.Z.floor.data[z]), (b as i32, Z_INSIDE, 0));
    assert_eq!((st.Z.x.data[z], st.Z.y.data[z]), (st.H.x.data[p], st.H.y.data[p]), "it rose somewhere else");
    assert_eq!(st.b_occ.data[b], occ0 - 1);
    assert_eq!(counter(&r, "turned"), 1);
    let turned = parse(&rep.events, "turned");
    assert_eq!(turned.len(), 1);
    assert_eq!((turned[0]["a"].as_u64(), turned[0]["z"].as_u64()), (Some(p as u64), Some(z as u64)));
    assert_eq!(turned[0]["bld"].as_u64(), Some(b as u64));
    let death = parse(&rep.events, "death");
    assert_eq!(death.len(), 1);
    assert_eq!(death[0]["cause"], "turned");
    assert!(st.reanimate.is_empty(), "a turned body queued to rise again");
    for &q in &mem[1..] {
        assert!(st.saw_turn.data[q] && st.H.aware.data[q], "{q} was there and did not see it");
    }
    // they were there: they know (news), and family take the shock now
    let knows = st.news.knows.0.iter().find(|x| x.0 == p as i64).map(|x| x.1 .0.clone()).unwrap();
    let others: Vec<i64> = mem[1..].iter().map(|&q| q as i64).collect();
    assert!(others.iter().all(|q| knows.contains(q)), "the household does not know: {knows:?}");
    for &q in &mem[1..] {
        assert!(st.mood.shock.data[q] > snap.sim.mood.shock.data[q], "{q} took no shock");
    }
    assert!(st.news.pending.0.iter().all(|x| x.1 .0.iter().all(|y| y.0 != p as i64)), "word pending for those there");
}

/// A housemate who knows what a bite does, awake beside them and ready: it goes down as it gets
/// up (`put_down_turning`), counted as theirs. Without the bite seen nobody is ready.
#[test]
fn ready_to_put_it_down() {
    let (snap, native) =
        start_with(&["run.start_day_of_week=2", "run.start_hour=19", "watch_turn.p_rules=1", "watch_turn.kin_mult=1"]);
    let (_, mem) = homes(&snap, 1, 3).remove(0);
    let p = mem[0];
    let ready = |s: &mut Snapshot, seen: bool| {
        wake(s, &mem);
        bitten(s, p, 0);
        s.sim.bite_seen.data[p] = seen;
        for &q in &mem[1..] {
            s.sim.know.level.data[q] = 3;
        }
    };
    let mut s = snap.clone();
    ready(&mut s, true);
    let mut r = attached(s, &native);
    let z0 = r.sim().Z.n as usize;
    let rep = r.turning_alone().unwrap();
    consistent(&r);
    let pd = parse(&rep.events, "put_down_turning");
    assert_eq!(pd.len(), 1, "nobody was ready");
    let w = pd[0]["a"].as_u64().unwrap() as usize;
    assert!(mem[1..].contains(&w), "{w} was not there");
    let st = r.sim();
    assert!(!st.Z.alive.data[z0], "it is still up");
    assert_eq!(st.H.kills.data[w], snap.sim.H.kills.data[w] + 1);
    assert_eq!(parse(&rep.events, "turned")[0]["put_down_by"].as_u64(), Some(w as u64));
    assert_eq!(counter(&r, "put_down_turning"), 1);
    assert_eq!(counter(&r, "zombies_destroyed"), 1);
    // nobody saw the bite, nobody told: nobody is waiting for it
    let mut s = snap.clone();
    ready(&mut s, false);
    let mut r = attached(s, &native);
    let rep = r.turning_alone().unwrap();
    assert!(parse(&rep.events, "put_down_turning").is_empty());
    assert!(r.sim().Z.alive.data[z0]);
    // in the street by their door: those still inside (within reach, ready) cannot get at it,
    // and do not see it happen; one of them out on the step with them does both
    let street = |s: &mut Snapshot, who: &[usize]| {
        let b = s.sim.H.b.data[p] as usize;
        for &q in who {
            s.sim.b_occ.data[b] -= 1;
            s.sim.H.mode.data[q] = M_WALK;
            s.sim.H.b.data[q] = -1;
            s.sim.H.x.data[q] += 3.0;
        }
        s.sim._pidx = None;
    };
    for out in [vec![p], vec![p, mem[1]]] {
        let mut s = snap.clone();
        ready(&mut s, true);
        street(&mut s, &out);
        let inside: Vec<usize> = mem.iter().copied().filter(|q| !out.contains(q)).collect();
        for &q in &inside {
            let d = (s.sim.H.x.data[q] - s.sim.H.x.data[p]).hypot(s.sim.H.y.data[q] - s.sim.H.y.data[p]);
            assert!(d < 20.0, "{q} is {d} m away: not within reach");
        }
        let mut r = attached(s, &native);
        let z0 = r.sim().Z.n as usize;
        let rep = r.turning_alone().unwrap();
        consistent(&r);
        let pd = parse(&rep.events, "put_down_turning");
        let st = r.sim();
        for &q in &inside {
            assert!(!st.saw_turn.data[q], "{q} saw it through the wall");
        }
        if out.len() == 1 {
            assert!(pd.is_empty(), "put down from indoors: {pd:?}");
            assert!(st.Z.alive.data[z0] && st.Z.b.data[z0] == -1);
        } else {
            assert_eq!(pd.len(), 1, "the one on the step did nothing");
            assert_eq!(pd[0]["a"].as_u64(), Some(mem[1] as u64));
            assert!(!st.Z.alive.data[z0] && st.saw_turn.data[mem[1]]);
        }
    }
}

/// Locked away when the time comes: it rises contained, where it was.
#[test]
fn locked_away_it_rises_contained() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=19"]);
    let (b, mem) = homes(&snap, 1, 2).remove(0);
    let p = mem[0];
    let mut s = snap.clone();
    bitten(&mut s, p, 0);
    s.sim.actions.isolated.data[p] = true;
    let mut r = attached(s, &native);
    let z0 = r.sim().Z.n as usize;
    let rep = r.turning_alone().unwrap();
    consistent(&r);
    let st = r.sim();
    assert_eq!((st.Z.state.data[z0], st.Z.b.data[z0]), (Z_CONTAINED, b as i32));
    assert_eq!(parse(&rep.events, "turned")[0]["contained"], true);
}

/// Killed by the dead (with reanimate_prob 1): queued to rise 10 to 60 minutes later where the
/// body lies, and it does, logged `rose`; a starved body of someone infected rises too, an
/// uninfected one stays down.
#[test]
fn the_killed_get_up() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=19", "infection.reanimate_prob=1"]);
    let picks = homes(&snap, 3, 2);
    let (b, mem) = &picks[0];
    let (p, q, u) = (mem[0], picks[1].1[0], picks[2].1[0]);
    let mut s = snap.clone();
    s.sim.H.infected.data[q] = true;
    s.sim.H.turn_tick.data[q] = 1_000_000;
    let mut r = attached(s, &native);
    let evs = r.kill(p, D_KILLED).unwrap();
    assert_eq!(parse(&evs, "death")[0]["cause"], "killed by the undead");
    r.kill(q, D_STARVED).unwrap();
    r.kill(u, D_STARVED).unwrap();
    consistent(&r);
    let q_ = r.sim().reanimate.clone();
    assert_eq!(q_.len(), 2, "queued: {q_:?}");
    let (t, who, x, y, qb, _) = q_[0];
    assert_eq!((who, qb), (p as i64, *b as i64));
    assert_eq!((x, y), (f64::from(r.sim().H.x.data[p]), f64::from(r.sim().H.y.data[p])));
    assert!((2..=12).contains(&t), "due at {t}");
    assert_eq!(q_[1].1, q as i64);
    let tmax = q_.iter().map(|x| x.0).max().unwrap();
    let mut rose = vec![];
    while r.sim().tick <= tmax {
        let rep = r.turning_alone().unwrap();
        for e in parse(&rep.events, "rose") {
            assert_eq!(rep.tick, if e["a"] == p as u64 { t } else { q_[1].0 }, "rose at the wrong time");
            rose.push(e["a"].as_u64().unwrap() as usize);
        }
        r.close_partial_tick();
        consistent(&r);
    }
    rose.sort();
    let mut want = vec![p, q];
    want.sort();
    assert_eq!(rose, want);
    assert!(r.sim().reanimate.is_empty());
    let st = r.sim();
    let z = (0..st.Z.n as usize).find(|&z| st.Z.person.data[z] == p as i32).unwrap();
    assert_eq!((st.Z.b.data[z], st.Z.state.data[z]), (*b as i32, Z_INSIDE));
}

/// Death lets go: the last one in a moving car leaves it abandoned on the road (out of the
/// traffic); a partner is a partner no more; a group leader dies and the group picks another or
/// ends.
#[test]
fn death_lets_go() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=19"]);
    let mut s = snap.clone();
    // a driver alone in a moving car
    let p = homes(&s, 1, 2)[0].1[0];
    let v = 0usize;
    {
        let sim = &mut s.sim;
        let b = sim.H.b.data[p] as usize;
        sim.b_occ.data[b] -= 1;
        sim.H.mode.data[p] = M_VEHICLE;
        sim.H.b.data[p] = -1;
        sim.H.veh.data[p] = v as i32;
        sim.H.x.data[p] = sim.V.x.data[v];
        sim.H.y.data[p] = sim.V.y.data[v];
        sim.V.state.data[v] = V_MOVING;
        sim.V.occ.0.retain(|x| x.0 != v as i64);
        sim.V.occ.0.push((v as i64, vec![p as i64]));
        if let Err(k) = sim.traffic.active.0.binary_search(&(v as i64)) {
            sim.traffic.active.0.insert(k, v as i64);
        }
        sim._pidx = None;
    }
    // a couple, apart (one at home, the other elsewhere): word of the death waits for them
    let picks = homes(&s, 3, 2);
    let (a, b) = (picks[1].1[0], picks[2].1[0]);
    s.sim.mood.partner.data[a] = b as i32;
    s.sim.mood.partner.data[b] = a as i32;
    let mut r = attached(s, &native);
    r.kill(p, D_KILLED).unwrap();
    consistent(&r);
    let st = r.sim();
    assert_eq!(st.V.state.data[v], V_ABANDONED);
    assert_eq!(st.V.speed.data[v], 0.0);
    assert!(!st.traffic.active.0.contains(&(v as i64)));
    assert!(st.V.occ.0.iter().all(|x| x.0 != v as i64));
    r.kill(a, D_STARVED).unwrap();
    consistent(&r);
    assert_eq!((r.sim().mood.partner.data[a], r.sim().mood.partner.data[b]), (-1, -1));
    let pending = r.sim().news.pending.0.iter().find(|x| x.0 == b as i64).map(|x| x.1 .0.clone()).unwrap_or_default();
    let kinds = pending.iter().find(|x| x.0 == a as i64).map(|x| x.1 .0.clone()).unwrap_or_default();
    assert!(kinds.contains(&"partner".to_string()), "no word waits for the partner: {kinds:?}");
    // a leader: a household learns something is wrong and gathers as a family group
    let (_, mem) = homes(&snap, 1, 3).remove(0);
    let mut r = attached(snap.clone(), &native);
    r.make_aware(mem[0], "saw").unwrap();
    let gid = i64::from(r.sim().H.group.data[mem[0]]);
    assert!(gid >= 0, "no family group formed");
    let leader = r.sim().social.groups.0.iter().find(|x| x.0 == gid).unwrap().1.leader as usize;
    let evs = r.kill(leader, D_KILLED).unwrap();
    consistent(&r);
    let g = r.sim().social.groups.0.iter().find(|x| x.0 == gid).map(|x| x.1.clone());
    match g {
        Some(g) => {
            assert_ne!(g.leader, leader as i64);
            assert!(!g.members.contains(&(leader as i64)));
            assert!(!parse(&evs, "new_leader").is_empty());
        }
        None => assert!(!parse(&evs, "group_end").is_empty()),
    }
}

/// `Wounds.hurt`: on the part named (or a likely one), up to the whole of it, opened; a dirty
/// wound may go bad; the injury is what the body's parts add up to. Nothing happens to the dead.
#[test]
fn a_wound_on_one_part() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=19"]);
    let p = homes(&snap, 1, 2)[0].1[0];
    let mut r = attached(snap, &native);
    assert_eq!(r.hurt(p, 4.5, Some(0), 0.0).unwrap(), 0);
    let h = &r.sim().H;
    assert_eq!((h.part.data[p * 6], h.pstage.data[p * 6]), (0.5, 1));
    assert!((h.injury.data[p] - 4.5).abs() < 1e-5, "injury {}", h.injury.data[p]);
    assert!(!h.wound_inf.data[p]);
    assert_eq!(r.hurt(p, 1.1, Some(4), 1.0).unwrap(), 4);
    let h = &r.sim().H;
    assert_eq!(h.pstage.data[p * 6 + 4], 2);
    assert!((h.part.data[p * 6 + 4] - 0.5).abs() < 1e-6, "a leg's share {}", h.part.data[p * 6 + 4]);
    assert!(h.wound_inf.data[p]);
    let want = 10.0f32 * (0.9 * 0.5 + 0.22 * 0.5) + 1.2;
    assert!((h.injury.data[p] - want).abs() < 1e-5, "injury {} want {want}", h.injury.data[p]);
    // a whole limb, and no more
    r.hurt(p, 100.0, Some(5), 0.0).unwrap();
    assert_eq!(r.sim().H.part.data[p * 6 + 5], 1.0);
    let k = r.hurt(p, 1.0, None, 0.0).unwrap();
    assert!((0..6).contains(&k));
    r.kill(p, D_STARVED).unwrap();
    assert_eq!(r.hurt(p, 1.0, None, 0.0).unwrap(), -1);
}

/// Turning in a car: it rises in the street where the car is; the others get out on foot and
/// think again (the fight in the car comes with encounters: counted as deferred).
#[test]
fn turning_in_a_car() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=19"]);
    let (b, mem) = homes(&snap, 1, 3).remove(0);
    let (p, q) = (mem[0], mem[1]);
    let v = 0usize;
    let mut s = snap.clone();
    {
        let sim = &mut s.sim;
        sim.b_occ.data[b] -= 2;
        for &x in &[p, q] {
            sim.H.mode.data[x] = M_VEHICLE;
            sim.H.b.data[x] = -1;
            sim.H.veh.data[x] = v as i32;
            sim.H.x.data[x] = sim.V.x.data[v];
            sim.H.y.data[x] = sim.V.y.data[v];
        }
        sim.V.state.data[v] = V_MOVING;
        sim.V.occ.0.retain(|x| x.0 != v as i64);
        sim.V.occ.0.push((v as i64, vec![p as i64, q as i64]));
        if let Err(k) = sim.traffic.active.0.binary_search(&(v as i64)) {
            sim.traffic.active.0.insert(k, v as i64);
        }
        sim._pidx = None;
    }
    bitten(&mut s, p, 0);
    let mut r = attached(s, &native);
    let z0 = r.sim().Z.n as usize;
    let rep = r.turning_alone().unwrap();
    consistent(&r);
    let st = r.sim();
    assert_eq!((st.Z.b.data[z0], st.Z.state.data[z0]), (-1, Z_IDLE));
    assert_eq!((st.Z.x.data[z0], st.Z.y.data[z0]), (st.V.x.data[v], st.V.y.data[v]));
    // the one beside it fights it in there, then gets out (if they still can)
    let reps = [rep];
    let combat = events(&reps, "combat");
    assert_eq!(combat.len(), 1, "{combat:?}");
    assert_eq!(combat[0]["p"][0][0].as_u64(), Some(q as u64));
    assert_eq!(combat[0]["z"][0][0].as_u64(), Some(z0 as u64));
    assert!(st.saw_turn.data[q]);
    if st.H.alive.data[q] {
        assert_eq!((st.H.mode.data[q], st.H.veh.data[q]), (M_WALK, -1));
        assert!(st.H.decide_now.data[q]);
    }
    assert_eq!(st.V.state.data[v], V_ABANDONED);
    assert!(reps[0].changes.iter().any(|c| c == "turning.car_fights: 1"));
    assert_eq!(deferred(&reps, "turning.car_fight"), 0);
}

/// Bites run their course through whole ticks: twenty of the bitten across the county turn
/// over the evening, with every stage running and the invariants checked after each tick; the
/// counts agree with the log; resumed from a save midway, the run is the same.
#[test]
fn bites_run_their_course() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=18"]);
    let mut s = snap.clone();
    let h = &s.sim.H;
    let picks: Vec<usize> =
        (0..h.n as usize).filter(|&p| h.alive.data[p] && h.age.data[p] >= 16).step_by(37).take(20).collect();
    for (k, &p) in picks.iter().enumerate() {
        bitten(&mut s, p, 1 + (k % 12) as i32);
    }
    let mut r = attached(s.clone(), &native);
    let mut reps = vec![];
    for _ in 0..16 {
        reps.extend(r.run_ticks(1, "turning").unwrap());
        consistent(&r);
    }
    let turned = events(&reps, "turned");
    eprintln!(
        "turned {} rose {} deaths {} put down {} witnesses' turns {}",
        turned.len(),
        events(&reps, "rose").len(),
        events(&reps, "death").len(),
        events(&reps, "put_down_turning").len(),
        r.sim().saw_turn.data.iter().filter(|&&x| x).count()
    );
    // (and whoever they bit in turn, if their time came)
    let bites = events(&reps, "bitten");
    let late = turned.iter().filter(|e| !picks.contains(&(e["a"].as_u64().unwrap() as usize)));
    assert!(late.clone().all(|e| bites.iter().any(|b| b["a"] == e["a"])), "someone turned without a bite");
    assert_eq!(turned.len() - late.count(), picks.len(), "not all the bitten turned");
    assert_eq!(counter(&r, "turned"), turned.len() as i64);
    let st = r.sim();
    for &p in &picks {
        assert!(!st.H.alive.data[p] && st.H.death.data[p] == D_TURNED, "{p} never turned");
        assert!(i64::from(st.H.death_tick.data[p]) >= i64::from(st.H.turn_tick.data[p]), "{p} turned early");
    }
    // resume
    let mut a = attached(s.clone(), &native);
    a.run_ticks(5, "turning").unwrap();
    let fx = sim_core::fixture::Fixture::parse(a.snapshot().encode("t").unwrap()).unwrap();
    let mut b = attached(Snapshot::from_fixture(&fx).unwrap(), &native);
    let ra = a.run_ticks(6, "turning").unwrap();
    let rb = b.run_ticks(6, "turning").unwrap();
    assert_eq!(ra, rb, "reports differ after resume");
    assert!(a.snapshot().encode("t").unwrap() == b.snapshot().encode("t").unwrap(), "state differs after resume");
}
