//! Who learns what, how, and from whom: what somebody could have seen or heard where they were, what they were
//! told by somebody who knew, and what the radio and the phones carried. Scenes set by hand on the small county's
//! start, at ten in the morning. After each, whatever anybody knows has a source that could have known it.

mod common;

use common::*;
use sim_core::state::Snapshot;
use sim_core::tick::Run;

const UNKNOWN: i8 = 0;
const SAW: i8 = 1;
const HEARD: i8 = 2;
const DOG: i8 = 3;
const TOLD: i8 = 4;
const PHONE: i8 = 5;
const ALERT: i8 = 6;
const FAMILY: i8 = 7;

fn morning() -> Snapshot {
    start_as(&["run.start_hour=10"]).0
}

/// They know of the dead (how, nobody has written down), and what orders they have.
fn knows(s: &mut Snapshot, p: usize, evac: bool, cordon: bool) {
    let h = &mut s.sim.H;
    (h.aware.data[p], h.aware_tick.data[p], h.heard_evac.data[p]) = (true, 0, evac);
    s.sim.cordon_heard.data[p] = cordon;
}

fn how(r: &Run, p: usize) -> (i8, i32) {
    (r.sim().aware_how.as_ref().unwrap().data[p], r.sim().aware_from.as_ref().unwrap().data[p])
}

/// Whatever anybody knows has a source: who was told names somebody who knew first; who has an order names nobody,
/// or somebody who has it too; and nobody has an order who does not know what it is about. (`ours`: made to know by
/// the scene, not by anything that happened.)
fn sourced(r: &Run, ours: &[usize]) {
    let v = r.sim();
    let h = &v.H;
    let person = |k: i8| [TOLD, PHONE, FAMILY].contains(&k);
    for p in 0..h.n as usize {
        let (k, from) = how(r, p);
        assert!(h.aware.data[p] || !(h.heard_evac.data[p] || v.cordon_heard.data[p]), "{p} has an order about nothing");
        assert_eq!(person(k), from >= 0, "{p}: {k} from {from}");
        if from >= 0 {
            let q = from as usize;
            assert!(
                h.aware.data[q] && h.aware_tick.data[q] <= h.aware_tick.data[p],
                "{p} was told by {q}, who knew nothing"
            );
        }
        assert!(!h.aware.data[p] || k != UNKNOWN || ours.contains(&p), "{p} knows, and nobody can say how");
        let orders = [(&v.evac_how, &v.evac_from, &h.heard_evac), (&v.cordon_how, &v.cordon_from, &v.cordon_heard)];
        for (k, from, has) in orders {
            let (Some(k), Some(from)) = (k, from) else { continue };
            assert!(k.data[p] == UNKNOWN || has.data[p], "{p}: word of an order they do not have");
            assert_eq!(person(k.data[p]), from.data[p] >= 0);
            assert!(from.data[p] < 0 || has.data[from.data[p] as usize], "{p} has it from somebody without it");
        }
    }
}

fn play(s: Snapshot, n: i64, at: &[i64], ours: &[usize]) -> Run {
    let (r, _) = played(s, n, "perceive", at);
    sourced(&r, ours);
    r
}

// ------------------------------------------------------------------ the danger at the door, and the official word

/// Somebody at home alone, cut off, with the alert and the cordon out: an hour in which nothing reaches them; then
/// the dead pound at the door for two ticks.
fn pounded_at() -> (Snapshot, usize, usize) {
    let mut s = morning();
    cut_off(&mut s);
    let p = alone(&s)[0];
    let b = s.sim.H.b.data[p] as usize;
    awake_in(&mut s, p, b, 0);
    (s.sim.alert_tick, s.sim.cordon_tick, s.sim.traffic.cordon) = (0, 0, true);
    let mut r = play(s, 12, &[6], &[]);
    assert!(!r.sim().H.aware.data[p] && !r.sim().H.heard_evac.data[p], "word reached somebody cut off");
    let mut s = r.snapshot().clone();
    let (x, y) = middle(&s, b);
    for _ in 0..6 {
        at_the_walls(&mut s, b, (x + 5.0, y));
    }
    (s.sim.b_hp.data[b], s.sim.b_noise_tick.data[b]) = (1e6, 12);
    let mut r = play(s, 2, &[1], &[]);
    let v = r.sim();
    assert!(v.H.aware.data[p]);
    assert_eq!(how(&r, p), (HEARD, -1));
    assert!(!v.H.heard_evac.data[p] && !v.cordon_heard.data[p], "a noise is not an order");
    (r.snapshot().clone(), p, b)
}

/// They have heard the dead at the door, and nothing of any order. A neighbour comes in who has: within the hour
/// they have it too, and what first told them stays the noise. From one who never heard of it they learn nothing.
#[test]
fn a_noise_is_not_an_order_and_a_neighbour_brings_it() {
    let (s, p, b) = pounded_at();
    let q = others(&s, p)[0];
    for official in [true, false] {
        let mut s = s.clone();
        let floor = s.sim.H.floor.data[p];
        awake_in(&mut s, q, b, floor);
        knows(&mut s, q, official, false);
        s.sim.aware_how.as_mut().unwrap().data[q] = ALERT;
        s.sim.aware_from.as_mut().unwrap().data[q] = -1;
        let r = play(s, 12, &[1], &[]);
        assert_eq!(r.sim().H.heard_evac.data[p], official);
        assert_eq!(how(&r, p).0, HEARD);
    }
}

#[test]
fn a_neighbour_on_the_same_floor_tells_them() {
    let mut s = morning();
    cut_off(&mut s);
    let p = alone(&s)[0];
    let (q, b) = (others(&s, p)[0], s.sim.H.b.data[p] as usize);
    s.sim.alert_tick = 0;
    awake_in(&mut s, p, b, 0);
    awake_in(&mut s, q, b, 0);
    knows(&mut s, q, true, false);
    let r = play(s, 12, &[6], &[q]);
    assert!(r.sim().H.aware.data[p] && r.sim().H.heard_evac.data[p]);
    assert_eq!(how(&r, p), (TOLD, q as i32));
}

/// Cut off but for a battery radio, with the station on the air. Whoever has one learns of it, order and all, and
/// however often it is repeated, when and how they first did stays. Somebody who knew before, without the order,
/// gets the order from it. (Asking what they know changes nothing.)
#[test]
fn the_radio_repeats_itself_and_the_first_word_stands() {
    let mut s = morning();
    cut_off(&mut s);
    let p = alone(&s)[0];
    let h = &s.sim.H;
    let q = others(&s, p).into_iter().filter(|&q| h.mode.data[q] == M_INSIDE && !h.aware.data[q]).nth(5).unwrap();
    (s.sim.alert_tick, s.sim.radio_off_tick) = (0, 1_000_000);
    s.sim.H.asleep.data[p] = false;
    s.sim.H.asleep.data[q] = false;
    (s.sim.H.radio.data[p], s.sim.H.radio.data[q]) = (1, 1);
    knows(&mut s, q, false, false);
    let mut plain = play(s.clone(), 18, &[9], &[q]);
    let mut r = Run::new(s).unwrap();
    let (mut first, mut orders) = (None, 0);
    for _ in 0..18 {
        let had = r.sim().H.heard_evac.data[q];
        r.run_ticks(1, "perceive").unwrap();
        orders += i32::from(!had && r.sim().H.heard_evac.data[q]);
        let t = r.person_trace(p);
        if t["aware"] == true {
            assert_eq!((t["how"].as_str(), t["heard_evac"].as_bool()), (Some("alert"), Some(true)));
            assert_eq!(*first.get_or_insert(t["aware_tick"].clone()), t["aware_tick"]);
        }
    }
    let t = r.person_trace(q);
    assert!(first.is_some() && orders == 1);
    assert_eq!((t["evac_how"].as_str(), t["evac_from"].as_i64()), (Some("alert"), Some(-1)));
    assert_eq!(t["how"], "unknown", "a beginning was made up for somebody who knew before");
    assert!(state(&mut r) == state(&mut plain));
}

/// No power anywhere. Of two at home alone and far apart, one is warned by their dog. Then the alert and the cordon
/// go out: with the phones up both have both by phone, and the dog stays how the first one learned; with the phones
/// gone neither has either.
#[test]
fn who_knew_before_still_gets_the_orders() {
    let mut s = morning();
    cut_off(&mut s);
    s.sim.util.grid_down_tick = None;
    let d = alone(&s)[0];
    let (u, b) = (alone_far_from(&s, d)[0], s.sim.H.b.data[d] as usize);
    (s.sim.H.asleep.data[d], s.sim.H.asleep.data[u]) = (false, false);
    s.sim.world.b.dogs.data[b] = 1;
    let (x, y) = middle(&s, b);
    for (x, y) in around(x, y, 4, 40.0) {
        spawn(&mut s, x, y);
    }
    let mut r = play(s, 2, &[1], &[]);
    let v = r.sim();
    assert_eq!((how(&r, d), v.H.aware_tick.data[d], v.H.aware.data[u]), ((DOG, -1), 1, false));
    assert!(!v.H.heard_evac.data[d] && !v.cordon_heard.data[d]);
    let s = r.snapshot().clone();
    for phones in [true, false] {
        let mut s = s.clone();
        (s.sim.alert_tick, s.sim.cordon_tick) = (2, 2);
        if !phones {
            s.sim.util.grid_down_tick = Some(-100);
        }
        let r = play(s, 22, &[1, 11], &[]);
        let v = r.sim();
        for p in [d, u] {
            assert_eq!((v.H.heard_evac.data[p], v.cordon_heard.data[p]), (phones, phones), "{p}");
            if phones {
                assert_eq!(v.evac_how.as_ref().unwrap().data[p], ALERT);
                assert_eq!(v.cordon_how.as_ref().unwrap().data[p], ALERT);
            }
        }
        assert_eq!((how(&r, d), v.H.aware_tick.data[d]), ((DOG, -1), 1));
    }
}

/// The cordon is lifted at tick 4. A radio switched on before that tells of it, and whoever heard that keeps it;
/// one switched on in that tick or later does not. The order to leave comes either way.
#[test]
fn a_lifted_cordon_is_not_announced() {
    const LIFTED: i64 = 4;
    for on in [0, LIFTED, LIFTED + 2] {
        let mut s = morning();
        cut_off(&mut s);
        let p = alone(&s)[0];
        s.sim.H.asleep.data[p] = false;
        (s.sim.alert_tick, s.sim.cordon_tick, s.sim.cordon_end_tick) = (0, 0, LIFTED);
        s.sim.radio_off_tick = 9999;
        let (mut r, _) = played(s, on, "perceive", &[]);
        assert!(!r.sim().H.aware.data[p]);
        let mut s = r.snapshot().clone();
        s.sim.H.radio.data[p] = 1;
        let mut r = Run::new(s.clone()).unwrap();
        let mut heard = None;
        for t in on..16 {
            r.run_ticks(1, "perceive").unwrap();
            if r.sim().cordon_heard.data[p] && heard.is_none() {
                heard = Some(t);
            }
        }
        sourced(&r, &[]);
        assert!(!r.sim().traffic.cordon && r.sim().H.heard_evac.data[p]);
        assert_eq!(r.sim().evac_how.as_ref().unwrap().data[p], ALERT);
        assert_eq!(heard.is_some_and(|t| t < LIFTED), on < LIFTED, "radio on at {on}: {heard:?}");
        assert_eq!(r.sim().cordon_heard.data[p], on < LIFTED);
        let mut saved = play(s, 16 - on, &[3], &[]);
        assert!(state(&mut saved) == state(&mut r));
    }
}

/// On one floor, cut off: A has only the order to leave, B only heard of the cordon, C knows nothing. C is told by
/// one of them what that one knows, then has the rest from the other. Whichever comes first in the list of people.
#[test]
fn each_order_comes_from_somebody_who_had_it() {
    for swap in [false, true] {
        let mut s = morning();
        cut_off(&mut s);
        let c = alone(&s)[0];
        let (o, home) = (others(&s, c), s.sim.H.b.data[c] as usize);
        let (a, b) = if swap { (o[1], o[0]) } else { (o[0], o[1]) };
        (s.sim.alert_tick, s.sim.cordon_tick, s.sim.traffic.cordon) = (0, 0, true);
        for p in [a, b, c] {
            awake_in(&mut s, p, home, 0);
        }
        knows(&mut s, a, true, false);
        knows(&mut s, b, false, true);
        let mut r = Run::new(s).unwrap();
        let has = |r: &Run, p: usize| (r.sim().H.heard_evac.data[p], r.sim().cordon_heard.data[p]);
        for _ in 0..16 {
            let was = [has(&r, a), has(&r, b), has(&r, c)];
            let knew = r.sim().H.aware.data[c];
            r.run_ticks(1, "perceive").unwrap();
            let now = has(&r, c);
            let of = |q: i32| if q == a as i32 { was[0] } else { was[1] };
            let v = r.sim();
            if !knew && v.H.aware.data[c] {
                let (k, from) = how(&r, c);
                assert!(k == TOLD && [a as i32, b as i32].contains(&from));
                assert!((!now.0 || of(from).0) && (!now.1 || of(from).1), "told what the teller did not know");
            }
            if now.0 && !was[2].0 {
                assert!(of(v.evac_from.as_ref().unwrap().data[c]).0);
            }
            if now.1 && !was[2].1 {
                assert!(of(v.cordon_from.as_ref().unwrap().data[c]).1);
            }
        }
        assert!(r.sim().H.aware.data[c]);
        sourced(&r, &[a, b]);
    }
}

// ------------------------------------------------------------------ family, and who only lives there

/// A guardian sees the dead; the child in their care is by themselves across town, and is phoned by family. Of two
/// who share a home and are no relation, the one elsewhere is not. (Where nobody wrote down who is related, as in
/// the oldest files, living together counts as family.)
#[test]
fn family_is_phoned_and_a_housemate_is_not() {
    let mut s = morning();
    let (g, c) = guardian(&s);
    let e = empty(&s, 2);
    no_dogs(&mut s);
    awake_in(&mut s, g, e[0], 0);
    awake_in(&mut s, c, e[1], 0);
    dead_inside(&mut s, e[0], 0);
    let kin = s.clone();
    let r = play(s, 8, &[3], &[]);
    assert_eq!(how(&r, g), (SAW, -1));
    let (k, from) = how(&r, c);
    assert!(k == PHONE && are_kin(&kin, c, from as usize), "{k} from {from}");

    let mut s = morning();
    let (u, v) = housemates(&s);
    no_dogs(&mut s);
    awake_in(&mut s, u, e[0], 0);
    awake_in(&mut s, v, e[1], 0);
    dead_inside(&mut s, e[0], 0);
    let r = play(s.clone(), 8, &[3], &[]);
    assert!(how(&r, u).0 == SAW && !r.sim().H.aware.data[v]);
    for p in (0..r.sim().H.n as usize).filter(|&p| how(&r, p) == (PHONE, u as i32)) {
        assert!(are_kin(&s, u, p), "{u} phoned {p}, who is nothing to them");
    }
    s.sim.ties = None;
    let r = play(s, 8, &[3], &[]);
    assert_eq!(how(&r, v), (PHONE, u as i32));
}

// ------------------------------------------------------------------ what is seen from where

/// A house gives way with somebody awake on the ground floor and the others asleep above. Who is below sees them
/// come in. Whoever above knows by the end of the tick heard it, or was told by somebody on their own floor: they
/// saw nothing where there was nothing to see.
#[test]
fn seen_on_one_floor_and_only_heard_on_another() {
    let mut s = morning();
    let wb = &s.sim.world.b;
    let ok = |&b: &usize| s.sim.b_occ.data[b] >= 3 && wb.floors.data[b] >= 2 && wb.x.data[b] > 1500.0;
    let b = (0..s.sim.world.n_b as usize).find(ok).unwrap();
    let ppl = inside_of(&s, b);
    no_dogs(&mut s);
    for (k, &p) in ppl.iter().enumerate() {
        awake_in(&mut s, p, b, i8::from(k > 0));
        s.sim.H.asleep.data[p] = k > 0;
    }
    let (x, y) = middle(&s, b);
    for at in around(x, y, 30, 12.0) {
        at_the_walls(&mut s, b, at);
    }
    (s.sim.b_hp.data[b], s.sim.b_noise_tick.data[b], s.sim.world.b.hold.data[b]) = (0.01, 0, 5.0);
    let (r, reps) = played(s, 1, "perceive", &[]);
    sourced(&r, &[]);
    assert_eq!(when(&reps, "breach"), [0]);
    assert_eq!(how(&r, ppl[0]), (SAW, -1));
    let v = r.sim();
    let z = &v.Z;
    for &p in &ppl[1..] {
        let floor = v.H.floor.data[p];
        let there = (0..z.n as usize)
            .any(|k| z.alive.data[k] && z.state.data[k] == 5 && z.b.data[k] == b as i32 && z.floor.data[k] == floor);
        let (k, from) = how(&r, p);
        assert!(k != SAW || there, "{p} saw what was not there");
        assert!(from < 0 || k == PHONE || v.H.floor.data[from as usize] == floor);
    }
}

/// One of the dead is upstairs already when the door gives way and more come in below. What each of those inside
/// is up against is counted as it is now: those on their floor most, all in the building, and the weight outside.
#[test]
fn those_who_come_in_below_do_not_hide_the_one_above() {
    let mut s = morning();
    let wb = &s.sim.world.b;
    let ok = |&b: &usize| s.sim.b_occ.data[b] >= 2 && wb.floors.data[b] >= 2 && wb.x.data[b] > 1500.0;
    let b = (0..s.sim.world.n_b as usize).find(ok).unwrap();
    let ppl = inside_of(&s, b);
    no_dogs(&mut s);
    for (k, &p) in ppl.iter().enumerate() {
        awake_in(&mut s, p, b, i8::from(k > 0));
    }
    dead_inside(&mut s, b, 1);
    let (x, y) = middle(&s, b);
    for at in around(x, y, 30, 12.0) {
        at_the_walls(&mut s, b, at);
    }
    (s.sim.b_hp.data[b], s.sim.b_noise_tick.data[b], s.sim.world.b.hold.data[b]) = (0.01, 0, 5.0);
    let r = play(s, 1, &[], &[]);
    let (v, z) = (r.sim(), &r.sim().Z);
    let inside = |f: Option<i8>| {
        let ok = |&k: &usize| {
            z.alive.data[k] && z.state.data[k] == 5 && z.b.data[k] == b as i32 && f.is_none_or(|f| z.floor.data[k] == f)
        };
        (0..z.n as usize).filter(ok).count() as f32
    };
    assert!(inside(Some(0)) >= 1.0 && inside(None) == inside(Some(0)) + 1.0);
    for p in ppl {
        let want = inside(Some(v.H.floor.data[p])) * 3.0 + inside(None) * 0.3 + v.b_pressure.data[b] as f32 * 0.04;
        assert_eq!(v.threat.data[p], want, "{p}");
    }
}

/// Somebody has died and got up again. Far from all of theirs, that is nobody's business yet. With a relative beside
/// them who knows what the dead are, the relative makes up their mind about them once. Either way the county goes on:
/// the alert reaches people, and nothing is put off.
#[test]
fn one_of_theirs_among_the_dead() {
    let s = morning();
    let h = &s.sim.H;
    let home = |&p: &usize| h.alive.data[p] && h.mode.data[p] == M_INSIDE && h.b.data[p] == h.home.data[p];
    let x = (0..h.n as usize).filter(home).nth(3).unwrap();
    let kin = |&q: &usize| are_kin(&s, x, q) && !h.dependent.data[q] && h.mobile.data[q];
    let q = (0..h.n as usize).find(kin).unwrap();
    let at = (h.x.data[x] + 400.0, h.y.data[x] + 400.0);
    for near in [false, true] {
        let mut s = s.clone();
        no_dogs(&mut s);
        (s.sim.alert_tick, s.sim.H.alive.data[x]) = (0, false);
        let z = spawn(&mut s, at.0, at.1);
        s.sim.Z.person.data[z] = x as i32;
        if near {
            put_out(&mut s, q, at.0 + 5.0, at.1);
            s.sim.H.asleep.data[q] = false;
            knows(&mut s, q, false, false);
        }
        let mut r = play(s, 6, &[3], &[q][..usize::from(near)]);
        assert!(r.snapshot().meta.provenance.get("deferred_work").is_none());
        assert!(r.sim().evac_how.as_ref().unwrap().data.contains(&ALERT));
        assert_eq!(r.sim().know.rolled.0.contains(&(q as i64, 0)), near);
    }
}
