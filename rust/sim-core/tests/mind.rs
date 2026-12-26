//! Phase 3G, part 1: whom the undead go for, what they make of a noise, how they lose somebody. Scenes
//! in an open field of the small county, far from everybody, by day.

mod common;

use common::*;
use sim_core::state::Snapshot;
use sim_core::tick::Run;

const Z_IDLE: i8 = 0;
const Z_SEEK: i8 = 1;
const Z_PURSUE: i8 = 2;
const Z_PRESS: i8 = 4;
const Z_INSIDE: i8 = 5;
const V_ABANDONED: i8 = 4;
/// (whoever runs is seen for certain; one who takes care may not be)
const A_FLEE: i8 = 5;
const AFTERNOON: [&str; 2] = ["run.start_day_of_week=2", "run.start_hour=14"];

/// A place with nothing and nobody within `far` m.
fn field(s: &Snapshot, far: f32) -> (f32, f32) {
    let (wb, h) = (&s.sim.world.b, &s.sim.H);
    let (w, d) = (s.sim.sound.nx as f32 * s.sim.sound.cell as f32, s.sim.sound.ny as f32 * s.sim.sound.cell as f32);
    let mut at = (0..40 * 40).map(|k| (w * ((k % 40) as f32 + 0.5) / 40.0, d * ((k / 40) as f32 + 0.5) / 40.0));
    at.find(|&(x, y)| {
        let clear = |xs: &[f32], ys: &[f32], n: usize| (0..n).all(|k| (xs[k] - x).hypot(ys[k] - y) > far);
        clear(&wb.x.data, &wb.y.data, s.sim.world.n_b as usize) && clear(&h.x.data, &h.y.data, h.n as usize)
    })
    .expect("no open field")
}

fn undead(s: &mut Snapshot, x: f32, y: f32) -> usize {
    let z = spawn(s, x, y);
    s.sim.Z.lure_k.data[z] = -1;
    z
}

/// What the undead's own stage makes the first time.
fn minds(s: &mut Snapshot) {
    let n = s.sim.Z.cap as usize;
    let nd = |v: i32| Some(sim_core::state::codec::Nd { shape: [n], data: vec![v; n] });
    (s.sim.z_off, s.sim.z_seen, s.sim.z_hunt) = (nd(0), nd(-1), nd(0));
}

fn aim(s: &mut Snapshot, z: usize, p: usize) {
    s.sim.Z.state.data[z] = Z_PURSUE;
    s.sim.Z.th.data[z] = p as i32;
    (s.sim.Z.tx.data[z], s.sim.Z.ty.data[z]) = (s.sim.H.x.data[p], s.sim.H.y.data[p]);
}

fn far(r: &Run, z: usize, x: f32, y: f32) -> f32 {
    (r.sim().Z.x.data[z] - x).hypot(r.sim().Z.y.data[z] - y)
}

fn bitten(s: &mut Snapshot, p: usize) {
    let h = &mut s.sim.H;
    (h.infected.data[p], h.bitten_tick.data[p], h.turn_tick.data[p]) = (true, 0, 5000);
}

/// People at these distances east and west of one of the undead, some bitten: whom it is after once it
/// has looked. (`before`: whom it was after.)
fn after(people: &[(f32, bool)], before: Option<usize>) -> Option<usize> {
    let (mut s, native) = start_with(&AFTERNOON);
    let (x, y) = field(&s, 400.0);
    let ppl = strangers(&s, 0, people.len());
    for (&p, &(d, bit)) in ppl.iter().zip(people) {
        plain(&mut s, p);
        put_out(&mut s, p, x + d, y);
        s.sim.H.action.data[p] = A_FLEE;
        if bit {
            bitten(&mut s, p);
        }
    }
    let z = undead(&mut s, x, y);
    if let Some(k) = before {
        aim(&mut s, z, ppl[k]);
    }
    let mut r = attached(s, &native);
    r.run_ticks(1, "undead").unwrap();
    let zz = &r.sim().Z;
    (zz.state.data[z] == Z_PURSUE).then(|| ppl.iter().position(|&p| p as i32 == zz.th.data[z]).unwrap())
}

#[test]
fn it_goes_for_the_nearest() {
    assert_eq!(after(&[(26.0, false), (-12.0, false)], None), Some(1));
    assert_eq!(after(&[(12.0, false), (-26.0, false)], None), Some(0));
}

/// Somebody bitten is somebody like any other, until they die or rise.
#[test]
fn the_bitten_stay_somebody_to_go_for() {
    assert_eq!(after(&[(26.0, false), (-12.0, true)], None), Some(1), "passes the bitten by");
    assert_eq!(after(&[(12.0, true), (-10.0, false)], Some(0)), Some(0), "drops the bitten");
}

/// It keeps to the one it is after until another is clearly nearer.
#[test]
fn it_turns_only_for_somebody_clearly_nearer() {
    assert_eq!(after(&[(20.0, false), (-16.0, false)], Some(0)), Some(0));
    assert_eq!(after(&[(20.0, false), (-8.0, false)], Some(0)), Some(1));
}

/// Somebody shoots at one of the undead that comes for them, with others standing about at `at` m, each as
/// `set` leaves it. The run after the encounters, the others, and where the shot fell.
fn a_shot(at: &[f32], set: impl Fn(&mut Snapshot, usize)) -> (Run, Vec<usize>, (f32, f32)) {
    let (mut s, native) = start_with(&AFTERNOON);
    let (x, y) = field(&s, 400.0);
    let p = strangers(&s, 0, 1)[0];
    plain(&mut s, p);
    put_out(&mut s, p, x, y);
    let h = &mut s.sim.H;
    (h.gun.data[p], h.ammo.data[p], h.firearm.data[p], h.nerve.data[p]) = (2, 60, 9.0, 9.0);
    let z = undead(&mut s, x + 70.0, y);
    aim(&mut s, z, p);
    let others: Vec<usize> = at
        .iter()
        .enumerate()
        .map(|(k, &d)| {
            let a = 1.0 + 4.0 * k as f32 / at.len() as f32;
            let z = undead(&mut s, x + d * a.cos(), y + d * a.sin());
            set(&mut s, z);
            z
        })
        .collect();
    minds(&mut s);
    (attached(s, &native), others, (x, y))
}

fn shot_of(r: &Run) -> i16 {
    r.sim().SND.0.iter().find(|k| k.0 == "gunshot").unwrap().1 as i16
}

/// The one 26 m from the shot in film 41 stood through it. Now all who stand idle near it turn, in the
/// tick it is fired in, not in the same moment, and get some way to it.
#[test]
fn a_shot_turns_those_who_stand_idle_near_it() {
    let at: Vec<f32> = (0..24).map(|k| 90.0 + 5.0 * k as f32).collect();
    let (mut r, others, (x, y)) = a_shot(&at, |s, z| s.sim.Z.kind.data[z] = 0);
    let before: Vec<f32> = others.iter().map(|&z| far(&r, z, x, y)).collect();
    r.encounters_alone().unwrap();
    let zz = &r.sim().Z;
    let shot = shot_of(&r);
    let turned = others.iter().filter(|&&z| zz.state.data[z] == Z_SEEK && zz.lure_k.data[z] == shot).count();
    let stood = others.iter().filter(|&&z| zz.alive.data[z] && zz.state.data[z] == Z_IDLE).count();
    assert!(stood == 0 && turned >= 20, "{stood} stand through a shot, {turned} turn to it");
    let off = r.startled();
    assert!(off.len() >= others.len() / 2, "{off:?}");
    let least = off.iter().map(|o| o.1).fold(1.0, f32::min);
    let most = off.iter().map(|o| o.1).fold(0.0, f32::max);
    assert!(least >= 0.33 && most < 1.0 && most - least > 0.1, "all at once: {off:?}");
    for (&z, &was) in others.iter().zip(&before).filter(|o| zz.alive.data[*o.0]) {
        let now = far(&r, z, x, y);
        assert!(if off.iter().any(|o| o.0 as usize == z) { now < was } else { now == was }, "{z}: {was} to {now}");
    }
}

/// A crowd at the walls of a house: a shot nearby draws some of them off, not all.
#[test]
fn a_shot_draws_some_of_a_crowd_off_a_house() {
    let at: Vec<f32> = (0..60).map(|k| 90.0 + (k % 20) as f32).collect();
    let (mut r, others, _) = a_shot(&at, |s, z| {
        let zz = &mut s.sim.Z;
        (zz.state.data[z], zz.interest.data[z], zz.tb.data[z]) = (Z_PRESS, 0.5, 0);
        (zz.tx.data[z], zz.ty.data[z]) = (zz.x.data[z] + 3.0, zz.y.data[z]);
    });
    r.encounters_alone().unwrap();
    let went = others.iter().filter(|&&z| r.sim().Z.state.data[z] == Z_SEEK).count();
    assert!((10..=55).contains(&went), "{went} of {} went to the shot", others.len());
}

/// Somebody it was after is suddenly far away: it goes to where they were and a little on, looks about
/// there, and only then stands idle.
#[test]
fn it_looks_about_where_it_lost_somebody() {
    let (mut s, native) = start_with(&AFTERNOON);
    let (x, y) = field(&s, 400.0);
    let p = strangers(&s, 0, 1)[0];
    plain(&mut s, p);
    put_out(&mut s, p, x + 60.0, y);
    let z = undead(&mut s, x, y);
    aim(&mut s, z, p);
    let mut r = attached(s, &native);
    edit(&mut r, |s| s.sim.H.x.data[p] = x + 390.0);
    let mut went = vec![];
    while r.sim().Z.state.data[z] != Z_IDLE {
        r.run_ticks(1, "undead").unwrap();
        went.push((r.sim().Z.x.data[z] - x, r.sim().Z.y.data[z] - y));
        assert!(went.len() < 12, "never gives up: {went:?}");
    }
    let at_most = went.iter().map(|w| (w.0 - 100.0).hypot(w.1)).fold(f32::INFINITY, f32::min);
    assert!(at_most < 8.0, "not where it saw them last, and on that way: {went:?}");
    let last = &went[went.len() - 3..];
    assert!(went.len() >= 4 && last[0] != last[1], "does not look about: {went:?}");
    assert!((r.sim().Z.x.data[z] - x) < 250.0, "knows where they are");
}

/// A house between two hides them from each other. (The small county has no walls: one is put up here,
/// 12 m wide and 30 m long.)
#[test]
fn walls_hide_people() {
    let (s, native) = start_with(&AFTERNOON);
    let (x, y) = field(&s, 400.0);
    let sees = |aside: f32| {
        let mut s = s.clone();
        let one = |v: f64| Some(sim_core::state::codec::Nd { shape: [1], data: vec![v] });
        let w = &mut s.sim.walls;
        (w.on, w.n, w.rmax) = (true, Some(1), Some(16.2));
        (w.cx, w.cy) = (one(f64::from(x)), one(f64::from(y)));
        (w.c, w.s, w.hw, w.hd) = (one(1.0), one(0.0), one(6.0), one(15.0));
        let p = strangers(&s, 0, 1)[0];
        plain(&mut s, p);
        put_out(&mut s, p, x + 8.0, y + aside);
        s.sim.H.action.data[p] = A_FLEE;
        let z = undead(&mut s, x - 8.0, y + aside);
        let mut r = attached(s, &native);
        r.run_ticks(1, "undead").unwrap();
        r.sim().Z.state.data[z] == Z_PURSUE && r.sim().Z.th.data[z] == p as i32
    };
    assert!(!sees(0.0) && !sees(12.0), "sees through the house");
    assert!(sees(18.0), "does not see past its corner");
}

/// One left in a house that somebody has just fled comes out after them.
#[test]
fn it_follows_out_of_a_house() {
    let (mut s, native) = start_with(&AFTERNOON);
    let p = strangers(&s, 0, 1)[0];
    let b = s.sim.H.b.data[p] as usize;
    let (bx, by) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
    let all: Vec<usize> = (0..s.sim.H.n as usize)
        .filter(|&q| s.sim.H.b.data[q] == b as i32 && s.sim.H.mode.data[q] == M_INSIDE)
        .collect();
    let away = (0..s.sim.world.n_b as usize).find(|&q| (s.sim.world.b.x.data[q] - bx).abs() > 900.0).unwrap();
    all.iter().for_each(|&q| put_in(&mut s, q, away));
    plain(&mut s, p);
    put_out(&mut s, p, bx + 25.0, by);
    let z = undead(&mut s, bx, by);
    let zz = &mut s.sim.Z;
    (zz.b.data[z], zz.state.data[z], zz.th.data[z]) = (b as i32, Z_INSIDE, p as i32);
    s.sim.z_in_b.data[b] = 1;
    s.sim.b_open.data[b] = true;
    minds(&mut s);
    s.sim.z_seen.as_mut().unwrap().data[z] = 0;
    let mut r = attached(s, &native);
    r.run_ticks(1, "undead").unwrap();
    let zz = &r.sim().Z;
    assert_eq!((zz.b.data[z], zz.state.data[z], zz.th.data[z]), (-1, Z_PURSUE, p as i32));
}

/// Saved in the middle of it all (some about to set off, some looking about where they lost somebody),
/// a run goes on as if it had not been; and one saved before there was any of this opens and goes on.
#[test]
fn it_all_survives_a_save() {
    let (s, native) = start_as(&["run.seed=5"]);
    let mut r = attached(s, &native);
    let mut busy = (false, false);
    for _ in 0..200 {
        r.run_ticks(1, "day").unwrap();
        let s = r.sim();
        let Some((off, hunt)) = s.z_off.as_ref().zip(s.z_hunt.as_ref()) else { continue };
        let now = s.tick as f64 * s.dt_s;
        let alive = |z: &usize| s.Z.alive.data[*z];
        busy = (
            (0..s.Z.n as usize).filter(alive).any(|z| f64::from(off.data[z]) > now),
            (0..s.Z.n as usize).filter(alive).any(|z| i64::from(hunt.data[z]) > s.tick),
        );
        if busy == (true, true) {
            break;
        }
    }
    assert_eq!(busy, (true, true), "never both at once");
    let mut again = resumed(&mut r, &native);
    let mut s = r.snapshot().clone();
    (s.sim.z_off, s.sim.z_seen, s.sim.z_hunt) = (None, None, None);
    let mut old = attached(s, &native);
    r.run_ticks(60, "day").unwrap();
    again.run_ticks(60, "day").unwrap();
    assert!(state(&mut r) == state(&mut again), "a save changes what comes");
    old.run_ticks(60, "day").unwrap();
    assert!(old.sim().z_off.is_some());
    consistent(&old);
}

/// A dozen people run out of a house past the one undead that is in it. It goes for one after the other,
/// but not for all of them, and once it has got hold of somebody the others get past it.
#[test]
fn one_at_the_door_does_not_get_them_all() {
    let (mut least, mut most) = (usize::MAX, 0);
    for seed in 1..6 {
        let (mut s, native) = start_with(&[&AFTERNOON[..], &[&format!("run.seed={seed}")]].concat());
        let ppl = strangers(&s, 0, 13);
        let (b, away) = (s.sim.H.b.data[ppl[0]] as usize, s.sim.H.b.data[ppl[12]]);
        for &p in &ppl[..12] {
            plain(&mut s, p);
            put_in(&mut s, p, b);
        }
        let (x, y) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
        let z = undead(&mut s, x, y);
        (s.sim.Z.b.data[z], s.sim.Z.state.data[z]) = (b as i32, Z_INSIDE);
        s.sim.z_in_b.data[b] = 1;
        let mut r = attached(s, &native);
        let n0 = r.snapshot().meta.events.len();
        for &p in &ppl[..12] {
            r.leave_for(p, away).unwrap();
        }
        let fights = parse(&r.snapshot().meta.events[n0..], "combat");
        assert!(fights.len() <= 3, "{} fights: {fights:?}", fights.len());
        let caught = |e: &serde_json::Value| ["bitten", "scratched", "torn"].iter().any(|h| e["p"][0][5] == *h);
        assert!(fights.iter().rev().skip(1).all(|e| !caught(e)), "lets go of somebody it has: {fights:?}");
        (least, most) = (least.min(fights.len()), most.max(fights.len()));
        assert!(ppl[..12].iter().all(|&p| r.sim().H.b.data[p] < 0));
        consistent(&r);
    }
    assert!(least >= 1 && most > 1, "{least} to {most} fights");
}

/// A car left running in the open brings those who hear it, and holds nobody once they have been to it.
#[test]
fn an_engine_left_running_is_looked_into_once() {
    let (mut s, native) = start_with(&AFTERNOON);
    let (x, y) = field(&s, 400.0);
    let v = &mut s.sim.V;
    (v.x.data[0], v.y.data[0], v.speed.data[0], v.fuel.data[0]) = (x, y, 0.0, 60.0);
    (v.engine.data[0], v.state.data[0]) = (true, V_ABANDONED);
    let zs: Vec<usize> = (0..20)
        .map(|k| {
            let a = k as f32 * 0.314;
            undead(&mut s, x + 180.0 * a.cos(), y + 180.0 * a.sin())
        })
        .collect();
    let mut r = attached(s, &native);
    let there = |r: &Run| zs.iter().filter(|&&z| far(r, z, x, y) < 110.0).count();
    let goes = |r: &Run| zs.iter().filter(|&&z| r.sim().Z.state.data[z] == Z_SEEK).count();
    r.run_ticks(6, "day").unwrap();
    assert!(there(&r) > 12, "{} came", there(&r));
    let mut busy = 0;
    r.run_ticks(12, "day").unwrap();
    for _ in 0..24 {
        r.run_ticks(1, "day").unwrap();
        busy += goes(&r);
    }
    assert!(r.sim().V.engine.data[0], "it ran out");
    assert!(busy < 24, "{busy} times of {} one was still at it", 24 * zs.len());
}
