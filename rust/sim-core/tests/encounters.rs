//! C5.2: encounters and the watch, on the native small-county start. Most tests run the
//! encounters stage alone on a prepared state ([`Run::encounters_alone`]: stage 5's recount, the
//! watch, then the fights), so one encounter is pinned without decisions changing it;
//! [`an_outbreak_through_whole_ticks`] runs every stage with the invariants checked after each
//! tick, and resumes exactly.

use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::cast::{self, CastProfile, Scenario};
use sim_core::pop::sched::{self, SchedProfile};
use sim_core::pop::{self, NameTables, Profile};
use sim_core::start;
use sim_core::state::Snapshot;
use sim_core::tick::blows::{Came, Deed};
use sim_core::tick::routine::Plans;
use sim_core::tick::{Run, StageReport};

const M_INSIDE: i8 = 0;
const M_WALK: i8 = 1;
const M_DEAD: i8 = 4;
const A_STAY: i8 = 1;
const Z_PURSUE: i8 = 2;
const Z_INSIDE: i8 = 5;
const D_TURNED: i8 = 1;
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

fn ids(v: &serde_json::Value) -> Vec<usize> {
    v.as_array().map_or(vec![], |a| a.iter().map(|x| x.as_u64().unwrap() as usize).collect())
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

/// Adults at home in one-floor houses, one per house, the first `take` in id order.
fn adults_at_home(s: &Snapshot, take: usize) -> Vec<usize> {
    let h = &s.sim.H;
    let wb = &s.sim.world.b;
    let mut seen = std::collections::HashSet::new();
    (0..h.n as usize)
        .filter(|&p| {
            let b = h.b.data[p];
            h.alive.data[p]
                && h.age.data[p] >= 25
                && h.age.data[p] <= 55
                && h.mobile.data[p]
                && !h.dependent.data[p]
                && h.mode.data[p] == M_INSIDE
                && b >= 0
                && wb.r#type.data[b as usize] == B_HOUSE
                && wb.floors.data[b as usize] == 1
                && h.group.data[p] < 0
                && seen.insert(b)
        })
        .take(take)
        .collect()
}

/// Person `p` aware, awake, steady, and out on foot `dx` m east of home.
fn out_on_foot(s: &mut Snapshot, p: usize, dx: f32) -> (f32, f32) {
    let sim = &mut s.sim;
    let b = sim.H.b.data[p] as usize;
    sim.b_occ.data[b] -= 1;
    let (x, y) = (sim.world.b.x.data[b] + dx, sim.world.b.y.data[b]);
    let h = &mut sim.H;
    h.mode.data[p] = M_WALK;
    h.b.data[p] = -1;
    h.floor.data[p] = 0;
    h.x.data[p] = x;
    h.y.data[p] = y;
    h.asleep.data[p] = false;
    h.aware.data[p] = true;
    h.aware_tick.data[p] = 0;
    sim._pidx = None;
    (x, y)
}

fn steady(s: &mut Snapshot, p: usize) {
    let h = &mut s.sim.H;
    h.asleep.data[p] = false;
    h.aware.data[p] = true;
    h.aware_tick.data[p] = 0;
    h.nerve.data[p] = 9.0;
    h.fear.data[p] = 0.0;
    h.fitness.data[p] = 7.0;
    h.injury.data[p] = 0.0;
}

fn rifle(s: &mut Snapshot, p: usize, ammo: i32) {
    let h = &mut s.sim.H;
    h.gun.data[p] = 2;
    h.ammo.data[p] = ammo;
    h.firearm.data[p] = 8.0;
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

/// Someone on foot with two of the dead on them in the street: one fight, everyone in it in the
/// combat line, the undead free again afterward; whoever comes out of it on their feet has
/// lived through one (and knows what they are now), and the dead left standing keep after them.
#[test]
fn a_street_fight() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=14"]);
    let p = adults_at_home(&snap, 1)[0];
    let mut s = snap.clone();
    let (x, y) = out_on_foot(&mut s, p, 60.0);
    steady(&mut s, p);
    let zs = [spawn(&mut s, x + 5.0, y), spawn(&mut s, x - 4.0, y + 3.0)];
    let mut r = attached(s, &native);
    let rep = r.encounters_alone().unwrap();
    consistent(&r);
    let reps = [rep];
    let combat = events(&reps, "combat");
    assert_eq!(combat.len(), 1, "{combat:?}");
    assert_eq!(combat[0]["ph"], "close");
    assert_eq!(ids(&combat[0]["people"]), vec![p]);
    let zl: Vec<usize> = combat[0]["z"].as_array().unwrap().iter().map(|e| e[0].as_u64().unwrap() as usize).collect();
    assert_eq!(zl, zs.to_vec());
    let how = combat[0]["p"][0][5].as_str().unwrap_or("").to_string();
    let st = r.sim();
    match how.as_str() {
        "killed" => assert!(!st.H.alive.data[p]),
        "bitten" | "scratched" => {
            assert!(st.H.alive.data[p] && (st.H.scratched_tick.data[p] == 0 || st.H.infected.data[p]));
            assert_eq!(events(&reps, if how == "bitten" { "bitten" } else { "scratched" }).len(), 1);
        }
        _ => {
            assert!(st.H.alive.data[p]);
            assert_eq!(st.H.threats_survived.data[p], 1.0, "came through it, and it counts");
            assert!(st.know.level.data[p] >= 2, "living through one teaches them");
            for &z in &zs {
                if st.Z.alive.data[z] {
                    assert_eq!((st.Z.state.data[z], st.Z.th.data[z]), (Z_PURSUE, p as i32), "{z} lets them go");
                }
            }
        }
    }
    let down = zs.iter().filter(|&&z| !st.Z.alive.data[z]).count() as i64;
    assert_eq!(counter(&r, "zombies_destroyed"), down);
}

/// A steady hand with a rifle and three of the dead coming for them across open ground: they
/// shoot as the dead close (a round of fire for every ~40 m), the rounds come out of their
/// ammunition, the shots are heard and remembered as theirs; with nothing in reach, no close
/// fight this tick.
#[test]
fn shots_on_the_approach() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=14"]);
    let p = adults_at_home(&snap, 1)[0];
    let mut s = snap.clone();
    let (x, y) = out_on_foot(&mut s, p, 60.0);
    steady(&mut s, p);
    rifle(&mut s, p, 30);
    let zs: Vec<usize> = [70.0f32, 80.0, 90.0]
        .iter()
        .map(|&d| {
            let z = spawn(&mut s, x + d, y);
            s.sim.Z.state.data[z] = Z_PURSUE;
            s.sim.Z.th.data[z] = p as i32;
            z
        })
        .collect();
    let mut r = attached(s, &native);
    let rep = r.encounters_alone().unwrap();
    consistent(&r);
    let reps = [rep];
    let fired = counter(&r, "rounds_approach");
    assert!(fired > 0, "no shots at the dead coming");
    assert_eq!(i64::from(r.sim().H.ammo.data[p]), 30 - fired);
    let shoot = events(&reps, "combat");
    assert_eq!(shoot.len(), 1, "{shoot:?}");
    assert_eq!(shoot[0]["ph"], "shoot");
    assert_eq!(shoot[0]["p"][0][2].as_i64().unwrap(), fired);
    assert!(r.sim().noises.iter().any(|n| n.4 == p as i64), "the shots are not theirs");
    let down = zs.iter().filter(|&&z| !r.sim().Z.alive.data[z]).count();
    assert_eq!(shoot[0]["p"][0][4].as_u64().unwrap() as usize, down);
    assert_eq!(r.sim().H.kills.data[p] as usize, down);
}

/// One of the dead inside a house: the people on its floor fight it; someone upstairs is not in
/// it. The fight is logged with the building and the floor.
#[test]
fn indoors_floor_by_floor() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=14"]);
    let h = &snap.sim.H;
    let (b, mem) = h
        .hh_members
        .iter()
        .map(|m| m.iter().map(|&q| q as usize).collect::<Vec<_>>())
        .find_map(|m| {
            let b = h.b.data[m[0]];
            (m.len() >= 3
                && b >= 0
                && m.iter().all(|&q| h.alive.data[q] && h.mode.data[q] == M_INSIDE && h.b.data[q] == b))
            .then_some((b as usize, m))
        })
        .unwrap();
    let mut s = snap.clone();
    for &q in &mem {
        steady(&mut s, q);
        s.sim.H.floor.data[q] = 0;
    }
    let up = mem[mem.len() - 1];
    s.sim.H.floor.data[up] = 1;
    let (bx, by) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
    let z = spawn(&mut s, bx, by);
    s.sim.Z.b.data[z] = b as i32;
    s.sim.Z.state.data[z] = Z_INSIDE;
    s.sim.z_in_b.data[b] += 1;
    let mut r = attached(s, &native);
    let rep = r.encounters_alone().unwrap();
    consistent(&r);
    let combat = events(&[rep], "combat");
    assert_eq!(combat.len(), 1, "{combat:?}");
    assert_eq!((combat[0]["bld"].as_u64(), combat[0]["fl"].as_u64()), (Some(b as u64), Some(0)));
    let mut got = ids(&combat[0]["people"]);
    got.sort_unstable();
    let mut want: Vec<usize> = mem.iter().copied().filter(|&q| q != up).collect();
    want.sort_unstable();
    assert_eq!(got, want, "the one upstairs was in it, or someone downstairs was not");
}

/// Caught unaware in the street, one after another: every bite and scratch is on the person
/// who was in the fight; a bite starts the clock (within the configured bounds) and they know
/// it, a scratch is marked as a scratch; the counters agree with the log.
#[test]
fn the_bite_starts_the_clock() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=14", "strain.fix.incubation=0"]);
    let ppl = adults_at_home(&snap, 30);
    let mut s = snap.clone();
    for &p in &ppl {
        let (x, y) = out_on_foot(&mut s, p, 60.0);
        s.sim.H.aware.data[p] = false;
        s.sim.H.aware_tick.data[p] = -1;
        for k in 0..3 {
            spawn(&mut s, x + 2.0 + k as f32, y);
        }
    }
    let mut r = attached(s, &native);
    let tick = r.sim().tick;
    let rep = r.encounters_alone().unwrap();
    consistent(&r);
    let reps = [rep];
    let bitten = events(&reps, "bitten");
    let scratched = events(&reps, "scratched");
    let deaths = events(&reps, "death");
    eprintln!("bitten {} scratched {} killed {}", bitten.len(), scratched.len(), deaths.len());
    assert!(!bitten.is_empty(), "thirty people caught unaware and nobody bitten");
    let dt = r.sim().dt_min;
    let lo = (15.0 / dt).round() as i64;
    let hi = (1080.0 / dt).round() as i64;
    let st = r.sim();
    for e in &bitten {
        let p = e["a"].as_u64().unwrap() as usize;
        assert!(ppl.contains(&p));
        assert!(st.H.infected.data[p] && st.H.knows_bitten.data[p] && st.H.aware.data[p]);
        assert_eq!(i64::from(st.H.bitten_tick.data[p]), tick);
        let t = i64::from(st.H.turn_tick.data[p]) - tick;
        assert!(t >= lo.max(1) && t <= hi, "{p} turns in {t} ticks");
    }
    for e in &scratched {
        let p = e["a"].as_u64().unwrap() as usize;
        assert_eq!(i64::from(st.H.scratched_tick.data[p]), tick);
    }
    assert_eq!(counter(&r, "bites"), bitten.len() as i64);
    assert_eq!(counter(&r, "scratches"), scratched.len() as i64);
    for e in &deaths {
        assert_eq!(e["cause"], "killed by the undead");
    }
}

/// Six hundred people caught unaware out in the open, each with `n` of the dead on them (of this
/// kind), under these settings: what the encounters stage did to them.
fn caught(sets: &[&str], n: usize, kind: i8) -> (Run, StageReport) {
    let mut all = vec!["run.start_day_of_week=2", "run.start_hour=14"];
    all.extend(sets);
    let (mut s, native) = start_with(&all);
    let ppl = adults_at_home(&s, 600);
    assert_eq!(ppl.len(), 600);
    for (k, &p) in ppl.iter().enumerate() {
        out_on_foot(&mut s, p, 0.0);
        // (far enough apart that nobody is in anybody else's fight)
        let (x, y) = ((k % 25) as f32 * 300.0, (k / 25) as f32 * 300.0);
        let h = &mut s.sim.H;
        (h.x.data[p], h.y.data[p]) = (x, y);
        h.aware.data[p] = false;
        h.aware_tick.data[p] = -1;
        for j in 0..n {
            let z = spawn(&mut s, x + 2.0 + j as f32, y);
            s.sim.Z.kind.data[z] = kind;
        }
    }
    let mut r = attached(s, &native);
    let rep = r.encounters_alone().unwrap();
    consistent(&r);
    (r, rep)
}

/// Whatever the strain, teeth always carry it, and a scratch never does.
#[test]
fn a_bite_always_takes_and_a_scratch_never() {
    for v in ["strain.virulence=-3", "strain.virulence=3"] {
        let (r, rep) = caught(&[v, "encounter.bite_share=0.5"], 2, 0);
        let bitten = parse(&rep.events, "bitten");
        assert!(bitten.len() > 50, "{v}: {} bitten", bitten.len());
        assert!(parse(&rep.events, "bite_clean").is_empty(), "{v}: a bite that carries nothing");
        let h = &r.sim().H;
        assert!(bitten.iter().all(|e| h.infected.data[e["a"].as_u64().unwrap() as usize]));
        let scratched: Vec<bool> =
            wounds(&r, &rep).into_iter().filter(|w| !w.teeth && w.lives).map(|w| w.took).collect();
        assert!(scratched.len() > 40, "{v}: {} scratched", scratched.len());
        assert!(!scratched.contains(&true), "{v}: a scratch that took");
    }
}

/// One wound of somebody's, and what it did.
struct Hurt {
    teeth: bool,
    lives: bool,
    /// it infected them (or, if it killed, they rise from it)
    took: bool,
}

/// The wounds of a fight that say something about what a wound carries. Somebody can get several, and
/// only those not infected yet are told of: so whoever is wounded again was not infected by the one
/// before. Whoever dies was felled by the last of their wounds, and that one counts as the one that killed. Left
/// out: a death after more than one, or after a scratch. (That scratch counts, as one they lived through: with no
/// wound told of since, as of somebody infected none is, it is the one that took.)
fn wounds(r: &Run, rep: &StageReport) -> Vec<Hurt> {
    let up: Vec<i64> = r.sim().reanimate.iter().map(|x| x.1).collect();
    let mut of = std::collections::BTreeMap::<i64, Vec<(String, String)>>::new();
    for e in &rep.events {
        let e: serde_json::Value = serde_json::from_str(e).unwrap();
        let kind = e["k"].as_str().unwrap().to_string();
        if ["bitten", "bite_clean", "scratched", "death"].contains(&kind.as_str()) {
            of.entry(e["a"].as_i64().unwrap()).or_default().push((kind, e["how"].as_str().unwrap_or("").into()));
        }
    }
    let mut out = vec![];
    for (p, had) in of {
        for (k, (kind, how)) in had.iter().enumerate() {
            let next = had.get(k + 1).map(|n| n.0.as_str());
            if kind == "death" {
                if (k == 0 || k == 1 && had[0].0 != "scratched") && how != "crushed" {
                    out.push(Hurt { teeth: how == "bitten", lives: false, took: up.contains(&p) });
                }
            } else if next != Some("death") || kind == "scratched" {
                let took = matches!(next, None | Some("death")) && r.sim().H.infected.data[p as usize];
                out.push(Hurt { teeth: kind != "scratched", lives: true, took });
            }
        }
    }
    out
}

/// Every wound the undead gave, by its kind (teeth or not) and whether they lived through it: how
/// many, and how many of them infected (or make them rise).
fn took(sets: &[&str], n: usize) -> std::collections::BTreeMap<(bool, bool), (usize, usize)> {
    let (r, rep) = caught(sets, n, 0);
    let mut by = std::collections::BTreeMap::<_, (usize, usize)>::new();
    for w in wounds(&r, &rep) {
        let c = by.entry((w.teeth, w.lives)).or_default();
        c.0 += 1;
        c.1 += usize::from(w.took);
    }
    by
}

/// The odds are settings, and mean what they say under a mild strain and a harsh one, whether the
/// wound is survived or kills: left alone, every bite and no scratch; at 0, none; at 1, all; and a quarter at a quarter.
#[test]
fn how_often_a_wound_takes_is_as_set() {
    // (enough of both wounds, survived and not: of those that four of a harsh strain go for hardly anybody lives)
    for (v, n) in [("strain.virulence=-3", 4), ("strain.virulence=3", 3)] {
        let base = [v, "encounter.bite_share=0.3", "encounter.kill_outright_per_extra=0.3"];
        for (bite, scratch) in [(None, None), (Some(0.0), Some(1.0)), (Some(1.0), Some(0.25)), (Some(0.0), Some(0.0))] {
            let set = |k: &str, x: Option<f64>| x.map(|x| format!("infection.{k}={x}"));
            let own = [set("bite_infect_prob", bite), set("scratch_carries", scratch)];
            let sets: Vec<&str> = base.into_iter().chain(own.iter().flatten().map(String::as_str)).collect();
            let by = took(&sets, n);
            // (nails kill nobody: whoever dies has been bitten)
            assert!(!by.contains_key(&(false, false)), "{sets:?}: {by:?}");
            assert!(by.len() == 3 && by.values().all(|n| n.0 >= 30), "{sets:?}: {by:?}");
            for ((teeth, _), (n, took)) in &by {
                let odds = if *teeth { bite.unwrap_or(1.0) } else { scratch.unwrap_or(0.0) };
                let (n, share) = (*n as f64, *took as f64 / *n as f64);
                assert!((share - odds).abs() <= 3.0 * (odds * (1.0 - odds) / n).sqrt(), "{sets:?}: {by:?}");
            }
        }
    }
}

/// The ordinary dead kill nobody who is on their feet: the pain of a bite puts them out, they are fed on, and so
/// whoever dies rises, however rarely teeth are used and whatever a scratch carries. A brute does kill outright.
#[test]
fn the_killed_were_felled_and_fed_on_and_rise() {
    let sets = ["strain.virulence=-3", "infection.reanimate_prob=0", "encounter.bite_share=0"];
    let (r, rep) = caught(&sets, 6, 0);
    let up: Vec<i64> = r.sim().reanimate.iter().map(|x| x.1).collect();
    let deaths = parse(&rep.events, "death");
    assert!(deaths.len() > 50, "{}", deaths.len());
    for e in &deaths {
        assert_eq!(e["how"], "bitten", "{e}");
        assert!(up.contains(&e["a"].as_i64().unwrap()), "stays down: {e}");
    }
    let (mut dead, mut lay) = (0, 0);
    for c in r.clashes() {
        for p in c.people.iter().map(|p| p.id) {
            let had: Vec<_> = c.blows.iter().filter(|b| b.deed.of_the_undead() && b.at == p).collect();
            let felled = had.iter().position(|b| b.came == Came::Felled);
            lay += usize::from(felled.is_some());
            if let Some(k) = had.iter().position(|b| b.came == Came::Killed) {
                dead += 1;
                assert_eq!(had[k].deed, Deed::Feed);
                assert!(felled.is_some_and(|f| f < k), "{p} died on their feet: {had:?}");
            }
        }
    }
    assert!(dead > 50 && lay >= dead, "{dead} of {lay}");
    let (_, rep) = caught(&sets, 6, 1);
    assert!(parse(&rep.events, "death").iter().any(|e| e["how"] == "crushed"), "no brute crushed anybody");
}

/// Somebody who went down and whose people get the undead off them lives, infected.
#[test]
fn who_is_dragged_off_in_time_lives_and_is_infected() {
    let mut lived = 0;
    for seed in 0..6 {
        let set = format!("run.seed={seed}");
        let (snap, native) = start_with(&[
            "run.start_day_of_week=2",
            "run.start_hour=14",
            "encounter.kill_outright_per_extra=0.5",
            &set,
        ]);
        let mut s = snap.clone();
        let ppl = adults_at_home(&snap, 240);
        for (k, five) in ppl.chunks(6).enumerate() {
            for (j, &p) in five.iter().enumerate() {
                out_on_foot(&mut s, p, 0.0);
                steady(&mut s, p);
                let h = &mut s.sim.H;
                h.melee.data[p] = 9.0;
                (h.x.data[p], h.y.data[p]) = ((k % 10) as f32 * 300.0 + j as f32, (k / 10) as f32 * 300.0);
            }
            // (one of them is in a bad way already, and four undead come from that side)
            s.sim.H.injury.data[five[0]] = 4.0;
            for z in 0..4 {
                spawn(&mut s, (k % 10) as f32 * 300.0 - 2.0 - z as f32, (k / 10) as f32 * 300.0);
            }
        }
        let mut r = attached(s, &native);
        let rep = r.encounters_alone().unwrap();
        consistent(&r);
        eprintln!("{} dead, {} went down", parse(&rep.events, "death").len(), parse(&rep.events, "went_down").len());
        for e in parse(&rep.events, "went_down") {
            let p = e["a"].as_u64().unwrap() as usize;
            assert!(r.sim().H.alive.data[p] && r.sim().H.infected.data[p], "{e}");
            lived += 1;
        }
    }
    assert!(lived > 0, "nobody was dragged off in time");
}

/// A brute's crushing carries nothing: whoever it kills rises if they were infected already, by a
/// bite or by a scratch that took, and stays down if a scratch did not take or nothing ever
/// touched them. There is no second roll, whatever `reanimate_prob`.
#[test]
fn the_crushed_rise_only_if_infected_before() {
    // one of the ordinary dead each, first: some are bitten, some scratched, some neither
    let (mut r, rep) = caught(
        &[
            "strain.enabled=false",
            "encounter.bite_share=0.4",
            "infection.scratch_carries=0.25",
            "infection.reanimate_prob=1",
        ],
        1,
        0,
    );
    let who = |kind: &str| -> Vec<usize> {
        parse(&rep.events, kind).iter().map(|e| e["a"].as_u64().unwrap() as usize).collect()
    };
    let (bitten, scratched) = (who("bitten"), who("scratched"));
    let before = r.sim().H.infected.data.clone();
    // then a brute each, and none of the others
    let mut s = r.snapshot().clone();
    (0..s.sim.Z.n as usize).for_each(|z| s.sim.Z.alive.data[z] = false);
    let ppl = (0..s.sim.H.n as usize).filter(|&p| s.sim.H.mode.data[p] == M_WALK && s.sim.H.alive.data[p]);
    for p in ppl.collect::<Vec<_>>() {
        let (x, y) = (s.sim.H.x.data[p], s.sim.H.y.data[p]);
        let z = spawn(&mut s, x + 2.0, y);
        s.sim.Z.kind.data[z] = 1;
    }
    r = Run::new(s).unwrap();
    let rep = r.encounters_alone().unwrap();
    consistent(&r);
    let up: Vec<i64> = r.sim().reanimate.iter().map(|x| x.1).collect();
    let mut by = std::collections::BTreeMap::<&str, (usize, usize)>::new();
    // (it can wound somebody first and crush them after: those are not told apart here)
    let again: Vec<_> =
        ["bitten", "scratched"].iter().flat_map(|k| parse(&rep.events, k)).map(|e| e["a"].clone()).collect();
    for e in parse(&rep.events, "death").iter().filter(|e| e["how"] == "crushed" && !again.contains(&e["a"])) {
        let p = e["a"].as_u64().unwrap() as usize;
        let had = match (bitten.contains(&p), scratched.contains(&p), before[p]) {
            (true, _, true) => "a bite",
            (_, true, true) => "a scratch that took",
            (_, true, false) => "a scratch that did not",
            (false, false, false) => "nothing",
            x => panic!("{p}: {x:?}"),
        };
        let n = by.entry(had).or_default();
        n.0 += 1;
        n.1 += usize::from(up.contains(&(p as i64)));
    }
    assert!(by.len() == 4 && by.values().all(|n| n.0 >= 3), "{by:?}");
    for (had, (n, rose)) in &by {
        assert_eq!(*rose, if ["a bite", "a scratch that took"].contains(had) { *n } else { 0 }, "{had}: {by:?}");
    }
}

/// Someone careful (aware, knowing the dead follow sound, the stealthiest there is) walking by
/// one of the dead 24 m off: it never notices them, and they slip past; no fight.
#[test]
fn slipping_past() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=14"]);
    let p = adults_at_home(&snap, 1)[0];
    let mut s = snap.clone();
    let (x, y) = out_on_foot(&mut s, p, 60.0);
    steady(&mut s, p);
    s.sim.H.knows_sound_rule.data[p] = true;
    s.sim.H.food.data[p] = 1.0;
    s.sim.H.water.data[p] = 1.0;
    s.sim.stealth.base.data[p] = 10.0;
    spawn(&mut s, x + 24.0, y);
    let mut r = attached(s, &native);
    let rep = r.encounters_alone().unwrap();
    consistent(&r);
    let reps = [rep];
    assert!(events(&reps, "combat").is_empty(), "a fight with one that never saw them");
    let sl = events(&reps, "slipped_past");
    assert_eq!(sl.len(), 1);
    assert_eq!(sl[0]["a"].as_u64(), Some(p as u64));
    assert_eq!(counter(&r, "slipped_past"), 1);
}

/// Noticed by one slow one of the dead, someone careful and able walks away instead of
/// fighting (with the odds set to certain): a step of `step_m` away from it, no fight, logged.
#[test]
fn walking_away() {
    let (snap, native) =
        start_with(&["run.start_day_of_week=2", "run.start_hour=14", "stealth.evade.base=5", "stealth.evade.max_p=1"]);
    let p = adults_at_home(&snap, 1)[0];
    let mut s = snap.clone();
    let (x, y) = out_on_foot(&mut s, p, 60.0);
    steady(&mut s, p);
    s.sim.H.knows_sound_rule.data[p] = true;
    s.sim.H.food.data[p] = 1.0;
    s.sim.H.water.data[p] = 1.0;
    let z = spawn(&mut s, x + 4.0, y);
    s.sim.Z.cond.data[z] = 0.3; // slow on its feet
    let mut r = attached(s, &native);
    let rep = r.encounters_alone().unwrap();
    consistent(&r);
    let reps = [rep];
    assert!(events(&reps, "combat").is_empty(), "they fought instead");
    assert_eq!(events(&reps, "broke_away").len(), 1);
    let st = r.sim();
    let moved = (st.H.x.data[p] - x).hypot(st.H.y.data[p] - y);
    assert!((moved - 40.0).abs() < 0.5, "moved {moved} m");
    let gap = (st.H.x.data[p] - st.Z.x.data[z]).hypot(st.H.y.data[p] - st.Z.y.data[z]);
    assert!(gap > 40.0, "stepped toward it");
}

/// A steady hand with a rifle at home, the dead about in the street: they keep watch and shoot,
/// never into their last `ammo_reserve` rounds; the dead they put down are counted.
#[test]
fn the_watch_shoots() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=14", "watch.every_ticks=1"]);
    let p = adults_at_home(&snap, 1)[0];
    let mut s = snap.clone();
    steady(&mut s, p);
    rifle(&mut s, p, 12);
    s.sim.H.action.data[p] = A_STAY;
    s.sim.alert_tick = 0;
    let b = s.sim.H.b.data[p] as usize;
    let (bx, by) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
    let zs: Vec<usize> = (0..8).map(|k| spawn(&mut s, bx + 15.0 + 6.0 * k as f32, by + 10.0)).collect();
    let mut r = attached(s, &native);
    let rep = r.encounters_alone().unwrap();
    consistent(&r);
    let shots = counter(&r, "watch_shots");
    assert!(shots > 0, "no shots from the window");
    assert_eq!(i64::from(r.sim().H.ammo.data[p]), 12 - shots);
    assert!(r.sim().H.ammo.data[p] >= 10, "shot into the reserve");
    let down = zs.iter().filter(|&&z| !r.sim().Z.alive.data[z]).count() as i64;
    assert_eq!(counter(&r, "sniped"), down);
    assert!(rep.changes.iter().any(|c| c.starts_with("encounters.watchers")));
}

/// A jumpy guard (mistakes made certain) at home with a rifle and strangers walking by in the
/// street: they take one for the dead and fire; it is logged with how it went, the guard is
/// remembered as having done it (they look twice next time), and the one shot at, if alive,
/// trusts them less.
#[test]
fn a_jumpy_guard() {
    let (snap, native) =
        start_with(&["run.start_day_of_week=2", "run.start_hour=14", "watch.every_ticks=1", "watch.mistake=1000"]);
    let ppl = adults_at_home(&snap, 6);
    let p = ppl[0];
    let mut s = snap.clone();
    steady(&mut s, p);
    s.sim.H.fear.data[p] = 6.0;
    rifle(&mut s, p, 30);
    s.sim.H.action.data[p] = A_STAY;
    s.sim.alert_tick = 0;
    let b = s.sim.H.b.data[p] as usize;
    let (bx, by) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
    // the dead about (somewhere in the next cells), and strangers walking by
    spawn(&mut s, bx + 90.0, by + 90.0);
    let walkers: Vec<usize> = ppl[1..].to_vec();
    for (k, &q) in walkers.iter().enumerate() {
        let hb = s.sim.H.b.data[q] as usize;
        s.sim.b_occ.data[hb] -= 1;
        let h = &mut s.sim.H;
        h.mode.data[q] = M_WALK;
        h.b.data[q] = -1;
        h.x.data[q] = bx + 20.0 + 8.0 * k as f32;
        h.y.data[q] = by - 25.0;
        h.injury.data[q] = 5.0;
    }
    s.sim._pidx = None;
    let mut r = attached(s, &native);
    let trust0: Vec<f64> = walkers.iter().map(|&q| r.trust(q, p)).collect();
    let rep = r.encounters_alone().unwrap();
    consistent(&r);
    let mis = events(&[rep], "mistaken");
    assert!(!mis.is_empty(), "nobody taken for one of the dead");
    assert_eq!(counter(&r, "mistaken"), mis.len() as i64);
    let st = r.sim();
    let made = st.watch._mistakes.0.iter().find(|e| e.0 == p as i64).map_or(0, |e| e.1);
    assert_eq!(made, mis.len() as i64);
    for e in &mis {
        assert_eq!(e["a"].as_u64(), Some(p as u64));
        let q = e["b"].as_u64().unwrap() as usize;
        let k = walkers.iter().position(|&w| w == q).unwrap();
        if st.H.alive.data[q] {
            assert!(r.trust(q, p) < trust0[k], "{q} shot at and trusts them as before");
        } else {
            assert_eq!(e["outcome"], "dead");
        }
    }
}

/// The dead loose in a town in the evening, every stage running: fights, bites, the bitten
/// turning when their time comes, the watch; the invariants hold after every tick, the counters
/// agree with the log, and resumed from a save midway, the run is the same.
#[test]
fn an_outbreak_through_whole_ticks() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=17"]);
    let mut s = snap.clone();
    s.sim.alert_tick = 0;
    let home: Vec<usize> = adults_at_home(&s, 40);
    for &p in &home[..20] {
        out_on_foot(&mut s, p, 40.0);
    }
    for &p in &home {
        let b = s.sim.H.home.data[p] as usize;
        let (bx, by) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
        spawn(&mut s, bx + 45.0, by + 3.0);
        spawn(&mut s, bx - 30.0, by - 20.0);
    }
    for &p in home.iter().step_by(4) {
        rifle(&mut s, p, 25);
    }
    let mut r = attached(s.clone(), &native);
    let mut reps = vec![];
    for _ in 0..24 {
        reps.extend(r.run_ticks(1, "turning").unwrap());
        consistent(&r);
    }
    let fights = events(&reps, "combat");
    let bitten = events(&reps, "bitten");
    let turned = events(&reps, "turned");
    eprintln!(
        "fights {} bitten {} scratched {} deaths {} turned {} kills {} slipped {} broke away {}",
        fights.len(),
        bitten.len(),
        events(&reps, "scratched").len(),
        events(&reps, "death").len(),
        turned.len(),
        events(&reps, "kill").len(),
        events(&reps, "slipped_past").len(),
        events(&reps, "broke_away").len()
    );
    assert!(!fights.is_empty() && !bitten.is_empty(), "no fights, or no bites");
    assert_eq!(counter(&r, "bites"), bitten.len() as i64);
    let st = r.sim();
    for e in &turned {
        let p = e["a"].as_u64().unwrap() as usize;
        assert_eq!(st.H.death.data[p], D_TURNED);
    }
    let bit: Vec<usize> = bitten.iter().map(|e| e["a"].as_u64().unwrap() as usize).collect();
    for &p in &bit {
        let due = i64::from(st.H.turn_tick.data[p]) < st.tick;
        if due {
            assert!(!st.H.alive.data[p], "{p} was due to turn and is still alive");
        }
    }
    // resumed from a save midway: the same run
    let mut a = attached(s.clone(), &native);
    a.run_ticks(12, "turning").unwrap();
    let fx = sim_core::fixture::Fixture::parse(a.snapshot().encode("t").unwrap()).unwrap();
    let mut b = attached(Snapshot::from_fixture(&fx).unwrap(), &native);
    let ra = a.run_ticks(12, "turning").unwrap();
    let rb = b.run_ticks(12, "turning").unwrap();
    assert_eq!(ra, rb, "reports differ after resume");
    assert!(a.snapshot().encode("t").unwrap() == b.snapshot().encode("t").unwrap(), "state differs after resume");
}

/// Two walkers 45 m apart (1.5 x contact) in the same cell, unarmed, stealth off, one of the
/// dead on B and within approach range of A: whoever's turn comes first in the shuffle, B
/// fights it, together with A, once (review of #24: when A went first, B was counted as in a
/// fight and the dead on B never attacked). Eight such pairs in one tick, so both orders occur.
#[test]
fn contact_with_anyone_on_the_side() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=14", "stealth.enabled=false"]);
    let ppl = adults_at_home(&snap, 400);
    let mut s = snap.clone();
    // pairs at houses at least 500 m apart
    let mut used: Vec<(f32, f32)> = vec![];
    let mut pairs = vec![];
    for w in ppl.chunks(2) {
        let (a, b) = (w[0], w[1]);
        let hb = s.sim.H.b.data[a] as usize;
        let (x, y) = (s.sim.world.b.x.data[hb], s.sim.world.b.y.data[hb]);
        if used.iter().any(|&(u, v)| (u - x).hypot(v - y) < 500.0) {
            continue;
        }
        used.push((x, y));
        let (ax, ay) = out_on_foot(&mut s, a, 60.0);
        out_on_foot(&mut s, b, 60.0);
        for &q in &[a, b] {
            let h = &mut s.sim.H;
            h.gun.data[q] = 0;
            h.ammo.data[q] = 0;
        }
        // B 45 m on from A, in the same sound cell
        s.sim.H.x.data[b] = ax + 45.0 * if (ax / 100.0).fract() < 0.5 { 1.0 } else { -1.0 };
        s.sim.H.y.data[b] = ay;
        let bx = s.sim.H.x.data[b];
        let z = spawn(&mut s, bx + 1.0, ay);
        s.sim.Z.state.data[z] = Z_PURSUE;
        s.sim.Z.th.data[z] = b as i32;
        pairs.push((a, b, z));
        if pairs.len() == 8 {
            break;
        }
    }
    assert_eq!(pairs.len(), 8);
    let mut r = attached(s, &native);
    let rep = r.encounters_alone().unwrap();
    consistent(&r);
    let close: Vec<serde_json::Value> = events(&[rep], "combat").into_iter().filter(|e| e["ph"] == "close").collect();
    let mut times: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for e in &close {
        for p in ids(&e["people"]) {
            *times.entry(p).or_default() += 1;
        }
    }
    for &(a, b, z) in &pairs {
        let fights: Vec<&serde_json::Value> = close.iter().filter(|e| ids(&e["people"]).contains(&b)).collect();
        assert_eq!(fights.len(), 1, "{b} (the one it is on) fought it {} times", fights.len());
        assert!(fights[0]["z"].as_array().unwrap().iter().any(|row| row[0].as_u64() == Some(z as u64)));
        assert!(ids(&fights[0]["people"]).contains(&a), "{a} stood beside {b} and was not in it");
        assert!(times.get(&a).copied().unwrap_or(0) <= 1, "{a} fought twice");
    }
}

/// A hard enclave (a family's home) with its leader on guard, and two strangers walking up to it.
/// The start, its companion, the guard, the enclave and the strangers.
fn hard_gate(sets: &[&str]) -> (Snapshot, Vec<u8>, usize, i64, Vec<usize>) {
    let (mut snap, native) = start_with(sets);
    // alerted households form family groups; then the dead are gone
    let who = adults_at_home(&snap, 600);
    for &p in who.iter().take(300).step_by(3) {
        let b = snap.sim.H.b.data[p] as usize;
        let (x, y) = (snap.sim.world.b.x.data[b], snap.sim.world.b.y.data[b]);
        spawn(&mut snap, x + 25.0, y);
    }
    let mut r = attached(snap, &native);
    r.run_ticks(2, "perceive").unwrap();
    let mut s = r.snapshot().clone();
    for z in 0..s.sim.Z.n as usize {
        s.sim.Z.alive.data[z] = false;
    }
    let h = &s.sim.H;
    let (gid, l, b) = s
        .sim
        .social
        .groups
        .0
        .iter()
        .map(|x| &x.1)
        .filter(|g| g.kind == "family" && h.alive.data[g.leader as usize])
        .map(|g| (g.gid, g.leader as usize, h.b.data[g.leader as usize]))
        .find(|x| x.2 >= 0 && h.mode.data[x.1] == M_INSIDE)
        .expect("a family group at home");
    let hhl = h.hh.data[l];
    let strangers: Vec<usize> = who
        .iter()
        .copied()
        .filter(|&p| {
            h.alive.data[p]
                && h.hh.data[p] != hhl
                && h.group.data[p] < 0
                && h.job.data[p] != 2
                && (h.work.data[p] < 0 || h.work.data[p] != h.work.data[l])
                && h.mode.data[p] == M_INSIDE
        })
        .take(2)
        .collect();
    {
        let g = &mut s.sim.social.groups.0.iter_mut().find(|x| x.0 == gid).unwrap().1;
        g.kind = "enclave".into();
        g.base_b = i64::from(b);
    }
    let bu = b as usize;
    let (bx, by) = (s.sim.world.b.x.data[bu], s.sim.world.b.y.data[bu]);
    let sim = &mut s.sim;
    sim.alert_tick = 0;
    sim.H.violence.data[l] = 9.0;
    sim.H.nerve.data[l] = 9.0;
    sim.H.fear.data[l] = 0.0;
    sim.H.aware.data[l] = true;
    sim.H.asleep.data[l] = false;
    sim.H.action.data[l] = 29; // on guard
    sim.H.gun.data[l] = 2;
    sim.H.ammo.data[l] = 1;
    sim.H.firearm.data[l] = 8.0;
    for (k, &q) in strangers.iter().enumerate() {
        let hb = sim.H.b.data[q] as usize;
        sim.b_occ.data[hb] -= 1;
        sim.H.mode.data[q] = M_WALK;
        sim.H.b.data[q] = -1;
        sim.H.floor.data[q] = 0;
        sim.H.x.data[q] = bx + 6.0 + 2.0 * k as f32;
        sim.H.y.data[q] = by;
        sim.H.target_b.data[q] = b;
        sim.H.moving.data[q] = true;
    }
    sim._pidx = None;
    (s, native, l, gid, strangers)
}

/// A hard enclave's sentry with one round left (no reserve) and two strangers walking up to the
/// gate, warnings made certain: one warning shot, the round spent, the gun empty; nothing for
/// the second (review of #24: the second warning took the ammunition to -1).
#[test]
fn a_sentry_with_one_round() {
    let (s, native, l, ..) = hard_gate(&[
        "run.start_day_of_week=0",
        "run.start_hour=10",
        "watch.every_ticks=1",
        "watch.ammo_reserve=0",
        "watch.warn=10",
        "watch.mistake=0",
    ]);
    let mut r = attached(s, &native);
    let rep = r.encounters_alone().unwrap();
    consistent(&r);
    let reps = [rep];
    let warned = events(&reps, "warned_off");
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(events(&reps, "shot_stranger").is_empty());
    assert_eq!(r.sim().H.ammo.data[l], 0);
    assert_eq!(counter(&r, "rounds_people"), 1);
    assert_eq!(r.sim().noises.iter().filter(|n| n.4 == l as i64).count(), 1, "a shot from an empty gun");
}

/// The sentry shoots to kill, and the first stranger is the last of a group listed before the
/// enclave: their group ends with them, and it is still the enclave's own who think of it, and
/// the enclave whose gate the next one is at.
#[test]
fn a_stranger_who_was_the_last_of_theirs() {
    let (s0, native, l, gid, strangers) = hard_gate(&[
        "run.start_day_of_week=0",
        "run.start_hour=10",
        "watch.every_ticks=1",
        "watch.ammo_reserve=0",
        "watch.warn=-9",
        "watch.mistake=0",
    ]);
    let mut died = 0;
    for k in 0..40 {
        let mut s = s0.clone();
        let mut dice = sim_core::rng::Generator::from_state(s.sim.rng.into());
        (0..k).for_each(|_| {
            dice.random();
        });
        s.sim.rng = dice.state().into();
        s.sim.H.ammo.data[l] = 60;
        let own = s.sim.social.groups.0.iter().find(|x| x.0 == gid).unwrap().clone();
        let mut last = own.1.clone();
        (last.gid, last.leader, last.kind) = (9999, strangers[0] as i64, "band".into());
        last.members = vec![strangers[0] as i64];
        last.base_b = -1;
        for g in &mut s.sim.H.group.data {
            if i64::from(*g) != gid {
                *g = -1;
            }
        }
        s.sim.H.group.data[strangers[0]] = 9999;
        let members = own.1.members.clone();
        let friend = members.iter().map(|&m| m as usize).find(|&m| m != l).expect("someone else in the family");
        s.sim.H.compassion.data[friend] = 9.0;
        s.sim.social.groups.0 = vec![(9999, last), own];
        let mut r = attached(s, &native);
        let before = r.trust(friend, l);
        let rep = r.encounters_alone().unwrap();
        let shot = events(&[rep], "shot_stranger");
        assert!(shot.iter().all(|e| e["g"].as_i64() == Some(gid)), "{shot:?}");
        if !r.sim().H.alive.data[strangers[0]] {
            died += 1;
            assert!(r.sim().social.groups.0.iter().all(|x| x.0 == gid));
            assert!(r.trust(friend, l) < before, "nobody at home minded");
        }
    }
    assert!(died > 0, "never killed one");
}

// ------------------------------------------------------------------ C5.3: the door

/// `n` of the dead pressing at the walls of building `b` (`Z_PRESS` on it).
fn press_at(s: &mut Snapshot, b: usize, n: usize) -> Vec<usize> {
    let (bx, by) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
    let zs: Vec<usize> = (0..n)
        .map(|k| {
            let z = spawn(s, bx + 6.0 + k as f32, by - 6.0);
            s.sim.Z.state.data[z] = 4;
            s.sim.Z.tb.data[z] = b as i32;
            z
        })
        .collect();
    s.sim.b_pressure.data[b] = n as _;
    zs
}

/// Adults alone at home (nobody to lead out), the first `take`.
fn alone_at_home(s: &Snapshot, take: usize) -> Vec<usize> {
    let h = &s.sim.H;
    let mut n_in = std::collections::HashMap::new();
    for p in 0..h.n as usize {
        if h.alive.data[p] && h.b.data[p] >= 0 {
            *n_in.entry(h.b.data[p]).or_insert(0) += 1;
        }
    }
    adults_at_home(s, usize::MAX).into_iter().filter(|&p| n_in[&h.b.data[p]] == 1).take(take).collect()
}

fn moved(ch: &[String], key: &str) -> u64 {
    ch.iter().find_map(|c| c.strip_prefix(&format!("decide.{key}: "))).map_or(0, |n| n.parse().unwrap())
}

/// Leaving home alone by day with sixteen of the dead at the walls: the door opens into some of them
/// (a quarter of the crowd, half that for someone who knows the house). Every one of them steps
/// out and fights there: out on the way, or dead on the doorstep; nobody slips past a crowd.
#[test]
fn a_blocked_exit() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=14"]);
    let who = alone_at_home(&snap, 12);
    assert_eq!(who.len(), 12);
    let mut s = snap.clone();
    for &p in &who {
        steady(&mut s, p);
        let b = s.sim.H.b.data[p] as usize;
        press_at(&mut s, b, 16);
    }
    let mut r = attached(s, &native);
    let n0 = r.snapshot().meta.events.len();
    let mut fights = 0;
    for (k, &p) in who.iter().enumerate() {
        let dest = r.sim().H.home.data[who[(k + 1) % who.len()]];
        let ch = r.leave_for(p, dest).unwrap();
        assert_eq!(moved(&ch, "door_exits"), 1, "{p}: {ch:?}");
        assert_eq!(moved(&ch, "door_slipped"), 0, "{p} slipped past a crowd");
        fights += moved(&ch, "door_fights");
        let h = &r.sim().H;
        if h.alive.data[p] {
            assert!(h.b.data[p] < 0 && h.mode.data[p] == M_WALK && h.moving.data[p], "{p} not on the way");
            assert_eq!(h.target_b.data[p], dest);
        } else {
            assert_eq!(moved(&ch, "door_deaths"), 1);
        }
    }
    assert_eq!(fights, who.len() as u64);
    let evs = r.snapshot().meta.events[n0..].to_vec();
    let combat = parse(&evs, "combat");
    assert!(combat.len() >= who.len(), "{} fights logged", combat.len());
    consistent(&r);
}

/// One of the dead at the walls, and someone careful at the door, alone (aware, knowing the dead go by
/// sound, as stealthy as anyone gets): often it never notices them leave, and the slip is
/// logged; when it does, they fight it. The same people without the sound rule always meet it.
#[test]
fn a_careful_one_slips_out() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=14"]);
    let who = alone_at_home(&snap, 30);
    assert_eq!(who.len(), 30);
    let run = |careful: bool| {
        let mut s = snap.clone();
        for &p in &who {
            steady(&mut s, p);
            s.sim.H.knows_sound_rule.data[p] = careful;
            s.sim.stealth.base.data[p] = 10.0;
            let b = s.sim.H.b.data[p] as usize;
            press_at(&mut s, b, 1);
        }
        let mut r = attached(s, &native);
        let n0 = r.snapshot().meta.events.len();
        let (mut slipped, mut fought) = (0, 0);
        for (k, &p) in who.iter().enumerate() {
            let dest = r.sim().H.home.data[who[(k + 1) % who.len()]];
            let ch = r.leave_for(p, dest).unwrap();
            assert_eq!(moved(&ch, "door_exits"), 1);
            let (sl, fo) = (moved(&ch, "door_slipped"), moved(&ch, "door_fights"));
            assert_eq!(sl + fo, 1, "{p}: slipped and fought, or neither: {ch:?}");
            slipped += sl;
            fought += fo;
        }
        let evs = r.snapshot().meta.events[n0..].to_vec();
        consistent(&r);
        (slipped, fought, parse(&evs, "slipped_past").len())
    };
    let (sl, fo, logged) = run(true);
    eprintln!("careful: {sl} slipped out, {fo} fought, {logged} logged");
    assert!(sl >= 10 && fo >= 3, "careful: {sl} slipped, {fo} fought");
    assert!(logged > 0 && logged as u64 <= sl);
    let (sl, fo, _) = run(false);
    assert_eq!((sl, fo), (0, 30), "careless");
}

/// Parents leading a child out, every other of them in no shape to fight and with the house full of the dead (four on
/// the ground floor, four at the walls), the rest with one in the house and one outside: the one leading goes first, and if they
/// fall at the door the child stays inside (nobody walks out behind a body). Whoever does come
/// through leaves with the child, or the child dies at the door after them.
#[test]
fn the_party_stays_if_the_leader_falls() {
    let (snap, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=14"]);
    let mut s = snap.clone();
    let wb = &snap.sim.world.b;
    let h = &snap.sim.H;
    let mut used = std::collections::HashSet::new();
    let pairs: Vec<(usize, usize)> = adults_at_home(&snap, usize::MAX)
        .into_iter()
        .filter_map(|p| {
            let b = h.b.data[p];
            let kid = h.hh_members[h.hh.data[p] as usize]
                .iter()
                .map(|&m| m as usize)
                .find(|&m| h.alive.data[m] && h.age.data[m] < 12 && h.b.data[m] == b && h.floor.data[m] == 0)?;
            let others = (0..h.n as usize).filter(|&q| h.b.data[q] == b).count();
            (others == 2 && wb.floors.data[b as usize] == 1 && used.insert(b)).then_some((p, kid))
        })
        .take(16)
        .collect();
    assert!(pairs.len() >= 8, "{} pairs", pairs.len());
    for (k, &(p, _)) in pairs.iter().enumerate() {
        steady(&mut s, p);
        // (every other one of them)
        if k % 2 == 0 {
            s.sim.H.fitness.data[p] = 0.0;
            s.sim.H.injury.data[p] = 2.0;
        }
        s.sim.H.nerve.data[p] = 1.0;
        let b = s.sim.H.b.data[p] as usize;
        let (bx, by) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
        // (nobody who is caught by several alone gets through)
        let n = if k % 2 == 0 { 4 } else { 1 };
        for _ in 0..n {
            let z = spawn(&mut s, bx, by);
            s.sim.Z.b.data[z] = b as i32;
            s.sim.Z.state.data[z] = 5;
        }
        s.sim.z_in_b.data[b] = n;
        press_at(&mut s, b, n as usize);
    }
    let mut r = attached(s, &native);
    let (mut fell, mut out_together) = (0, 0);
    for (k, &(p, kid)) in pairs.iter().enumerate() {
        let home = r.sim().H.b.data[p];
        let dest = r.sim().H.home.data[pairs[(k + 1) % pairs.len()].0];
        let ch = r.leave_for(p, dest).unwrap();
        let h = &r.sim().H;
        if !h.alive.data[p] {
            fell += 1;
            assert_eq!(moved(&ch, "door_exits"), 1, "the child went out behind a body: {ch:?}");
            assert!(h.alive.data[kid] && h.b.data[kid] == home, "child {kid} not left inside");
        } else if h.alive.data[kid] {
            assert_eq!(moved(&ch, "door_exits"), 2);
            assert!(h.b.data[kid] < 0 && r.sim().actions.tow.data[kid] == p as i32, "child {kid} not with {p}");
            out_together += 1;
        }
    }
    eprintln!("{} pairs: {fell} leaders fell at the door, {out_together} got out with the child", pairs.len());
    assert!(fell > 0, "nobody fell");
    assert!(out_together > 0, "nobody got through");
    consistent(&r);
}
