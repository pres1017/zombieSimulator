//! The refuges the broadcast names, what becomes of them, and what each of those who hear of one has heard: from
//! whom, and how old it is. Scenes set by hand on the small county's start, at ten in the morning, with the refuges
//! named as soon as the alert is out, so that the whole life of one fits into a short run. (People go and come by
//! hand: nobody moves in these stages.)

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use sim_core::state::Snapshot;
use sim_core::tick::{Run, StageReport};

const SAW: i8 = 1;
const TOLD: i8 = 4;
const PHONE: i8 = 5;
const ALERT: i8 = 6;
const OPEN: i8 = 1;
const CLOSED: i8 = 2;
const FELL: i8 = 3;
/// Whoever can pass on what they heard does so, whenever it is asked.
const TALK: &str = "refuge.talk_p=1";
const CALL: &str = "refuge.phone_p=1";
/// Every set that works has the broadcast on.
const TUNED_IN: &str = "refuge.broadcast_p=1";
/// The refuges close half an hour after they were named, at tick 6 (else three hours after).
const CLOSE_SOON: &str = "refuge.close_hours=0.5";

fn start(sets: &[&str]) -> Snapshot {
    let base = ["run.start_hour=10", "refuge.announce_hours=0", "refuge.close_hours=3", "refuge.toll_hours=1"];
    let mut s = start_as(&[&base[..], sets].concat()).0;
    s.sim.alert_tick = 0;
    s
}

/// What somebody has heard of a refuge: how it is, as of when, when they heard, how, and from whom.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Report {
    status: i8,
    as_of: i32,
    tick: i32,
    how: i8,
    from: i32,
}

fn news(s: &Snapshot) -> BTreeMap<(usize, usize), Report> {
    let Some((p, b, status, as_of, tick, how, from)) = &s.sim.refuge.news else { return BTreeMap::new() };
    let at = |k: usize| Report {
        status: status.data[k],
        as_of: as_of.data[k],
        tick: tick.data[k],
        how: how.data[k],
        from: from.data[k],
    };
    (0..p.data.len()).map(|k| ((p.data[k] as usize, b.data[k] as usize), at(k))).collect()
}

/// `n` ticks (the same when saved and opened after `at`), and what is so then. Every report is of a place the
/// broadcast named, says what its source could have said, and has one: the broadcast (which only ever says that a
/// place is open), having been there, or somebody who has word of the same place at least as new.
fn play(s: &Snapshot, n: i64, at: &[i64]) -> (Snapshot, Vec<StageReport>) {
    let (mut r, reps) = played(s.clone(), n, "refuge", at);
    let s = r.snapshot().clone();
    let all = news(&s);
    for (&(p, b), x) in &all {
        assert!(s.sim.refuge.places.0.iter().any(|k| k.0 == b as i64), "{p} has heard of {b}, which was never named");
        assert!(x.as_of <= x.tick && i64::from(x.tick) < s.sim.tick, "{p}, {b}: {x:?}");
        match x.how {
            ALERT => assert!(x.from == -1 && x.as_of == x.tick && x.status == OPEN),
            SAW => assert!(x.from == -1 && x.as_of == x.tick),
            _ => {
                assert!([TOLD, PHONE].contains(&x.how));
                let of = all.get(&(x.from as usize, b)).expect("told by somebody who had not heard");
                assert!(of.as_of >= x.as_of, "{p}, {b}: {x:?} from {of:?}");
            }
        }
    }
    let have: BTreeSet<usize> = all.keys().map(|k| k.0).collect();
    let heard = &s.sim.refuge.heard.data;
    assert_eq!(have, (0..heard.len()).filter(|&p| heard[p]).collect());
    (s, reps)
}

fn places(s: &Snapshot) -> Vec<usize> {
    s.sim.refuge.places.0.iter().map(|p| p.0 as usize).collect()
}

fn place(s: &Snapshot, b: usize) -> &sim_core::state::generated::RefugePlacesVal {
    &s.sim.refuge.places.0.iter().find(|p| p.0 == b as i64).unwrap().1
}

/// Named at tick 0, with everybody cut off from the broadcast; and the places.
fn named(sets: &[&str]) -> (Snapshot, Vec<usize>) {
    let mut s = start(sets);
    cut_off(&mut s);
    s.sim.radio_off_tick = 9999;
    let (s, _) = play(&s, 1, &[]);
    let at = places(&s);
    assert!(s.sim.refuge.named && at.len() >= 2);
    (s, at)
}

fn aware(s: &mut Snapshot, ppl: &[usize]) {
    for &p in ppl {
        let h = &mut s.sim.H;
        (h.aware.data[p], h.aware_tick.data[p], h.asleep.data[p]) = (true, 0, false);
    }
}

/// Grown-ups awake at `b`.
fn there(s: &Snapshot, b: usize) -> Vec<usize> {
    let h = &s.sim.H;
    inside_of(s, b).into_iter().filter(|&p| !h.asleep.data[p] && !h.dependent.data[p]).collect()
}

fn siege(s: &mut Snapshot, b: usize) {
    let (x, y) = middle(s, b);
    for at in around(x, y, 30, 12.0) {
        at_the_walls(s, b, at);
    }
    (s.sim.b_hp.data[b], s.sim.b_noise_tick.data[b], s.sim.world.b.hold.data[b]) = (0.01, 1, 5.0);
}

/// The tick something of this kind happened to refuge `b`.
fn at(reps: &[StageReport], kind: &str, b: usize) -> i64 {
    events(reps, kind).iter().find(|e| e["bld"] == b).unwrap_or_else(|| panic!("no {kind}"))["t"].as_i64().unwrap()
}

// ------------------------------------------------------------------ which places are named

#[test]
fn no_refuges_where_they_are_off_or_there_is_no_place() {
    let (s, reps) = play(&start(&["refuge.enabled=false"]), 6, &[]);
    assert!(!s.sim.refuge.named && places(&s).is_empty() && news(&s).is_empty());
    assert!(!reps.iter().flat_map(|r| &r.events).any(|e| e.contains("\"refuge_")));
    // every hospital, clinic, school and church is broken into: the broadcast names nothing
    let mut s = start(&[]);
    for b in 0..s.sim.world.n_b as usize {
        s.sim.b_breached.data[b] |= [8, 9, 10, 11].contains(&s.sim.world.b.r#type.data[b]);
    }
    let (s, _) = play(&s, 8, &[4]);
    assert!(s.sim.refuge.named && places(&s).is_empty() && news(&s).is_empty());
}

/// One of the dead has just got into what would be the hospital: it is passed over.
#[test]
fn a_place_with_the_dead_in_it_is_not_named() {
    let s = start(&[]);
    let (then, _) = play(&s, 1, &[]);
    let hospital = places(&then).into_iter().find(|&b| place(&then, b).kind == "hospital").unwrap();
    let mut s = s;
    dead_inside(&mut s, hospital, 0);
    assert!(!places(&play(&s, 1, &[]).0).contains(&hospital));
}

// ------------------------------------------------------------------ how word of them gets about

/// A has been at one refuge and B at another. Each then goes to stand beside somebody who knows of neither. Each of
/// those learns of the one place, from the one who was there, as it was when they were.
#[test]
fn word_of_one_place_is_only_of_that_place() {
    let (mut s, at) = named(&[]);
    let (x, y) = (at[0], at[1]);
    let c = alone(&s)[0];
    let d = alone_far_from(&s, c)[0];
    let (home_c, home_d) = (s.sim.H.b.data[c] as usize, s.sim.H.b.data[d] as usize);
    let h = &s.sim.H;
    let free = |&p: &usize| h.b.data[p] >= 0 && ![x, y, home_c, home_d].contains(&(h.b.data[p] as usize));
    let ab: Vec<usize> = others(&s, c).into_iter().filter(free).take(2).collect();
    let (a, b) = (ab[0], ab[1]);
    aware(&mut s, &[a, b, c, d]);
    awake_in(&mut s, a, x, 0);
    awake_in(&mut s, b, y, 0);
    let (mut s, _) = play(&s, 2, &[1]);
    assert!(news(&s)[&(a, x)].how == SAW && !news(&s).contains_key(&(a, y)));
    let (fc, fd) = (s.sim.H.floor.data[c], s.sim.H.floor.data[d]);
    awake_in(&mut s, a, home_c, fc);
    awake_in(&mut s, b, home_d, fd);
    let (s, _) = play(&s, 30, &[15]);
    let n = news(&s);
    let of = n[&(c, x)];
    assert_eq!((of.how, of.from, n[&(d, y)].from), (TOLD, a as i32, b as i32));
    assert!(!n.contains_key(&(c, y)) && !n.contains_key(&(d, x)));
    assert!(of.as_of == n[&(a, x)].as_of && of.as_of < of.tick, "old news is told as new");
    assert!(!n.values().any(|r| [ALERT, PHONE].contains(&r.how)));
}

/// With the power on whoever has a set hears that the places are open; without power or a radio nobody does.
#[test]
fn the_broadcast_needs_a_working_set() {
    let mut s = start(&[]);
    s.sim.util.grid_down_tick = Some(-100);
    let heard = |s: &Snapshot| news(s).values().filter(|r| r.how == ALERT).count();
    assert!(heard(&play(&s, 12, &[6]).0) > 0);
    cut_off(&mut s);
    let s = play(&s, 12, &[6]).0;
    assert!(!news(&s).values().any(|r| [ALERT, PHONE].contains(&r.how)));
}

/// The phones work and there is no broadcast. A guardian who was at a refuge calls the child in their care across
/// town; somebody who was there does not call the one they only share a home with. (Where nobody wrote down who is
/// related, they do.)
#[test]
fn family_is_called_about_it_and_a_housemate_is_not() {
    for written in [true, false] {
        let mut s = start(&[TALK, CALL]);
        let ((g, c), (u, v)) = (guardian(&s), housemates(&s));
        let known = s.clone();
        cut_off(&mut s);
        s.sim.util.grid_down_tick = None;
        if !written {
            s.sim.ties = None;
        }
        let (mut s, _) = play(&s, 1, &[]);
        let x = places(&s)[0];
        let far = alone_far_from(&s, g);
        let (hc, hv) = (s.sim.H.b.data[far[0]] as usize, s.sim.H.b.data[far[1]] as usize);
        aware(&mut s, &[g, c, u, v]);
        for (p, b, floor) in [(g, x, 0), (u, x, 1), (c, hc, 0), (v, hv, 0)] {
            awake_in(&mut s, p, b, floor);
        }
        let n = news(&play(&s, 24, &[12]).0);
        if written {
            let of = n[&(c, x)];
            assert!(of.how == PHONE && are_kin(&known, c, of.from as usize), "{of:?}");
            assert!(!n.contains_key(&(v, x)));
        } else {
            assert_eq!((n[&(v, x)].how, n[&(v, x)].from), (PHONE, u as i32));
        }
    }
}

/// Two of one family: one at home with the television on, the other out across town with nobody to ask and no phone.
/// The first has heard of the refuges, the second has not, and nothing pretends that they had.
#[test]
fn one_family_two_pictures() {
    let mut s = start(&["refuge.broadcast_p=0.5"]);
    let (g, c) = guardian(&s);
    let far = alone_far_from(&s, g)[0];
    let (home, x, y) = (s.sim.H.home.data[g] as usize, s.sim.H.x.data[far] + 30.0, s.sim.H.y.data[far]);
    s.sim.util.grid_down_tick = Some(-100);
    s.sim.H.radio.data.fill(0);
    no_dogs(&mut s);
    aware(&mut s, &[g, c]);
    awake_in(&mut s, g, home, 0);
    put_out(&mut s, c, x, y);
    let s = play(&s, 12, &[6]).0;
    let r = Run::new(s).unwrap();
    let (tg, tc) = (r.person_trace(g), r.person_trace(c));
    let heard = tg["refuges"].as_array().unwrap();
    assert!(!heard.is_empty() && heard.iter().all(|x| x["how"] == "alert" && x["status"] == "open"));
    assert!(tc["refuges"].as_array().unwrap().is_empty() && tc["refuge_heard"] == false);
}

/// A has seen one place and B another; both come to stand beside C. C has each from the one who was there, and the
/// two have each other's.
#[test]
fn two_who_tell_of_two_places() {
    let (mut s, at) = named(&[TALK]);
    let c = alone(&s)[0];
    let far = alone_far_from(&s, c);
    let (a, b, home) = (far[0], far[1], s.sim.H.b.data[c] as usize);
    aware(&mut s, &[a, b, c]);
    awake_in(&mut s, a, at[0], 0);
    awake_in(&mut s, b, at[1], 0);
    let (mut s, _) = play(&s, 2, &[]);
    let floor = s.sim.H.floor.data[c];
    awake_in(&mut s, a, home, floor);
    awake_in(&mut s, b, home, floor);
    let n = news(&play(&s, 6, &[3]).0);
    assert_eq!((n[&(c, at[0])].from, n[&(c, at[1])].from), (a as i32, b as i32));
    assert_eq!((n[&(a, at[1])].from, n[&(b, at[0])].from), (b as i32, a as i32));
}

// ------------------------------------------------------------------ what becomes of them

/// Somebody sees the place open and goes home before it closes. Those who are there see it close; the one who left
/// still has it open, as of when they saw it.
#[test]
fn who_left_does_not_know_that_it_closed() {
    let (mut s, at_) = named(&[]);
    let x = at_[0];
    let stay: Vec<usize> = inside_of(&s, x).into_iter().take(2).collect();
    let a = alone(&s)[0];
    let home = s.sim.H.b.data[a] as usize;
    awake_in(&mut s, a, x, 0);
    let (mut s, _) = play(&s, 3, &[]);
    let seen = news(&s)[&(a, x)];
    assert_eq!((seen.status, seen.how), (OPEN, SAW));
    awake_in(&mut s, a, home, 0);
    let (o, reps) = play(&s, 40, &[at(&play(&s, 40, &[]).1, "refuge_closed", x) - 4]);
    let closed = at(&reps, "refuge_closed", x);
    assert!(!place(&o, x).open && place(&o, x).fell == -1);
    let n = news(&o);
    assert_eq!(n[&(a, x)], seen);
    for p in stay.into_iter().filter(|&p| o.sim.H.b.data[p] == x as i32) {
        assert_eq!((n[&(p, x)].status, n[&(p, x)].how), (CLOSED, SAW));
    }
    assert!(!n.iter().any(|(k, r)| k.1 == x && r.how == ALERT && i64::from(r.tick) >= closed));
}

/// The dead break into a refuge. It falls when they are inside, not before; whoever is there sees it; and an hour
/// later the count is of those who came, with the dead among them.
#[test]
fn a_refuge_falls_and_its_dead_are_counted() {
    let (mut s, at_) = named(&[]);
    let x = at_[0];
    siege(&mut s, x);
    let (then, _) = play(&s, 1, &[]);
    assert!(then.sim.b_breached.data[x] && place(&then, x).open);
    let entered = i64::from(then.sim.b_hold_until.data[x]);
    let (mut o, reps) = play(&s, 9, &[1, 3]);
    let fell = events(&reps, "refuge_fell");
    assert_eq!((fell[0]["bld"].as_i64(), fell[0]["how"].as_str()), (Some(x as i64), Some("overrun")));
    // (they are looked at every second tick)
    assert_eq!(fell[0]["t"].as_i64(), Some(entered + entered % 2));
    let ppl: Vec<usize> =
        fell[0]["occupants"].as_array().unwrap().iter().map(|p| p.as_u64().unwrap() as usize).collect();
    let n = news(&o);
    let h = &o.sim.H;
    assert!(ppl.len() >= 2);
    assert!(ppl.iter().filter(|&&p| h.alive.data[p] && h.b.data[p] == x as i32).all(|&p| n[&(p, x)].status == FELL));
    for &p in &ppl[..2] {
        o.sim.H.alive.data[p] = false;
    }
    let toll = events(&play(&o, 14, &[7]).1, "refuge_toll");
    let lost: Vec<usize> = toll[0]["lost"].as_array().unwrap().iter().map(|p| p.as_u64().unwrap() as usize).collect();
    assert!(toll[0]["dead"].as_i64().unwrap() >= 2 && ppl[..2].iter().all(|p| lost.contains(p)));
}

/// With every set tuned in, nobody hears that a place is open in the tick in which it closes or falls, or after. One
/// at home has the last word from before it; one who is there sees it.
#[test]
fn a_place_is_not_called_open_once_it_is_not() {
    for falls in [false, true] {
        let (mut s, at_) = named(&[TUNED_IN, if falls { "refuge.close_hours=3" } else { CLOSE_SOON }]);
        let x = at_[0];
        let (away, here) = (alone(&s)[0], there(&s, x)[0]);
        aware(&mut s, &[away, here]);
        (s.sim.H.radio.data[away], s.sim.H.radio.data[here]) = (1, 1);
        if falls {
            siege(&mut s, x);
        }
        let kind = if falls { "refuge_fell" } else { "refuge_closed" };
        let end = at(&play(&s, 11, &[]).1, kind, x);
        assert!(falls || end == 6);
        let (o, _) = play(&s, 11, &[end - 2]);
        let n = news(&o);
        assert!(!n.iter().any(|(k, r)| k.1 == x && r.status == OPEN && i64::from(r.as_of) >= end));
        let last = n[&(away, x)];
        assert!(last.status == OPEN && last.how == ALERT && i64::from(last.as_of) < end);
        let h = &o.sim.H;
        if h.alive.data[here] && h.b.data[here] == x as i32 && !h.asleep.data[here] {
            let seen = n[&(here, x)];
            assert_eq!((seen.status, seen.how), (if falls { FELL } else { CLOSED }, SAW));
        }
    }
}

/// Somebody at a refuge falls asleep before it closes. Asleep they notice nothing and are still counted among those
/// who are there; awake again they see it. (Not at the hospital: its generator wakes people.)
#[test]
fn who_sleeps_through_it_sees_it_on_waking() {
    let (mut s, at) = named(&[TUNED_IN, CLOSE_SOON]);
    let x = at.into_iter().find(|&b| place(&s, b).kind == "shelter").unwrap();
    let p = there(&s, x)[0];
    aware(&mut s, &[p]);
    let (mut s, _) = play(&s, 4, &[]);
    let before = news(&s)[&(p, x)];
    assert_eq!((before.status, before.how), (OPEN, SAW));
    s.sim.H.asleep.data[p] = true;
    let (mut s, _) = play(&s, 2, &[1]);
    assert!(s.sim.H.asleep.data[p] && !place(&s, x).open);
    assert_eq!(news(&s)[&(p, x)], before);
    assert!(place(&s, x).before.0.contains(&(p as i64)));
    s.sim.H.asleep.data[p] = false;
    let after = news(&play(&s, 2, &[1]).0)[&(p, x)];
    assert_eq!((after.status, after.how, after.as_of), (CLOSED, SAW, 8));
}

/// A saw it open and went; B stayed and saw it close. When both stand beside C, C and A have it closed, from B,
/// whichever of the two comes first in the list of people.
#[test]
fn newer_word_beats_older() {
    for stays_first in [false, true] {
        let (mut s, at) = named(&[TALK, CLOSE_SOON]);
        let x = at[0];
        let c = alone(&s)[0];
        let (one, two) = (alone_far_from(&s, c)[0], there(&s, x)[0]);
        let (first, last) = (one.min(two), one.max(two));
        let (a, b) = if stays_first { (last, first) } else { (first, last) };
        let home = s.sim.H.b.data[c] as usize;
        aware(&mut s, &[a, b, c]);
        awake_in(&mut s, a, x, 0);
        awake_in(&mut s, b, x, 0);
        let (mut s, _) = play(&s, 2, &[]);
        let floor = s.sim.H.floor.data[c];
        awake_in(&mut s, a, home, floor);
        let (mut s, _) = play(&s, 4, &[]);
        assert_eq!((news(&s)[&(b, x)].status, news(&s)[&(a, x)].status), (CLOSED, OPEN));
        let floor = s.sim.H.floor.data[c];
        awake_in(&mut s, b, home, floor);
        let n = news(&play(&s, 4, &[2]).0);
        for p in [a, c] {
            assert_eq!((n[&(p, x)].status, n[&(p, x)].from), (CLOSED, b as i32));
        }
    }
}

/// The most who were ever there counts those whom the broadcast found there, though half of them leave at once.
#[test]
fn the_crowd_it_began_with_counts() {
    let (mut s, at) = named(&[]);
    let x = at[0];
    let crowd = place(&s, x).before.0.clone();
    assert!(!crowd.is_empty() && place(&s, x).peak == crowd.len() as i64);
    let away = alone_far_from(&s, crowd[0] as usize)[0];
    let away = s.sim.H.b.data[away] as usize;
    for &p in &crowd[..crowd.len() / 2] {
        let home = s.sim.H.home.data[p as usize];
        awake_in(&mut s, p as usize, if home == x as i32 { away } else { home as usize }, 0);
    }
    assert_eq!(place(&play(&s, 3, &[]).0, x).peak, crowd.len() as i64);
}
