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
use sim_core::state::generated::{Group, SimHelpCallsItem, SimPostsItem};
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

/// No car is about to carry more people than it has seats.
fn seats_hold(r: &Run) {
    let s = r.sim();
    let h = &s.H;
    let mut riders: std::collections::BTreeMap<i32, usize> = Default::default();
    for p in 0..h.n as usize {
        if h.alive.data[p] && h.mode.data[p] == 1 && h.b.data[p] < 0 && h.moving.data[p] && h.rode.data[p] >= 0 {
            *riders.entry(h.rode.data[p]).or_insert(0) += 1;
        }
    }
    for (v, k) in riders {
        let cap = sim_core::tick::routine::seats(s.V.kind.data[v as usize]);
        assert!(k <= cap, "car {v}: {k} about to ride, {cap} seats");
    }
}

/// After every tick: a resident who left a building with the dead in it this tick fought or
/// slipped their way out (`exits`, the door fights of the tick); a traveler is counted at neither end and knows where they are going; a child who left went with
/// an adult who left the same building; nobody picked an action this stage cannot start.
fn consistent(r: &Run, before: &Snapshot, exits: u64) {
    let mut past_the_dead = 0u64;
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
        A_LEAVE_GROUP,
        A_ISOLATE,
        A_CONCEAL,
        A_CONFESS,
        A_RAID,
        A_BUNKER,
        A_LURE,
        A_GUARD,
        A_RESCUE,
        A_ERRAND,
        A_OFFROAD,
        A_ABANDON_CAR,
        A_WAIT_CAR,
    ];
    for p in 0..n {
        if !h.alive.data[p] {
            continue;
        }
        // (a routine block "on the road" puts someone in the street without a trip: not a decision)
        let left = b0.b.data[p] >= 0 && h.b.data[p] < 0 && h.action.data[p] != 0;
        if left && !s.actions.commute.data[p] {
            let b = b0.b.data[p] as usize;
            past_the_dead +=
                u64::from((before.sim.z_in_b.data[b] > 0 || before.sim.b_pressure.data[b] > 0) && s.z_in_b.data[b] > 0);
            assert!(
                h.moving.data[p],
                "tick {}: {p} left {b} and is going nowhere: {} tow {} rode {} mode {} commute before {} target {} age {} dest {} {}",
                s.tick,
                action_name(h.action.data[p]),
                s.actions.tow.data[p],
                h.rode.data[p],
                h.mode.data[p],
                before.sim.actions.commute.data[p],
                h.target_b.data[p],
                h.age.data[p],
                h.dest_x.data[p],
                h.dest_y.data[p]
            );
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
        // a party shares one car or none (Astra's check, as tests/routine.rs does for trips), and
        // nobody standing still in the street still has a car waiting
        if tow >= 0 {
            let l = tow as usize;
            assert_eq!(h.rode.data[p], h.rode.data[l], "{p} (age {}) towed by {l} in a different car", h.age.data[p]);
        } else if h.mode.data[p] == 1 && h.b.data[p] < 0 && !h.moving.data[p] {
            let leads = (0..n).any(|f| h.alive.data[f] && s.actions.tow.data[f] == p as i32);
            assert!(leads || h.rode.data[p] < 0, "{p} stopped in the street with car {} still waiting", h.rode.data[p]);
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
                    "child {p} (asleep {}, group {}) left alone at home {home} by a decision: {:?}",
                    h.asleep.data[p],
                    h.group.data[p],
                    hh.iter()
                        .map(|&m| (
                            m,
                            action_name(h.action.data[m as usize]),
                            h.group.data[m as usize],
                            h.b.data[m as usize],
                            b0.b.data[m as usize]
                        ))
                        .collect::<Vec<_>>()
                );
            }
        }
    }
    // cars: whoever is in one is among its riders, and nobody else is
    for p in 0..n {
        if !h.alive.data[p] {
            continue;
        }
        let v = h.veh.data[p];
        if h.mode.data[p] == 2 {
            assert!(v >= 0, "{p} in a car with no car");
            let occ = s.V.occ.0.iter().find(|(k, _)| *k == v as i64).map(|x| x.1.clone()).unwrap_or_default();
            assert!(occ.contains(&(p as i64)), "{p} in car {v}, not among its riders {occ:?}");
        } else {
            assert!(v < 0 || b0.mode.data[p] != 2, "{p} got out of car {v} and still has it");
        }
    }
    for (v, occ) in &s.V.occ.0 {
        for &p in occ {
            assert!(
                h.mode.data[p as usize] == 2 && h.veh.data[p as usize] == *v as i32,
                "car {v} lists {p}, who is not in it"
            );
        }
    }
    // a leader who set off took every follower who was with them
    for (gid, g) in &s.social.groups.0 {
        let l = g.leader as usize;
        let left = b0.b.data[l] >= 0 && h.b.data[l] < 0 && h.moving.data[l] && !s.actions.commute.data[l];
        if !left {
            continue;
        }
        if h.action.data[l] == A_ERRAND {
            // a food or water run is one person's: a grown-up of theirs (group or household)
            // stays minding the place
            let b = b0.b.data[l];
            assert!(
                (0..n).any(|m| m != l
                    && h.alive.data[m]
                    && h.b.data[m] == b
                    && h.age.data[m] >= 18
                    && (g.members.contains(&(m as i64)) || h.hh.data[m] == h.hh.data[l])),
                "group {gid}: {l} went on an errand leaving nobody grown at {b}"
            );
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
                // (a child the others look to may be taken along by someone grown, and the small
                // ones with them; the rest think for themselves)
                let taken = h.age.data[l] < 13 && s.actions.tow.data[l] >= 0;
                if taken && h.age.data[m] >= 13 {
                    continue;
                }
                let by = if taken { s.actions.tow.data[l] } else { l as i32 };
                assert!(
                    h.b.data[m] < 0 && s.actions.tow.data[m] == by,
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
    assert!(past_the_dead <= exits, "{past_the_dead} walked out past the dead, {exits} fought their way out");
}

/// `n` ticks through the decision stage, checked after each.
fn run_checked(r: &mut Run, n: i64) -> Vec<StageReport> {
    let mut out = vec![];
    for _ in 0..n {
        let before = r.snapshot().clone();
        let reps = r.run_ticks(1, "decide").unwrap();
        consistent(r, &before, change(&reps, "door_exits"));
        out.extend(reps);
        seats_hold(r);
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
/// building with one of them inside is a fight on the way out (`exit_building`): a runner either
/// gets out the door or dies there; nobody else leaves.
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
    let mut ran = 0;
    for &p in &home {
        let a = h.action.data[p];
        // a follower may keep with their leader; only someone who takes it for a sick man sits
        // tight, or sees to the doors and windows, with one of them in the room
        let confused = r.sim().know.level.data[p] <= 1;
        assert!(
            [A_FLEE, A_FIGHT, A_HIDE, A_FREEZE, A_APPROACH, A_FOLLOW, A_HELP].contains(&a)
                || (confused && [A_STAY, A_FORTIFY].contains(&a)),
            "{p} chose {}",
            action_name(a)
        );
        if a == A_FLEE {
            ran += 1;
            assert!(!h.alive.data[p] || (h.b.data[p] < 0 && h.moving.data[p]), "{p} ran but is still inside");
            // remembered as a scare: they keep away from the doors around here
            assert!(i64::from(r.sim().ai.scare_t.data[p]) == r.sim().tick - 1);
        } else {
            // (whoever hid may still be taken along by the one who leads them, and die at the door)
            let led = r.sim().actions.tow.data[p] >= 0;
            assert!(h.b.data[p] >= 0 || led || !h.alive.data[p], "{p} got out without running: {}", action_name(a));
        }
    }
    // (others in those houses, the ones they lead out among them, may run too)
    assert!(change(&reps, "door_fights") >= ran);
    assert!(ran > 0, "nobody ran");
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

/// More people due than a tick takes: whoever has waited longest goes first, whatever their number.
#[test]
fn the_longest_waiting_decide_first() {
    let (mut snap, native) = start_with(&MONDAY_10);
    let n = snap.sim.H.n as usize;
    let late = |p: usize| p >= n - n / 3;
    let h = &mut snap.sim.H;
    for p in 0..n {
        h.aware.data[p] = true;
        h.asleep.data[p] = false;
        h.next_decide.data[p] = if late(p) { -20 } else { -1 };
    }
    let mut r = attached(snap, &native);
    let reps = run_checked(&mut r, 1);
    assert!(change(&reps, "over_cap") > 0, "no rush");
    let h = &r.sim().H;
    let kept: Vec<usize> =
        (0..n).filter(|&p| late(p) && !h.dependent.data[p] && h.next_decide.data[p] == -20).collect();
    // (those on the road decide when they get there)
    assert!(kept.iter().all(|&p| h.mode.data[p] != 0), "still waiting: {kept:?}");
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

/// Families at home at 21:00 see one of the dead on their floor. Whoever leads the family out
/// fights it at the door, then the party comes out after them, each meeting what is left there
/// (`exit_building`, leader then followers). A party leaves together or not at all: no living
/// child is anywhere but with a living adult of the family (inside with them, or out on the
/// way, towed by them); if the leader dies at the door the rest stay in. Resume is exact.
#[test]
fn a_family_fights_its_way_out() {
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
    let mut out_together = 0;
    let mut reps = vec![];
    for t in 0..2 {
        reps.extend(run_checked(&mut r, 1));
        let s = r.sim();
        let h = &s.H;
        for (b, m) in &families {
            for &p in m {
                if t == 0 && p == m[0] {
                    eprintln!("tick {}: family in building {b}:", s.tick - 1);
                }
                if t == 0 {
                    eprintln!(
                        "  {p} age {:2} {:>9} alive {} b {} target {} moving {} tow {}",
                        h.age.data[p],
                        action_name(h.action.data[p]),
                        h.alive.data[p],
                        h.b.data[p],
                        h.target_b.data[p],
                        h.moving.data[p],
                        s.actions.tow.data[p],
                    );
                }
                // out the door only, or still at home
                assert!(h.b.data[p] == *b || h.b.data[p] < 0, "{p} somewhere else");
            }
            let adults: Vec<usize> = m.iter().copied().filter(|&p| h.age.data[p] >= 18 && h.alive.data[p]).collect();
            for &k in m.iter().filter(|&&p| h.age.data[p] < 12 && h.alive.data[p]) {
                if h.b.data[k] >= 0 {
                    // inside: an adult of the family is in there with them, or none is left alive
                    // anywhere to be with
                    assert!(adults.iter().any(|&a| h.b.data[a] == *b) || adults.is_empty(), "child {k} left inside");
                } else {
                    let lead = s.actions.tow.data[k];
                    assert!(lead >= 0, "child {k} out alone");
                    let lead = lead as usize;
                    assert!(h.alive.data[lead] && h.b.data[lead] < 0, "child {k} towed by {lead}, not out with them");
                    if t == 0 && m.contains(&lead) {
                        out_together += 1;
                    }
                }
            }
        }
    }
    let n_exit = change(&reps, "door_exits");
    eprintln!(
        "door: {n_exit} exits, {} fights, {} deaths; {out_together} children out with their family",
        change(&reps, "door_fights"),
        change(&reps, "door_deaths")
    );
    assert!(n_exit > 0, "nobody tried to leave");
    assert!(out_together > 0, "no family got out together");
    resumes_exactly(&snap, &native, 1);
}

// ------------------------------------------------------------------ C4d.2

/// Adults at home at 21:00, every household's grown-ups together.
fn at_home_adults(s: &Snapshot, take: usize) -> Vec<usize> {
    let h = &s.sim.H;
    (0..h.n as usize)
        .filter(|&p| h.alive.data[p] && h.age.data[p] >= 25 && h.mobile.data[p] && h.b.data[p] == h.home.data[p])
        .take(take)
        .collect()
}

fn evs_of(reps: &[StageReport], kind: &str, who: usize) -> Vec<serde_json::Value> {
    events(reps, kind).into_iter().filter(|e| e["a"] == who as i64).collect()
}

/// Bitten, and knowing what a bite means (without the mind block, so no plan is simply kept):
/// each one isolates, hides it, or tells the group, or weighs it against the rest; whatever they do follows through (shut away, concealed, told
/// and locked away or sent off). Nobody who doesn't know picks any of it. Resumes exactly.
#[test]
fn bitten_and_knowing() {
    let (mut snap, native) =
        // (without the mind block, nobody simply keeps the plan they had: every choice is open)
        start_with(&["run.start_day_of_week=0", "run.start_hour=21", "mind.enabled=false"]);
    let who = at_home_adults(&snap, 300);
    // a tick for the households to find out together (family groups)
    alert(&mut snap, who.iter().copied());
    let mut r = attached(snap, &native);
    run_checked(&mut r, 1);
    let mut snap = r.snapshot().clone();
    let (bitten, unknowing): (Vec<usize>, Vec<usize>) = who.iter().take(160).partition(|&&p| p % 2 == 0);
    for &p in bitten.iter().chain(&unknowing) {
        let s = &mut snap.sim;
        s.H.infected.data[p] = true;
        s.H.knows_bitten.data[p] = true;
        s.H.decide_now.data[p] = true;
        s.H.turn_tick.data[p] = 500;
        s.know.level.data[p] = if bitten.contains(&p) { 2 } else { 1 };
        s.know.fight_only.data[p] = false;
        // the kind and steady; the frightened and hard
        let kind = p % 4 == 0;
        s.H.compassion.data[p] = if kind { 10.0 } else { 0.0 };
        s.H.medical.data[p] = if kind { 8.0 } else { 0.0 };
        s.H.nerve.data[p] = if kind { 10.0 } else { 3.0 };
        s.H.fear.data[p] = if kind { 0.0 } else { 10.0 };
    }
    let mut r = attached(snap.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let s = r.sim();
    let (mut iso, mut con, mut told) = (0, 0, 0);
    for &p in &bitten {
        if !evs_of(&reps, "isolate", p).is_empty() {
            iso += 1;
            assert!(s.actions.isolated.data[p] && s.H.action.data[p] == A_ISOLATE);
        }
        if !evs_of(&reps, "conceal", p).is_empty() {
            con += 1;
            assert!(s.actions.concealed.data[p] && s.H.action.data[p] != A_CONCEAL);
        }
        if !evs_of(&reps, "confess", p).is_empty() {
            told += 1;
            assert!(s.actions.confessed.data[p] && !s.actions.concealed.data[p]);
            let locked = !evs_of(&reps, "locked_away", p).is_empty();
            let sent = !evs_of(&reps, "exiled", p).is_empty();
            assert!(locked != sent, "{p}: told the group, and neither locked away nor sent off");
            if locked {
                assert!(s.actions.isolated.data[p]);
            } else {
                assert!(s.H.group.data[p] < 0);
            }
        }
    }
    for &p in &unknowing {
        for k in ["isolate", "conceal", "confess"] {
            assert!(evs_of(&reps, k, p).is_empty(), "{p} doesn't know what a bite means, yet chose to {k}");
        }
    }
    eprintln!("bitten {}: isolate {iso}, conceal {con}, confess {told}", bitten.len());
    assert!(iso > 0 && con > 0);
    // shut away: nothing more to decide while it lasts
    let reps = run_checked(&mut r, 1);
    for &p in &bitten {
        if r.sim().actions.isolated.data[p] {
            assert!(evs_of(&reps, "decide", p).is_empty());
        }
    }
    resumes_exactly(&snap, &native, 1);
}

/// A bite thought to be only a bite (`know.shrugged`): the fever comes at `fever_at` of the
/// time to turning, someone of theirs sits with them, and they stay; someone who knows what a
/// bite means sees it for what it is. Until then nobody isolates or confesses.
#[test]
fn only_a_bite() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=16"]);
    let who = at_home_adults(&snap, 400);
    alert(&mut snap, who.iter().copied());
    let h = &snap.sim.H;
    // bitten: one grown-up of households with another grown-up at home
    let bitten: Vec<usize> = who
        .iter()
        .copied()
        .filter(|&p| who.iter().any(|&q| q != p && h.hh.data[q] == h.hh.data[p]))
        .step_by(2)
        .take(30)
        .collect();
    assert!(bitten.len() >= 10);
    for &p in &bitten {
        let s = &mut snap.sim;
        s.H.infected.data[p] = true;
        s.H.turn_tick.data[p] = 40; // the fever at 24
        s.know.shrugged.0.push((p as i64, 0));
    }
    for p in 0..snap.sim.H.n as usize {
        snap.sim.know.level.data[p] = 1;
    }
    let mut r = attached(snap.clone(), &native);
    let reps = run_checked(&mut r, 30);
    let fever = events(&reps, "fever");
    let sat = events(&reps, "sat_with");
    eprintln!("fever {}, sat with {}", fever.len(), sat.len());
    assert!(fever.iter().all(|e| e["t"].as_i64().is_none_or(|t| t >= 24)));
    assert!(!fever.is_empty() && !sat.is_empty());
    for e in &sat {
        let (q, p) = (e["a"].as_i64().unwrap() as usize, e["b"].as_i64().unwrap() as usize);
        let s = r.sim();
        assert_eq!(s.H.b.data[q], s.H.b.data[p], "{q} sits with {p} elsewhere");
    }
    for k in ["isolate", "confess", "locked_away", "realises_bite"] {
        assert!(events(&reps, k).is_empty(), "{k} before anyone knew");
    }
    // a carer learns what it means: they see the fever for what it is
    let mut snap2 = r.snapshot().clone();
    let (q, p) = {
        let e = &sat[0];
        (e["a"].as_i64().unwrap() as usize, e["b"].as_i64().unwrap() as usize)
    };
    snap2.sim.know.level.data[q] = 2;
    snap2.sim.H.asleep.data[q] = false; // awake at the bedside
    let mut r2 = attached(snap2, &native);
    let reps = run_checked(&mut r2, 2);
    let rec = events(&reps, "recognised_bite");
    assert!(
        rec.iter().any(|e| e["a"] == q as i64 && e["b"] == p as i64),
        "{rec:?} {q} b {} {} {:?} / {p} b {} alive {} knows {}",
        r2.sim().H.b.data[q],
        action_name(r2.sim().H.action.data[q]),
        evs_of(&reps, "decide", q),
        r2.sim().H.b.data[p],
        r2.sim().H.alive.data[p],
        r2.sim().H.knows_bitten.data[p]
    );
    assert!(r2.sim().H.knows_bitten.data[p]);
    resumes_exactly(&snap, &native, 26);
}

/// One of the dead pressing at building `b`'s door.
fn press(s: &mut Snapshot, b: usize) {
    let (x, y) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
    let z = spawn(s, x + 6.0, y, -1, 0);
    s.sim.Z.state.data[z] = 4;
    s.sim.Z.tb.data[z] = b as i32;
}

/// Under siege (the dead at the doors, none inside): those who know how sound draws them throw
/// tin cans away from where the dead are (a sound on the next build, remembered as theirs);
/// where there is a bunker under the building, some go down with their people.
#[test]
fn a_house_under_siege() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=21", "mind.enabled=false"]);
    let wb = &snap.sim.world.b;
    let bunkers: Vec<usize> = (0..wb.child.data.len()).filter(|&b| wb.child.data[b] >= 0).collect();
    eprintln!("buildings with a bunker: {}", bunkers.len());
    let h = &snap.sim.H;
    let homes: Vec<usize> = at_home_adults(&snap, 2000).into_iter().map(|p| h.b.data[p] as usize).collect();
    let mut sieged: Vec<usize> = homes.iter().copied().take(40).collect();
    sieged.sort_unstable();
    sieged.dedup();
    // and every building with a bunker, with a few grown-ups placed in it
    let n = snap.sim.H.n as usize;
    let spare: Vec<usize> = (0..n)
        .filter(|&p| snap.sim.H.alive.data[p] && snap.sim.H.age.data[p] >= 25 && snap.sim.H.mobile.data[p])
        .rev()
        .take(4 * bunkers.len())
        .collect();
    for (k, &b) in bunkers.iter().enumerate() {
        for &p in &spare[4 * k..4 * k + 4] {
            let s = &mut snap.sim;
            s.H.b.data[p] = b as i32;
            s.H.mode.data[p] = 0;
            s.H.floor.data[p] = 0;
            s.H.moving.data[p] = false;
            s.H.x.data[p] = s.world.b.x.data[b];
            s.H.y.data[p] = s.world.b.y.data[b];
        }
        sieged.push(b);
    }
    let inside: Vec<usize> = (0..n)
        .filter(|&p| {
            snap.sim.H.alive.data[p]
                && sieged.contains(&(snap.sim.H.b.data[p].max(0) as usize))
                && snap.sim.H.b.data[p] >= 0
        })
        .collect();
    for &b in &sieged {
        press(&mut snap, b);
    }
    for &p in &inside {
        let h = &mut snap.sim.H;
        if !h.dependent.data[p] {
            h.knows_sound_rule.data[p] = p % 2 == 0;
            h.survival.data[p] = 8.0;
        }
    }
    alert(&mut snap, inside.iter().copied());
    let mut r = attached(snap.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let s = r.sim();
    let lures = events(&reps, "lure");
    let down = events(&reps, "bunker");
    eprintln!("inside {}, lures {}, into a bunker {}", inside.len(), lures.len(), down.len());
    let tin = s.SND.0.iter().find(|(k, _)| k == "tin_cans").unwrap().1;
    for e in &lures {
        let p = e["a"].as_i64().unwrap();
        assert!(s.H.knows_sound_rule.data[p as usize], "{p} threw cans not knowing what sound does");
        let (x, y) = (e["x"].as_f64().unwrap(), e["y"].as_f64().unwrap());
        assert!(s.sound.ek.contains(&tin) && s.noises.iter().any(|nz| nz.4 == p && nz.3 == tin));
        let b = e["bld"].as_i64().unwrap() as usize;
        let d = (x - f64::from(s.world.b.x.data[b])).hypot(y - f64::from(s.world.b.y.data[b]));
        assert!((300.0..460.0).contains(&d), "cans thrown {d} m");
    }
    assert!(!lures.is_empty());
    for e in &down {
        let (p, bk) = (e["a"].as_i64().unwrap() as usize, e["bld"].as_i64().unwrap() as i32);
        assert_eq!(s.H.b.data[p], bk);
        assert!(bunkers.iter().any(|&b| s.world.b.child.data[b] == bk));
    }
    if !bunkers.is_empty() {
        assert!(!down.is_empty(), "nobody went down into a bunker");
    }
    resumes_exactly(&snap, &native, 1);
}

/// Cars stuck on the road at 21:00, the dead beside some of them: drivers wait, take a pickup
/// across the fields, or get everyone out and walk; a car abandoned is empty and stays where
/// it stood, its riders on foot (the driver's group with them, anyone else thinking for
/// themselves); nobody is left listed in a car they are not in.
#[test]
fn stuck_on_the_road() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=21", "mind.enabled=false"]);
    let n = snap.sim.H.n as usize;
    let s = &snap.sim;
    let cars: Vec<(usize, Vec<usize>)> = (0..s.V.n as usize)
        .filter(|&v| s.V.state.data[v] == 0 && s.V.owner.data[v] >= 0)
        .filter_map(|v| {
            let o = s.V.owner.data[v] as usize;
            let h = &s.H;
            if !(h.alive.data[o] && h.age.data[o] >= 25 && h.mobile.data[o] && h.b.data[o] >= 0) {
                return None;
            }
            let mut riders = vec![o];
            riders.extend(
                (0..n)
                    .filter(|&q| q != o && h.hh.data[q] == h.hh.data[o] && h.alive.data[q] && h.b.data[q] >= 0)
                    .take(2),
            );
            Some((v, riders))
        })
        .step_by(3)
        .take(30)
        .collect();
    assert!(cars.len() >= 20);
    let ne = snap.sim.world.e_u.data.len();
    for (k, (v, riders)) in cars.iter().enumerate() {
        let e = (k * 97) % ne;
        let nd = snap.sim.world.e_u.data[e] as usize;
        let (x, y) = (snap.sim.world.node_x.data[nd], snap.sim.world.node_y.data[nd]);
        let s = &mut snap.sim;
        for (_, list) in s.V.parked_at.0.iter_mut() {
            list.retain(|&q| q != *v as i64);
        }
        s.V.state.data[*v] = 2;
        s.V.edge.data[*v] = e as i32;
        s.V.x.data[*v] = x;
        s.V.y.data[*v] = y;
        s.V.stuck.data[*v] = 5 + k as i32;
        s.V.speed.data[*v] = 0.0;
        s.V.kind.data[*v] = (k % 2) as i8; // cars and pickups
        s.V.b.data[*v] = -1;
        s.V.occ.0.push((*v as i64, riders.iter().map(|&p| p as i64).collect()));
        match s.traffic.q.0.iter_mut().find(|(q, _)| *q == e as i64) {
            Some(q) => q.1.push_back(*v as i64),
            None => s.traffic.q.0.push((e as i64, std::iter::once(*v as i64).collect())),
        }
        s.traffic.active.0.push(*v as i64);
        for &p in riders {
            let h = &mut s.H;
            h.mode.data[p] = 2;
            h.veh.data[p] = *v as i32;
            h.b.data[p] = -1;
            h.x.data[p] = x;
            h.y.data[p] = y;
            h.moving.data[p] = true;
            h.asleep.data[p] = false;
            h.driving.data[p] = 8.0;
        }
        if k % 3 == 0 {
            spawn(&mut snap, x + 3.0, y, -1, 0);
        }
    }
    let drivers: Vec<usize> = cars.iter().map(|c| c.1[0]).collect();
    alert(&mut snap, cars.iter().flat_map(|c| c.1.clone()));
    let mut r = attached(snap.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let s = r.sim();
    let mut tally = std::collections::BTreeMap::new();
    for (v, riders) in &cars {
        let d = riders[0];
        *tally.entry(action_name(s.H.action.data[d])).or_insert(0) += 1;
        // (a passenger may get everyone out too)
        let gone = events(&reps, "abandon_car").iter().any(|e| e["v"] == *v as i64);
        if gone {
            assert_eq!(s.V.state.data[*v], 4, "car {v} left, not abandoned");
            assert!(!s.V.occ.0.iter().any(|(k, _)| *k == *v as i64));
            for &p in riders {
                assert!(s.H.mode.data[p] == 1 && s.H.veh.data[p] < 0);
                assert!(
                    (s.H.x.data[p], s.H.y.data[p]) == (s.V.x.data[*v], s.V.y.data[*v])
                        || s.actions.tow.data[p] == d as i32
                );
            }
            let a = events(&reps, "abandon_car").iter().find(|e| e["v"] == *v as i64).unwrap()["a"].as_i64().unwrap()
                as usize;
            assert!(s.H.moving.data[a] && s.H.target_b.data[a] >= 0, "{a} left the car and is going nowhere");
        }
        if !gone && !evs_of(&reps, "offroad", d).is_empty() {
            assert_eq!(s.V.state.data[*v], 3);
            assert_eq!(s.V.edge.data[*v], -1);
            assert!(s.V.kind.data[*v] == 1 && s.H.driving.data[d] >= 6.0);
        }
    }
    eprintln!("drivers: {tally:?}");
    assert!(drivers.iter().all(|&d| s.H.alive.data[d]));
    assert!(!events(&reps, "abandon_car").is_empty());
    resumes_exactly(&snap, &native, 1);
}

/// Deputies man the roadblocks in the first days (a post short of three), each to a spot at
/// the post; a call for help on the radio is answered only by someone who heard it (a radio
/// of their own, or one in the building), has a car there, is outside the caller's group and
/// near enough; an old call by nobody.
#[test]
fn roadblocks_and_radio_calls() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10", "mind.enabled=false"]);
    let n = snap.sim.H.n as usize;
    let deputies: Vec<usize> = (0..n).filter(|&p| snap.sim.H.job.data[p] == 5 && snap.sim.H.alive.data[p]).collect();
    eprintln!("deputies {}", deputies.len());
    let (px, py) = (snap.sim.world.b.x.data[0] as f64 + 300.0, snap.sim.world.b.y.data[0] as f64);
    snap.sim.posts.push(SimPostsItem { edges: vec![], x: px, y: py, staff: 0 });
    // the call: someone at home, at 10:00
    let caller = at_home_adults(&snap, 50)[7];
    let cb = snap.sim.H.b.data[caller] as i64;
    snap.sim.help_calls.push(SimHelpCallsItem { tick: 0, caller: caller as i64, b: cb });
    // everyone with a car at home hears it, and they are the kind who go
    let with_car: Vec<usize> = (0..n)
        .filter(|&p| {
            let h = &snap.sim.H;
            h.alive.data[p]
                && h.age.data[p] >= 25
                && h.mobile.data[p]
                && h.b.data[p] >= 0
                && snap.sim.V.parked_at.0.iter().any(|(b, vs)| {
                    *b == i64::from(h.b.data[p]) && vs.iter().any(|&v| snap.sim.V.owner.data[v as usize] == p as i32)
                })
        })
        .take(400)
        .collect();
    for &p in &with_car {
        snap.sim.H.radio.data[p] = 2;
        snap.sim.H.compassion.data[p] = 10.0;
    }
    alert(&mut snap, deputies.iter().chain(&with_car).copied());
    let mut r = attached(snap.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let s = r.sim();
    let guards: Vec<usize> = deputies.iter().copied().filter(|&p| s.H.action.data[p] == A_GUARD).collect();
    let rescuers: Vec<usize> = (0..n).filter(|&p| s.H.action.data[p] == A_RESCUE).collect();
    eprintln!("guards {}, rescuers {}", guards.len(), rescuers.len());
    for &p in &guards {
        let d = (f64::from(s.H.dest_x.data[p]) - px).hypot(f64::from(s.H.dest_y.data[p]) - py);
        assert!(d <= 20.0 * std::f64::consts::SQRT_2 + 1e-3, "{p} sent {d} m from the post");
    }
    assert!(!guards.is_empty() || deputies.is_empty());
    for &p in &rescuers {
        assert!(with_car.contains(&p), "{p} answered a call they could not hear or drive to");
        assert_eq!(i64::from(s.H.target_b.data[p]), cb);
        assert!(p != caller);
    }
    assert!(!rescuers.is_empty());
    let _ = reps;
    resumes_exactly(&snap, &native, 1);
    // a call a day old: nobody goes
    let mut old = snap.clone();
    old.sim.help_calls[0].tick = -30;
    let mut r = attached(old, &native);
    run_checked(&mut r, 1);
    assert!((0..n).all(|p| r.sim().H.action.data[p] != A_RESCUE));
}

/// Any group at all, to make another of.
fn a_group(r: &Run) -> Group {
    r.sim().social.groups.0.first().expect("a group").1.clone()
}

/// A group of the people who form at home: the first family group with a grown-up follower.
fn a_family_group(r: &Run) -> Group {
    let s = r.sim();
    s.social
        .groups
        .0
        .iter()
        .map(|x| x.1.clone())
        .find(|g| {
            g.kind == "family"
                && g.members.len() >= 3
                && g.members.iter().filter(|&&m| s.H.age.data[m as usize] >= 18).count() >= 2
        })
        .expect("a family group")
}

/// A family group as the engine makes one: they gather when the dead are at the door.
fn a_family() -> Group {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=21"]);
    for &p in &at_home_adults(&snap, 100) {
        let b = snap.sim.H.b.data[p] as usize;
        let (x, y) = (snap.sim.world.b.x.data[b], snap.sim.world.b.y.data[b]);
        spawn(&mut snap, x + 25.0, y, -1, 0);
    }
    let mut r = attached(snap, &native);
    run_checked(&mut r, 2);
    a_group(&r)
}

/// Raids and enclaves: a raid leader on the road keeps going while the dead are not on them;
/// an enclave's leader away from it heads back to their people; a member who tells the group
/// about a bite is either locked away or sent off, and their group knows.
#[test]
fn raids_enclaves_and_a_confession() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=21", "mind.enabled=false"]);
    let who = at_home_adults(&snap, 600);
    for &p in &who {
        let (x, y) = (snap.sim.H.x.data[p], snap.sim.H.y.data[p]);
        let b = snap.sim.H.b.data[p];
        let _ = (x, y, b);
    }
    // family groups form when a household sees the dead: one on each of a few doorsteps
    let homes: Vec<i32> = who.iter().map(|&p| snap.sim.H.b.data[p]).collect();
    let mut seen = std::collections::BTreeSet::new();
    for &b in homes.iter().filter(|&&b| seen.insert(b)).take(60) {
        let bu = b as usize;
        let (x, y) = (snap.sim.world.b.x.data[bu], snap.sim.world.b.y.data[bu]);
        spawn(&mut snap, x + 25.0, y, -1, 0);
    }
    let mut r = attached(snap, &native);
    run_checked(&mut r, 2);
    let base = r.snapshot().clone();
    let fam = a_family_group(&r);
    let gid = fam.gid;
    // 1. a raid: the leader on foot on the road
    let mut s1 = base.clone();
    let l = fam.leader as usize;
    {
        let g = &mut s1.sim.social.groups.0.iter_mut().find(|x| x.0 == gid).unwrap().1;
        g.kind = "raid".into();
        let s = &mut s1.sim;
        s.H.mode.data[l] = 1;
        s.H.b.data[l] = -1;
        // on the road, well away from the dead on the doorsteps
        s.H.x.data[l] += 3000.0;
        s.H.moving.data[l] = true;
        s.H.action.data[l] = A_RAID;
        s.H.decide_now.data[l] = true;
        s.threat.data[l] = 0.0;
    }
    let mut r1 = attached(s1, &native);
    let reps = run_checked(&mut r1, 1);
    assert!(
        evs_of(&reps, "decide", l).is_empty() && r1.sim().H.action.data[l] == A_RAID,
        "the raid leader stopped to think"
    );
    assert!(change(&reps, "on_a_raid") >= 1);
    // 2. an enclave whose leader is away from its base
    let away = who
        .iter()
        .copied()
        .find(|&p| base.sim.H.group.data[p] < 0 && base.sim.H.b.data[p] != base.sim.H.b.data[l])
        .unwrap();
    let home = base.sim.H.b.data[l];
    let mut back = 0;
    for seed_off in 0u32..10 {
        let mut s2 = base.clone();
        {
            let g = &mut s2.sim.social.groups.0.iter_mut().find(|x| x.0 == gid).unwrap().1;
            g.kind = "enclave".into();
            g.base_b = i64::from(home);
            g.leader = away as i64;
            g.members.push(away as i64);
        }
        s2.sim.H.group.data[away] = gid as i32;
        alert(&mut s2, [away]);
        s2.sim.rng.state = s2.sim.rng.state.wrapping_add(u128::from(seed_off) << 64);
        let mut r2 = attached(s2, &native);
        run_checked(&mut r2, 1);
        let s = r2.sim();
        if s.H.action.data[away] == A_SEEK_SAFE {
            assert_eq!(s.H.target_b.data[away], home, "an enclave's leader went somewhere other than its base");
            back += 1;
        }
        assert_ne!(s.H.action.data[away], A_GO_RURAL, "an enclave's leader left for the country");
    }
    eprintln!("enclave leader heads back in {back} of 10");
    assert!(back > 0);
    // 3. a member tells the group about a bite
    let m = fam
        .members
        .iter()
        .map(|&m| m as usize)
        .find(|&m| m != l && base.sim.H.age.data[m] >= 18 && !base.sim.H.asleep.data[m])
        .unwrap();
    let mut told = 0;
    for seed_off in 0u32..400 {
        if told > 2 {
            break;
        }
        let mut s3 = base.clone();
        let s = &mut s3.sim;
        s.H.infected.data[m] = true;
        s.H.knows_bitten.data[m] = true;
        s.H.turn_tick.data[m] = 500;
        s.know.level.data[m] = 2;
        s.know.fight_only.data[m] = false;
        s.H.decide_now.data[m] = true;
        s.H.compassion.data[m] = 0.0; // not one to shut themselves away...
        s.actions.concealed.data[m] = true; // ...and hiding it so far
        s.rng.state = s.rng.state.wrapping_add(u128::from(seed_off) << 64);
        let mut r3 = attached(s3, &native);
        let reps = run_checked(&mut r3, 1);
        if evs_of(&reps, "confess", m).is_empty() {
            continue;
        }
        told += 1;
        let s = r3.sim();
        let locked = !evs_of(&reps, "locked_away", m).is_empty();
        let sent = !evs_of(&reps, "exiled", m).is_empty();
        assert!(locked != sent);
        assert!(s.actions.confessed.data[m]);
        if sent {
            assert!(s.H.group.data[m] < 0 && !s.social.groups.0.iter().any(|g| g.1.members.contains(&(m as i64))));
        } else {
            assert!(s.actions.isolated.data[m] && s.H.action.data[m] == A_ISOLATE);
        }
    }
    eprintln!("confessed in {told} runs");
    assert!(told > 0);
}

/// Out of food at home with the family around them: a group's leader who goes for supplies
/// goes alone and leaves the others minding the place (an errand, `intents.py`), unless
/// someone is already out for it; nobody is towed along. When it is a child the others look to,
/// someone grown goes.
#[test]
fn a_food_run() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=21", "mind.enabled=false"]);
    let who = at_home_adults(&snap, 2000);
    let homes: Vec<i32> = who.iter().map(|&p| snap.sim.H.b.data[p]).collect();
    let mut seen = std::collections::BTreeSet::new();
    for &b in homes.iter().filter(|&&b| seen.insert(b)).take(150) {
        let bu = b as usize;
        let (x, y) = (snap.sim.world.b.x.data[bu], snap.sim.world.b.y.data[bu]);
        spawn(&mut snap, x + 25.0, y, -1, 0);
    }
    let mut r = attached(snap, &native);
    run_checked(&mut r, 2);
    let mut snap = r.snapshot().clone();
    // the dead gone again; the cupboards bare; a few days in
    for z in 0..snap.sim.Z.n as usize {
        snap.sim.Z.alive.data[z] = false;
    }
    let leaders: Vec<usize> =
        snap.sim.social.groups.0.iter().filter(|g| g.1.kind == "family").map(|g| g.1.leader as usize).collect();
    assert!(leaders.len() >= 20, "{} groups", leaders.len());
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
    for (k, &l) in leaders.iter().enumerate() {
        snap.sim.H.decide_now.data[l] = true;
        if k % 2 == 1 {
            snap.sim.H.age.data[l] = 12;
        }
    }
    snap.sim.tick += 3 * 96;
    let mut r = attached(snap.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let s = r.sim();
    let runs = events(&reps, "errand");
    let formed = events(&reps, "group_formed");
    eprintln!("leaders {}, errands {}", leaders.len(), runs.len());
    let (mut for_a_child, mut minded) = (0, 0);
    for e in &runs {
        let p = e["a"].as_i64().unwrap() as usize;
        assert!(s.H.age.data[p] >= 18, "{p}, {}, sent out for food", s.H.age.data[p]);
        let by = e.get("sent_by").and_then(|x| x.as_u64()).map(|l| l as usize);
        // (or those of a family that came together this very tick)
        let l = by.unwrap_or(p);
        assert!(leaders.contains(&l) || formed.iter().any(|e| e["a"] == l), "{l} leads nobody");
        for_a_child += usize::from(by.is_some_and(|l| s.H.age.data[l] == 12));
        assert_eq!(s.H.action.data[p], A_ERRAND);
        let it = s.intents.of.0.iter().find(|x| x.0 == p as i64).expect("the errand is kept").1.clone();
        assert_eq!(it.what, e["what"].as_str().unwrap());
        assert_eq!(i64::from(s.H.target_b.data[p]), it.src);
        assert!(s.actions.tow.data.iter().all(|&t| t != p as i32), "{p} took someone along on a food run");
        assert!(s.intents.busy.0.iter().any(|x| x.1 == p as i64));
        // whoever stays behind minds the place (or, later in the tick, took the children along)
        let base = it.base as i32;
        let there: Vec<usize> = it.r#for.iter().map(|&q| q as usize).filter(|&q| s.H.b.data[q] == base).collect();
        let age = |q: usize| s.H.age.data[q];
        assert!(there.iter().all(|&q| age(q) >= 13) || there.iter().any(|&q| age(q) >= 16), "{there:?} left at {base}");
        minded += usize::from(!there.is_empty());
    }
    assert!(for_a_child > 0 && minded + 3 > runs.len(), "{for_a_child} for a child, {minded} minded");
    // the runner keeps on with it while the dead are not on them
    let reps2 = run_checked(&mut r, 1);
    for e in &runs {
        let p = e["a"].as_i64().unwrap() as usize;
        if r.sim().H.moving.data[p] {
            assert!(evs_of(&reps2, "decide", p).is_empty());
        }
    }
    resumes_exactly(&snap, &native, 1);
}

/// Someone with a neighbour's child in the house for the afternoon, and nothing to eat: they do
/// not walk out on the child because it isn't theirs.
#[test]
fn a_sitter_takes_the_child_along() {
    sitters_go_out(false);
}

/// Nor when the sitter's whole family is there and leaves together: each of them could have minded
/// the child, and none of them stays to. (A family once drove off to another county from beside a
/// sleeping two-year-old.)
#[test]
fn a_sitters_family_takes_the_child_along() {
    sitters_go_out(true);
}

fn sitters_go_out(family: bool) {
    let (snap, native) = start_with(&[
        "run.start_day_of_week=0",
        "run.start_hour=15",
        "mind.enabled=false",
        "humans.food_run_alone=false", // (nobody goes for the others: whoever goes, all go)
    ]);
    let mut r = attached(snap, &native);
    let mut asked = std::collections::BTreeSet::new();
    for _ in 0..36 {
        let reps = r.run_ticks(1, "traffic").unwrap();
        for (kind, by, child) in [("fetch_child", "a", "child"), ("escort", "by", "a")] {
            for e in events(&reps, kind) {
                asked.insert((e[by].as_u64().unwrap() as usize, e[child].as_u64().unwrap() as usize));
            }
        }
    }
    let mut snap = r.snapshot().clone();
    // the two of them in the child's home, everybody else round at the sitter's
    let mut pairs = vec![];
    let mut used = std::collections::BTreeSet::new();
    let w = snap.sim.world.b.clone();
    let h = &mut snap.sim.H;
    for (a, k) in asked {
        let (b, other) = (h.home.data[k], h.home.data[a]);
        let house = |b: i32| w.r#type.data[b as usize] == 0;
        if h.hh.data[a] == h.hh.data[k] || h.age.data[k] >= 13 || !house(b) || !house(other) || !used.insert(b) {
            continue;
        }
        for p in 0..h.n as usize {
            if p != k && h.hh.data[p] == h.hh.data[k] {
                h.mobile.data[p] = false; // (whoever of them gets home this minute is laid up)
            }
            let theirs = family && h.hh.data[p] == h.hh.data[a] && h.alive.data[p];
            let to = if p == a || p == k || theirs {
                b
            } else if h.b.data[p] == b {
                other
            } else {
                continue;
            };
            (h.b.data[p], h.floor.data[p], h.mode.data[p], h.moving.data[p]) = (to, 0, 0, false);
            (h.x.data[p], h.y.data[p]) = (w.x.data[to as usize], w.y.data[to as usize]);
            snap.sim.actions.tow.data[p] = -1;
        }
        pairs.push((a, k, b));
    }
    let any = a_family(); // (to fill in)
    for &(a, k, b) in &pairs {
        let theirs = h.hh_members[h.hh.data[a] as usize].iter().map(|&p| p as usize);
        let with: Vec<usize> = theirs.filter(|&p| p != a && h.b.data[p] == b).collect();
        for p in [a, k].into_iter().chain(with.iter().copied()) {
            (h.aware.data[p], h.asleep.data[p]) = (true, false);
            (h.food.data[p], h.hunger.data[p]) = (0.0, 1.5);
            h.next_decide.data[p] = 1_000_000;
        }
        h.decide_now.data[a] = true;
        if family {
            // the others look to the sitter, and go where the sitter goes
            let gid = snap.sim.social.next_gid;
            snap.sim.social.next_gid += 1;
            let mut g = any.clone();
            (g.gid, g.kind, g.leader, g.base_b, g.name) = (gid, "family".into(), a as i64, i64::from(b), String::new());
            g.members = with.iter().chain([&a]).map(|&p| p as i64).collect();
            for &p in &g.members {
                h.group.data[p as usize] = gid as i32;
            }
            for &p in &with {
                h.action.data[p] = A_FOLLOW;
            }
            snap.sim.social.groups.0.push((gid, g));
        }
        snap.sim.world.b.food.data[b as usize] = 0.0;
    }
    let mut r = attached(snap, &native);
    r.run_ticks(1, "decide").unwrap();
    let h = &r.sim().H;
    // (of a family: those who all went, more than one of them grown)
    let all_went = |a: usize, b: i32| {
        let theirs = || h.hh_members[h.hh.data[a] as usize].iter().map(|&p| p as usize);
        theirs().all(|p| h.b.data[p] != b) && theirs().any(|p| p != a && h.age.data[p] >= 18)
    };
    let gone: Vec<_> = pairs.iter().filter(|&&(a, _, b)| h.b.data[a] != b && (!family || all_went(a, b))).collect();
    eprintln!("{} sitters, {} went out", pairs.len(), gone.len());
    assert!(!gone.is_empty());
    for &&(a, k, b) in &gone {
        assert_ne!(h.b.data[k], b, "{a} left {k}, {}, by themselves", h.age.data[k]);
        assert!(h.hh.data[r.sim().actions.tow.data[k] as usize] == h.hh.data[a], "{k} went with somebody else");
    }
}

/// A husband, a wife, a child, a parent who has just turned, seen on the same floor: those who
/// don't yet know what it means may go to them (`know.loved_p` raised so that every roll goes);
/// each relative rolls once for each of them.
#[test]
fn going_to_a_turned_loved_one() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=21", "know.loved_p=10"]);
    let who = at_home_adults(&snap, 400);
    let h = &snap.sim.H;
    let pairs: Vec<(usize, usize)> = who
        .iter()
        .filter_map(|&p| {
            who.iter()
                .copied()
                .find(|&q| q != p && h.hh.data[q] == h.hh.data[p] && h.floor.data[q] == h.floor.data[p])
                .map(|q| (p, q))
        })
        .step_by(2)
        .take(15)
        .collect();
    assert!(pairs.len() >= 8);
    let mut turned = vec![];
    for &(p, q) in &pairs {
        let (b, f) = (snap.sim.H.b.data[p], snap.sim.H.floor.data[p]);
        snap.sim.H.alive.data[p] = false;
        let (x, y) = (snap.sim.H.x.data[p], snap.sim.H.y.data[p]);
        let z = spawn(&mut snap, x, y, b, f);
        snap.sim.Z.person.data[z] = p as i32;
        turned.push((q, z));
        snap.sim.know.level.data[q] = 1;
        snap.sim.H.aware.data[q] = true;
        snap.sim.H.asleep.data[q] = false;
    }
    let mut r = attached(snap.clone(), &native);
    let reps = run_checked(&mut r, 2);
    let went = events(&reps, "went_to_turned");
    eprintln!("pairs {}, went {}", pairs.len(), went.len());
    for &(q, z) in &turned {
        let rolled = r.sim().know.rolled.0.iter().filter(|x| **x == (q as i64, z as i64)).count();
        assert!(rolled <= 1, "{q} rolled twice for {z}");
    }
    assert!(!went.is_empty());
    for e in &went {
        let (q, z) = (e["a"].as_i64().unwrap() as usize, e["z"].as_i64().unwrap() as usize);
        let p = r.sim().Z.person.data[z] as usize;
        assert!(turned.iter().any(|t| t.1 == z), "{q} went to {z}, who turned before the run");
        assert_eq!(r.sim().H.hh.data[q], r.sim().H.hh.data[p], "{q} went to {z}, not theirs");
    }
    resumes_exactly(&snap, &native, 1);
}

/// Monday 06:30, the dead in the streets of the biggest town while families set off for work
/// and school (Astra's county repro, at small scale): a party leaves together, in one car or on
/// foot, never split between the two. A driver who changes their mind before pulling out keeps
/// the whole party in the car; one who stops in the street calls the car off; one who goes back
/// indoors takes the party in. With every vehicle a two-seater, a bigger party walks (or waits
/// if one of them cannot) and no car is overfilled. Checked after every tick (`consistent`,
/// `seats_hold`) and across a resume taken while parties are on their way.
#[test]
fn a_party_travels_as_one() {
    for two_seaters in [false, true] {
        let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=6.5"]);
        if two_seaters {
            for k in snap.sim.V.kind.data.iter_mut() {
                *k = 2;
            }
        }
        let t = snap.sim.world.towns.iter().max_by(|a, b| a.r.partial_cmp(&b.r).unwrap()).unwrap().clone();
        for k in 0..60 {
            let ang = k as f64 * 2.399;
            let rr = t.r * 0.6 * ((k % 10) as f64 + 1.0) / 10.0;
            spawn(&mut snap, (t.x + rr * ang.cos()) as f32, (t.y + rr * ang.sin()) as f32, -1, 0);
        }
        for k in [1, 7] {
            resumes_exactly(&snap, &native, k);
        }
        let mut a = attached(snap, &native);
        let mut in_cars = 0;
        let mut walking = 0;
        let mut reps = vec![];
        for _ in 0..24 {
            reps.extend(run_checked(&mut a, 1));
            let s = a.sim();
            let h = &s.H;
            for p in 0..h.n as usize {
                let l = s.actions.tow.data[p];
                if l >= 0 && h.alive.data[p] && h.moving.data[p] {
                    if h.rode.data[p] >= 0 {
                        in_cars += 1;
                    } else {
                        walking += 1;
                    }
                }
            }
        }
        let rerouted = change(&reps, "rerouted");
        eprintln!(
            "two-seaters {two_seaters}: towed in cars {in_cars}, on foot {walking}, rerouted {rerouted}, \
             called off {}, back in {}, cannot walk {}",
            change(&reps, "car_called_off"),
            change(&reps, "party_back_in"),
            change(&reps, "party_cannot_walk")
        );
        assert!(walking > 0);
        assert!(rerouted > 0, "no driver changed their mind before pulling out");
        if !two_seaters {
            assert!(in_cars > 0);
        }
    }
}

/// Family by typed ties (partner, parent, guardian, grandparent, siblings), or a partner.
fn kin(s: &Snapshot, i: usize, m: usize) -> bool {
    if s.sim.mood.partner.data[i] == m as i32 {
        return true;
    }
    let t = s.sim.ties.as_ref().expect("native start has typed ties");
    (0..t.0.data.len()).any(|k| {
        (0..=6).contains(&t.2.data[k])
            && ((t.0.data[k] as usize == i && t.1.data[k] as usize == m)
                || (t.0.data[k] as usize == m && t.1.data[k] as usize == i))
    })
}

/// Reunions look for family where they are expected to be, by typed ties (Astra's repro).
/// Monday 14:00, parents told while their children are at school: the children are secretly
/// moved to one far building (the dead have not been seen anywhere). Parents who go for them go
/// to the school or the centre the plans name, or home, never to where the children really are.
/// Then the whole town told at 10:00: everyone who picks reunite has a family member by a typed
/// tie in their household who is not with them (an unrelated housemate is nobody to reunite
/// with). Resumes exactly.
#[test]
fn reunions_by_ties_and_plans() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=14"]);
    let n = snap.sim.H.n as usize;
    let plans = Plans::read(native.clone(), "test.native.zsfx").unwrap();
    let tick = snap.sim.tick;
    // the far building: the one furthest from the town centre that nobody is in
    let far = {
        let w = &snap.sim.world;
        let t = w.towns.iter().max_by(|a, b| a.r.partial_cmp(&b.r).unwrap()).unwrap();
        (0..w.n_b as usize)
            .filter(|&b| snap.sim.b_occ.data[b] == 0)
            .max_by(|&a, &b| {
                let d = |k: usize| (f64::from(w.b.x.data[k]) - t.x).hypot(f64::from(w.b.y.data[k]) - t.y);
                d(a).partial_cmp(&d(b)).unwrap()
            })
            .unwrap() as i32
    };
    let mut parents = vec![];
    let mut moved = vec![];
    {
        let h = &snap.sim.H;
        for c in 0..n {
            if !(h.alive.data[c] && h.age.data[c] < 12 && h.b.data[c] >= 0 && h.b.data[c] != h.home.data[c]) {
                continue;
            }
            let sim_core::tick::routine::Loc::In(at) = plans.want(c, tick).0 else { continue };
            if at != h.b.data[c] {
                continue;
            }
            for &m in &h.hh_members[h.hh.data[c] as usize] {
                let m = m as usize;
                if h.age.data[m] >= 25 && h.alive.data[m] && h.mobile.data[m] && h.b.data[m] != at && kin(&snap, m, c) {
                    parents.push(m);
                }
            }
            moved.push((c, at));
        }
    }
    parents.sort_unstable();
    parents.dedup();
    assert!(moved.len() > 50 && parents.len() > 30, "{} children, {} parents", moved.len(), parents.len());
    for &(c, _) in &moved {
        snap.sim.H.b.data[c] = far;
        snap.sim.H.x.data[c] = snap.sim.world.b.x.data[far as usize];
        snap.sim.H.y.data[c] = snap.sim.world.b.y.data[far as usize];
    }
    sim_core::tick::Run::new(snap.clone()).unwrap(); // still a valid state
    alert(&mut snap, parents.iter().copied());
    resumes_exactly(&snap, &native, 2);
    let mut r = attached(snap.clone(), &native);
    let mut went = 0;
    for _ in 0..4 {
        let reps = run_checked(&mut r, 1);
        let h = &r.sim().H;
        for e in events(&reps, "decide") {
            if e["pick"] != "reunite" {
                continue;
            }
            let p = e["a"].as_u64().unwrap() as usize;
            let to = h.target_b.data[p];
            assert_ne!(to, far, "{p} went straight to where the children secretly are");
            let now = r.sim().tick;
            let ok = to == h.home.data[p]
                || to < 0
                || h.hh_members[h.hh.data[p] as usize].iter().any(|&c| {
                    let c = c as usize;
                    kin(&snap, p, c)
                        && (plans.want(c, now).0 == sim_core::tick::routine::Loc::In(to) || h.home.data[c] == to)
                });
            assert!(ok, "{p} went to {to}: not a school or carer the plans name, nor home");
            went += 1;
        }
    }
    assert!(went > 20, "{went} parents went for their children");

    // the whole town told at 10:00: reunions only with family by typed ties
    let (mut snap, native) = start_with(&MONDAY_10);
    let n = snap.sim.H.n as usize;
    alert(&mut snap, 0..n);
    let mut r = attached(snap.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let before = &snap.sim.H;
    let mut picks = 0;
    for e in events(&reps, "decide") {
        if e["pick"] != "reunite" {
            continue;
        }
        let p = e["a"].as_u64().unwrap() as usize;
        let apart = before.hh_members[before.hh.data[p] as usize].iter().any(|&m| {
            let m = m as usize;
            let with = (before.b.data[p] >= 0 && before.b.data[m] == before.b.data[p])
                || (before.veh.data[p] >= 0 && before.veh.data[m] == before.veh.data[p])
                || (before.group.data[p] >= 0 && before.group.data[m] == before.group.data[p]);
            // (who was with them and has set out in this very tick, before they made up their mind, is gone too)
            let left = with && m < p && r.sim().H.b.data[m] != before.b.data[m];
            m != p && before.alive.data[m] && kin(&snap, p, m) && (!with || left)
        });
        assert!(
            apart,
            "{p} (age {}, b {}) set out to reunite with no family apart: {:?} now {:?}",
            before.age.data[p],
            before.b.data[p],
            before.hh_members[before.hh.data[p] as usize]
                .iter()
                .map(|&m| (m, before.age.data[m as usize], before.b.data[m as usize], kin(&snap, p, m as usize)))
                .collect::<Vec<_>>(),
            before.hh_members[before.hh.data[p] as usize]
                .iter()
                .map(|&m| (r.sim().H.b.data[m as usize], r.sim().H.group.data[m as usize]))
                .collect::<Vec<_>>()
        );
        picks += 1;
    }
    assert!(picks > 100, "{picks}");
}

/// What is inside a place out of sight does not steer anyone (Astra's repro: food at a shop
/// 16.9 km away). Monday 10:00, hungry residents at home with nothing left in the house are
/// told; the same tick is run twice, the second time with every building out of everyone's
/// sight emptied of food, water and medicine. Their choices and destinations are the same: they
/// go by what they expect of a place (a shop's usual shelves, a pantry), and some go further
/// than they can see.
#[test]
fn unseen_stock_does_not_steer() {
    let (mut snap, native) = start_with(&MONDAY_10);
    let who: Vec<usize> = at_home_adults(&snap, 3000).into_iter().step_by(40).take(40).collect();
    assert!(who.len() >= 20, "{}", who.len());
    for &p in &who {
        let s = &mut snap.sim;
        s.H.hunger.data[p] = 3.5;
        s.H.thirst.data[p] = 0.2;
        let b = s.H.b.data[p] as usize;
        s.world.b.food.data[b] = 0.0;
    }
    alert(&mut snap, who.iter().copied());
    const SEE_M: f64 = 900.0;
    let wb = &snap.sim.world.b;
    let far = |b: usize| {
        who.iter().all(|&p| {
            let h = &snap.sim.H;
            (f64::from(wb.x.data[b]) - f64::from(h.x.data[p])).hypot(f64::from(wb.y.data[b]) - f64::from(h.y.data[p]))
                > SEE_M
        })
    };
    let hidden: Vec<usize> = (0..snap.sim.world.n_b as usize).filter(|&b| far(b)).collect();
    let mut bare = snap.clone();
    for &b in &hidden {
        let wb = &mut bare.sim.world.b;
        wb.food.data[b] = 0.0;
        wb.water.data[b] = 0.0;
        wb.chronic.data[b] = 0.0;
        wb.meds.data[b] = 0.0;
    }
    let picks = |s: &Snapshot| {
        let mut r = attached(s.clone(), &native);
        let reps = run_checked(&mut r, 1);
        let out: Vec<(usize, String, i32)> = events(&reps, "decide")
            .iter()
            .map(|e| {
                let p = e["a"].as_u64().unwrap() as usize;
                (p, e["pick"].as_str().unwrap().to_string(), r.sim().H.target_b.data[p])
            })
            .collect();
        out
    };
    let (a, b) = (picks(&snap), picks(&bare));
    let gone_far = a.iter().filter(|(_, k, t)| k == "scavenge" && *t >= 0 && hidden.contains(&(*t as usize))).count();
    eprintln!(
        "{} decisions, {} scavenge, {} of them out of sight; {} buildings hidden",
        a.len(),
        a.iter().filter(|x| x.1 == "scavenge").count(),
        gone_far,
        hidden.len()
    );
    assert_eq!(a, b, "what was out of sight changed a choice");
    assert!(gone_far > 0, "nobody went further than they could see: the test shows nothing");
}

/// Thanks for being led out come once they are out (Astra's repro: the dead on the floor in 600
/// houses at 21:00). Someone who offers to lead the vulnerable out fights a way past the dead at
/// the door. Whoever they got out trusts them for it, once: not while either is still inside,
/// not again on later ticks, and not again after a save. Those who did not get out owe nothing.
#[test]
fn thanks_once_out() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=21"]);
    let h = &snap.sim.H;
    let n = h.n as usize;
    let home: Vec<usize> = (0..n)
        .filter(|&p| {
            h.age.data[p] >= 25
                && h.mobile.data[p]
                && h.b.data[p] == h.home.data[p]
                && h.floor.data[p] == 0
                && snap.sim.world.b.r#type.data[h.b.data[p] as usize] == 0
        })
        .take(600)
        .collect();
    for &p in &home {
        let b = snap.sim.H.b.data[p];
        let (x, y) = (snap.sim.world.b.x.data[b as usize], snap.sim.world.b.y.data[b as usize]);
        spawn(&mut snap, x, y, b, 0);
    }
    alert(&mut snap, home.iter().copied());
    let mut r = attached(snap.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let helps = events(&reps, "help");
    eprintln!("{} offered to lead others out", helps.len());
    assert!(!helps.is_empty(), "nobody offered help");
    let mut owed = std::collections::BTreeMap::new();
    let mut paid = std::collections::BTreeSet::new();
    let mut reps = reps;
    for _ in 0..4 {
        for e in events(&reps, "help") {
            let a = e["a"].as_u64().unwrap() as usize;
            for v in e["people"].as_array().unwrap() {
                owed.insert((a, v.as_u64().unwrap() as usize), e["bld"].as_i64().unwrap() as i32);
            }
        }
        for e in events(&reps, "led_out") {
            let (a, v) = (e["a"].as_u64().unwrap() as usize, e["b"].as_u64().unwrap() as usize);
            let b = owed.get(&(a, v)).unwrap_or_else(|| panic!("{v} thanked {a}, who never offered"));
            assert!(paid.insert((a, v)), "{v} thanked {a} twice");
            let h = &r.sim().H;
            assert_ne!(h.b.data[a], *b, "{a} thanked while still inside");
            assert_ne!(h.b.data[v], *b, "{v} thanked {a} without getting out");
        }
        reps = run_checked(&mut r, 1);
    }
    eprintln!("{} of {} thanked once out", paid.len(), owed.len());
    assert!(!paid.is_empty(), "nobody got out to thank anyone");
    resumes_exactly(&snap, &native, 1);
}

/// Thanks are for getting out together: someone who got out another way, streets from whoever
/// offered to lead them, owes nothing.
#[test]
fn out_by_another_way() {
    for apart in [10.0f32, 400.0] {
        let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=21"]);
        let who = at_home_adults(&snap, 2);
        let (l, v) = (who[0], who[1]);
        let base = snap.sim.H.b.data[l];
        // (families gather when the dead are near)
        for &p in &at_home_adults(&snap, 100) {
            let b = snap.sim.H.b.data[p] as usize;
            let (x, y) = (snap.sim.world.b.x.data[b], snap.sim.world.b.y.data[b]);
            spawn(&mut snap, x + 25.0, y, -1, 0);
        }
        let mut r = attached(snap, &native);
        run_checked(&mut r, 2);
        let mut s = r.snapshot().clone();
        s.sim.Z.alive.data.fill(false);
        let mut g = a_group(&r);
        g.kind = "band".into();
        g.leader = l as i64;
        g.members = vec![l as i64, v as i64];
        g.base_b = i64::from(base);
        g.party0 = vec![v as i64];
        let gid = g.gid;
        s.sim.social.groups.0.retain(|x| x.0 == gid || !x.1.members.iter().any(|&m| m == l as i64 || m == v as i64));
        for x in s.sim.H.group.data.iter_mut().filter(|x| **x == gid as i32) {
            *x = -1;
        }
        match s.sim.social.groups.0.iter_mut().find(|x| x.0 == gid) {
            Some(x) => x.1 = g,
            None => s.sim.social.groups.0.push((gid, g)),
        }
        let (x, y) = (s.sim.world.b.x.data[base as usize], s.sim.world.b.y.data[base as usize]);
        for (p, dx) in [(l, 0.0), (v, apart)] {
            let h = &mut s.sim.H;
            (h.group.data[p], h.b.data[p], h.mode.data[p]) = (gid as i32, -1, 1);
            (h.x.data[p], h.y.data[p], h.moving.data[p]) = (x + dx, y, false);
            (h.next_decide.data[p], h.decide_now.data[p]) = (1_000_000, false);
        }
        let mut r = attached(s, &native);
        let thanked = !events(&r.run_ticks(1, "decide").unwrap(), "led_out").is_empty();
        assert_eq!(thanked, apart < 60.0, "{apart} m apart");
    }
}

/// Put car `v` stuck on road edge `e` with `riders` aboard (the first at the wheel).
fn strand(snap: &mut Snapshot, v: usize, riders: &[usize], e: usize, kind: i8) {
    let nd = snap.sim.world.e_u.data[e] as usize;
    let (x, y) = (snap.sim.world.node_x.data[nd], snap.sim.world.node_y.data[nd]);
    let s = &mut snap.sim;
    for (_, list) in s.V.parked_at.0.iter_mut() {
        list.retain(|&q| q != v as i64);
    }
    s.V.state.data[v] = 2;
    s.V.edge.data[v] = e as i32;
    s.V.x.data[v] = x;
    s.V.y.data[v] = y;
    s.V.stuck.data[v] = 12;
    s.V.speed.data[v] = 0.0;
    s.V.kind.data[v] = kind;
    s.V.b.data[v] = -1;
    s.V.occ.0.push((v as i64, riders.iter().map(|&p| p as i64).collect()));
    match s.traffic.q.0.iter_mut().find(|(q, _)| *q == e as i64) {
        Some(q) => q.1.push_back(v as i64),
        None => s.traffic.q.0.push((e as i64, std::iter::once(v as i64).collect())),
    }
    s.traffic.active.0.push(v as i64);
    for &p in riders {
        let h = &mut s.H;
        h.mode.data[p] = 2;
        h.veh.data[p] = v as i32;
        h.b.data[p] = -1;
        h.x.data[p] = x;
        h.y.data[p] = y;
        h.moving.data[p] = true;
        h.asleep.data[p] = false;
    }
}

/// Only the one at the wheel takes a stuck pickup across the fields, on their own skill and
/// their own cooldown, and is named for it. A skilled passenger beside an unskilled driver is
/// never offered it; with the skills the other way round, the driver goes, the event names
/// them, their cooldown (not the passenger's) is set, and a save before or after changes
/// nothing.
#[test]
fn only_the_driver_goes_offroad() {
    let (mut snap, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=21", "mind.enabled=false"]);
    let n = snap.sim.H.n as usize;
    // pairs of grown-ups at home, each with a car of theirs parked
    let pairs: Vec<(usize, usize, usize)> = {
        let s = &snap.sim;
        let h = &s.H;
        (0..s.V.n as usize)
            .filter(|&v| s.V.state.data[v] == 0 && s.V.owner.data[v] >= 0)
            .filter_map(|v| {
                let o = s.V.owner.data[v] as usize;
                if !(h.alive.data[o] && h.age.data[o] >= 25 && h.mobile.data[o] && h.b.data[o] >= 0) {
                    return None;
                }
                let q = (0..n).find(|&q| {
                    q != o && h.hh.data[q] == h.hh.data[o] && h.alive.data[q] && h.age.data[q] >= 18 && h.b.data[q] >= 0
                })?;
                Some((v, o, q))
            })
            .step_by(2)
            .take(40)
            .collect()
    };
    assert!(pairs.len() >= 30, "{}", pairs.len());
    let ne = snap.sim.world.e_u.data.len();
    let mut due = vec![];
    // the first half: an unskilled driver, a skilled passenger who alone is due to decide;
    // the second half: the other way round
    let half = pairs.len() / 2;
    for (k, &(v, d, p)) in pairs.iter().enumerate() {
        strand(&mut snap, v, &[d, p], (k * 97) % ne, 1);
        let unskilled_driver = k < half;
        let h = &mut snap.sim.H;
        h.driving.data[d] = if unskilled_driver { 2.0 } else { 8.0 };
        h.driving.data[p] = if unskilled_driver { 8.0 } else { 2.0 };
        due.push(if unskilled_driver { p } else { d });
    }
    alert(&mut snap, due.iter().copied());
    let before = snap.sim.actions.offroad_tick.clone();
    for k in [0, 1] {
        resumes_exactly(&snap, &native, k);
    }
    let mut r = attached(snap.clone(), &native);
    let reps = run_checked(&mut r, 1);
    let s = r.sim();
    let tick = s.tick - 1;
    let mut went = 0;
    for (k, &(v, d, p)) in pairs.iter().enumerate() {
        let who = due[k];
        for e in evs_of(&reps, "decide", who) {
            assert!(
                k >= half || !e["opts"].to_string().contains("offroad"),
                "passenger {p} offered to take car {v} off-road: {e}"
            );
        }
        assert_eq!(s.actions.offroad_tick.data[p], before.data[p], "passenger {p}'s cooldown set");
        let off = events(&reps, "offroad").into_iter().filter(|e| e["v"] == v as i64).collect::<Vec<_>>();
        if k < half {
            assert!(off.is_empty(), "car {v} went off-road with {d} (skill 2) at the wheel");
            assert_ne!(s.V.state.data[v], 3);
        } else if !off.is_empty() {
            assert_eq!(off[0]["a"], d as i64, "car {v}: someone else named for the driving");
            assert_eq!(i64::from(s.actions.offroad_tick.data[d]), tick, "driver {d}'s cooldown not set");
            assert_eq!(s.V.state.data[v], 3);
            went += 1;
        }
    }
    eprintln!("{went} of {} skilled drivers went off-road", pairs.len() - half);
    assert!(went > 0, "no skilled driver went off-road");
}
