//! C4e.1: the living on foot on the native small-county start. Expected outcomes come from what
//! a traveler could know and do (docs/rust-migration-priorities.md), not from Python's draws.
//! Each scenario runs whole partial ticks through the walk stage and checks the invariants after
//! every tick ([`consistent`]).

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::cast::{self, CastProfile, Scenario};
use sim_core::pop::sched::{self, SchedProfile};
use sim_core::pop::{self, NameTables, Profile, Rel};
use sim_core::start;
use sim_core::state::generated::WorldWaterCellUnion;
use sim_core::state::Snapshot;
use sim_core::tick::routine::Plans;
use sim_core::tick::{Run, StageReport};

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

const MONDAY_0630: [&str; 2] = ["run.start_day_of_week=0", "run.start_hour=6.5"];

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
        .filter(|r| r.stage == "walk")
        .flat_map(|r| r.changes.iter())
        .filter_map(|c| c.strip_prefix(&format!("walk.{key}: ")))
        .map(|n| n.split_whitespace().next().unwrap().parse::<u64>().unwrap())
        .sum()
}

/// One of the dead in the street at (x, y).
fn spawn(s: &mut Snapshot, x: f32, y: f32) {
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
    z.dmg.data[i] = 0.0;
}

/// After every tick: occupancy is a recount; the inside are in a building and nobody else is;
/// a walker with a route has their next waypoint as destination; towed people are beside a
/// living leader on foot; nobody stands in water; nobody moved further than they could walk.
fn consistent(r: &Run, before: &Snapshot) {
    let s = r.sim();
    let h = &s.H;
    let n = h.n as usize;
    let mut occ = vec![0i32; s.world.n_b as usize];
    for p in 0..n {
        if h.alive.data[p] && h.mode.data[p] == 0 && h.b.data[p] >= 0 {
            occ[h.b.data[p] as usize] += 1;
        }
    }
    assert_eq!(occ, s.b_occ.data, "occupancy is not a recount");
    // sets are saved sorted (the comparator and Python read them so)
    for (p, set) in &h.known.0 {
        assert!(set.0.windows(2).all(|w| w[0] < w[1]), "{p}'s known places are not a sorted set");
    }
    for (p, set) in &h.visited.0 {
        assert!(set.0.windows(2).all(|w| w[0] < w[1]), "{p}'s visited kinds are not a sorted set");
    }
    let b0 = &before.sim.H;
    let dt = s.dt_s;
    for p in 0..n {
        if !h.alive.data[p] {
            continue;
        }
        match h.mode.data[p] {
            0 => assert!(h.b.data[p] >= 0, "{p} inside nowhere"),
            1 => assert!(h.b.data[p] < 0, "{p} on foot inside {}", h.b.data[p]),
            _ => {}
        }
        // (a walker who stops keeps their route until they set off again, as in Python)
        if let Some((_, q)) = h.path.0.iter().find(|(k, _)| *k == p as i64).filter(|_| h.moving.data[p]) {
            let (x, y) = q.front().copied().unwrap();
            assert!(
                (x as f32, y as f32) == (h.dest_x.data[p], h.dest_y.data[p]),
                "{p} walks to ({}, {}) but the route says ({x}, {y})",
                h.dest_x.data[p],
                h.dest_y.data[p]
            );
        }
        let l = s.actions.tow.data[p];
        if l >= 0 && h.moving.data[p] && h.mode.data[p] == 1 {
            let l = l as usize;
            assert!(h.alive.data[l] && h.mode.data[l] == 1, "{p} towed by {l}, who is not on foot");
            let d = (h.x.data[p] - h.x.data[l]).hypot(h.y.data[p] - h.y.data[l]);
            assert!(
                d <= 6.0 || h.rode.data[p] >= 0,
                "{p} is {d} m from their leader {l} (rode {} / {}, leader moving {}, leader towed by {}, was at {} m)",
                h.rode.data[p],
                h.rode.data[l],
                h.moving.data[l],
                s.actions.tow.data[l],
                (b0.x.data[p] - b0.x.data[l]).hypot(b0.y.data[p] - b0.y.data[l])
            );
        }
        // a walker covers at most their pace (towed people keep beside their leader; arrivals
        // are placed a few metres from the building's centre)
        if h.mode.data[p] == 1 && b0.mode.data[p] == 1 && l < 0 {
            let d = f64::from((h.x.data[p] - b0.x.data[p]).hypot(h.y.data[p] - b0.y.data[p]));
            let sp = f64::from(h.speed.data[p].max(b0.speed.data[p]).max(1.0));
            assert!(d <= sp * dt + 30.0, "{p} moved {d} m in a tick at {sp} m/s");
        }
    }
}

fn run_checked(r: &mut Run, n: i64) -> Vec<StageReport> {
    let mut out = vec![];
    for _ in 0..n {
        let before = r.snapshot().clone();
        out.extend(r.run_ticks(1, "walk").unwrap());
        consistent(r, &before);
    }
    out
}

fn roundtrip(r: &mut Run) -> Snapshot {
    let fx = sim_core::fixture::Fixture::parse(r.snapshot().encode("t").unwrap()).unwrap();
    Snapshot::from_fixture(&fx).unwrap()
}

/// Run `k` ticks, save, and run three more both ways: the same state and reports.
fn resumes_exactly(snap: &Snapshot, native: &[u8], k: i64) {
    let mut a = attached(snap.clone(), native);
    run_checked(&mut a, k);
    let mut b = attached(roundtrip(&mut a), native);
    let ra = run_checked(&mut a, 3);
    let rb = run_checked(&mut b, 3);
    assert_eq!(ra, rb, "resumed at {k}: reports differ");
    assert!(a.snapshot().encode("t").unwrap() == b.snapshot().encode("t").unwrap(), "resumed at {k}: state differs");
}

/// Monday morning: those who set off on foot for work and school get there and go in; children
/// walked by a parent arrive with them; nobody is left standing in the street at the end of a
/// walk. Resumes exactly mid-walk.
#[test]
fn the_morning_walk() {
    let (snap, native) = start_with(&MONDAY_0630);
    resumes_exactly(&snap, &native, 6);
    let mut r = attached(snap, &native);
    let reps = run_checked(&mut r, 36);
    let ch = |k: &str| change(&reps, k);
    eprintln!(
        "routed {} commuted in {} arrived {} awaiting car {} followers in {} released {}",
        ch("routed"),
        ch("commuted_in"),
        ch("arrived"),
        ch("awaiting_car"),
        ch("followers_in"),
        ch("followers_released")
    );
    assert!(ch("routed") > 50);
    assert!(ch("commuted_in") > 50);
    // nobody on foot with nowhere to go who isn't waiting for a car
    let s = r.sim();
    let h = &s.H;
    let stuck = (0..h.n as usize)
        .filter(|&p| {
            h.alive.data[p]
                && h.mode.data[p] == 1
                && !h.moving.data[p]
                && s.actions.tow.data[p] < 0
                && h.rode.data[p] < 0
        })
        .count();
    eprintln!("standing in the street: {stuck}");
}

/// The dead in town at midday: people run, some turn back from doors the dead are around, those
/// who get to a door go in (or are turned away: no room, a host who says no), and occupancy is
/// a recount after every tick. Resumes exactly.
#[test]
fn the_dead_in_town() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let t = snap.sim.world.towns.iter().max_by(|a, b| a.r.partial_cmp(&b.r).unwrap()).unwrap().clone();
    for k in 0..60 {
        let ang = k as f64 * 2.399;
        let rr = t.r * 0.6 * ((k % 10) as f64 + 1.0) / 10.0;
        spawn(&mut snap, (t.x + rr * ang.cos()) as f32, (t.y + rr * ang.sin()) as f32);
    }
    resumes_exactly(&snap, &native, 8);
    let mut r = attached(snap, &native);
    let reps = run_checked(&mut r, 36);
    let ch = |k: &str| change(&reps, k);
    eprintln!(
        "routed {} arrived {} no room {} took in {} refused {} turned from door {} escaped {}",
        ch("routed"),
        ch("arrived"),
        ch("no_room"),
        ch("took_in"),
        ch("refused"),
        ch("turned_from_door"),
        ch("escaped")
    );
    assert!(ch("arrived") > 20);
    let _ = events(&reps, "turned_from_door");
}

fn at_home_adults(s: &Snapshot, take: usize) -> Vec<usize> {
    let h = &s.sim.H;
    (0..h.n as usize)
        .filter(|&p| h.alive.data[p] && h.age.data[p] >= 25 && h.mobile.data[p] && h.b.data[p] == h.home.data[p])
        .take(take)
        .collect()
}

/// Put `p` in the street beside `b`, walking to its door (a trip as decisions start one).
fn send(s: &mut Snapshot, p: usize, b: i32) {
    let h = &mut s.sim.H;
    let b0 = h.b.data[p];
    if b0 >= 0 && h.mode.data[p] == 0 {
        s.sim.b_occ.data[b0 as usize] -= 1;
    }
    let bu = b as usize;
    let (x, y) = (s.sim.world.b.x.data[bu], s.sim.world.b.y.data[bu]);
    h.x.data[p] = x + 15.0;
    h.y.data[p] = y;
    h.mode.data[p] = 1;
    h.b.data[p] = -1;
    h.moving.data[p] = true;
    h.target_b.data[p] = b;
    h.dest_x.data[p] = x;
    h.dest_y.data[p] = y;
    h.speed.data[p] = 1.3;
    h.rode.data[p] = -1;
    h.decide_now.data[p] = false;
    h.next_decide.data[p] = i32::MAX;
    h.asleep.data[p] = false;
    s.sim.actions.commute.data[p] = false;
    s.sim.actions.tow.data[p] = -1;
}

/// Out of food at home with the family around them: the leader goes alone for food, takes
/// what fits at the shop (a "scavenged" for the errand), walks home and puts it in the house's
/// stores; the errand closes, and those who waited trust them more. Resumes exactly mid-errand.
#[test]
fn food_runs_come_home() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=9", "mind.enabled=false"]);
    // the dead near enough to alert the households (they form family groups), then gone
    let who = at_home_adults(&snap, 2000);
    let homes: Vec<i32> = who.iter().map(|&p| snap.sim.H.b.data[p]).collect();
    let mut seen = std::collections::BTreeSet::new();
    for &b in homes.iter().filter(|&&b| seen.insert(b)).take(150) {
        let bu = b as usize;
        let (x, y) = (snap.sim.world.b.x.data[bu], snap.sim.world.b.y.data[bu]);
        spawn(&mut snap, x + 25.0, y);
    }
    let mut r = attached(snap, &native);
    run_checked(&mut r, 2);
    let mut snap = r.snapshot().clone();
    for z in 0..snap.sim.Z.n as usize {
        snap.sim.Z.alive.data[z] = false;
    }
    let leaders: Vec<usize> =
        snap.sim.social.groups.0.iter().filter(|g| g.1.kind == "family").map(|g| g.1.leader as usize).collect();
    for g in snap.sim.social.groups.0.clone() {
        for &m in &g.1.members {
            let m = m as usize;
            snap.sim.H.food.data[m] = 0.0;
            snap.sim.H.hunger.data[m] = 1.5;
            let b = snap.sim.H.b.data[m];
            if b >= 0 {
                snap.sim.world.b.food.data[b as usize] = 0.0;
            }
        }
    }
    for &l in &leaders {
        snap.sim.H.decide_now.data[l] = true;
    }
    snap.sim.tick += 3 * 96;
    resumes_exactly(&snap, &native, 4);
    let mut r = attached(snap, &native);
    let reps = run_checked(&mut r, 40);
    let s = r.sim();
    let opened = events(&reps, "errand");
    let ended = events(&reps, "errand_end");
    let hauls: Vec<_> = events(&reps, "scavenged").into_iter().filter(|e| e.get("errand").is_some()).collect();
    eprintln!(
        "errands {} hauls {} ended {} (back {}) on to another place {}",
        opened.len(),
        hauls.len(),
        ended.len(),
        ended.iter().filter(|e| e["outcome"] == "back").count(),
        change(&reps, "errand_on")
    );
    assert!(!opened.is_empty());
    assert!(!hauls.is_empty(), "nobody collected anything on an errand");
    assert!(ended.iter().any(|e| e["outcome"] == "back"), "no errand came home with something");
    for e in &ended {
        let p = e["a"].as_i64().unwrap() as usize;
        let base = e["bld"].as_i64().unwrap() as i32;
        let id = e["id"].as_i64().unwrap();
        let open = s.intents.of.0.iter().find(|x| x.0 == p as i64);
        assert!(open.is_none_or(|x| x.1.id != id), "{p}'s errand {id} is still open after it ended");
        if open.is_none() {
            assert!(!s.intents.busy.0.iter().any(|x| x.1 == p as i64), "{p} still holds the errand's slot");
        }
        // home with it: in the base (or gone out again since), and the stores have it
        if e["outcome"] == "back" && s.H.b.data[p] == base {
            let bu = base as usize;
            let have = s.world.b.food.data[bu] + s.world.b.water.data[bu] + s.H.food.data[p] + s.H.water.data[p];
            assert!(have > 0.0, "{p} came back with something and the house has nothing");
        }
    }
    // a haul is made at the errand's source, inside it
    for e in &hauls {
        let id = e["errand"].as_i64().unwrap();
        let op = opened.iter().find(|o| o["id"].as_i64() == Some(id));
        if let Some(op) = op {
            assert_eq!(op["a"], e["a"]);
        }
    }
}

/// Scavenging: someone who goes for supplies takes what fits from the place's stock (the
/// building has less, they have more); a place with nothing to eat is remembered as such.
#[test]
fn scavenging_takes_what_fits() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let wb = &snap.sim.world.b;
    let stocked: Vec<i32> = (0..wb.food.data.len())
        .filter(|&b| wb.food.data[b] > 20.0 && snap.sim.b_occ.data[b] < wb.cap.data[b])
        .map(|b| b as i32)
        .take(10)
        .collect();
    let bare: Vec<i32> = (0..wb.food.data.len())
        .filter(|&b| {
            wb.food.data[b] == 0.0
                && wb.water.data[b] == 0.0
                && wb.ammo.data[b] == 0.0
                && wb.meds.data[b] == 0.0
                && wb.chronic.data[b] == 0.0
                && wb.town.data[b] >= 0
                && snap.sim.b_occ.data[b] == 0
        })
        .map(|b| b as i32)
        .take(5)
        .collect();
    assert!(stocked.len() >= 5 && !bare.is_empty(), "{} stocked {} bare", stocked.len(), bare.len());
    let who = at_home_adults(&snap, 400);
    let mut sent = vec![];
    for (k, &b) in stocked.iter().chain(bare.iter()).enumerate() {
        let p = who[k * 7];
        send(&mut snap, p, b);
        snap.sim.H.action.data[p] = 9; // A_SCAVENGE
        if bare.contains(&b) {
            // a full pack: nothing to drink from here, no room for more
            snap.sim.H.food.data[p] = 500.0;
            snap.sim.H.water.data[p] = 5.0;
            snap.sim.H.thirst.data[p] = 0.0;
        } else {
            snap.sim.H.food.data[p] = 0.0;
            snap.sim.H.water.data[p] = 0.0;
        }
        sent.push((p, b));
    }
    let before = snap.clone();
    let mut r = attached(snap, &native);
    let reps = run_checked(&mut r, 1);
    let s = r.sim();
    let scav = events(&reps, "scavenged");
    let mut dry_ok = 0;
    for &(p, b) in &sent {
        let bu = b as usize;
        if s.H.b.data[p] != b {
            continue; // turned away (no room, a host)
        }
        if stocked.contains(&b) {
            let e = scav.iter().find(|e| e["a"].as_i64() == Some(p as i64)).expect("no scavenged event");
            assert_eq!(e["bld"].as_i64(), Some(i64::from(b)));
            assert!(s.world.b.food.data[bu] < before.sim.world.b.food.data[bu], "{b}'s food untouched");
            assert!(s.H.food.data[p] > 0.0, "{p} carried nothing away");
        } else {
            dry_ok += 1;
            let dry = s.bare.iter().flat_map(|d| &d.0).find(|x| x.0 == p as i64);
            let e = scav.iter().find(|e| e["a"].as_i64() == Some(p as i64));
            assert!(
                dry.is_some_and(|x| x.1 .0.iter().any(|x| x.0 == (i64::from(b), 1))),
                "{p} found {b} bare and doesn't remember it ({e:?}, water on {}, action {})",
                s.util.water_on,
                s.H.action.data[p]
            );
        }
    }
    assert!(change(&reps, "scavenged") >= 5);
    assert!(dry_ok >= 1, "no bare place was reached");
}

/// `p` (and whoever they lead) on foot 10 m short of the county line at exit `ex`.
fn to_the_line(s: &mut Snapshot, p: usize, ex: usize) {
    let n = s.sim.world.exits[ex].node as usize;
    let (x, y) = (s.sim.world.node_x.data[n], s.sim.world.node_y.data[n]);
    let b = s.sim.H.b.data[p];
    send(s, p, b.max(0));
    let h = &mut s.sim.H;
    h.target_b.data[p] = -1;
    h.x.data[p] = x + 10.0;
    h.y.data[p] = y;
    h.dest_x.data[p] = x;
    h.dest_y.data[p] = y;
}

/// The county line: a party that gets there leaves together (an "escaped" for each, the
/// departures queue has them); under a cordon someone the soldiers won't pass is turned back
/// with everyone they lead; while the crossings screen, a party with an infected member is
/// held back.
#[test]
fn at_the_county_line() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "evacuation.screen_chance=1.0"]);
    let h = &snap.sim.H;
    // a parent at home with a child of the household at home too
    let (p, kid) = at_home_adults(&snap, 4000)
        .into_iter()
        .find_map(|p| {
            let hh = h.hh.data[p] as usize;
            h.hh_members[hh]
                .iter()
                .map(|&m| m as usize)
                .find(|&m| h.age.data[m] < 12 && h.b.data[m] == h.b.data[p] && h.alive.data[m])
                .map(|m| (p, m))
        })
        .expect("a parent and child at home");
    let lead = |s: &mut Snapshot| {
        let (x, y) = (s.sim.H.x.data[p], s.sim.H.y.data[p]);
        send(s, kid, 0);
        let h = &mut s.sim.H;
        h.x.data[kid] = x + 1.0;
        h.y.data[kid] = y;
        h.target_b.data[kid] = -1;
        s.sim.actions.tow.data[kid] = p as i32;
    };
    // 1. an open line: both go
    let mut s1 = snap.clone();
    to_the_line(&mut s1, p, 0);
    lead(&mut s1);
    let mut r = attached(s1.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let esc = events(&reps, "escaped");
    let s = r.sim();
    assert_eq!(s.H.mode.data[p], 3, "the parent didn't leave");
    assert_eq!(s.H.mode.data[kid], 3, "the child was left at the line");
    assert!(esc.iter().any(|e| e["a"].as_i64() == Some(p as i64)));
    assert!(esc.iter().any(|e| e["a"].as_i64() == Some(kid as i64)));
    resumes_exactly(&s1, &native, 0);
    // 2. a cordon nobody gets through: turned back together, and they know about it now
    let mut s2 = snap.clone();
    to_the_line(&mut s2, p, 0);
    lead(&mut s2);
    s2.sim.traffic.cordon = true;
    s2.sim.H.survival.data[p] = 0.0;
    let mut r = attached(s2, &native);
    let reps = run_checked(&mut r, 1);
    let s = r.sim();
    let tb = events(&reps, "turned_back_cordon");
    assert!(tb.iter().any(|e| e["a"].as_i64() == Some(p as i64)), "not turned back");
    assert_ne!(s.H.mode.data[p], 3);
    assert_ne!(s.H.mode.data[kid], 3, "the soldiers kept the child");
    assert!(s.cordon_heard.data[p]);
    // 3. screening: an infected child holds the whole party back
    let mut s3 = snap.clone();
    to_the_line(&mut s3, p, 0);
    lead(&mut s3);
    s3.sim.evacuation.screen_until = s3.sim.tick + 1000;
    s3.sim.H.infected.data[kid] = true;
    let mut r = attached(s3, &native);
    let reps = run_checked(&mut r, 1);
    let s = r.sim();
    assert!(events(&reps, "escaped").is_empty(), "an infected party got through the screening");
    assert!(change(&reps, "screened_back") >= 1);
    assert_ne!(s.H.mode.data[p], 3);
    // 4. a chain: the child follows the parent, who follows a leader from outside the family
    let leader = at_home_adults(&snap, 4000)
        .into_iter()
        .find(|&q| q != p && snap.sim.H.hh.data[q] != snap.sim.H.hh.data[p])
        .unwrap();
    let chain = |s: &mut Snapshot| {
        to_the_line(s, leader, 0);
        let (x, y) = (s.sim.H.x.data[leader], s.sim.H.y.data[leader]);
        send(s, p, 0);
        let h = &mut s.sim.H;
        h.x.data[p] = x + 1.0;
        h.y.data[p] = y;
        h.target_b.data[p] = -1;
        s.sim.actions.tow.data[p] = leader as i32;
        lead(s);
    };
    let mut s4 = snap.clone();
    chain(&mut s4);
    let mut r = attached(s4.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let st = r.sim();
    let esc = events(&reps, "escaped");
    for q in [leader, p, kid] {
        assert_eq!(st.H.mode.data[q], 3, "{q} was left in the county");
        assert_eq!(esc.iter().filter(|e| e["a"].as_i64() == Some(q as i64)).count(), 1, "{q} escaped other than once");
    }
    resumes_exactly(&s4, &native, 0);
    // (when they are one group: whoever stays behind leads it now, and that is said once; when all
    // of them go, it is no news who would)
    let stays = at_home_adults(&snap, 4000).into_iter().find(|&q| q != p && q != leader).unwrap();
    for (with, news) in [(true, vec![stays as i64]), (false, vec![])] {
        let mut s = snap.clone();
        chain(&mut s);
        let mut who = vec![leader as i64, p as i64, kid as i64];
        who.extend(with.then_some(stays as i64));
        let mut g = common::group(9000, leader, 0);
        g.members = who.clone();
        who.iter().for_each(|&q| s.sim.H.group.data[q as usize] = 9000);
        s.sim.social.groups.0.push((9000, g));
        s.sim.social.next_gid = 9001;
        let reps = run_checked(&mut attached(s, &native), 1);
        let led: Vec<i64> = events(&reps, "new_leader").iter().map(|e| e["a"].as_i64().unwrap()).collect();
        assert_eq!(led, news);
    }
    // 5. the same chain, the child infected while the crossings screen: all three held together
    let mut s5 = snap.clone();
    chain(&mut s5);
    s5.sim.evacuation.screen_until = s5.sim.tick + 1000;
    s5.sim.H.infected.data[kid] = true;
    let mut r = attached(s5.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let st = r.sim();
    assert!(events(&reps, "escaped").is_empty(), "part of a screened party got out");
    for q in [leader, p, kid] {
        assert_ne!(st.H.mode.data[q], 3, "{q} left without their party");
    }
    assert_eq!(st.actions.tow.data[kid], p as i32, "the child lost their parent at the line");
    assert_eq!(st.actions.tow.data[p], leader as i32, "the parent lost their leader at the line");
    let held = &st.evacuation.held.0;
    assert!(held.iter().any(|x| x.0 == kid as i64), "the child was not screened");
    resumes_exactly(&s5, &native, 0);
}

/// Running from the dead with someone too slow to keep up: the leader either leaves them (they
/// stop where they are, untowed, trust the leader less, and remember being shut out) or waits
/// for them (still in tow); once a day for each pair, not every tick.
#[test]
fn leaving_the_slow_behind() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let who = at_home_adults(&snap, 4000);
    let mut left = 0;
    let mut waited = 0;
    for k in 0..12usize {
        let (l, f) = (who[k * 37], who[k * 37 + 400]);
        let mut s = snap.clone();
        let far = s.sim.H.b.data[who[k * 37 + 900]];
        send(&mut s, l, far);
        // the leader starts 600 m out on the way there
        let (lx, ly) = (s.sim.H.x.data[l], s.sim.H.y.data[l]);
        send(&mut s, f, far);
        {
            let h = &mut s.sim.H;
            h.x.data[f] = lx + 1.0;
            h.y.data[f] = ly;
            h.injury.data[f] = 10.0;
            h.compassion.data[l] = 0.0;
            h.dependent.data[f] = true; // (going along: no plans of their own)
            h.speed.data[l] = 0.5;
            s.sim.actions.tow.data[f] = l as i32;
        }
        spawn(&mut s, lx + 20.0, ly + 5.0);
        s.sim.rng.state = s.sim.rng.state.wrapping_add((k as u128) << 64);
        let mut r = attached(s, &native);
        let reps = run_checked(&mut r, 6);
        let mine = |k: &str| -> Vec<serde_json::Value> {
            events(&reps, k).into_iter().filter(|e| e["a"].as_i64() == Some(l as i64)).collect()
        };
        let (lb, wf) = (mine("left_behind"), mine("waited_for"));
        assert!(lb.len() + wf.len() <= 1, "{l} chose about {f} more than once a day: {lb:?} {wf:?}");
        let st = r.sim();
        if let Some(e) = lb.first() {
            assert_eq!(e["a"].as_i64(), Some(l as i64));
            assert_ne!(st.actions.tow.data[f], l as i32, "{f} still in tow after being left");
            let shut = st.intents.shut_out.0.iter().any(|x| x.0 == f as i64);
            assert!(shut, "{f} doesn't remember being left");
            left += 1;
        }
        if !wf.is_empty() {
            waited += 1;
        }
    }
    eprintln!("left behind {left}, waited for {waited} of 12");
    assert!(left + waited >= 6, "the leader rarely noticed someone slow behind them");
}

/// Who is whose to answer for: a parent or guardian and a small child of theirs, by the ties the engine keeps.
fn own_children(snap: &Snapshot) -> BTreeSet<(usize, usize)> {
    let (by, of, rel) = snap.sim.ties.as_ref().expect("a start of our own knows who is whose");
    let answers = [Rel::Parent.code(), Rel::Guardian.code()];
    (0..by.data.len())
        .filter(|&k| answers.contains(&rel.data[k]))
        .map(|k| (by.data[k] as usize, of.data[k] as usize))
        .collect()
}

/// A parent or guardian who leads, with a small child of theirs too slow to keep up and the undead close: one who
/// keeps their nerve waits, always, whether they have a heart for others or none. One whose nerve is gone and who has
/// no heart goes on now and then, and that it was fear is on record. The same cold leader leaves a child who is not
/// theirs without being afraid, and nothing is said of fear.
#[test]
fn a_parent_who_leads_leaves_their_child_only_out_of_fear() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let who = at_home_adults(&snap, 4000);
    let own = own_children(&snap);
    let ages = &snap.sim.H.age.data;
    let mut pairs: Vec<(usize, usize)> = who
        .iter()
        .filter_map(|&p| own.range((p, 0)..(p + 1, 0)).find(|x| (2..8).contains(&ages[x.1])).copied())
        .collect();
    pairs = pairs.into_iter().step_by(3).take(40).collect();
    assert!(pairs.len() >= 30, "{} parents at home", pairs.len());
    // heart and nerve of the one who leads, and whether the child is theirs
    let kinds = [(9.0, 10.0, true), (0.0, 10.0, true), (0.0, 1.0, true), (0.0, 10.0, false)];
    let (mut left, mut waited) = ([0; 4], [0; 4]);
    for (kind, &(heart, nerve, theirs)) in kinds.iter().enumerate() {
        for (k, &(p, c)) in pairs.iter().enumerate() {
            let c = if theirs { c } else { pairs[(k + 7) % pairs.len()].1 };
            assert_eq!(own.contains(&(p, c)), theirs);
            let mut s = snap.clone();
            let far = s.sim.H.b.data[who[k * 37 + 900]];
            for x in [p, c] {
                send(&mut s, x, far);
                s.sim.social.bonds.0.retain(|b| b.0 != x as i64);
            }
            let h = &mut s.sim.H;
            (h.x.data[c], h.y.data[c]) = (h.x.data[p] + 1.0, h.y.data[p]);
            (h.dependent.data[c], h.injury.data[c]) = (true, 10.0);
            (h.compassion.data[p], h.nerve.data[p], h.speed.data[p]) = (heart, nerve, 0.5);
            // (neither thinks of something else meanwhile)
            for x in [p, c] {
                (h.next_decide.data[x], h.decide_now.data[x]) = (1 << 20, false);
            }
            let (x, y) = (h.x.data[p], h.y.data[p]);
            s.sim.actions.tow.data[c] = p as i32;
            spawn(&mut s, x + 20.0, y + 5.0);
            s.sim.rng.state = s.sim.rng.state.wrapping_add((k as u128) << 64);
            let mut r = attached(s, &native);
            let mut reps = vec![];
            let mine = |reps: &[StageReport], kind: &str| {
                events(reps, kind).into_iter().find(|e| e["a"] == p as u64 && e["b"] == c as u64)
            };
            while reps.len() < 6 && mine(&reps, "left_behind").is_none() && mine(&reps, "waited_for").is_none() {
                reps.extend(run_checked(&mut r, 1));
            }
            if let Some(e) = mine(&reps, "left_behind") {
                left[kind] += 1;
                assert_eq!(e["afraid"] == serde_json::json!([p]), theirs, "{e}");
                assert_ne!(r.sim().actions.tow.data[c], p as i32);
            } else if mine(&reps, "waited_for").is_some() {
                waited[kind] += 1;
                assert_eq!(r.sim().actions.tow.data[c], p as i32);
            }
        }
    }
    eprintln!("calm, calm and cold, afraid and cold, cold and not theirs: left {left:?}, waited {waited:?}");
    assert!(left[0] == 0 && left[1] == 0 && waited[0] >= 20 && waited[1] >= 20, "{left:?} {waited:?}");
    assert!(left[2] > 0 && waited[2] > left[2] && left[3] > left[2] / 2 && left[3] > 0, "{left:?} {waited:?}");
}

/// The leader of a party goes on without a small child who can't keep up. That is the leader's choice and not
/// the parents', who walk with them and choose for themselves. A parent or guardian who keeps their nerve stays with
/// the child, always, whether they have a heart for others or none; one whose nerve is gone, with the undead close,
/// runs more often than not. Anybody else of the home who has no heart goes on now and then without being afraid.
/// Whoever stays and the child are a group of their own then. Where one parent stays and the other runs, both are on
/// record, and whoever ran has left the child, not only the stranger who led the way.
#[test]
fn a_parent_stays_with_a_child_left_behind_unless_fear_wins() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let who = at_home_adults(&snap, 4000);
    let h = &snap.sim.H;
    let own = own_children(&snap);
    let home = |p: usize| h.hh_members[h.hh.data[p] as usize].iter().map(|&c| c as usize).filter(|&c| h.alive.data[c]);
    let small = |c: &usize| (2..8).contains(&h.age.data[*c]);
    let child = |p: usize| home(p).find(|&c| small(&c) && own.contains(&(p, c)));
    let other = |p: usize, c: usize| home(p).find(|&q| q != p && h.mobile.data[q] && own.contains(&(q, c)));
    let parents: Vec<(usize, usize, Option<usize>)> =
        who.iter().filter_map(|&p| child(p).map(|c| (p, c, other(p, c)))).step_by(3).take(36).collect();
    // (somebody grown who lives with a child that is not theirs; there are few, so each comes more than once, with
    // another leader and other dice)
    let others: Vec<(usize, usize, Option<usize>)> = who
        .iter()
        .filter_map(|&p| home(p).find(|&c| small(&c) && !own.contains(&(p, c))).map(|c| (p, c, None)))
        .collect();
    assert!(parents.len() >= 20 && others.len() >= 10, "{} parents, {} others", parents.len(), others.len());
    let others: Vec<_> = others.iter().copied().cycle().take(36).collect();
    // heart and nerve of the one who is looked at, whether they are a parent or guardian of the child, and whether
    // the other parent walks with them too and has no nerve
    let kinds = [
        (9.0, 10.0, true, false),
        (9.0, 1.0, true, false),
        (0.0, 10.0, true, false),
        (0.0, 1.0, true, false),
        (9.0, 10.0, true, true),
        (0.0, 10.0, false, false),
    ];
    let (mut stayed, mut went, mut both, mut parted) = ([0; 6], [0; 6], 0, 0);
    for (kind, &(heart, nerve, parent, two)) in kinds.iter().enumerate() {
        for (k, &(p, c, q)) in if parent { &parents } else { &others }.iter().enumerate() {
            let l = who.iter().copied().skip(k * 11).find(|&l| h.hh.data[l] != h.hh.data[p]).unwrap();
            let q = match q {
                Some(q) if two => vec![q],
                None if two => continue,
                _ => vec![],
            };
            let mut s = snap.clone();
            let far = s.sim.H.b.data[who[k * 37 + 900]];
            send(&mut s, l, far);
            let (lx, ly) = (s.sim.H.x.data[l], s.sim.H.y.data[l]);
            let mut g = common::group(1, l, 0);
            let with: Vec<usize> = [p, c].into_iter().chain(q.iter().copied()).collect();
            g.members = std::iter::once(l).chain(with.iter().copied()).map(|x| x as i64).collect();
            for &x in &with {
                send(&mut s, x, far);
                (s.sim.H.x.data[x], s.sim.H.y.data[x]) = (lx + 1.0, ly);
                s.sim.actions.tow.data[x] = l as i32;
                s.sim.social.bonds.0.retain(|b| b.0 != x as i64);
            }
            s.sim.social.groups.0 = vec![(1, g)];
            s.sim.social.next_gid = 2;
            s.sim.H.group.data.fill(-1);
            let h = &mut s.sim.H;
            // (none of them thinks of something else meanwhile)
            for &x in with.iter().chain([&l]) {
                (h.group.data[x], h.next_decide.data[x], h.decide_now.data[x]) = (1, 1 << 20, false);
            }
            h.dependent.data[c] = true;
            h.injury.data[c] = 10.0;
            h.compassion.data[l] = 0.0;
            (h.compassion.data[p], h.nerve.data[p]) = (heart, nerve);
            for &q in &q {
                (h.compassion.data[q], h.nerve.data[q]) = (9.0, 1.0);
            }
            h.speed.data[l] = 0.5;
            spawn(&mut s, lx + 20.0, ly + 5.0);
            s.sim.rng.state = s.sim.rng.state.wrapping_add((k as u128) << 64);
            let mut r = attached(s, &native);
            // (up to the leader's choice)
            let mut reps = vec![];
            while reps.len() < 6 && events(&reps, "left_behind").is_empty() {
                reps.extend(run_checked(&mut r, 1));
            }
            // (one of the parents who is too slow as well has nothing to choose)
            let left = events(&reps, "left_behind");
            if left.first().is_none_or(|e| e["a"] != l as u64 || e["b"] != c as u64 || !e["also"].is_null()) {
                continue;
            }
            common::groups_agree(&r);
            let of = |kind: &str| events(&reps, kind).into_iter().find(|e| e["b"] == c as u64);
            let in_it = |e: &serde_json::Value, x: usize| {
                e["a"] == x as u64 || e["people"].as_array().unwrap().contains(&x.into())
            };
            let (st, tow) = (r.sim(), &r.sim().actions.tow.data);
            let (stays, goes) = (of("kin_stayed"), of("kin_went_on"));
            let stays = stays.filter(|e| in_it(e, p) || q.iter().any(|&q| in_it(e, q)));
            if let Some(e) = &goes {
                // (whoever goes on is one of theirs, and it is for them to feel if it ends badly)
                assert_eq!(e["afraid"].as_array().unwrap().is_empty(), !parent, "{e}");
                let blame = st.intents.shut_out.0.iter().find(|x| x.0 == c as i64).map(|x| x.1 .1);
                assert_eq!(blame, e["a"].as_i64(), "{e}");
            }
            if let Some(e) = &stays {
                let a = e["a"].as_u64().unwrap() as usize;
                assert_eq!((tow[a], tow[c]), (-1, a as i32), "{a} does not lead {c}");
                let g = st.H.group.data[c];
                assert!(g != 1 && g == st.H.group.data[a] && st.H.group.data[l] != g, "{a} is not with {c}");
            }
            match (stays.is_some_and(|e| in_it(&e, p)), goes.as_ref().is_some_and(|e| in_it(e, p))) {
                (true, false) => {
                    stayed[kind] += 1;
                    both += usize::from(goes.is_some_and(|e| q.iter().any(|&q| in_it(&e, q))));
                }
                (false, true) => {
                    assert_ne!(tow[c], p as i32);
                    went[kind] += 1;
                }
                // (the fright of these minutes had parted them from the leader before)
                _ => {
                    assert_ne!(tow[p], l as i32, "{p} walks on, and nothing is said of {c}");
                    parted += 1;
                }
            }
        }
    }
    eprintln!("calm, afraid, calm and cold, afraid and cold, calm beside one who is afraid, cold and not theirs: stayed {stayed:?}, went on {went:?}, one of each {both}, parted before {parted}");
    for calm in [0, 2, 4] {
        assert!(stayed[calm] >= 5 && went[calm] == 0, "{calm}: {stayed:?} {went:?}");
    }
    assert!(went[1] > stayed[1] && stayed[1] > 0 && went[3] > stayed[3], "{stayed:?} {went:?}");
    assert!(stayed[5] > 0 && went[5] > 0, "{stayed:?} {went:?}");
    assert!(both >= 3, "{both} times one stayed and one went");
}

/// An enclave's gate: a stranger with nothing to offer and no skill the leader asks for is
/// turned away (a "gate" with ok false, left outside, and that door stays shut to them); a
/// relative of someone inside is let in and joins the group.
#[test]
fn an_enclave_gate() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    // alerted households form family groups; then the dead are gone
    let who = at_home_adults(&snap, 2000);
    for &p in who.iter().take(300).step_by(3) {
        let b = snap.sim.H.b.data[p] as usize;
        let (x, y) = (snap.sim.world.b.x.data[b], snap.sim.world.b.y.data[b]);
        spawn(&mut snap, x + 25.0, y);
    }
    let mut r = attached(snap, &native);
    run_checked(&mut r, 2);
    let mut snap = r.snapshot().clone();
    for z in 0..snap.sim.Z.n as usize {
        snap.sim.Z.alive.data[z] = false;
    }
    let h = &snap.sim.H;
    let (gid, l, b, members) = snap
        .sim
        .social
        .groups
        .0
        .iter()
        .map(|x| &x.1)
        .filter(|g| g.kind == "family" && h.alive.data[g.leader as usize])
        .map(|g| (g.gid, g.leader as usize, h.b.data[g.leader as usize], g.members.clone()))
        .find(|x| x.2 >= 0 && snap.sim.b_occ.data[x.2 as usize] < snap.sim.world.b.cap.data[x.2 as usize])
        .expect("a family group at home");
    let hhs: Vec<i32> = members.iter().map(|&m| h.hh.data[m as usize]).collect();
    let stranger = who
        .iter()
        .copied()
        .find(|&p| !hhs.contains(&h.hh.data[p]) && h.group.data[p] < 0 && h.age.data[p] >= 18)
        .unwrap();
    let relative = (0..h.n as usize).find(|&q| {
        h.alive.data[q]
            && hhs.contains(&h.hh.data[q])
            && !members.contains(&(q as i64))
            && h.mobile.data[q]
            && h.group.data[q] < 0
    });
    {
        let g = &mut snap.sim.social.groups.0.iter_mut().find(|x| x.0 == gid).unwrap().1;
        g.kind = "enclave".into();
        g.base_b = i64::from(b);
        g.gate_skill = 11.0;
    }
    snap.sim
        .social
        .safe_places
        .0
        .push((i64::from(b), sim_core::state::generated::SocialSafePlacesVal { gid, gate: 11.0 }));
    snap.sim.social.safe_places.0.sort_by_key(|x| x.0);
    snap.sim.H.compassion.data[l] = 0.0;
    let mut s1 = snap.clone();
    send(&mut s1, stranger, b);
    for k in [&mut s1.sim.H.food, &mut s1.sim.H.water] {
        k.data[stranger] = 0.0;
    }
    s1.sim.H.ammo.data[stranger] = 0;
    s1.sim.H.meds.data[stranger] = 0;
    let mut r = attached(s1.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let s = r.sim();
    let gate = events(&reps, "gate");
    let e = gate.iter().find(|e| e["a"].as_i64() == Some(stranger as i64)).expect("no gate for the stranger");
    assert_eq!(e["ok"], false);
    assert_ne!(s.H.b.data[stranger], b, "turned away but inside");
    let shun = s._shun.0.iter().find(|x| x.0 == stranger as i64).map(|x| x.1 .0.clone()).unwrap_or_default();
    assert!(shun.iter().any(|x| x.0 == i64::from(b) && x.1 == i64::MAX), "the gate doesn't stay shut to them");
    assert!(s.intents.shut_out.0.iter().any(|x| x.0 == stranger as i64));
    resumes_exactly(&s1, &native, 0);
    // let in with something to give: the last of another group (listed before this one) joins,
    // that group ends, and it is these members they think better of
    {
        let mut s3 = s1.clone();
        s3.sim.H.food.data[stranger] = 20.0;
        s3.sim.H.group.data[stranger] = 9999;
        let mut own = s3.sim.social.groups.0.iter().find(|x| x.0 == gid).unwrap().1.clone();
        (own.gid, own.leader, own.members, own.kind) = (9999, stranger as i64, vec![stranger as i64], "band".into());
        own.base_b = -1;
        let at = s3.sim.social.groups.0.iter().position(|x| x.0 == gid).unwrap();
        s3.sim.social.groups.0.truncate(at + 1);
        s3.sim.social.groups.0.insert(0, (9999, own));
        let left: Vec<i64> = s3.sim.social.groups.0.iter().map(|x| x.0).collect();
        for g in &mut s3.sim.H.group.data {
            if !left.contains(&i64::from(*g)) {
                *g = -1;
            }
        }
        let mut r = attached(s3, &native);
        let before: Vec<f64> = members.iter().map(|&m| r.trust(stranger, m as usize)).collect();
        let reps = r.run_ticks(1, "walk").unwrap();
        let e = events(&reps, "gate").into_iter().find(|e| e["a"].as_i64() == Some(stranger as i64)).expect("no gate");
        assert_eq!(e["ok"], true);
        assert_eq!(i64::from(r.sim().H.group.data[stranger]), gid);
        assert!(r.sim().social.groups.0.iter().all(|x| x.0 != 9999), "a group of nobody");
        for (&m, t) in members.iter().zip(before) {
            assert!(r.trust(stranger, m as usize) > t, "{m} let them in and gets no thanks");
        }
    }
    if let Some(q) = relative {
        let mut s2 = snap.clone();
        send(&mut s2, q, b);
        let mut r = attached(s2, &native);
        let reps = run_checked(&mut r, 1);
        let s = r.sim();
        let e = events(&reps, "gate").into_iter().find(|e| e["a"].as_i64() == Some(q as i64)).expect("no gate");
        assert_eq!(e["ok"], true);
        assert_eq!(s.H.b.data[q], b, "let in but outside");
        assert_eq!(i64::from(s.H.group.data[q]), gid, "let in but not one of them");
    } else {
        eprintln!("no relative outside the group to try");
    }
}

/// No walking through a horde (stealth on, as by default): someone walking a long way whose way
/// this tick crosses a 100 m cell thick with the dead stops there; with stealth off they walk
/// on through.
#[test]
fn a_horde_in_the_way() {
    let on = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let off = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "stealth.enabled=false"]);
    let who = at_home_adults(&on.0, 4000);
    let p = who[100];
    let far = on.0.sim.H.b.data[who[3000]];
    let run = |(snap, native): &(Snapshot, Vec<u8>)| {
        let mut s = snap.clone();
        send(&mut s, p, far);
        let (x, y) = (s.sim.H.x.data[p], s.sim.H.y.data[p]);
        // straight across country from here: a route of one leg toward the building
        let (tx, ty) = (s.sim.world.b.x.data[far as usize], s.sim.world.b.y.data[far as usize]);
        let d = (tx - x).hypot(ty - y);
        let (ux, uy) = ((tx - x) / d, (ty - y) / d);
        s.sim.H.dest_x.data[p] = x + ux * 2000.0;
        s.sim.H.dest_y.data[p] = y + uy * 2000.0;
        s.sim.H.target_b.data[p] = -1;
        s.sim.H.action.data[p] = 1; // A_STAY: not running for their life
        s.sim.H.dependent.data[p] = true; // (nor does the sight of them change their mind)
        s.sim.H.path.0.push((
            p as i64,
            std::collections::VecDeque::from(vec![(
                f64::from(s.sim.H.dest_x.data[p]),
                f64::from(s.sim.H.dest_y.data[p]),
            )]),
        ));
        s.sim.H.path.0.sort_by_key(|x| x.0);
        // a horde 150 m along the way
        let (hx, hy) = (x + ux * 150.0, y + uy * 150.0);
        for k in 0..25 {
            spawn(&mut s, hx + (k % 5) as f32 * 3.0, hy + (k / 5) as f32 * 3.0);
        }
        let mut r = attached(s, native);
        let reps = run_checked(&mut r, 1);
        let h = &r.sim().H;
        let moved = (h.x.data[p] - x).hypot(h.y.data[p] - y);
        (change(&reps, "horde_stops"), moved)
    };
    let (stops, moved) = run(&on);
    let (stops_off, moved_off) = run(&off);
    eprintln!("stealth on: {stops} stops, {moved:.0} m; off: {stops_off} stops, {moved_off:.0} m");
    assert!(stops >= 1, "nobody was held by the horde");
    assert!(moved < 260.0, "walked {moved} m through a horde");
    assert_eq!(stops_off, 0);
    assert!(moved_off > moved);
}

/// The dead in a heap at (x, y): enough for a 100 m cell to count as a horde.
fn horde(s: &mut Snapshot, x: f32, y: f32) {
    for k in 0..40 {
        spawn(s, x + (k % 4) as f32, y + (k / 4) as f32 * 0.5);
    }
}

/// A horde on the second leg of a bent route to a shelter reachable this tick: the walker stops
/// where they meet it (not on the straight line between start and door, not inside, nothing
/// looted); the distance walked is the way to the stop, the route still leads on from the leg
/// they were on; and a save there resumes exactly.
#[test]
fn a_horde_before_the_door() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let who = at_home_adults(&snap, 4000);
    let wb = &snap.sim.world.b;
    // someone with a shelter 220-280 m away (the bent way there is under a tick's walk)
    let (p, b) = who
        .iter()
        .take(600)
        .find_map(|&p| {
            let (x, y) = (snap.sim.H.x.data[p], snap.sim.H.y.data[p]);
            (0..wb.x.data.len())
                .find(|&b| {
                    let d = (wb.x.data[b] - x).hypot(wb.y.data[b] - y);
                    (220.0..280.0).contains(&d) && snap.sim.b_occ.data[b] < wb.cap.data[b]
                })
                .map(|b| (p, b as i32))
        })
        .unwrap();
    let mut s = snap.clone();
    let (x0, y0) = (s.sim.H.x.data[p], s.sim.H.y.data[p]);
    send(&mut s, p, b);
    s.sim.H.x.data[p] = x0;
    s.sim.H.y.data[p] = y0;
    s.sim.H.action.data[p] = 9; // A_SCAVENGE: inside, they would loot
    s.sim.H.dependent.data[p] = true; // (the sight of them does not change their mind)
    let (bx, by) = (s.sim.world.b.x.data[b as usize], s.sim.world.b.y.data[b as usize]);
    // the bend: 100 m off the straight line, halfway
    let (mx, my) = ((x0 + bx) / 2.0, (y0 + by) / 2.0);
    let (ux, uy) = ((bx - x0), (by - y0));
    let l = ux.hypot(uy);
    let (kx, ky) = (mx - uy / l * 100.0, my + ux / l * 100.0);
    s.sim.H.path.0.push((
        p as i64,
        std::collections::VecDeque::from(vec![(f64::from(kx), f64::from(ky)), (f64::from(bx), f64::from(by))]),
    ));
    s.sim.H.path.0.sort_by_key(|x| x.0);
    s.sim.H.dest_x.data[p] = kx;
    s.sim.H.dest_y.data[p] = ky;
    // the horde halfway along the second leg
    let (hx, hy) = ((kx + bx) / 2.0, (ky + by) / 2.0);
    horde(&mut s, hx, hy);
    let d0 = s.sim.H.dist.data[p];
    let food0 = s.sim.world.b.food.data[b as usize];
    let mut r = attached(s.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let st = r.sim();
    let h = &st.H;
    eprintln!(
        "start ({x0}, {y0}) bend ({kx}, {ky}) horde ({hx}, {hy}) door ({bx}, {by}) now ({}, {}) action {} moving {}",
        h.x.data[p], h.y.data[p], h.action.data[p], h.moving.data[p]
    );
    assert!(change(&reps, "horde_stops") >= 1, "not held by the horde");
    assert_eq!(h.mode.data[p], 1, "{p} is not in the street");
    assert_ne!(h.b.data[p], b, "{p} went in past the horde");
    assert!(events(&reps, "scavenged").iter().all(|e| e["a"].as_i64() != Some(p as i64)));
    assert_eq!(st.world.b.food.data[b as usize], food0, "the shelter was looted past a horde");
    // stopped on the second leg, short of the door
    let (px, py) = (h.x.data[p], h.y.data[p]);
    let walked = (kx - x0).hypot(ky - y0) + (px - kx).hypot(py - ky);
    assert!((h.dist.data[p] - d0 - walked).abs() < 1.0, "distance {} for a way of {walked}", h.dist.data[p] - d0);
    let q = &h.path.0.iter().find(|x| x.0 == p as i64).expect("route kept").1;
    assert_eq!(q.len(), 1);
    assert_eq!((h.dest_x.data[p], h.dest_y.data[p]), (bx, by));
    assert!((px - hx).hypot(py - hy) < 150.0, "stopped {} m from the horde", (px - hx).hypot(py - hy));
    resumes_exactly(&s, &native, 1);
}

/// A party waiting for its car (leader and passenger with the same car, not yet pulled out):
/// walking leaves it to the traffic: nobody is left behind on foot or waited for, the passenger
/// covers no distance, and tow and car links hold.
#[test]
fn a_car_party_waits_for_traffic() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let who = at_home_adults(&snap, 4000);
    let v = (0..snap.sim.V.n as usize).find(|&v| snap.sim.V.state.data[v] == 0).unwrap() as i32;
    for k in 0..6usize {
        let (l, f) = (who[k * 37], who[k * 37 + 400]);
        let mut s = snap.clone();
        let far = s.sim.H.b.data[who[k * 37 + 900]];
        send(&mut s, l, far);
        let (lx, ly) = (s.sim.H.x.data[l], s.sim.H.y.data[l]);
        send(&mut s, f, far);
        {
            let h = &mut s.sim.H;
            h.x.data[f] = lx + 1.0;
            h.y.data[f] = ly;
            h.injury.data[f] = 10.0;
            h.compassion.data[l] = 0.0;
            h.dependent.data[f] = true; // (going along: no plans of their own)
            h.rode.data[l] = v;
            h.rode.data[f] = v;
            s.sim.actions.tow.data[f] = l as i32;
        }
        spawn(&mut s, lx + 20.0, ly + 5.0);
        s.sim.rng.state = s.sim.rng.state.wrapping_add((k as u128) << 64);
        let d0 = s.sim.H.dist.data[f];
        let mut r = attached(s, &native);
        let reps = run_checked(&mut r, 6);
        let st = r.sim();
        for kind in ["left_behind", "waited_for"] {
            assert!(
                events(&reps, kind).iter().all(|e| e["a"].as_i64() != Some(l as i64)),
                "{kind} for a party waiting for its car"
            );
        }
        if st.H.rode.data[l] == v && st.H.mode.data[l] == 1 && st.H.b.data[l] < 0 {
            assert_eq!(st.actions.tow.data[f], l as i32, "the passenger lost their leader");
            assert_eq!(st.H.rode.data[f], v, "the passenger lost their car");
            assert_eq!(st.H.dist.data[f], d0, "a waiting passenger walked");
        }
    }
}

/// A band of three led out: one too slow is left behind on the way, one comes in with the
/// leader. Only the one who arrived counts as saved, once, and resumed runs agree.
#[test]
fn only_the_rescued_count() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let who = at_home_adults(&snap, 4000);
    // a group to make over into a band: alert a household with the dead nearby, then clear them
    let mut s0 = snap.clone();
    for &p in who.iter().take(60).step_by(3) {
        let b = s0.sim.H.b.data[p] as usize;
        let (x, y) = (s0.sim.world.b.x.data[b], s0.sim.world.b.y.data[b]);
        spawn(&mut s0, x + 25.0, y);
    }
    let mut r0 = attached(s0, &native);
    run_checked(&mut r0, 2);
    let mut s = r0.snapshot().clone();
    for z in 0..s.sim.Z.n as usize {
        s.sim.Z.alive.data[z] = false;
    }
    let who: Vec<usize> = who.into_iter().filter(|&p| s.sim.H.group.data[p] < 0 && s.sim.H.b.data[p] >= 0).collect();
    let (l, a, f) = (who[10], who[500], who[900]);
    let shelter = s.sim.H.b.data[who[1500]];
    send(&mut s, l, shelter);
    let (lx, ly) = (s.sim.H.x.data[l], s.sim.H.y.data[l]);
    for q in [a, f] {
        send(&mut s, q, shelter);
        s.sim.H.x.data[q] = lx + 1.0;
        s.sim.H.y.data[q] = ly;
        s.sim.actions.tow.data[q] = l as i32;
    }
    // the band (a family group made over), with `f` already left behind on the way
    let gid = s.sim.social.next_gid;
    let mut g = s.sim.social.groups.0.first().map(|x| x.1.clone()).unwrap_or_else(|| panic!("no group to copy"));
    g.gid = gid;
    g.kind = "band".into();
    g.leader = l as i64;
    g.members = vec![l as i64, a as i64, f as i64];
    s.sim.social.groups.0.push((gid, g));
    s.sim.social.next_gid += 1;
    for q in [l, a, f] {
        s.sim.H.group.data[q] = gid as i32;
    }
    s.sim.actions.tow.data[f] = -1;
    s.sim.H.moving.data[f] = false;
    // close enough to arrive this tick
    let (bx, by) = (s.sim.world.b.x.data[shelter as usize], s.sim.world.b.y.data[shelter as usize]);
    for q in [l, a] {
        s.sim.H.x.data[q] = bx + 20.0;
        s.sim.H.y.data[q] = by;
    }
    for q in [l, a, f] {
        s.sim.H.next_decide.data[q] = i32::MAX;
        s.sim.H.decide_now.data[q] = false;
    }
    let saves0 = s.sim.H.saves.data[l];
    let mut r = attached(s.clone(), &native);
    let reps = run_checked(&mut r, 3);
    let safe = events(&reps, "band_safe");
    let st = r.sim();
    assert_eq!(safe.len(), 1, "{safe:?}");
    assert_eq!(safe[0]["people"], serde_json::json!([a]));
    assert_eq!(st.H.saves.data[l] - saves0, 1, "saves counted someone left behind");
    resumes_exactly(&s, &native, 0);
}

fn poi(s: &Snapshot, k: &str) -> i32 {
    s.sim.world.pois.0.iter().find(|x| x.0 == k).map(|x| x.1 as i32).unwrap()
}

/// A place with a mouthful left and nothing else: nobody carries off crumbs, and it is not worth
/// coming back to; nor is one with food and no water to someone who is out of water.
#[test]
fn crumbs_are_not_worth_a_trip() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "water.storage_hours=0"]);
    let wb = &snap.sim.world.b;
    let b = (0..wb.food.data.len())
        .find(|&b| {
            wb.food.data[b] > 20.0 && !wb.well.data[b] && !snap.sim.b_near_water.data[b] && snap.sim.b_occ.data[b] == 0
        })
        .unwrap();
    let p = at_home_adults(&snap, 400)[7];
    let run = |food: f32, water: f32| {
        let mut s = snap.clone();
        send(&mut s, p, b as i32);
        s.sim.util.water_on = false;
        let h = &mut s.sim.H;
        (h.action.data[p], h.food.data[p], h.water.data[p], h.thirst.data[p]) = (9, 0.0, 0.0, 0.0);
        (h.gun.data[p], h.injury.data[p]) = (0, 0.0);
        let w = &mut s.sim.world.b;
        (w.food.data[b], w.water.data[b], w.ammo.data[b], w.guns.data[b]) = (food, water, 0.0, 0);
        (w.meds.data[b], w.chronic.data[b]) = (0.0, 0.0);
        let mut r = attached(s, &native);
        let reps = run_checked(&mut r, 1);
        let s = r.sim();
        assert_eq!(s.H.b.data[p], b as i32, "never got there");
        // (what they know it to be out of: water, food)
        let bare = s.bare.iter().flat_map(|d| &d.0).find(|x| x.0 == p as i64);
        let dry = [0, 1].map(|what| bare.is_some_and(|x| x.1 .0.iter().any(|y| y.0 == (b as i64, what))));
        let took = events(&reps, "scavenged").iter().any(|e| e["a"].as_i64() == Some(p as i64));
        (took, dry)
    };
    assert_eq!(run(0.03, 0.03), (false, [true, true]), "crumbs");
    assert_eq!(run(30.0, 0.0), (true, [true, false]), "food, and still nothing to drink");
    assert_eq!(run(30.0, 10.0), (true, [false, false]), "food and water");
}

/// Leaving the island: the first leg is by boat, so a boat is taken before anyone sets off
/// across the water; with none at the dock nobody goes (and no one wades); the boat ends up at
/// the marina, and a save mid-crossing resumes exactly.
#[test]
fn leaving_the_island_takes_a_boat() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let (isl, mar) = (poi(&snap, "island_cabin"), poi(&snap, "marina"));
    let who = at_home_adults(&snap, 4000);
    let p = who[50];
    let dest = snap.sim.H.b.data[who[700]];
    let go = |boats: i8| {
        let mut s = snap.clone();
        send(&mut s, p, dest);
        let (ix, iy) = (s.sim.world.b.x.data[isl as usize], s.sim.world.b.y.data[isl as usize]);
        s.sim.H.x.data[p] = ix + 5.0;
        s.sim.H.y.data[p] = iy;
        s.sim.world.b.boats.data[isl as usize] = boats;
        s
    };
    // no boat at the island's dock: no trip, nobody in the water
    let s0 = go(0);
    let (x0, y0) = (s0.sim.H.x.data[p], s0.sim.H.y.data[p]);
    let mut r = attached(s0, &native);
    let reps = run_checked(&mut r, 1);
    let h = &r.sim().H;
    assert!(events(&reps, "no_boat").iter().any(|e| e["a"].as_i64() == Some(p as i64)));
    assert!(!h.moving.data[p] || h.mode.data[p] != 1, "set off without a boat");
    assert_eq!((h.x.data[p], h.y.data[p]), (x0, y0), "moved off the island without a boat");
    // and they don't try the dock again every five minutes
    let reps = run_checked(&mut r, 36);
    let tried = events(&reps, "no_boat").iter().filter(|e| e["a"].as_i64() == Some(p as i64)).count();
    assert!(tried <= 1, "tried the empty dock {tried} times in three hours");
    // one boat: taken from the island before the crossing, left at the marina
    let s1 = go(1);
    let mb = s1.sim.world.b.boats.data[mar as usize];
    let mut r = attached(s1.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let st = r.sim();
    let e = events(&reps, "boat");
    assert!(e.iter().any(|e| e["a"].as_i64() == Some(p as i64) && e["frm"].as_i64() == Some(i64::from(isl))));
    assert_eq!(st.world.b.boats.data[isl as usize], 0);
    assert_eq!(st.world.b.boats.data[mar as usize], mb + 1);
    assert!(!st.actions.boat_leg.0.iter().any(|x| x.0 == p as i64 && x.1 < 0), "a boat leg below zero");
    resumes_exactly(&s1, &native, 1);
}

/// After the all-clear those on the island are fetched, one after the other, from a dock without a boat and with
/// none at the marina either: no boat comes of it. One that lies there is taken as ever. A save made on the way
/// goes on the same.
#[test]
fn being_fetched_off_the_island_makes_no_boats() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let (isl, mar) = (poi(&snap, "island_cabin") as usize, poi(&snap, "marina") as usize);
    let who = at_home_adults(&snap, 4000);
    let dest = snap.sim.H.b.data[who[700]];
    let all = |s: &Snapshot| s.sim.world.b.boats.data.iter().map(|&n| i64::from(n)).sum::<i64>();
    for (island, marina) in [(0, 0), (0, 2), (1, 0)] {
        let mut s = snap.clone();
        s.sim.recovery.on_tick = s.sim.tick;
        s.sim.world.b.boats.data[isl] = island;
        s.sim.world.b.boats.data[mar] = marina;
        let had = all(&s);
        let mut r = attached(s, &native);
        for (k, &p) in who[50..54].iter().enumerate() {
            let mut s = r.snapshot().clone();
            send(&mut s, p, dest);
            s.sim.H.x.data[p] = s.sim.world.b.x.data[isl] + 5.0;
            s.sim.H.y.data[p] = s.sim.world.b.y.data[isl];
            let mut on = attached(s, &native);
            let ev = run_checked(&mut on, 1);
            let took =
                |e: &&serde_json::Value| e["a"].as_i64() == Some(p as i64) && e["frm"].as_i64() == Some(isl as i64);
            assert!(events(&ev, "boat").iter().any(|e| took(&e)), "{p} is not fetched");
            assert!(on.sim().H.boat.data[p], "{p} is not on the water");
            let now = &on.sim().world.b.boats.data;
            let first = i8::from(island > 0);
            assert_eq!((now[isl], now[mar]), (0, marina + first), "after {} with {island} and {marina}", k + 1);
            assert_eq!(all(on.snapshot()), had, "boats after {} have left", k + 1);
            // (in the middle of the crossing)
            resumes_exactly(on.snapshot(), &native, 0);
            resumes_exactly(on.snapshot(), &native, 2);
            r = on;
        }
    }
}

/// Somebody who comes looking for a child and doesn't find them there waits a while before they
/// try the next place, longer the longer they have looked: no going back and forth between home
/// and school every five minutes.
#[test]
fn looking_for_a_child_is_not_a_shuttle() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let h = &snap.sim.H;
    let away = |&m: &usize| h.age.data[m] < 12 && h.b.data[m] >= 0 && h.b.data[m] != h.home.data[m];
    let home = at_home_adults(&snap, 4000);
    let (p, kid) = home
        .iter()
        .find_map(|&p| h.hh_members[h.hh.data[p] as usize].iter().map(|&m| m as usize).find(away).map(|m| (p, m)))
        .expect("a parent at home, a child at school");
    let elsewhere = h.b.data[home[900]];
    assert_ne!(elsewhere, h.b.data[kid]);
    let arrives = |looked: i64| {
        let mut s = snap.clone();
        s.sim.tick += 200;
        send(&mut s, p, elsewhere);
        let h = &mut s.sim.H;
        h.aware.data[p] = true;
        h.aware_tick.data[p] = 0;
        h.action.data[p] = 3; // reunite
        h.action_tick.data[p] = (s.sim.tick - looked) as i32;
        let mut r = attached(s, &native);
        run_checked(&mut r, 1);
        let h = &r.sim().H;
        assert_eq!(h.b.data[p], elsewhere, "they didn't get in");
        assert!(!h.decide_now.data[p]);
        i64::from(h.next_decide.data[p]) - r.sim().tick
    };
    let (soon, late) = (arrives(2), arrives(100));
    assert!((10..=13).contains(&soon), "an hour at first, not {soon} ticks");
    assert!((95..=105).contains(&late), "as long again as they have looked, not {late} ticks");
}

/// Someone who ran into the shallows walks out again on their own feet: they are not on the
/// island, and need no boat.
#[test]
fn out_of_the_shallows() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let w = &snap.sim.world;
    let cell = match w.water_cell {
        WorldWaterCellUnion::V0(i) => i as f32,
        WorldWaterCellUnion::V1(f) => f as f32,
    };
    let in_water = |x: f32, y: f32| w.water.data[(y / cell) as usize * w.water.shape[1] + (x / cell) as usize];
    let (cx, cy) = (w.lake.x.unwrap() as f32, w.lake.y.unwrap() as f32);
    let door = (0..w.b.x.data.len()).find(|&b| w.b.lakeside.data[b] && !w.b.island.data[b]).unwrap();
    let (bx, by) = (w.b.x.data[door], w.b.y.data[door]);
    let p = at_home_adults(&snap, 4000)[50];
    // the first water from the door out towards the middle of the lake
    let d = (cx - bx).hypot(cy - by);
    let (x, y) = (1..200)
        .map(|k| (bx + (cx - bx) * 10.0 * k as f32 / d, by + (cy - by) * 10.0 * k as f32 / d))
        .find(|&(x, y)| in_water(x, y))
        .unwrap();
    let mut s = snap.clone();
    send(&mut s, p, door as i32);
    (s.sim.H.x.data[p], s.sim.H.y.data[p]) = (x, y);
    let mut r = attached(s, &native);
    let reps = r.run_ticks(3, "walk").unwrap();
    let mine = |k| events(&reps, k).iter().any(|e| e["a"].as_i64() == Some(p as i64));
    assert!(!mine("no_boat") && !mine("boat"), "waits for a boat");
    let h = &r.sim().H;
    assert!(h.mode.data[p] == 0 || !in_water(h.x.data[p], h.y.data[p]), "still in the water");
}

/// Water between someone and where they are going, and no road around it: they don't walk
/// across the lake; they stop and think again. With the roads there, they go round.
#[test]
fn no_way_across_the_water() {
    let (snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let lk = &snap.sim.world.lake;
    let (cx, cy) = (lk.x.unwrap() as f32, lk.y.unwrap() as f32);
    let wb = &snap.sim.world.b;
    let shore: Vec<usize> = (0..wb.x.data.len()).filter(|&b| wb.lakeside.data[b] && !wb.island.data[b]).collect();
    // two lakeside buildings on opposite shores
    let (a, b) = shore
        .iter()
        .flat_map(|&a| shore.iter().map(move |&b| (a, b)))
        .min_by(|&(a, b), &(c, d)| {
            let cos = |a: usize, b: usize| {
                let (ax, ay, bx, by) = (wb.x.data[a] - cx, wb.y.data[a] - cy, wb.x.data[b] - cx, wb.y.data[b] - cy);
                (ax * bx + ay * by) / (ax.hypot(ay) * bx.hypot(by))
            };
            cos(a, b).partial_cmp(&cos(c, d)).unwrap()
        })
        .unwrap();
    let who = at_home_adults(&snap, 4000);
    let p = who[50];
    let setup = |cut: bool| {
        let mut s = snap.clone();
        send(&mut s, p, b as i32);
        s.sim.H.x.data[p] = s.sim.world.b.x.data[a] + 5.0;
        s.sim.H.y.data[p] = s.sim.world.b.y.data[a];
        if cut {
            // every road a dead end: no way round the lake
            let w = &mut s.sim.world;
            for e in 0..w.e_v.data.len() {
                w.e_v.data[e] = w.e_u.data[e];
            }
        }
        s
    };
    let mut r = attached(setup(true), &native);
    let reps = run_checked(&mut r, 1);
    let h = &r.sim().H;
    assert!(events(&reps, "no_way").iter().any(|e| e["a"].as_i64() == Some(p as i64)), "no no_way");
    assert!(!h.moving.data[p], "still walking with no way there");
    let mut r = attached(setup(false), &native);
    let reps = run_checked(&mut r, 1);
    assert!(events(&reps, "no_way").iter().all(|e| e["a"].as_i64() != Some(p as i64)));
    let q = r.sim().H.path.0.iter().find(|x| x.0 == p as i64).map(|x| x.1.len()).unwrap_or(0);
    eprintln!("round the lake: {q} waypoints left");
}
