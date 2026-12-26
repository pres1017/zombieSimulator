//! Phase 3 D2: the past of a run. What it answers is what was so; a view of an earlier moment
//! is the same however the run went on; and writing it down changes nothing.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use common::start_as;
use sim_core::history::view::{Area, Belief, Ending, Place};
use sim_core::history::{kinds, History, View, What};
use sim_core::save::{digest, Policy, Store};
use sim_core::state::Snapshot;
use sim_core::tick::Run;

const TICKS: i64 = 600;
const EVERY: i64 = 50;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("zsim-history-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// How someone really was: building or -1, vehicle or -1, x, y, alive, out of the county,
/// infected, group.
type Truth = (i32, i32, f32, f32, bool, bool, bool, i32);

/// Two days of an outbreak in the small county, closed and opened again on the way at odd
/// moments, with how everyone really was written down beside it every few ticks.
struct Past {
    whole: History,
    /// the same up to some of the saves made on the way
    then: Vec<History>,
    /// the same with the file of its second day damaged
    hurt: History,
    /// the file of its first day
    day: Vec<u8>,
    /// where everyone was after each tick of the first night: building, on which floor, asleep;
    /// or None on the road or dead
    night: Vec<Vec<Option<(i32, i8, bool)>>>,
    /// the undead at the end: who each was, building or -1, x, y, still up
    undead: Vec<(i32, i32, f32, f32, bool)>,
    truth: BTreeMap<i64, Vec<Truth>>,
    digest: String,
    log: Vec<String>,
}

fn county() -> (Snapshot, Vec<u8>) {
    static C: OnceLock<(Snapshot, Vec<u8>)> = OnceLock::new();
    C.get_or_init(|| {
        let (mut snap, native) = start_as(&[]);
        // a bad night: sixty of the dead already in the streets, among the houses
        let h = &snap.sim.H;
        let doors: Vec<_> = (0..60).map(|k| k * 157).map(|p| (h.x.data[p] + 25.0, h.y.data[p] + 25.0)).collect();
        doors.iter().for_each(|&(x, y)| {
            common::spawn(&mut snap, x, y);
        });
        (snap, native)
    })
    .clone()
}

fn truth(r: &Run) -> Vec<Truth> {
    let h = &r.sim().H;
    let one = |p: usize| {
        let gone = h.mode.data[p] == 3;
        let (b, v) = (h.b.data[p], h.veh.data[p]);
        (b, v, h.x.data[p], h.y.data[p], h.alive.data[p], gone, h.infected.data[p], h.group.data[p])
    };
    (0..h.n as usize).map(one).collect()
}

fn rooms(r: &Run) -> Vec<Option<(i32, i8, bool)>> {
    let h = &r.sim().H;
    let indoors = |p: &usize| h.alive.data[*p] && h.mode.data[*p] == common::M_INSIDE;
    (0..h.n as usize)
        .map(|p| Some(p).filter(indoors).map(|p| (h.b.data[p], h.floor.data[p], h.asleep.data[p])))
        .collect()
}

fn past() -> &'static Past {
    static P: OnceLock<Past> = OnceLock::new();
    P.get_or_init(|| {
        let dir = Dir::new("past");
        let (snap, native) = county();
        let (mut store, mut run) = Store::create(&dir.0, snap, native).unwrap();
        let policy = Policy { every: EVERY, keep: 1000, keep_days: 0 };
        store.policy = policy;
        let mut all = BTreeMap::from([(0, truth(&run))]);
        let mut night = vec![rooms(&run)];
        while run.sim().tick < TICKS {
            run.run_ticks(1, "day").unwrap();
            store.after_tick(&mut run).unwrap();
            let t = run.sim().tick;
            if t <= 120 {
                night.push(rooms(&run));
            }
            if t % 7 == 0 || t % EVERY == 0 {
                all.insert(t, truth(&run));
            }
            if [130, 288, 289, 471].contains(&t) {
                store.checkpoint(&mut run, None).unwrap();
                drop((store, run));
                store = Store::open(&dir.0).unwrap();
                store.policy = policy;
                run = store.restore_latest().unwrap().run;
            }
        }
        let log = store.log(store.head().unwrap(), i64::MIN, i64::MAX).unwrap();
        let whole = store.history(store.head().unwrap()).unwrap();
        let saves: Vec<_> = store.list().unwrap().into_iter().map(|c| c.1.unwrap()).collect();
        let few = saves.iter().filter(|c| [50, 150, 288, 350, 600].contains(&c.tick));
        let then: Vec<_> = few.map(|c| store.history(c).unwrap()).collect();
        let bad = Dir::new("hurt");
        for sub in ["ck", "hist"] {
            fs::create_dir_all(bad.0.join(sub)).unwrap();
        }
        for (from, to) in ["", "ck", "hist"].map(|d| (dir.0.join(d), bad.0.join(d))) {
            for f in fs::read_dir(from).unwrap().map(|f| f.unwrap()).filter(|f| f.path().is_file()) {
                fs::copy(f.path(), to.join(f.file_name())).unwrap();
            }
        }
        let first = fs::read(dir.0.join("hist").join(&store.head().unwrap().history[0].file)).unwrap();
        let day = bad.0.join("hist").join(&store.head().unwrap().history[1].file);
        let mut b = fs::read(&day).unwrap();
        let mid = b.len() / 2;
        b[mid..mid + 4].iter_mut().for_each(|x| *x ^= 0x55);
        fs::write(&day, b).unwrap();
        let hurt = Store::open(&bad.0).unwrap();
        let head = hurt.list().unwrap().into_iter().filter_map(|c| c.1.ok()).max_by_key(|c| c.tick).unwrap();
        let hurt = hurt.history(&head).unwrap();
        hurt.now().log(0).unwrap();
        (0..40i64).for_each(|p| drop(hurt.now().path(p * 997 % 9000, 0).unwrap()));
        let z = &run.sim().Z;
        let undead = (0..z.n as usize)
            .map(|k| (z.person.data[k], z.b.data[k], z.x.data[k], z.y.data[k], z.alive.data[k]))
            .collect();
        // open every file before the folder goes: nothing is there to remove it when the tests end
        then.iter().chain([&whole]).for_each(|h| assert!(!h.now().log(0).unwrap().is_empty()));
        Past { digest: digest(&run.snap).unwrap(), truth: all, log, whole, then, hurt, day: first, night, undead }
    })
}

fn whole() -> &'static History {
    &past().whole
}

/// Residents to ask about: some at random and those the log has most to say of.
fn some_people(n: usize) -> Vec<i64> {
    let people = whole().facts.people() as i64;
    let mut v: Vec<i64> = (0..n as i64).map(|k| k * 7919 % people).collect();
    for kind in ["bitten", "grief", "found_child", "gate", "turned", "escaped"] {
        v.extend(common::parse(&past().log, kind).iter().step_by(9).take(n / 6).map(|e| e["a"].as_i64().unwrap()));
    }
    v.sort_unstable();
    v.dedup();
    v
}

/// Writing the history down, or not, or starting to in the middle: the same run.
#[test]
fn recording_changes_nothing() {
    let (snap, native) = county();
    let mut r = common::attached(snap, &native);
    assert!(r.recorder.is_none());
    r.run_ticks(100, "day").unwrap();
    r.record();
    r.run_ticks(300, "day").unwrap();
    r.recorder = None;
    r.run_ticks(TICKS - 400, "day").unwrap();
    assert_eq!(digest(&r.snap).unwrap(), past().digest);
    assert!(r.snap.meta.events == past().log);
}

/// At every moment written down beside the run, everyone is where the history says they were, in
/// the state and the group it says.
#[test]
fn everyone_was_where_it_says() {
    let mut moved = 0;
    let few = some_people(40);
    for (&t, truth) in &past().truth {
        let v = whole().at(t);
        let f = v.frame().unwrap().unwrap();
        for (p, &(b, veh, x, y, alive, gone, infected, group)) in truth.iter().enumerate() {
            let r = &f.people[p];
            let at = if veh >= 0 { -2 - veh } else { b };
            assert_eq!((r.at, f.group[p]), (at, group), "person {p} at tick {t}");
            let bits = (r.s & 1 == 0, r.s & 2 != 0, r.s & 4 != 0);
            assert_eq!(bits, (alive, gone, infected), "person {p} at tick {t}");
            if at < 0 {
                let off = (f32::from(r.x) * 10.0 - x).abs().max((f32::from(r.y) * 10.0 - y).abs());
                assert!(off <= 10.0, "person {p} at tick {t}: {r:?}, really {:?}", truth[p]);
                moved += 1;
            }
        }
        // asked one at a time it is the same
        for &p in &few {
            let s = v.standing(p).unwrap().unwrap();
            let (b, veh, _, _, alive, gone, infected, group) = truth[p as usize];
            let place = match s.place {
                Place::Building(b) => (b, -1),
                Place::Outside(..) => (-1, -1),
                Place::Vehicle(v, ..) => (-1, v),
            };
            assert_eq!(place, (if veh >= 0 { -1 } else { i64::from(b) }, i64::from(veh)), "person {p} at {t}");
            assert_eq!((s.alive, s.gone, s.infected), (alive, gone, infected));
            assert_eq!(s.group, (group >= 0).then_some(i64::from(group)));
        }
    }
    assert!(moved > 10_000, "nobody was on the way anywhere: {moved}");
}

/// Everything there is to ask, about a good many people, houses and groups.
fn everything(v: View) -> Vec<String> {
    let f = v.facts();
    let mut out = vec![];
    let people = some_people(60);
    let mut say = |what: &str, id: i64, a: String| out.push(format!("{what} {id}: {a}"));
    for &p in &people {
        say("standing", p, format!("{:?}", v.standing(p).unwrap()));
        let path = v.path(p, 0).unwrap();
        say("path", p, format!("{path:?}"));
        say("path from", p, format!("{:?}", v.path(p, v.tick() / 2).unwrap()));
        say("path now", p, format!("{:?}", v.path(p, v.tick()).unwrap()));
        say("about", p, format!("{:?}", v.about(What::Person, p, 0).unwrap()));
        say("known", p, format!("{:?}", v.known_to(p, 0).unwrap()));
        say("beliefs", p, format!("{:?}", v.beliefs(p).unwrap()));
        say("news", p, format!("{:?}", v.news_of(p).unwrap()));
        say("undead", p, format!("{:?}", v.undead_of(p).unwrap()));
        say("apart", p, format!("{:?}", v.apart(i64::from(f.hh[p as usize]), 0).unwrap()));
        if let Some(s) = path.last().filter(|s| s.from > 0) {
            say("why", p, format!("{:?}", v.why(p, s.from).unwrap()));
        }
    }
    for g in (0..3000).step_by(97) {
        say("members", g, format!("{:?}", v.members(g).unwrap()));
        say("group", g, format!("{:?}", v.about(What::Group, g, 0).unwrap()));
    }
    for b in (0..f.b_x.len() as i64).step_by(1201) {
        say("visits", b, format!("{:?}", v.visits(b, 0).unwrap()));
        say("visits now", b, format!("{:?}", v.visits(b, v.tick()).unwrap()));
        say("house", b, format!("{:?}", v.about(What::Building, b, 0).unwrap()));
    }
    let (_, x, y, r) = f.towns().next().unwrap();
    let a = Area { x, y, r: r / 3.0 };
    say("area", 0, format!("{:?}", v.happened_in(a, 0).unwrap()));
    // (the days a run was stopped in are counted from other moments, the days themselves are not)
    let days = v.standings(a).unwrap();
    say("standings", 0, format!("{days:?}"));
    for e in v.about(What::Person, people[3], 0).unwrap() {
        // (`line` counts from where that stretch of the log was cut, which differs between the two)
        let who: Vec<_> = v.witnesses(&e).unwrap().iter().map(|w| (w.who, w.saw)).collect();
        say("witnesses", e.n as i64, format!("{who:?}"));
    }
    out
}

/// The past as seen from an earlier moment is the past of a run that got no further: nothing
/// that came later shows, in any answer. Held against the saves made on the way, whose history
/// ends where they do.
#[test]
fn nothing_later_shows() {
    assert!(past().then.len() >= 5);
    for then in &past().then {
        let (a, b) = (everything(then.now()), everything(whole().at(then.end())));
        assert_eq!(a.len(), b.len());
        for (a, b) in a.iter().zip(&b) {
            assert!(a == b, "at tick {}:\n{a}\n{b}", then.end());
        }
        assert!(then.lost().is_empty() && whole().lost().is_empty());
    }
}

/// Asked from the view's own moment on, people (and the undead) are where they are then, not where
/// the day began; asked from later than that, there is nothing to tell.
fn from_this_moment(v: View) {
    let (now, day) = (v.tick(), (v.tick() - 1).div_euclid(288) * 288);
    let mut moved = 0;
    for p in 0..whole().facts.people() as i64 {
        let there = v.standing(p).unwrap().unwrap().place;
        if whole().at(day).standing(p).unwrap().unwrap().place == there {
            continue;
        }
        let path = v.path(p, now).unwrap();
        assert_eq!(
            path.iter().map(|s| (s.from, s.to, s.place)).collect::<Vec<_>>(),
            [(now, None, there)],
            "{p} at {now}"
        );
        if let Place::Building(b) = there {
            let in_it = v.visits(b, now).unwrap();
            assert!(in_it.iter().any(|x| (x.who, x.from, x.to) == (p, now, None)), "{p} in {b} at {now}");
        }
        let hh = i64::from(whole().facts.hh[p as usize]);
        assert_eq!(v.together(p, p, now).unwrap().is_empty(), !v.standing(p).unwrap().unwrap().alive);
        for later in [now + 1, now + 12, now + 300] {
            assert!(v.path(p, later).unwrap().is_empty() && v.together(p, p, later).unwrap().is_empty());
            assert!(v.apart(hh, later).unwrap().is_empty() && v.known_to(p, later).unwrap().is_empty());
            assert!(v.visits(whole().facts.home[p as usize].into(), later).unwrap().is_empty());
        }
        moved += 1;
        if moved == 150 {
            break;
        }
    }
    assert!(moved == 150, "only {moved} had moved by {now}");
    for z in 0..v.frame().unwrap().unwrap().undead.len() as i64 {
        let all = v.path_of_undead(z, 0).unwrap();
        let last = v.path_of_undead(z, now).unwrap();
        assert_eq!(last.iter().map(|s| (s.from, s.place)).collect::<Vec<_>>(), [(now, all.last().unwrap().place)]);
        assert!(v.path_of_undead(z, now + 1).unwrap().is_empty());
    }
}

/// The same, in the middle of a day, where one day meets the next, and in runs that end there.
#[test]
fn asked_from_the_moment_itself() {
    for t in [100, 288, 400, 576, TICKS] {
        from_this_moment(whole().at(t));
    }
    past().then.iter().filter(|h| h.end() >= 150).for_each(|h| from_this_moment(h.now()));
    // at the very start there is only how it began
    let v = whole().at(0);
    for p in some_people(20) {
        assert_eq!(v.path(p, 0).unwrap()[0].place, v.standing(p).unwrap().unwrap().place);
        assert!(v.path(p, 1).unwrap().is_empty());
    }
}

/// While a run is played its past is there up to the last tick, saved or not, and is the same.
#[test]
fn the_run_in_play_has_its_past() {
    let d = Dir::new("live");
    let (snap, native) = county();
    let (mut s, mut r) = Store::create(&d.0, snap, native).unwrap();
    s.policy = Policy { every: 100, ..Policy::default() };
    for _ in 0..150 {
        r.run_ticks(1, "day").unwrap();
        s.after_tick(&mut r).unwrap();
    }
    // only what changed is noted: of the ticks since the last save, a row or two for most people
    let held = r.recorder.as_ref().unwrap().days(288, &[]);
    let rows: usize = held.iter().map(|d| d.1.people.len()).sum();
    assert!(rows > 1000 && rows < 5 * whole().facts.people(), "{rows} rows in 50 ticks");
    let live = s.history_of(&r).unwrap();
    assert_eq!((live.end(), live.recorded()), (150, vec![(0, 150)]));
    assert!(everything(live.now()) == everything(whole().at(150)));
    assert!(everything(live.at(60)) == everything(whole().at(60)));
    // and a day played in one go, saved at other moments, is the same file as one stopped and
    // carried on halfway
    for _ in 150..288 {
        r.run_ticks(1, "day").unwrap();
        s.after_tick(&mut r).unwrap();
    }
    let still_in_parts = s.history_of(&r).unwrap();
    r.run_ticks(1, "day").unwrap();
    s.checkpoint(&mut r, None).unwrap();
    let joined = s.history(s.head().unwrap()).unwrap();
    for t in [100, 200, 288] {
        from_this_moment(still_in_parts.at(t));
        assert!(everything(still_in_parts.at(t)) == everything(joined.at(t)), "at {t}");
    }
    let day = &s.head().unwrap().history[0];
    assert_eq!(day.whole, Some((0, 288)));
    assert!(fs::read(d.0.join("hist").join(&day.file)).unwrap() == past().day);
}

/// What nobody could have known at the time is not said: when the bitten will turn, who the dead
/// at the door used to be.
#[test]
fn secrets_are_kept() {
    let v = whole().now();
    let bitten = common::parse(&past().log, "bitten");
    assert!(bitten.len() > 20 && bitten.iter().all(|e| e["timer_min"].is_i64()));
    let mut told = 0;
    for b in &bitten {
        let a = b["a"].as_i64().unwrap();
        let all = v.about(What::Person, a, 0).unwrap();
        let e = all.iter().find(|e| e.kind == "bitten").unwrap();
        assert!(e.says.get("timer_min").is_none() && e.says.get("z").is_some());
        for e in v.known_to(a, 0).unwrap().iter().filter(|e| e.kind == "bitten") {
            assert!(e.says.get("zp").is_none());
            told += 1;
        }
    }
    assert!(told > 10);
}

/// Before engine 5 some bites carried nothing, and a run carried on from then has them in its log:
/// that it was a clean one shows only hours later, so to them it is a bite like any other.
#[test]
fn an_old_clean_bite_is_told_as_a_bite() {
    let d = Dir::new("clean");
    let (snap, native) = county();
    let (mut s, mut r) = Store::create(&d.0, snap, native).unwrap();
    r.run_ticks(3, "day").unwrap();
    let who = [40i64, 41, 42];
    for a in who {
        assert!(r.snap.sim.H.alive.data[a as usize]);
        r.snap.meta.events.push(format!(r#"{{"t":3,"k":"bite_clean","a":{a},"z":0}}"#));
        r.snap.sim.log.n += 1;
    }
    r.run_ticks(1, "day").unwrap();
    s.checkpoint(&mut r, None).unwrap();
    let past = s.history(s.head().unwrap()).unwrap();
    let v = past.now();
    for a in who {
        assert!(v.about(What::Person, a, 3).unwrap().iter().any(|e| e.kind == "bite_clean"));
        let told = v.known_to(a, 0).unwrap();
        assert!(told.iter().all(|e| e.kind != "bite_clean") && told.iter().any(|e| e.kind == "bitten" && e.t == 3));
    }
}

/// Someone bitten without knowing it has nothing to tell of it until they know.
#[test]
fn a_bite_not_noticed_is_not_told() {
    let d = Dir::new("asleep");
    let (snap, native) = county();
    let (mut s, mut r) = Store::create(&d.0, snap, native).unwrap();
    r.recorder = None;
    r.run_ticks(60, "day").unwrap();
    s.checkpoint(&mut r, None).unwrap();
    let log = s.log(s.head().unwrap(), 0, 60).unwrap();
    let h = &mut r.snap.sim.H;
    let mut who: Vec<usize> = common::parse(&log, "bitten").iter().map(|b| b["a"].as_u64().unwrap() as usize).collect();
    who.retain(|&p| h.alive.data[p]);
    who.truncate(8);
    who.iter().for_each(|&p| h.knows_bitten.data[p] = false);
    r.record();
    r.run_ticks(1, "day").unwrap();
    who.retain(|&p| !r.snap.sim.H.knows_bitten.data[p]);
    who.iter().for_each(|&p| r.snap.sim.H.knows_bitten.data[p] = true);
    r.run_ticks(1, "day").unwrap();
    s.checkpoint(&mut r, None).unwrap();
    let past = s.history(s.head().unwrap()).unwrap();
    assert!(who.len() > 3);
    for p in who {
        let told = [61, 62]
            .map(|t| past.at(t).known_to(p as i64, 0).unwrap().iter().any(|e| e.kind == "bitten" && e.says["a"] == p));
        assert_eq!(told, [false, true], "person {p}");
        assert!(past.at(61).about(What::Person, p as i64, 0).unwrap().iter().any(|e| e.kind == "bitten"));
    }
}

/// Who learned of a death: those the engine says know, each from the tick they did; and what
/// their family believes at every step is what they could: together, last seen there and then, or
/// dead, once they have heard.
#[test]
fn a_family_hears_of_a_death() {
    let v = whole().now();
    let (mut heard, mut unknowing) = (0, 0);
    for e in common::parse(&past().log, "grief").iter().filter(|e| e["heard"].is_i64()) {
        let (q, dead, t) = (e["a"].as_i64().unwrap(), e["b"].as_i64().unwrap(), e["t"].as_i64().unwrap());
        let l = *v.news_of(dead).unwrap().iter().find(|l| i64::from(l.who) == q).unwrap();
        assert_eq!((i64::from(l.t), i64::from(l.by)), (t, e["heard"].as_i64().unwrap()));
        let died = t - e["late"].as_i64().unwrap();
        let what = |t: i64| {
            let all = whole().at(t).beliefs(q).unwrap();
            all.into_iter().find(|b| b.0 == dead).map(|b| b.2)
        };
        let Some(after) = what(t + 1) else { continue }; // a friend, not family
        assert_eq!(after, Belief::Dead { since: t, by: i64::from(l.by) });
        heard += 1;
        // between the death and the word of it they do not know, and nothing says so
        if t > died + 1 {
            assert!(!whole().at(died + 1).standing(dead).unwrap().unwrap().alive);
            match what(t).unwrap() {
                Belief::LastSeen { t: seen, place } => {
                    assert!(seen <= died + 1);
                    // (that is where they were)
                    let then = whole().at(seen).standing(dead).unwrap().unwrap();
                    assert_eq!(then.place, place);
                    unknowing += 1;
                }
                Belief::NotSeen => {}
                b => panic!("{q} of {dead} at {t}: {b:?}"),
            }
            assert!(whole().at(t).known_to(q, 0).unwrap().iter().all(|e| e.kind != "grief" || e.says["b"] != dead));
        }
    }
    assert!(heard > 3 && unknowing > 0, "{heard} heard, {unknowing} of them did not know before");
}

/// Households: each time apart begins when someone went and ends when all are together again,
/// checked against where they really were.
#[test]
fn families_part_and_meet() {
    let f = &whole().facts;
    let v = whole().now();
    let mut ends = BTreeMap::<String, usize>::new();
    for hh in (0..f.members.len()).step_by(11) {
        let who = &f.members[hh];
        let all = v.apart(hh as i64, 0).unwrap();
        for a in &all {
            *ends.entry(format!("{:?}", a.ending)).or_default() += 1;
            assert_eq!(a.to.is_none(), a.ending == Ending::StillApart);
            assert!(a.sides.len() > 1);
            // they lost someone if one of them was still about before, and is not after
            let Some(t) = a.to else { continue };
            let about = |t: i64| -> Vec<i64> {
                let is = |&&p: &&i64| whole().at(t).standing(p).unwrap().is_some_and(|s| s.alive && !s.gone);
                who.iter().filter(is).copied().collect()
            };
            assert_eq!(a.ending == Ending::Loss, about(t) != about(t + 1), "household {hh}: {a:?}");
        }
        for (&t, truth) in &past().truth {
            let live: Vec<_> = who.iter().map(|&p| truth[p as usize]).filter(|x| x.4 && !x.5).collect();
            let indoors = live.iter().all(|x| x.0 >= 0 && x.1 < 0);
            let places: BTreeSet<i32> = live.iter().map(|x| x.0).collect();
            // (what is so after tick t - 1 is so in the view at t)
            let apart = all.iter().any(|a| a.from.unwrap_or(-1) < t && a.to.is_none_or(|e| e >= t));
            if indoors {
                assert_eq!(apart, places.len() > 1, "household {hh} at {t}: {live:?}\n{all:?}");
            }
        }
    }
    assert!(ends.len() == 3 && ends.values().all(|&n| n > 3), "{ends:?}");
}

/// Two people outdoors are together when they are near each other, and not when they are not.
#[test]
fn near_is_together() {
    let mut n = [0; 2];
    for (&t, truth) in past().truth.iter().filter(|x| *x.0 >= 140).step_by(4) {
        let out = |p: &usize| truth[*p].0 < 0 && truth[*p].1 < 0 && truth[*p].4 && !truth[*p].5;
        let mut out: Vec<usize> = (0..truth.len()).filter(out).collect();
        out.sort_by(|&a, &b| truth[a].2.total_cmp(&truth[b].2));
        for w in out.windows(4).take(60) {
            let (a, b) = (w[0], w[3]);
            let far = f64::from(truth[a].2 - truth[b].2).hypot(f64::from(truth[a].3 - truth[b].3));
            if (80.0..=200.0).contains(&far) {
                continue;
            }
            let all = whole().at(t).together(a as i64, b as i64, 0).unwrap();
            assert_eq!(all.last().is_some_and(|x| x.1.is_none()), far < 80.0, "{a} and {b}, {far} m apart at {t}");
            n[usize::from(far < 80.0)] += 1;
        }
    }
    assert!(n[0] > 50 && n[1] > 50, "{n:?}");
}

/// Why someone left home: what they were doing, with whom, and what the log says of it.
#[test]
fn there_is_a_reason() {
    let v = whole().now();
    let f = &whole().facts;
    let (mut left, mut told, mut routine, mut decided) = (0, 0, 0, 0);
    for p in some_people(450) {
        let path = v.path(p, 0).unwrap();
        for w in path.windows(2) {
            if w[0].place != Place::Building(i64::from(f.home[p as usize])) {
                continue;
            }
            left += 1;
            let why = v.why(p, w[1].from).unwrap().unwrap();
            assert_eq!((why.doing, why.routine), (w[1].doing, w[1].routine));
            assert!(why.said.iter().all(|e| e.t <= w[1].from));
            for &q in why.with.iter().take(3) {
                let theirs = v.path(q, 0).unwrap();
                assert!(theirs.iter().any(|s| s.place == w[0].place && s.to == Some(w[1].from)), "{q} with {p}");
            }
            routine += usize::from(why.routine);
            decided += usize::from(why.said.iter().any(|e| e.kind == "decide"));
            told += usize::from(why.routine || !why.said.is_empty() || why.doing != Some("routine"));
        }
    }
    assert!(left > 300 && routine > 0 && decided > 50, "{left} left, {routine} {decided}");
    assert!(told * 100 >= left * 97, "{told} of {left} departures have a reason");
}

/// Everything the log has to say in two days is in a form this knows: no line has a field
/// nobody has said the meaning of, and what is said to be a person, a building or a group is one.
#[test]
fn every_line_is_understood() {
    let f = &whole().facts;
    let mut seen = BTreeMap::<(String, String), i64>::new();
    for l in &past().log {
        let kind = serde_json::from_str::<serde_json::Value>(l).unwrap()["k"].as_str().unwrap().to_string();
        for (k, v) in kinds::fields(l) {
            let what = kinds::role(&kind, k).unwrap_or_else(|| panic!("{k} in {l}"));
            for n in kinds::numbers(v).filter(|_| what.is_some()) {
                let most = match what.unwrap() {
                    What::Person => f.people() as i64,
                    What::Building => f.b_x.len() as i64,
                    _ => 1 << 20,
                };
                assert!((-1..most).contains(&n), "{k} in {l}");
                let e = seen.entry((kind.clone(), k.to_string())).or_default();
                *e = n.max(*e);
            }
        }
    }
    assert!(seen.len() > 60, "{}", seen.len());
}

/// A day whose file is damaged is said to be lost; every other day still answers, and the same.
#[test]
fn a_lost_day_is_said_to_be_lost() {
    let h = &past().hurt;
    let lost = h.lost();
    assert_eq!(lost.iter().map(|x| x.0.whole.unwrap()).collect::<Vec<_>>(), [(288, 576)]);
    for p in some_people(60) {
        for t in [0, 100, 288, 590] {
            assert_eq!(h.at(t).standing(p).unwrap(), whole().at(t).standing(p).unwrap());
        }
        assert_eq!(h.at(400).standing(p).unwrap(), None);
        assert_eq!(h.at(288).path(p, 0).unwrap(), whole().at(288).path(p, 0).unwrap());
        // over the gap: what is known on either side, and nothing made up between
        let over = h.now().path(p, 0).unwrap();
        assert!(over.iter().all(|s| s.from <= 288 || s.from >= 576));
        let all = h.now().about(What::Person, p, 0).unwrap();
        let mut want = whole().now().about(What::Person, p, 0).unwrap();
        want.retain(|e| all.contains(e) || !(288..576).contains(&e.t));
        assert_eq!(all, want);
        // who left a building or a group on the lost day is not still there after it
        let (last, home) = (&past().truth[&TICKS], whole().facts.home[p as usize]);
        let there = h.now().visits(home.into(), 0).unwrap();
        let there: BTreeSet<i64> = there.iter().filter(|v| v.to.is_none()).map(|v| v.who).collect();
        assert_eq!(there, (0..last.len()).filter(|&q| last[q].0 == home && last[q].1 < 0).map(|q| q as i64).collect());
        for g in past().truth.iter().map(|t| t.1[p as usize].7).filter(|g| *g >= 0).collect::<BTreeSet<_>>() {
            let of = h.now().members(g.into()).unwrap();
            let of: BTreeSet<i64> = of.iter().filter(|m| m.to.is_none()).map(|m| m.who).collect();
            assert_eq!(of, (0..last.len()).filter(|&q| last[q].7 == g).map(|q| q as i64).collect(), "group {g}");
        }
    }
}

/// A run that was not recorded, or was saved before there was a record, has its log: what can be
/// read off that is answered, and what cannot is not made up. It can be recorded from now on.
#[test]
fn a_run_without_a_record() {
    let d = Dir::new("bare");
    let (snap, native) = county();
    let (mut s, mut r) = Store::create(&d.0, snap, native).unwrap();
    r.recorder = None;
    s.policy = Policy { every: 40, ..Policy::default() };
    let go = |s: &mut Store, r: &mut Run, n: i64| {
        for _ in 0..n {
            r.run_ticks(1, "day").unwrap();
            s.after_tick(r).unwrap();
        }
        s.checkpoint(r, None).unwrap();
        s.history(s.head().unwrap()).unwrap()
    };
    let h = go(&mut s, &mut r, 100);
    let (v, w) = (h.now(), whole().at(100));
    assert!(h.recorded().is_empty() && h.lost().is_empty());
    let (_, x, y, wide) = whole().facts.towns().next().unwrap();
    let a = Area { x, y, r: wide / 4.0 };
    let here = v.happened_in(a, 0).unwrap();
    assert!(here.len() > 20 && here == w.happened_in(a, 0).unwrap());
    assert!(v.log(0).unwrap() == w.log(0).unwrap());
    for p in some_people(60) {
        assert_eq!(v.about(What::Person, p, 0).unwrap(), w.about(What::Person, p, 0).unwrap());
        assert_eq!(v.standing(p).unwrap(), None);
        assert!(v.path(p, 0).unwrap().is_empty() && v.beliefs(p).unwrap().iter().all(|b| b.2 == Belief::NotSeen));
    }
    r.record();
    let h = go(&mut s, &mut r, 60);
    assert_eq!(h.recorded(), [(100, 160)]);
    for p in some_people(60) {
        assert_eq!(h.at(130).standing(p).unwrap(), whole().at(130).standing(p).unwrap());
        assert_eq!(h.at(90).standing(p).unwrap(), None);
        assert_eq!(h.now().about(What::Person, p, 0).unwrap(), whole().at(160).about(What::Person, p, 0).unwrap());
    }
}

/// Who was there when someone died or was attacked: everyone awake on that floor of that building
/// before and after it is named, and nobody who slept through it or was elsewhere.
#[test]
fn those_who_were_there_saw_it() {
    let v = whole().at(120);
    let (mut there, mut not, mut told) = (0, 0, 0);
    for e in v.log(0).unwrap().iter().filter(|e| matches!(e.kind.as_str(), "death" | "bitten")) {
        let [before, after] = [0, 1].map(|k| &past().night[(e.t + k) as usize]);
        let a = e.says["a"].as_i64().unwrap();
        // (someone who came in, or changed floors, in that very tick is no test)
        let Some((b, floor, _)) = before[a as usize].filter(|x| e.says["bld"] == x.0) else { continue };
        if after[a as usize].is_some_and(|x| (x.0, x.1) != (b, floor)) {
            continue;
        }
        let saw = v.witnesses(e).unwrap();
        let named: BTreeSet<i64> = saw.iter().map(|w| w.who.into()).collect();
        assert!(!named.contains(&a) && named.len() == saw.len());
        for (p, x) in before.iter().zip(after).enumerate().filter(|x| x.0 as i64 != a) {
            let (Some(x), Some(y)) = x else { continue };
            if *x == (b, floor, false) && x == y {
                assert!(named.contains(&(p as i64)), "{p} was there: {e:?}");
                there += 1;
            } else if x == y {
                assert!(!named.contains(&(p as i64)), "{p} was elsewhere or asleep: {e:?}");
                not += usize::from(x.0 == b);
            }
        }
        // and those who saw it can tell of it
        for w in saw.iter().filter(|w| w.saw).take(2) {
            assert!(v.known_to(w.who.into(), e.t).unwrap().iter().any(|x| x.n == e.n));
            told += 1;
        }
    }
    assert!(there > 10 && not > 30 && told > 10, "{there} {not} {told}");
}

/// The dead who get up are still who they were: from the person to the one of the undead and on.
#[test]
fn the_dead_keep_their_names() {
    let v = whole().now();
    let up = common::parse(&past().log, "turned").len() + common::parse(&past().log, "rose").len();
    let mut n = 0;
    for (z, &(p, b, x, y, up)) in past().undead.iter().enumerate() {
        if p >= 0 {
            let (which, t) = v.undead_of(p.into()).unwrap().unwrap();
            assert_eq!(which, z as i64);
            assert!(!v.standing(p.into()).unwrap().unwrap().alive);
            assert!(whole().at(t).undead_of(p.into()).unwrap().is_none(), "{p} rose in tick {t}, not before");
            n += 1;
        }
        let last = v.path_of_undead(z as i64, 0).unwrap();
        match last.last().unwrap().place {
            Place::Building(at) => assert_eq!(at, i64::from(b)),
            Place::Outside(ax, ay) if up => {
                assert!(b < 0 && (ax - f64::from(x)).abs() <= 50.0 && (ay - f64::from(y)).abs() <= 50.0, "{z}");
            }
            _ => {}
        }
    }
    assert!(n > 100 && n <= up, "{n} of {up}");
}

/// Questions of a person, a place, a group and a circle on the map find every line there is and
/// no other, held against reading the log through; stays in a building and time in a group are
/// what everyone's places say.
#[test]
fn nothing_is_missed() {
    let v = whole().now();
    let log: Vec<serde_json::Value> = past().log.iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    let ids = |v: &sim_core::history::view::Event| v.n;
    let mut held = 0;
    for p in some_people(60) {
        let found: BTreeSet<u64> = v.about(What::Person, p, 0).unwrap().iter().map(ids).collect();
        for (n, e) in log.iter().enumerate() {
            let named = ["a", "b"].iter().any(|k| e[k] == p)
                || e["people"].as_array().is_some_and(|a| a.iter().any(|x| *x == p));
            if named && !matches!(e["k"].as_str().unwrap(), "roadblocks" | "route_incident") {
                assert!(found.contains(&(n as u64)), "{p}: {e}");
                held += 1;
            }
            if found.contains(&(n as u64)) {
                assert!(past().log[n].contains(&p.to_string()));
            }
        }
    }
    assert!(held > 500);
    let (_, x, y, wide) = whole().facts.towns().next().unwrap();
    let a = Area { x, y, r: wide / 4.0 };
    let found: BTreeSet<u64> = v.happened_in(a, 0).unwrap().iter().map(ids).collect();
    let f = &whole().facts;
    // (to hear of a place is not to be there)
    assert!(found.iter().all(|&n| log[n as usize]["k"] != "learn"));
    for (n, e) in log.iter().enumerate().filter(|e| e.1["k"] != "learn") {
        let near = |x: f64, y: f64| (x - a.x).hypot(y - a.y) <= a.r;
        let at = |k: &str| e[k].as_f64();
        let b = e["bld"].as_u64().is_some_and(|b| near(f.b_x[b as usize].into(), f.b_y[b as usize].into()));
        let there = b || matches!((at("x"), at("y")), (Some(x), Some(y)) if near(x, y));
        // (someone is a few metres from the middle of the building they are in: on the very edge
        // either answer will do)
        let edge = |x: f64, y: f64| ((x - a.x).hypot(y - a.y) - a.r).abs() < 15.0;
        let door = e["bld"].as_u64().is_some_and(|b| edge(f.b_x[b as usize].into(), f.b_y[b as usize].into()));
        if door || matches!((at("x"), at("y")), (Some(x), Some(y)) if edge(x, y)) {
            continue;
        }
        assert_eq!(found.contains(&(n as u64)), there, "{e}");
    }
    assert!(found.len() > 1000);
    // buildings and groups
    let busy: BTreeSet<i64> =
        log.iter().filter(|e| e["k"] == "death").filter_map(|e| e["bld"].as_i64()).take(12).collect();
    let groups: BTreeSet<i64> =
        log.iter().filter(|e| e["k"] == "group_join").filter_map(|e| e["g"].as_i64()).take(40).collect();
    let mut stays = 0;
    let visits: Vec<_> = busy.iter().map(|&b| (b, v.visits(b, 0).unwrap())).collect();
    let members: Vec<_> = groups.iter().map(|&g| (g, v.members(g).unwrap())).collect();
    for (&t, truth) in past().truth.iter().filter(|x| *x.0 > 0) {
        let during = |from: i64, to: Option<i64>| (from < t || from == 0) && to.is_none_or(|e| e >= t);
        for (b, all) in &visits {
            let there: Vec<i64> = all
                .iter()
                .filter(|x| during(x.from, x.to))
                .map(|x| x.who)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let really = (0..truth.len()).filter(|&p| i64::from(truth[p].0) == *b && truth[p].1 < 0);
            assert_eq!(there, really.map(|p| p as i64).collect::<Vec<_>>(), "building {b} at {t}");
            stays += there.len();
        }
        for (g, all) in &members {
            let of: BTreeSet<i64> = all.iter().filter(|x| during(x.from, x.to)).map(|x| x.who).collect();
            assert_eq!(
                of,
                (0..truth.len()).filter(|&p| i64::from(truth[p].7) == *g).map(|p| p as i64).collect(),
                "group {g} at {t}"
            );
        }
    }
    assert!(stays > 1000 && members.len() > 20);
}
