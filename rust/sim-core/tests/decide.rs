//! C4d.1: resident decisions on the native small-county start. Expected outcomes come from what a
//! resident could know and do (docs/rust-migration-priorities.md), not from Python's draws.
//! Each scenario sets its situation up in the save, runs whole partial ticks through the
//! decision stage, and checks the invariants after every tick ([`consistent`]).

use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::cast::{self, CastProfile, Scenario};
use sim_core::pop::sched::{self, SchedProfile};
use sim_core::pop::{self, NameTables, Profile};
use sim_core::start;
use sim_core::state::Snapshot;
use sim_core::tick::decide::*;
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

/// Monday 10:00: adults at work, children at school.
const MONDAY_10: [&str; 2] = ["run.start_day_of_week=0", "run.start_hour=10"];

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
        .filter(|r| r.stage == "decide")
        .flat_map(|r| r.changes.iter())
        .filter_map(|c| c.strip_prefix(&format!("decide.{key}: ")))
        .map(|n| n.parse::<u64>().unwrap())
        .sum()
}

/// Everyone in `who` knows of the outbreak and thinks now.
fn alert(s: &mut Snapshot, who: impl IntoIterator<Item = usize>) {
    for p in who {
        s.sim.H.aware.data[p] = true;
        s.sim.H.aware_tick.data[p] = 0;
        s.sim.H.decide_now.data[p] = true;
        s.sim.H.asleep.data[p] = false;
    }
}

/// One of the dead (`Zombies.spawn`), inside `b` on `floor`, or in the street at (x, y).
fn spawn(s: &mut Snapshot, x: f32, y: f32, b: i32, floor: i8) -> usize {
    let z = &mut s.sim.Z;
    let i = z.n as usize;
    z.n += 1;
    z.x.data[i] = x;
    z.y.data[i] = y;
    z.alive.data[i] = true;
    z.b.data[i] = b;
    z.floor.data[i] = floor;
    z.state.data[i] = if b >= 0 { 5 } else { 0 };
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
    i
}

/// After every tick: a resident who left a building this tick did so through a clear door; a
/// traveler is counted at neither end and knows where they are going; a child who left went with
/// an adult who left the same building; nobody picked an action this stage cannot start.
fn consistent(r: &Run, before: &Snapshot) {
    let s = r.sim();
    let h = &s.H;
    let n = h.n as usize;
    let b0 = &before.sim.H;
    let ported = [
        A_STAY,
        A_FORTIFY,
        A_REUNITE,
        A_EVACUATE,
        A_FLEE,
        A_FIGHT,
        A_HIDE,
        A_FREEZE,
        A_SCAVENGE,
        A_SEEK_MEDICAL,
        A_SEEK_SAFE,
        A_GO_RURAL,
        A_JOIN,
        A_FORAGE,
        A_HARVEST,
        A_APPROACH,
        A_HELP,
        A_FOLLOW,
    ];
    for p in 0..n {
        if !h.alive.data[p] {
            continue;
        }
        let left = b0.b.data[p] >= 0 && h.b.data[p] < 0;
        if left && !s.actions.commute.data[p] {
            let b = b0.b.data[p] as usize;
            assert!(
                before.sim.z_in_b.data[b] == 0 && before.sim.b_pressure.data[b] == 0 || s.z_in_b.data[b] == 0,
                "{p} walked out of {b} past the dead"
            );
            assert!(h.moving.data[p], "{p} left {b} and is going nowhere");
            let tow = s.actions.tow.data[p];
            if tow >= 0 {
                assert_eq!(b0.b.data[tow as usize], b as i32, "{p} left {b} with {tow}, who was elsewhere");
                assert!(h.moving.data[tow as usize]);
            } else {
                assert!(
                    h.age.data[p] >= 13 || !h.dependent.data[p],
                    "child {p} (age {}) set off alone from {b}: {}",
                    h.age.data[p],
                    action_name(h.action.data[p])
                );
                assert!(ported.contains(&h.action.data[p]), "{p}: {}", action_name(h.action.data[p]));
            }
        }
        if h.mode.data[p] == 1 && h.moving.data[p] {
            assert!(h.b.data[p] < 0);
        }
        // travel links: someone towed has no destination of their own (as in Python) and is kept
        // with a living traveler on foot, who is towed by nobody; the leader may stop in the street
        // (hiding there, say): movement keeps the follower at their side
        let tow = s.actions.tow.data[p];
        if tow >= 0 && h.moving.data[p] {
            let l = tow as usize;
            assert!(
                h.alive.data[l] && h.mode.data[l] == 1 && h.b.data[l] < 0,
                "{p} towed by {l}, who is not on foot outside: {} b {} mode {}",
                action_name(h.action.data[l]),
                h.b.data[l],
                h.mode.data[l]
            );
            assert!(s.actions.tow.data[l] < 0, "{p} towed by {l}, who is towed in turn");
            assert!(h.b.data[p] < 0);
        }
        // supervision: no young child is left at home because a carer of theirs decided to go
        let home = h.home.data[p];
        if h.age.data[p] < 12 && h.dependent.data[p] && home >= 0 && h.b.data[p] == home && b0.b.data[p] == home {
            let hh = &h.hh_members[h.hh.data[p] as usize];
            let adult = |m: usize, b: &sim_core::state::generated::Humans| b.age.data[m] >= 18 && b.alive.data[m];
            let was = hh.iter().any(|&m| adult(m as usize, b0) && b0.b.data[m as usize] == home);
            let gone_by_choice = hh.iter().any(|&m| {
                let m = m as usize;
                adult(m, b0) && b0.b.data[m] == home && h.b.data[m] < 0 && !s.actions.commute.data[m]
            });
            if was && gone_by_choice {
                assert!(
                    (0..n).any(|m| h.alive.data[m] && h.age.data[m] >= 18 && h.b.data[m] == home),
                    "child {p} left alone at home {home} by a decision"
                );
            }
        }
    }
    // a leader who set off took every follower who was with them
    for (gid, g) in &s.social.groups.0 {
        let l = g.leader as usize;
        let left = b0.b.data[l] >= 0 && h.b.data[l] < 0 && h.moving.data[l] && !s.actions.commute.data[l];
        if !left {
            continue;
        }
        for &m in &g.members {
            let m = m as usize;
            if m != l
                && h.alive.data[m]
                && h.action.data[m] == A_FOLLOW
                && b0.action.data[m] == A_FOLLOW
                && b0.b.data[m] == b0.b.data[l]
                && b0.mode.data[m] == b0.mode.data[l]
            {
                assert!(
                    h.b.data[m] < 0 && s.actions.tow.data[m] == l as i32,
                    "group {gid}: {l} set off without follower {m}"
                );
            }
        }
    }
    let occ =
        (0..n).filter(|&p| h.alive.data[p] && h.b.data[p] >= 0).fold(vec![0i32; s.world.n_b as usize], |mut v, p| {
            v[h.b.data[p] as usize] += 1;
            v
        });
    assert_eq!(s.b_occ.data, occ, "occupancy is a recount");
}

/// `n` ticks through the decision stage, checked after each.
fn run_checked(r: &mut Run, n: i64) -> Vec<StageReport> {
    let mut out = vec![];
    for _ in 0..n {
        let before = r.snapshot().clone();
        out.extend(r.run_ticks(1, "decide").unwrap());
        consistent(r, &before);
    }
    out
}

fn roundtrip(r: &mut Run) -> Snapshot {
    let fx = sim_core::fixture::Fixture::parse(r.snapshot().encode("t").unwrap()).unwrap();
    Snapshot::from_fixture(&fx).unwrap()
}

/// Run `k` ticks, save, and run one more both ways: the same state and reports.
fn resumes_exactly(snap: &Snapshot, native: &[u8], k: i64) -> (Run, Vec<StageReport>) {
    let mut a = attached(snap.clone(), native);
    run_checked(&mut a, k);
    let mut b = attached(roundtrip(&mut a), native);
    let ra = run_checked(&mut a, 1);
    let rb = run_checked(&mut b, 1);
    assert_eq!(ra, rb, "resumed at {k}: reports differ");
    assert!(a.snapshot().encode("t").unwrap() == b.snapshot().encode("t").unwrap(), "resumed at {k}: state differs");
    (a, ra)
}

/// Nobody who has seen nothing of the dead runs, hides, freezes or fights: the whole town told
/// at 10:00 on a Monday, with none of the dead anywhere, weighs staying, going home to the
/// children, fortifying, leaving. Resumes exactly.
#[test]
fn no_danger_no_panic() {
    let (mut snap, native) = start_with(&MONDAY_10);
    let n = snap.sim.H.n as usize;
    alert(&mut snap, 0..n);
    let (_, reps) = resumes_exactly(&snap, &native, 3);
    let mut r = attached(snap, &native);
    let reps0 = run_checked(&mut r, 1);
    let picks = events(&reps0, "decide");
    assert!(picks.len() > 1000, "{}", picks.len());
    for e in &picks {
        let p = e["pick"].as_str().unwrap();
        assert!(!["flee", "hide", "freeze", "fight"].contains(&p), "{e}");
    }
    // parents of children at school go for them
    assert!(picks.iter().filter(|e| e["pick"] == "reunite").count() > 50);
    assert!(change(&reps0, "departed") > 0);
    let _ = reps;
}

/// The dead on their floor: a resident at home runs, hides, freezes or fights. Running from a
/// building with one of them inside is a fight on the way out (combat, not ported): they stay in,
/// waiting to leave, with where they are running to set.
#[test]
fn the_dead_on_their_floor() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=21"]);
    let h = &snap.sim.H;
    let n = h.n as usize;
    // adults at home, on the ground floor of a house
    let home: Vec<usize> = (0..n)
        .filter(|&p| {
            h.age.data[p] >= 25
                && h.mobile.data[p]
                && h.b.data[p] == h.home.data[p]
                && h.floor.data[p] == 0
                && snap.sim.world.b.r#type.data[h.b.data[p] as usize] == 0
        })
        .take(40)
        .collect();
    assert!(home.len() >= 20);
    for &p in &home {
        let b = snap.sim.H.b.data[p];
        let (x, y) = (snap.sim.world.b.x.data[b as usize], snap.sim.world.b.y.data[b as usize]);
        spawn(&mut snap, x, y, b, 0);
    }
    alert(&mut snap, home.iter().copied());
    let mut r = attached(snap.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let h = &r.sim().H;
    let mut waiting = 0;
    for &p in &home {
        let a = h.action.data[p];
        // a follower may keep with their leader; only someone who takes it for a sick man sits
        // tight with one of them in the room
        let confused = r.sim().know.level.data[p] <= 1;
        assert!(
            [A_FLEE, A_FIGHT, A_HIDE, A_FREEZE, A_APPROACH, A_FOLLOW, A_HELP].contains(&a) || (confused && a == A_STAY),
            "{p} chose {}",
            action_name(a)
        );
        assert!(h.b.data[p] >= 0, "{p} got out past the dead");
        if a == A_FLEE {
            waiting += 1;
            assert!(!h.moving.data[p]);
            // remembered as a scare: they keep away from the doors around here
            assert!(i64::from(r.sim().ai.scare_t.data[p]) == r.sim().tick - 1);
        }
    }
    // (others in those houses, the ones they lead out among them, may run too)
    assert!(change(&reps, "waiting_to_leave") >= waiting);
    assert!(waiting > 0, "nobody ran");
    resumes_exactly(&snap, &native, 1);
}

/// The broadcast's refuges, as heard: a resident who heard a shelter was open may go there; one
/// who never heard of it, or heard it had closed, never picks it, whatever is true of it.
#[test]
fn refuges_as_heard() {
    let (mut snap, native) = start_with(&MONDAY_10);
    let n = snap.sim.H.n as usize;
    let school = (0..snap.sim.world.n_b as usize).find(|&b| snap.sim.world.b.r#type.data[b] == 10).unwrap() as i64;
    snap.sim.refuge.places.0.push((
        school,
        sim_core::state::generated::RefugePlacesVal {
            kind: "shelter".into(),
            name: "the school".into(),
            t: 0,
            open: true,
            fell: -1,
            before: sim_core::state::codec::Set(vec![]),
            arrived: sim_core::state::codec::Set(vec![]),
            turned: vec![],
            peak: 0,
            toll: false,
            at_fall: None,
        },
    ));
    // the first half heard it is open, the second half heard it closed
    let heard: Vec<usize> = (0..n).filter(|&p| snap.sim.H.age.data[p] >= 18).collect();
    let half = heard.len() / 2;
    let mut cols = (vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
    for (k, &p) in heard.iter().enumerate() {
        snap.sim.refuge.heard.data[p] = true;
        cols.0.push(p as i32);
        cols.1.push(school as i32);
        cols.2.push(if k < half { 1i8 } else { 2 });
        cols.3.push(0);
        cols.4.push(0);
        cols.5.push(6i8);
        cols.6.push(-1);
    }
    let m = heard.len();
    let n32 = |v: Vec<i32>| sim_core::state::codec::Nd { shape: [m], data: v };
    let n8 = |v: Vec<i8>| sim_core::state::codec::Nd { shape: [m], data: v };
    snap.sim.refuge.news =
        Some((n32(cols.0), n32(cols.1), n8(cols.2), n32(cols.3), n32(cols.4), n8(cols.5), n32(cols.6)));
    alert(&mut snap, 0..n);
    let mut r = attached(snap, &native);
    let reps = run_checked(&mut r, 1);
    let to_school: Vec<i64> = events(&reps, "decide")
        .iter()
        .filter(|e| e["pick"] == "seek_safe" && e["tgt"] == school)
        .map(|e| e["a"].as_i64().unwrap())
        .collect();
    assert!(!to_school.is_empty(), "nobody went to the open shelter they heard of");
    for p in to_school {
        let k = heard.iter().position(|&q| q as i64 == p).expect("never heard of it");
        assert!(k < half, "{p} heard it had closed");
    }
}

/// Situations that call for what C4d.2 ports (a car on the road, a known bite) are not decided
/// for: nothing else is chosen in their place, and the stage counts them.
#[test]
fn deferred_situations_wait() {
    let (mut snap, native) = start_with(&MONDAY_10);
    let n = snap.sim.H.n as usize;
    alert(&mut snap, 0..n);
    let (g, b) = (10usize, 20usize);
    snap.sim.H.mode.data[g] = 2;
    snap.sim.H.veh.data[g] = 0;
    snap.sim.H.b.data[g] = -1;
    snap.sim.V.state.data[0] = 1;
    snap.sim.H.infected.data[b] = true;
    snap.sim.H.knows_bitten.data[b] = true;
    let before = (snap.sim.H.action.data[g], snap.sim.H.action.data[b]);
    let mut r = attached(snap, &native);
    let reps = run_checked(&mut r, 1);
    assert_eq!((r.sim().H.action.data[g], r.sim().H.action.data[b]), before);
    assert!(r.sim().H.decide_now.data[g] && r.sim().H.decide_now.data[b], "still to decide");
    assert!(reps.iter().any(|x| x.changes.iter().any(|c| c.starts_with("deferred decide.vehicles: "))));
    assert!(events(&reps, "decide").iter().all(|e| e["a"] != g as i64 && e["a"] != b as i64));
    // counted since tick zero in provenance.deferred_work, carried across a save
    let (v, k) = (r.deferred["decide.vehicles"], r.deferred["decide.bites"]);
    assert!(v >= 1 && k >= 1);
    let saved = roundtrip(&mut r);
    assert_eq!(saved.meta.provenance["deferred_work"]["decide.bites"], k);
    let mut resumed = attached(saved, &native);
    run_checked(&mut resumed, 1);
    run_checked(&mut r, 1);
    assert_eq!(resumed.deferred, r.deferred);
    assert!(r.deferred["decide.bites"] > k, "still waiting, still counted");
}

/// Who decides: only the aware, never the dependent or the asleep (unless urgent), and someone
/// already walking somewhere only when urgent; each sets when to think again.
#[test]
fn who_decides_and_when() {
    let (mut snap, native) = start_with(&MONDAY_10);
    let n = snap.sim.H.n as usize;
    let aware: Vec<usize> = (0..n).step_by(3).collect();
    for &p in &aware {
        snap.sim.H.aware.data[p] = true;
        snap.sim.H.next_decide.data[p] = 0;
    }
    let mut r = attached(snap.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let decided: std::collections::BTreeSet<i64> =
        events(&reps, "decide").iter().map(|e| e["a"].as_i64().unwrap()).collect();
    let h = &r.sim().H;
    for &p in &decided {
        assert!(aware.contains(&(p as usize)), "{p} decided unaware");
        assert!(!h.dependent.data[p as usize]);
    }
    for &p in &decided {
        assert!(i64::from(h.next_decide.data[p as usize]) > r.sim().tick - 1, "{p} will never think again");
    }
    assert!(change(&reps, "due") as usize <= aware.len());
}

/// The dead in the streets of the biggest town at 10:00 on a Monday: those who see them learn,
/// families gather into groups, and people decide. Over 30 ticks every invariant holds (a
/// leader who sets off takes the followers with them; nobody walks out past the dead), and a
/// resume at tick 15 is exact.
#[test]
fn the_dead_in_town() {
    let (mut snap, native) = start_with(&MONDAY_10);
    let t = snap.sim.world.towns.iter().max_by(|a, b| a.r.partial_cmp(&b.r).unwrap()).unwrap().clone();
    for k in 0..40 {
        let ang = k as f64 * 2.399;
        let rr = t.r * 0.6 * ((k % 10) as f64 + 1.0) / 10.0;
        spawn(&mut snap, (t.x + rr * ang.cos()) as f32, (t.y + rr * ang.sin()) as f32, -1, 0);
    }
    resumes_exactly(&snap, &native, 15);
    let mut a = attached(snap, &native);
    let reps = run_checked(&mut a, 30);
    let aware = a.sim().H.aware.data.iter().filter(|&&x| x).count();
    let picks = events(&reps, "decide");
    eprintln!("aware {aware}, decisions {}, groups {}", picks.len(), events(&reps, "group_formed").len());
    assert!(aware > 100, "{aware}");
    assert!(picks.len() > 100, "{}", picks.len());
    assert!(!events(&reps, "group_formed").is_empty());
}

/// Families at home at 21:00 see one of the dead on their floor. Whoever decides to get out
/// cannot pass it: the plan is kept (target and destination set) but nobody leaves, the
/// children stay with the adults, occupancy is unchanged, and nothing beyond what they saw is
/// recorded. The pending exit survives a save: resume is exact, two ticks on.
#[test]
fn a_family_held_at_a_blocked_door() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=21"]);
    let n = snap.sim.H.n as usize;
    let families: Vec<(i32, Vec<usize>)> = {
        let h = &snap.sim.H;
        let mut by_hh: std::collections::BTreeMap<i32, Vec<usize>> = Default::default();
        for p in 0..n {
            if h.alive.data[p] && h.b.data[p] == h.home.data[p] && h.b.data[p] >= 0 {
                by_hh.entry(snap.sim.H.hh.data[p]).or_default().push(p);
            }
        }
        let mut used = std::collections::BTreeSet::new();
        by_hh
            .into_values()
            .filter(|m| {
                let b = h.b.data[m[0]];
                m.iter().all(|&p| h.b.data[p] == b && h.floor.data[p] == h.floor.data[m[0]])
                    && m.iter().any(|&p| h.age.data[p] >= 25 && h.mobile.data[p])
                    && m.iter().any(|&p| h.age.data[p] < 12 && h.dependent.data[p])
            })
            .filter(|m| used.insert(h.b.data[m[0]]))
            .take(12)
            .map(|m| (h.b.data[m[0]], m))
            .collect()
    };
    assert!(families.len() >= 8, "{} families", families.len());
    for (b, m) in &families {
        let (x, y) = (snap.sim.world.b.x.data[*b as usize], snap.sim.world.b.y.data[*b as usize]);
        let f = snap.sim.H.floor.data[m[0]];
        spawn(&mut snap, x, y, *b, f);
    }
    let mut r = attached(snap.clone(), &native);
    let known0 = snap.sim.H.known.clone();
    let mut held = 0;
    for t in 0..2 {
        let before = r.snapshot().clone();
        let reps = run_checked(&mut r, 1);
        let s = r.sim();
        let h = &s.H;
        for (b, m) in &families {
            for &p in m {
                if t == 0 && p == m[0] {
                    eprintln!("tick {}: family in building {b}:", s.tick - 1);
                }
                if t == 0 {
                    eprintln!(
                        "  {p} age {:2} {:>9} b {} floor {} target {} moving {} tow {} group {}",
                        h.age.data[p],
                        action_name(h.action.data[p]),
                        h.b.data[p],
                        h.floor.data[p],
                        h.target_b.data[p],
                        h.moving.data[p],
                        s.actions.tow.data[p],
                        h.group.data[p]
                    );
                }
                assert_eq!(h.b.data[p], *b, "{p} got out past the dead");
                assert!(!h.moving.data[p] || before.sim.H.moving.data[p], "{p} set off");
                let pending = h.target_b.data[p] != before.sim.H.target_b.data[p]
                    || h.dest_x.data[p] != before.sim.H.dest_x.data[p];
                if pending && !h.moving.data[p] {
                    held += 1;
                }
            }
            // every child is still with an adult of the family
            assert!(m.iter().any(|&p| h.age.data[p] >= 18 && h.b.data[p] == *b));
        }
        // nothing learned of places by being held at the door
        if change(&reps, "waiting_to_leave") > 0 && events(&reps, "learn").is_empty() {
            assert_eq!(s.H.known, known0);
        }
    }
    assert!(held > 0, "nobody tried to leave");
    eprintln!("held at the door: {held} resident-ticks");
    // the pending exit is saved: resume after the first tick is exact
    resumes_exactly(&snap, &native, 1);
}
