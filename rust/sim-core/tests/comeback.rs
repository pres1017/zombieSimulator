//! The county taken back: the Guard comes in and survivors go out with it, town by town.

mod common;

use common::*;
use sim_core::state::Snapshot;
use sim_core::tick::Run;

const DAY: i64 = 288;
/// 06:00, when patrols go out; the dead don't rot, so whoever goes is put down.
const SETS: [&str; 6] = [
    "run.start_day_of_week=2",
    "run.start_hour=6",
    "outside.presence=0",
    "recovery.guard_day=2",
    "zombies.decay_halflife_days=0",
    "recovery.guard_per_day=30",
];

/// `n` of the undead in the street in every town, the alert given this morning, nobody with a gun.
fn overrun(n: usize, sets: &[&str]) -> (Snapshot, Vec<u8>) {
    let (mut s, native) = start_with(&[&SETS[..], sets].concat());
    s.sim.alert_tick = 0;
    s.sim.H.gun.data.iter_mut().for_each(|g| *g = 0);
    s.sim.H.aware.data.iter_mut().for_each(|a| *a = true);
    let towns: Vec<(f64, f64)> = s.sim.world.towns.iter().map(|t| (t.x, t.y)).collect();
    for (x, y) in towns {
        for k in 0..n {
            spawn(&mut s, x as f32 + k as f32, y as f32);
        }
    }
    (s, native)
}

/// The morning of a day, and what it wrote.
fn morning(r: &mut Run, native: &[u8], day: i64) -> Vec<String> {
    let mut s = r.snapshot().clone();
    tick_to(&mut s, day * DAY);
    sated(&mut s);
    *r = attached(s, native);
    r.needs_alone().unwrap().events
}

fn dead_near(r: &Run, town: i64) -> usize {
    let s = r.sim();
    let t = &s.world.towns[town as usize];
    let near = |k: usize| (f64::from(s.Z.x.data[k]) - t.x).hypot(f64::from(s.Z.y.data[k]) - t.y) < 200.0;
    (0..s.Z.n as usize).filter(|&k| s.Z.alive.data[k] && near(k)).count()
}

/// Nobody comes before their day. Then they work outwards from the evacuation road, never where
/// they have not got to yet; the line is held until the all-clear; and it does get to that. Stopped
/// and gone on half way, it is the same.
#[test]
fn town_by_town() {
    let (s, native) = overrun(50, &[]);
    let towns = s.sim.world.towns.len();
    let mut r = attached(s, &native);
    let (mut came, mut held, mut clear) = (None, vec![], None);
    for day in 0..40 {
        let mut again = (day == 5).then(|| resumed(&mut r, &native));
        let ev = morning(&mut r, &native, day);
        if let Some(b) = &mut again {
            assert_eq!(ev, morning(b, &native, day));
            assert_eq!(state(&mut r), state(b));
        }
        if !parse(&ev, "guard_in").is_empty() {
            assert!(came.replace(day).is_none(), "they came twice");
        }
        match &r.sim().recovery.front {
            Some(f) => {
                assert!(f.1.starts_with(&held), "a town given up: {held:?} {:?}", f.1);
                assert!(f.1.len() <= held.len() + 2, "{:?}", f.1);
                held = f.1.clone();
                for k in (0..towns as i64).filter(|k| !held.contains(k)) {
                    assert_eq!(dead_near(&r, k), 50, "somebody was in a town the Guard hasn't got to");
                }
                assert!(r.sim().cordon_end_tick < 0 || r.sim().cordon_end_tick > 40 * DAY);
            }
            None => assert!(came.is_none() && parse(&ev, "sweep").is_empty()),
        }
        if !parse(&ev, "all_clear").is_empty() {
            clear = Some(day);
            break;
        }
    }
    assert_eq!(came, Some(2));
    assert_eq!(held.len(), towns, "every town was taken back");
    let left: usize = (0..towns as i64).map(|k| dead_near(&r, k)).sum();
    assert!(clear.is_some() && left <= 30, "{clear:?}, {left} left");
}

/// Survivors who can handle themselves make it go faster; those who can't don't.
#[test]
fn survivors_join_in() {
    let first = |gun: i8, nerve: f32| {
        let (mut s, native) = overrun(1500, &["recovery.guard_day=0"]);
        s.sim.H.gun.data.iter_mut().for_each(|g| *g = gun);
        s.sim.H.nerve.data.iter_mut().for_each(|x| *x = nerve);
        let mut r = attached(s, &native);
        let sweep = parse(&morning(&mut r, &native, 0), "sweep").remove(0);
        (sweep["streets"].as_i64().unwrap(), sweep["volunteers"].as_i64().unwrap())
    };
    let (alone, n) = first(0, 7.0);
    assert_eq!((alone, n), (30, 0), "nobody has a gun or has lived through one");
    assert_eq!(first(1, 1.0), (30, 0), "nobody dares");
    let (with, n) = first(1, 7.0);
    assert!(n > 50 && with == 30 + (0.3 * n as f64) as i64, "{with} with {n} volunteers");
}

/// Each morning's work is told where it was done: a town the Guard has only just come to is not
/// given what was put down in the one before it.
#[test]
fn sweeps_are_told_where_they_happened() {
    let told = |in_each: [usize; 2]| {
        let (mut s, native) = overrun(0, &[]);
        let towns: Vec<(f64, f64)> = s.sim.world.towns.iter().map(|t| (t.x, t.y)).collect();
        for (n, (x, y)) in in_each.into_iter().zip(&towns) {
            for k in 0..n {
                spawn(&mut s, *x as f32 + k as f32, *y as f32);
            }
        }
        s.sim.recovery.front = Some((0, vec![0, 1]));
        let mut r = attached(s, &native);
        let ev = parse(&morning(&mut r, &native, 2), "sweep");
        let down: Vec<usize> = (0..2).map(|t| in_each[t] - dead_near(&r, t as i64)).collect();
        assert_eq!(down.iter().sum::<usize>(), 30);
        let w = &r.sim().world.towns;
        let want: Vec<_> = (0..2)
            .filter(|&t| down[t] > 0)
            .map(|t| (w[t].name.clone(), w[t].x.round() as i64, w[t].y.round() as i64, down[t] as i64))
            .collect();
        let n = |e: &serde_json::Value, k: &str| e[k].as_i64().unwrap();
        let got: Vec<_> = ev
            .iter()
            .map(|e| (e["place"].as_str().unwrap().to_string(), n(e, "x"), n(e, "y"), n(e, "streets") + n(e, "houses")))
            .collect();
        assert_eq!(got, want);
        got.len()
    };
    assert_eq!(told([40, 0]), 1, "all of it in the first town, though they are at the second");
    assert_eq!(told([40, 40]), 2, "some in each");
}

/// A county of several companies' size gets that many, and they do not stop for the day at the
/// first town that is clear.
#[test]
fn a_bigger_county_gets_a_bigger_guard() {
    let first = |sets: &[&str]| {
        let (s, native) = overrun(50, &[&["recovery.guard_day=0"], sets].concat());
        let mut r = attached(s, &native);
        let ev = parse(&morning(&mut r, &native, 0), "sweep");
        let down: i64 = ev.iter().map(|e| e["streets"].as_i64().unwrap()).sum();
        (down, r.sim().recovery.front.as_ref().unwrap().1.len())
    };
    assert_eq!(first(&[]), (30, 1), "a county of 10,000: one company");
    assert_eq!(first(&["recovery.guard_company=2500"]), (120, 3), "two towns cleared, and on to a third");
}

/// When the state itself starts to go, it wants its soldiers back.
#[test]
fn called_away() {
    let (s, native) = overrun(400, &[]);
    let mut r = attached(s, &native);
    (0..4).for_each(|d| drop(morning(&mut r, &native, d)));
    assert!(r.sim().recovery.front.is_some());
    edit(&mut r, |s| s.sim.util.stress = 0.5);
    let before = r.sim().Z.alive.data.iter().filter(|&&a| a).count();
    let ev = morning(&mut r, &native, 4);
    assert_eq!(parse(&ev, "guard_out").len(), 1);
    assert!(parse(&ev, "sweep").is_empty() && r.sim().recovery.front.is_none());
    assert_eq!(before, r.sim().Z.alive.data.iter().filter(|&&a| a).count());
}

/// Two in five are dead, too many for the shops to keep going; after the all-clear, relief gets
/// through all the same.
#[test]
fn relief_does_not_wait_for_shopkeepers() {
    let level = |over: i64| {
        let (mut s, native) = overrun(0, &["recovery.guard_day=-1"]);
        s.sim.recovery.on_tick = over;
        let n = s.sim.H.n as usize;
        for p in (0..n).filter(|p| p % 5 < 2) {
            if s.sim.H.mode.data[p] == M_INSIDE && s.sim.H.b.data[p] >= 0 {
                s.sim.b_occ.data[s.sim.H.b.data[p] as usize] -= 1;
            }
            (s.sim.H.alive.data[p], s.sim.H.mode.data[p], s.sim.H.b.data[p]) = (false, M_DEAD, -1);
        }
        let mut r = attached(s, &native);
        r.needs_alone().unwrap();
        r.sim().supplies.level
    };
    assert_eq!(level(-1), 0.0);
    assert!(level(0) >= 0.6);
}
