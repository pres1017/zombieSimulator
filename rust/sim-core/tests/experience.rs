//! What living through the outbreak teaches: encounters do, days on a calendar don't.

mod common;

use common::*;
use sim_core::state::Snapshot;
use sim_core::tick::{lived, practice, Run};

const NOON: [&str; 2] = ["run.start_day_of_week=2", "run.start_hour=14"];

/// Thirty people, each alone in the street with one of the undead on them.
fn fights(s: &mut Snapshot) -> Vec<usize> {
    let ppl = strangers(s, 0, 30);
    for &p in &ppl {
        plain(s, p);
        let (x, y) = (s.sim.H.x.data[p] + 60.0, s.sim.H.y.data[p]);
        put_out(s, p, x, y);
        spawn(s, x + 5.0, y);
    }
    ppl
}

/// The tick, and the encounters stage of it.
fn one(r: &mut Run, native: &[u8], tick: i64) {
    let mut s = r.snapshot().clone();
    tick_to(&mut s, tick);
    *r = attached(s, native);
    r.encounters_alone().unwrap();
}

/// Forty days of knowing about the outbreak are worth nothing by themselves.
#[test]
fn days_alone_teach_nothing() {
    let (snap, native) = start_with(&NOON);
    let mut ends = vec![];
    for aware in [0, 40 * 288] {
        let mut s = snap.clone();
        tick_to(&mut s, 40 * 288);
        let ppl = fights(&mut s);
        ppl.iter().for_each(|&p| s.sim.H.aware_tick.data[p] = aware);
        let mut r = attached(s, &native);
        assert!(ppl.iter().all(|&p| practice(&r, p).unwrap() == 1.0));
        r.encounters_alone().unwrap();
        let h = &r.sim().H;
        ends.push(ppl.iter().map(|&p| (h.alive.data[p], h.infected.data[p], h.injury.data[p])).collect::<Vec<_>>());
    }
    assert_eq!(ends[0], ends[1], "how long they have known changed how the same fights went");
}

/// Contact that goes on is one encounter; broken off for an hour, the next is another. Coming
/// back from a save in between changes nothing.
#[test]
fn a_long_fight_is_one_encounter() {
    let (snap, native) = start_with(&NOON);
    let mut s = snap.clone();
    let ppl = fights(&mut s);
    let t0 = s.sim.tick;
    let mut r = attached(s, &native);
    assert!(r.sim().met.is_none(), "nothing is kept before anyone has met one");
    r.encounters_alone().unwrap();
    let mut left: Vec<usize> = ppl.into_iter().filter(|&p| lived(r.sim(), p) == 1).collect();
    assert!(left.len() >= 10, "{} of 30 came through the first tick of it", left.len());
    // (whoever lives through this tick too: contact is counted by threats_survived)
    let more = |r: &Run, v: &mut Vec<usize>, n: f32| v.retain(|&p| r.sim().H.threats_survived.data[p] == n);
    one(&mut r, &native, t0 + 1);
    more(&r, &mut left, 2.0);
    assert!(left.len() >= 3, "too few still in it: {}", left.len());
    assert!(left.iter().all(|&p| lived(r.sim(), p) == 1), "the same fight counted twice");
    let mut back = resumed(&mut r, &native);
    for r in [&mut r, &mut back] {
        one(r, &native, t0 + 1 + 12);
    }
    assert_eq!(state(&mut r), state(&mut back));
    more(&r, &mut left, 3.0);
    assert!(!left.is_empty());
    assert!(left.iter().all(|&p| lived(r.sim(), p) == 2), "an hour later it is another one");
}

/// Each encounter is worth something, each less than the one before, and never more than fourfold.
#[test]
fn practice_grows_and_levels_off() {
    let (snap, native) = start_with(&NOON);
    let mut s = snap.clone();
    let p = strangers(&s, 0, 1)[0];
    let n = s.sim.H.n as usize;
    let mut worth = vec![];
    for k in 0..5 {
        s.sim.met = Some(sim_core::state::codec::Nd { shape: [n], data: vec![0; n] });
        s.sim.met.as_mut().unwrap().data[p] = k;
        worth.push(practice(&attached(s.clone(), &native), p).unwrap());
    }
    let gains: Vec<f64> = worth.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(worth[0], 1.0);
    assert!(gains.iter().all(|&g| g > 0.0) && gains.windows(2).all(|g| g[1] < g[0]), "{worth:?}");
    s.sim.met.as_mut().unwrap().data[p] = 10_000;
    assert!((3.9..=4.0).contains(&practice(&attached(s, &native), p).unwrap()));
}

/// A small child has no practice of its own, only that of a grown-up of the household beside it.
#[test]
fn a_child_is_as_safe_as_whoever_is_with_it() {
    let (snap, native) = start_with(&NOON);
    let mut s = snap.clone();
    let h = &s.sim.H;
    let (kid, mum) = (0..h.n as usize)
        .filter(|&p| h.dependent.data[p])
        .find_map(|p| {
            let kin = &h.hh_members[h.hh.data[p] as usize];
            kin.iter().map(|&q| q as usize).find(|&q| h.age.data[q] >= 25).map(|q| (p, q))
        })
        .unwrap();
    let home = h.home.data[kid] as usize;
    let n = h.n as usize;
    let others: Vec<usize> = h.hh_members[h.hh.data[kid] as usize].iter().map(|&q| q as usize).collect();
    s.sim.met = Some(sim_core::state::codec::Nd { shape: [n], data: vec![0; n] });
    s.sim.met.as_mut().unwrap().data[mum] = 6;
    s.sim.met.as_mut().unwrap().data[kid] = 50;
    others.iter().for_each(|&q| put_in(&mut s, q, home));
    s.sim.H.asleep.data[mum] = false;
    let with = attached(s.clone(), &native);
    assert_eq!(practice(&with, kid).unwrap(), practice(&with, mum).unwrap());
    assert!(practice(&with, kid).unwrap() > 1.0);
    let far = strangers(&s, 0, 9).into_iter().map(|q| s.sim.H.home.data[q] as usize).find(|&b| b != home).unwrap();
    put_in(&mut s, mum, far);
    assert_eq!(practice(&attached(s, &native), kid).unwrap(), 1.0, "she is across the county");
}

/// A save from before encounters were counted: what they had lived through is not forgotten.
#[test]
fn an_older_save_keeps_what_people_had_learned() {
    let (snap, native) = start_with(&NOON);
    let mut s = snap.clone();
    let ppl = fights(&mut s);
    let old = strangers(&s, 0, 31)[30];
    s.sim.H.threats_survived.data[old] = 50.0;
    let mut r = attached(s, &native);
    r.encounters_alone().unwrap();
    assert!(ppl.iter().any(|&p| lived(r.sim(), p) == 1));
    assert_eq!(lived(r.sim(), old), 3, "fifty ticks of contact are about three encounters");
}
