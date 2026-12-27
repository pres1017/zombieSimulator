//! Phase 3G, part 3: doors, and what stands about them. Scenes in the small county, by day.

mod common;

use common::*;
use sim_core::state::codec::Nd;
use sim_core::state::generated::Sim;
use sim_core::state::Snapshot;

const Z_SEEK: i8 = 1;
const Z_PRESS: i8 = 4;
const AFTERNOON: [&str; 2] = ["run.start_day_of_week=2", "run.start_hour=14"];

/// The small county (it has no outlines of its own), as it begins, with somebody's house of 14 by 10 m and all
/// others too small to be in the way; who that is, and the house.
fn walled(seed: u32) -> (Snapshot, Vec<u8>, usize, usize) {
    let (mut s, native) = start_with(&[&AFTERNOON[..], &[&format!("run.seed={seed}")]].concat());
    let p = strangers(&s, 0, 1)[0];
    let b = s.sim.H.home.data[p] as usize;
    let n = s.sim.world.n_b as usize;
    let house = |v: f64| (0..n).map(|k| if k == b { v } else { 0.5 }).collect();
    let all = |v: Vec<f64>| Some(Nd { shape: [n], data: v });
    let (x, y) = (&s.sim.world.b.x.data, &s.sim.world.b.y.data);
    let (x, y) = (x.iter().map(|v| f64::from(*v)).collect(), y.iter().map(|v| f64::from(*v)).collect());
    let w = &mut s.sim.walls;
    (w.on, w.n, w.rmax, w.cx, w.cy) = (true, Some(n as i64), Some(8.6), all(x), all(y));
    (w.c, w.s, w.hw, w.hd) = (all(vec![1.0; n]), all(vec![0.0; n]), all(house(7.0)), all(house(5.0)));
    (s, native, p, b)
}

/// A place `out` m before side `e` (0 and 1 across, 2 and 3 along) of building `b`, `along` m from its middle.
fn before(s: &Snapshot, b: usize, e: usize, along: f64, out: f64) -> (f32, f32) {
    let w = &s.sim.walls;
    let of = |a: &Option<Nd<f64, 1>>| a.as_ref().unwrap().data[b];
    let to = if e % 2 == 1 { 1.0 } else { -1.0 };
    let (u, v) = if e < 2 { (along, to * (of(&w.hd) + out)) } else { (to * (of(&w.hw) + out), along) };
    ((of(&w.cx) + u * of(&w.c) - v * of(&w.s)) as f32, (of(&w.cy) + u * of(&w.s) + v * of(&w.c)) as f32)
}

/// Which side of building `b` a place is at, and how far from its walls (less than 0: inside).
fn side(s: &Sim, b: usize, x: f32, y: f32) -> (usize, f64) {
    let w = &s.walls;
    let of = |a: &Option<Nd<f64, 1>>| a.as_ref().unwrap().data[b];
    let (dx, dy) = (f64::from(x) - of(&w.cx), f64::from(y) - of(&w.cy));
    let (u, v) = (dx * of(&w.c) + dy * of(&w.s), dy * of(&w.c) - dx * of(&w.s));
    let (pu, pv) = (u.abs() - of(&w.hw), v.abs() - of(&w.hd));
    (if pu > pv { 2 + usize::from(u > 0.0) } else { usize::from(v > 0.0) }, pu.max(pv))
}

/// Somebody at home leaves with so many of the undead at the front of the house, at its back, and at each of its
/// ends: how many of ten such fight at the door, and how many come out at the front and at the back.
fn leaves(at: [usize; 3]) -> (usize, [usize; 2]) {
    let (mut fought, mut out) = (0, [0; 2]);
    for seed in 1..=10 {
        let (s, native, p, b) = walled(seed);
        let ppl = strangers(&s, 0, 40);
        let away = s.sim.H.b.data[*ppl.iter().find(|q| s.sim.H.b.data[**q] != b as i32).unwrap()];
        // (the front is where they come out when all doors are alike)
        let mut front = None;
        for at in [[1; 3], at] {
            let mut s = s.clone();
            plain(&mut s, p);
            put_in(&mut s, p, b);
            for e in 0..4 {
                let n = front.map_or(1, |f| if e == f { at[0] } else { at[if e == f ^ 1 { 1 } else { 2 }] });
                for k in 0..n {
                    let (x, y) = before(&s, b, e, k as f64 - n as f64 / 2.0, 1.0);
                    let z = spawn(&mut s, x, y);
                    (s.sim.Z.state.data[z], s.sim.Z.tb.data[z]) = (Z_PRESS, b as i32);
                    s.sim.b_pressure.data[b] += 1;
                }
            }
            let mut r = attached(s, &native);
            let n0 = r.snapshot().meta.events.len();
            r.leave_for(p, away).unwrap();
            let fights = parse(&r.snapshot().meta.events[n0..], "combat").len();
            let h = &r.sim().H;
            let (e, far) = side(r.sim(), b, h.x.data[p], h.y.data[p]);
            assert!(far > 0.0, "comes out in the wall");
            consistent(&r);
            let Some(f) = front else {
                front = Some(e);
                continue;
            };
            assert!(e == f || e == f ^ 1, "leaves where there is no door");
            fought += usize::from(fights > 0);
            out[usize::from(e != f)] += 1;
        }
    }
    (fought, out)
}

/// With the undead at one door people at home leave by the other; with some at every door they must get past.
#[test]
fn people_leave_by_the_door_that_is_clear() {
    assert_eq!(leaves([5, 0, 0]), (0, [0, 10]));
    assert_eq!(leaves([0, 5, 0]), (0, [10, 0]));
    assert_eq!(leaves([0, 0, 5]), (0, [10, 0]));
    let (fought, _) = leaves([5, 5, 5]);
    assert!(fought >= 7, "{fought} of 10 fight their way out of a house that is surrounded");
}

/// Those at the corner of a house get at whoever comes out of its door, but not past the sheds that stand
/// against the wall between.
#[test]
fn nobody_at_a_door_is_got_at_past_a_shed() {
    let mut fought = [0; 2];
    for seed in 1..=10 {
        let (s, native, p, b) = walled(seed);
        let away = s.sim.H.b.data[*strangers(&s, 0, 40).iter().find(|q| s.sim.H.b.data[**q] != b as i32).unwrap()];
        for sheds in [false, true] {
            let mut s = s.clone();
            plain(&mut s, p);
            put_in(&mut s, p, b);
            // (at the front and the back, at both corners: a shed of 1 by 5 m, and behind it three of the undead)
            let others = (0..s.sim.world.n_b as usize).filter(|k| *k != b);
            for (k, (e, to)) in others.zip([(0, -1.0), (0, 1.0), (1, -1.0), (1, 1.0)]) {
                if sheds {
                    let (x, y) = before(&s, b, e, to * 5.0, 2.6);
                    let w = &mut s.sim.walls;
                    for (a, v) in
                        [(&mut w.cx, f64::from(x)), (&mut w.cy, f64::from(y)), (&mut w.hw, 0.5), (&mut w.hd, 2.5)]
                    {
                        a.as_mut().unwrap().data[k] = v;
                    }
                }
                for along in [5.8, 6.2, 6.6] {
                    let (x, y) = before(&s, b, e, to * along, 1.0);
                    let z = spawn(&mut s, x, y);
                    (s.sim.Z.state.data[z], s.sim.Z.tb.data[z]) = (Z_PRESS, b as i32);
                    s.sim.b_pressure.data[b] += 1;
                }
            }
            let mut r = attached(s, &native);
            let n0 = r.snapshot().meta.events.len();
            r.leave_for(p, away).unwrap();
            fought[usize::from(sheds)] += parse(&r.snapshot().meta.events[n0..], "combat").len();
            consistent(&r);
        }
    }
    assert!(fought[0] >= 7 && fought[1] == 0, "{fought:?} of 10 fight without the sheds and with them");
}

/// Many who come to a house from one side do not all stand there: a wall has room for so many.
#[test]
fn a_crowd_goes_round_a_house() {
    let sides = |n: usize| {
        let (mut s, native, _, b) = walled(1);
        for k in 0..n {
            let (x, y) = before(&s, b, 0, (k % 20) as f64 - 10.0, 12.0 + (k / 20) as f64);
            let z = spawn(&mut s, x, y);
            let zz = &mut s.sim.Z;
            (zz.state.data[z], zz.tb.data[z], zz.interest.data[z]) = (Z_SEEK, b as i32, 50.0);
            (zz.tx.data[z], zz.ty.data[z]) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
        }
        let mut r = attached(s, &native);
        r.run_ticks(2, "undead").unwrap();
        let mut at = [0; 4];
        let zz = &r.sim().Z;
        for z in (0..zz.n as usize).filter(|&z| zz.state.data[z] == Z_PRESS && zz.tb.data[z] == b as i32) {
            let (e, far) = side(r.sim(), b, zz.x.data[z], zz.y.data[z]);
            assert!(far > 0.0);
            at[e] += 1;
        }
        at
    };
    let few = sides(6);
    assert!(few[0] >= 4, "{few:?}");
    let many = sides(150);
    assert!(many.iter().sum::<usize>() > 100 && many.iter().filter(|n| **n > 10).count() >= 3, "{many:?}");
}

/// A building in the way has to be walked around, and none of the undead stops inside of one.
#[test]
fn walls_are_walked_around() {
    let goes = |wall: bool| {
        let (mut s, native) = start_with(&AFTERNOON);
        let (x, y) = (2000.0f32, 2000.0f32);
        let one = |v: f64| Some(Nd { shape: [1], data: vec![v] });
        let w = &mut s.sim.walls;
        (w.on, w.n, w.rmax) = (wall, Some(1), Some(36.1));
        (w.cx, w.cy) = (one(f64::from(x)), one(f64::from(y)));
        (w.c, w.s, w.hw, w.hd) = (one(1.0), one(0.0), one(20.0), one(30.0));
        let z = spawn(&mut s, x - 25.0, y);
        let zz = &mut s.sim.Z;
        (zz.state.data[z], zz.interest.data[z]) = (Z_SEEK, 50.0);
        (zz.tx.data[z], zz.ty.data[z]) = (x + 900.0, y);
        let mut r = attached(s, &native);
        let mut at = vec![];
        for _ in 0..4 {
            r.run_ticks(1, "undead").unwrap();
            at.push(r.sim().Z.x.data[z] - x);
        }
        at
    };
    let (free, held) = (goes(false), goes(true));
    assert!(held.iter().all(|x| x.abs() > 20.0), "stops in the house: {held:?}");
    assert!((10.0..60.0).contains(&(free[3] - held[3])), "{free:?} {held:?}");
}

/// The way in that gives is at the side where the most of them press, and the log says where.
#[test]
fn the_door_that_gave_is_told() {
    for e in 0..4 {
        let (mut s, native, p, b) = walled(1);
        plain(&mut s, p);
        put_in(&mut s, p, b);
        for side in 0..4 {
            for k in 0..if side == e { 9 } else { 2 } {
                let (x, y) = before(&s, b, side, f64::from(k) * 0.8 - 2.0, 1.0);
                let z = spawn(&mut s, x, y);
                (s.sim.Z.state.data[z], s.sim.Z.tb.data[z]) = (Z_PRESS, b as i32);
                s.sim.b_pressure.data[b] += 1;
            }
        }
        s.sim.b_hp.data[b] = 0.001;
        let mut r = attached(s, &native);
        let n0 = r.snapshot().meta.events.len();
        r.run_ticks(1, "undead").unwrap();
        let told = parse(&r.snapshot().meta.events[n0..], "breach");
        let told = told.iter().find(|x| x["bld"] == b).expect("it gives");
        let at = |k: &str| told[k].as_f64().expect("where") as f32;
        let (found, far) = side(r.sim(), b, at("at_x"), at("at_y"));
        assert!(found == e && far.abs() < 0.2, "{e}: {told}");
    }
}
