//! What the undead do by themselves: scenes set by hand on a real county's start, each with what must come
//! of it, and each the same when it is saved half way. What draws them, how they get into a house, how they
//! gather, and what they cannot know. (Whom they go for and how they lose somebody: mind.rs.)

mod common;

use common::*;
use sim_core::state::generated::SpecialsRecVal;
use sim_core::state::Snapshot;
use sim_core::tick::Run;

const Z_IDLE: i8 = 0;
const Z_SEEK: i8 = 1;
const Z_PURSUE: i8 = 2;
const Z_PRESS: i8 = 4;
const Z_INSIDE: i8 = 5;
/// By day nothing is lit; without scent there is only what can be seen and heard.
const BY_DAY: [&str; 2] = ["run.start_hour=10", "zombies.scent_prob=0"];
const COLLAPSE: &str = "outside.mode=collapse";
const NEVER: i32 = -1_000_000;

fn start(sets: &[&str]) -> Snapshot {
    start_as(sets).0
}

/// The first building with `k` or more inside, at least `floors` high, away from the edge of the map.
fn occupied(s: &Snapshot, k: i32, floors: i8) -> usize {
    let ok = |&b: &usize| s.sim.b_occ.data[b] >= k && s.sim.world.b.floors.data[b] >= floors && inland(s, b, 1500.0);
    (0..s.sim.world.n_b as usize).find(ok).unwrap()
}

/// One of the dead that nothing has drawn yet.
fn undead(s: &mut Snapshot, (x, y): (f32, f32)) -> usize {
    let z = spawn(s, x, y);
    (s.sim.Z.lure_k.data[z], s.sim.Z.lure_t.data[z]) = (-1, NEVER);
    (s.sim.Z.tx.data[z], s.sim.Z.ty.data[z]) = (x, y);
    z
}

fn special(s: &mut Snapshot, z: usize, kind: i8) {
    s.sim.Z.kind.data[z] = kind;
    let rec =
        SpecialsRecVal { kind: i64::from(kind), person: -1, born: 0, kills: 0, bitten: 0, breaches: vec![], howls: 0 };
    s.sim.specials.rec.0.push((z as i64, rec));
}

fn sound(r: &Run, name: &str) -> i16 {
    r.sim().SND.0.iter().find(|x| x.0 == name).unwrap().1 as i16
}

fn from(r: &Run, z: usize, (x, y): (f32, f32)) -> f32 {
    (r.sim().Z.x.data[z] - x).hypot(r.sim().Z.y.data[z] - y)
}

fn aims(r: &Run, z: usize, (x, y): (f32, f32)) -> f32 {
    (r.sim().Z.tx.data[z] - x).hypot(r.sim().Z.ty.data[z] - y)
}

// ------------------------------------------------------------------ what draws them

/// Everyone asleep, no dogs: nothing to go by, and in two hours nothing has drawn a single one.
#[test]
fn a_sleeping_county_draws_nobody() {
    let mut s = start(&[]);
    still(&mut s);
    let (w, h) = (s.sim.world.width as f32, s.sim.world.height as f32);
    for at in around(w / 2.0, h / 2.0, 40, w.min(h) / 2.0 - 500.0) {
        undead(&mut s, at);
    }
    let (r, reps) = played(s, 24, "undead", &[12]);
    let z = &r.sim().Z;
    assert!((0..40).all(|k| z.lure_t.data[k] == NEVER && z.state.data[k] != Z_PURSUE), "something drew them");
    assert!(when(&reps, "breach").is_empty() && when(&reps, "howl").is_empty());
}

/// A dark town at night: the generators that start are what the dead come to.
#[test]
fn generators_draw_them_in_a_dark_town() {
    let mut s = start(&[COLLAPSE]);
    dark_town(&mut s);
    let at = middle(&s, occupied(&s, 5, 1));
    for at in around(at.0, at.1, 160, 3000.0) {
        undead(&mut s, at);
    }
    let (r, _) = played(s, 24, "undead", &[12]);
    let k = sound(&r, "generator");
    assert!((0..160).any(|z| r.sim().Z.lure_k.data[z] == k), "no one of them went to a generator");
}

/// Somebody standing in the street by day with the dead a few steps off: they come for them.
#[test]
fn they_give_chase() {
    let mut s = start(&["run.start_hour=10"]);
    let b = occupied(&s, 5, 1);
    let (p, (x, y)) = (inside_of(&s, b)[0], middle(&s, b));
    put_out(&mut s, p, x + 60.0, y);
    for at in around(x + 60.0, y, 6, 30.0) {
        undead(&mut s, at);
    }
    let mut r = Run::new(s.clone()).unwrap();
    let mut chased = false;
    for _ in 0..6 {
        r.run_ticks(1, "undead").unwrap();
        chased |= (0..6).any(|z| r.sim().Z.state.data[z] == Z_PURSUE && r.sim().Z.th.data[z] >= 0);
    }
    assert!(chased);
    played(s, 6, "undead", &[3]);
}

/// Everyone inside asleep, by day, no dogs: only the scent of who is in there, and that is noticed.
#[test]
fn they_smell_who_is_inside() {
    let mut s = start(&["zombies.scent_prob=0.5", "run.start_hour=10"]);
    still(&mut s);
    let homes: Vec<usize> = (0..s.sim.world.n_b as usize).filter(|&b| s.sim.b_occ.data[b] >= 1).take(30).collect();
    for b in homes {
        let (x, y) = middle(&s, b);
        undead(&mut s, (x + 12.0, y + 5.0));
    }
    let (r, _) = played(s, 13, "undead", &[6]);
    assert!(r.sim().b_scent_tick.as_ref().unwrap().data.iter().any(|&t| t >= 0));
}

/// One of the dead 450 m from a crowd of theirs, with nothing else to see or hear.
fn listener(crowd: usize) -> (Run, f32, (f32, f32)) {
    let mut s = start(&BY_DAY);
    still(&mut s);
    let (x, y) = middle(&s, occupied(&s, 5, 1));
    let at = (x + 1200.0, y);
    undead(&mut s, (at.0 - 450.0, at.1));
    for p in around(at.0, at.1, crowd, 150.0) {
        undead(&mut s, p);
    }
    let (r, _) = played(s, 3, "undead", &[1]);
    let loudest = r.sim().moan.level.data.iter().fold(0.0f32, |a, &b| a.max(b));
    (r, loudest, at)
}

/// Four hundred moan, and one within earshot walks to them. Fifteen are too few to be heard at all.
#[test]
fn a_crowd_moans_and_is_joined() {
    let (r, loudest, crowd) = listener(400);
    let z = &r.sim().Z;
    assert!(loudest > 0.0);
    assert_eq!((z.state.data[0], z.tb.data[0], z.lure_t.data[0]), (Z_SEEK, -1, NEVER));
    assert!(aims(&r, 0, crowd) < 200.0 && from(&r, 0, crowd) < 400.0);
    let (r, loudest, crowd) = listener(15);
    assert_eq!((loudest, r.sim().Z.state.data[0]), (0.0, Z_IDLE));
    assert_eq!((from(&r, 0, crowd), aims(&r, 0, crowd)), (450.0, 450.0), "it moved, and nothing moaned");
}

// ------------------------------------------------------------------ what they cannot know

/// How far from where it lost somebody one of them still looks about for them, m.
const LOOKS_ABOUT: f32 = 150.0;

/// One of the dead after somebody who is indoors by now, `far` m from their house: it last saw them 5 m nearer to
/// it. By day, everyone asleep, nothing to hear or smell.
fn pursuer(s: &mut Snapshot, b: usize, far: f32) -> (f32, f32) {
    still(s);
    let (x, y) = middle(s, b);
    let z = undead(s, (x + far, y));
    let seen = (x + far - 5.0, y);
    let p = inside_of(s, b)[0];
    let zz = &mut s.sim.Z;
    (zz.state.data[z], zz.th.data[z], zz.interest.data[z]) = (Z_PURSUE, p as i32, 0.6);
    (zz.tx.data[z], zz.ty.data[z]) = seen;
    seen
}

/// From 40 m it saw them go in, and goes to the house. From a kilometre it did not: it goes to where it saw them
/// last, looks about there, and the house is safe.
#[test]
fn it_follows_somebody_indoors_only_from_where_it_could_see_them() {
    let mut s = start(&BY_DAY);
    let b = occupied(&s, 3, 1);
    pursuer(&mut s, b, 40.0);
    let (r, _) = played(s, 3, "undead", &[1]);
    let z = &r.sim().Z;
    assert_eq!((z.tb.data[0], z.th.data[0]), (b as i32, -1));
    assert!([Z_SEEK, Z_PRESS].contains(&z.state.data[0]));

    let mut s = start(&BY_DAY);
    let (seen, house) = (pursuer(&mut s, b, 1000.0), middle(&s, b));
    let (r, _) = played(s, 3, "undead", &[1]);
    let z = &r.sim().Z;
    assert_eq!((z.tb.data[0], z.th.data[0]), (-1, -1), "it knows where they hid");
    assert!(aims(&r, 0, seen) < LOOKS_ABOUT && from(&r, 0, house) > 1000.0 - LOOKS_ABOUT);
}

/// It lost them 250 m from the house. Then the power goes, and the house's own generator (the only one there is)
/// starts: that sound brings it there, and nothing did before.
#[test]
fn a_later_sound_brings_it_to_the_house() {
    let mut s = start(&[&BY_DAY[..], &[COLLAPSE]].concat());
    let ok = |&b: &usize| s.sim.b_occ.data[b] >= 3 && s.sim.world.b.generator.data[b] > 0 && inland(&s, b, 2000.0);
    let b = (0..s.sim.world.n_b as usize).find(ok).unwrap();
    let seen = pursuer(&mut s, b, 250.0);
    (s.sim.power_fail_tick, s.sim.water_fail_tick) = (6, 100_000);
    s.sim.world.b.generator.data.fill(0);
    s.sim.world.b.generator.data[b] = 1;
    let (r, _) = played(s.clone(), 6, "undead", &[]);
    assert!(r.sim().Z.tb.data[0] == -1 && r.sim().Z.lure_t.data[0] < 6 && from(&r, 0, seen) < LOOKS_ABOUT);
    let (r, _) = played(s, 36, "undead", &[6, 18]);
    let z = &r.sim().Z;
    assert_eq!((z.tb.data[0], z.lure_k.data[0], z.lure_b.data[0]), (b as i32, sound(&r, "generator"), b as i32));
    assert!(z.lure_t.data[0] >= 6);
}

// ------------------------------------------------------------------ at the walls, and in

/// Forty at the door of a house that has just made a noise and has next to nothing before the door, a brute among
/// them: it gives way at once, the brute is told of, and they get in unless somebody holds the door.
#[test]
fn they_break_in() {
    let mut s = start(&[]);
    let b = occupied(&s, 5, 1);
    let (x, y) = middle(&s, b);
    for at in around(x, y, 40, 12.0) {
        at_the_walls(&mut s, b, at);
    }
    special(&mut s, 0, 1);
    (s.sim.b_noise_tick.data[b], s.sim.b_hp.data[b]) = (0, 1.0);
    let (r, reps) = played(s, 6, "undead", &[3]);
    assert_eq!((when(&reps, "breach"), when(&reps, "brute_breach")), (vec![0], vec![0]));
    let v = r.sim();
    assert!(v.b_breached.data[b]);
    assert!(v.Z.b.data[..40].contains(&(b as i32)) || i64::from(v.b_hold_until.data[b]) >= v.tick);
}

/// They wear down a house that is heard, however long it holds; they give up on one that is silent and empty.
#[test]
fn they_press_where_somebody_is_heard() {
    let mut s = start(&[]);
    let a = occupied(&s, 3, 1);
    let e = (0..s.sim.world.n_b as usize).find(|&b| s.sim.b_occ.data[b] == 0 && inland(&s, b, 1500.0)).unwrap();
    for b in [a, e] {
        let (x, y) = middle(&s, b);
        for at in around(x, y, 15, 10.0) {
            at_the_walls(&mut s, b, at);
        }
    }
    (s.sim.b_noise_tick.data[a], s.sim.b_noise_tick.data[e], s.sim.b_hp.data[a]) = (0, -100, 1e6);
    let (r, reps) = played(s, 12, "undead", &[6]);
    assert!(when(&reps, "breach").is_empty() && r.sim().b_hp.data[a] < 1e6);
    assert!(r.sim().Z.tb.data[15..30].iter().any(|&b| b != e as i32), "they all stay at an empty house");
}

#[test]
fn a_howler_howls_at_the_walls() {
    let mut s = start(&[]);
    let b = occupied(&s, 5, 1);
    let (x, y) = middle(&s, b);
    for at in around(x, y, 3, 10.0) {
        at_the_walls(&mut s, b, at);
    }
    special(&mut s, 0, 2);
    (s.sim.b_noise_tick.data[b], s.sim.b_hp.data[b]) = (0, 1e6);
    let (_, reps) = played(s, 13, "undead", &[6]);
    // (`specials.howl_every_ticks`: 6)
    let howls = when(&reps, "howl");
    assert!(howls[0] == 0 && howls.windows(2).all(|w| w[1] - w[0] >= 6), "{howls:?}");
}

/// The dead in a house whose people are all on the top floor go up after them.
#[test]
fn they_climb_the_stairs() {
    let mut s = start(&[COLLAPSE]);
    dark_town(&mut s);
    let b = occupied(&s, 3, 3);
    for p in inside_of(&s, b) {
        s.sim.H.floor.data[p] = 2;
    }
    for _ in 0..4 {
        dead_inside(&mut s, b, 0);
    }
    let (r, _) = played(s, 24, "undead", &[12]);
    assert!(r.sim().Z.floor.data[..4].iter().any(|&f| f > 0));
}

/// A broken house with people in it, silent for hours, its door held until the third tick; twenty at the walls, of
/// whom two can get in at a time. Those who give up stay where they stand, outside; nobody gets in past whoever
/// holds the door; then never more than two in a tick, and nobody is ever inside no building at all.
#[test]
fn few_at_a_time_get_through_a_door() {
    const HOLD: i64 = 2;
    let mut s = start(&["zombies.scent_prob=0", "zombies.enter_rate_per_tick=2"]);
    still(&mut s);
    let b = occupied(&s, 5, 1);
    let mid = middle(&s, b);
    for at in around(mid.0, mid.1, 20, 12.0) {
        at_the_walls(&mut s, b, at);
    }
    let v = &mut s.sim;
    (v.b_breached.data[b], v.b_open.data[b], v.b_hp.data[b]) = (true, true, 0.0);
    (v.b_noise_tick.data[b], v.b_hold_until.data[b]) = (-100, HOLD as i32);
    let mut r = Run::new(s.clone()).unwrap();
    let (mut got_in, mut gave_up) = (0, 0);
    for t in 0..6 {
        let was = r.sim().Z.clone();
        r.run_ticks(1, "undead").unwrap();
        let now = &r.sim().Z;
        let (mut quit, mut entered, mut pressed) = (0, 0, 0);
        for z in 0..20 {
            assert!(now.state.data[z] != Z_INSIDE || now.b.data[z] == b as i32, "{z} is inside of nothing");
            if was.state.data[z] != Z_PRESS {
                continue;
            }
            pressed += 1;
            if now.state.data[z] == Z_IDLE {
                quit += 1;
                assert_eq!((now.b.data[z], now.tb.data[z]), (-1, -1));
                assert_eq!((now.x.data[z], now.y.data[z]), (was.x.data[z], was.y.data[z]));
            } else if now.state.data[z] == Z_INSIDE {
                entered += 1;
                assert_eq!((now.x.data[z], now.y.data[z]), mid);
                if got_in + entered == 1 {
                    // (what is told of the house that tick counts those who came in with it)
                    let e = &r.zombie_trace(z).unwrap()["target"];
                    let n = |k: &str| e[k].as_i64().unwrap();
                    assert!(n("zombies_inside_at_recount") == 0 && (1..=2).contains(&n("entered_after_recount")));
                    assert_eq!(n("zombies_inside"), n("entered_after_recount"));
                }
            }
        }
        assert_eq!(entered, if t < HOLD { 0 } else { 2.min(pressed - quit) }, "tick {t}");
        got_in += entered;
        gave_up += quit;
    }
    assert!(got_in > 0 && gave_up > 0);
    let (mut whole, _) = played(s, 6, "undead", &[1, 2, 3, 4, 5]);
    assert!(state(&mut whole) == state(&mut r));
}

// ------------------------------------------------------------------ crowds, and who is near

/// A hundred and ninety about a house that holds, forty of them at its walls: after three hours together they are
/// told of as a horde, and as one that lays siege. The same when it is saved before they are.
#[test]
fn a_crowd_that_stays_together_is_a_horde() {
    let mut s = start(&[]);
    no_dogs(&mut s);
    let b = occupied(&s, 5, 1);
    let (x, y) = middle(&s, b);
    for at in around(x, y, 40, 12.0) {
        at_the_walls(&mut s, b, at);
    }
    for at in around(x, y, 150, 350.0) {
        undead(&mut s, at);
    }
    (s.sim.b_noise_tick.data[b], s.sim.b_hp.data[b]) = (40, 1e9);
    let (r, reps) = played(s, 73, "undead", &[20, 40]);
    assert_eq!((when(&reps, "horde_formed"), when(&reps, "horde_siege")), (vec![36], vec![36]));
    assert!(r.sim().hordes.h.0.iter().any(|x| x.1.ok) && !r.sim().hordes.sieges.0.is_empty());
}

fn cell(r: &Run, (x, y): (f32, f32)) -> usize {
    let f = &r.sim().sound;
    (f64::from(y) / f.cell as f64) as usize * f.nx as usize + (f64::from(x) / f.cell as f64) as usize
}

/// One of the dead goes by, 200 m from a house with a dog. Before the dead have been counted there is nothing for a
/// dog to notice; from the next tick it barks, and stops when it has gone on. Saved after the first count, the
/// counts are in the file; saved before, there are none to save.
#[test]
fn dogs_bark_at_who_is_near_once_it_has_been_counted() {
    let mut s = start(&[]);
    let dog = |&b: &usize| s.sim.world.b.dogs.data[b] > 0 && inland(&s, b, 3000.0);
    let b = (0..s.sim.world.n_b as usize).find(dog).unwrap();
    let (x, y) = middle(&s, b);
    let z = undead(&mut s, (x + 200.0, y));
    let zz = &mut s.sim.Z;
    (zz.state.data[z], zz.interest.data[z], zz.lure_t.data[z]) = (Z_SEEK, 50.0, 0);
    zz.tx.data[z] = x + 3000.0;
    assert!(s.sim.z_near.is_none());
    let (r, reps) = played(s.clone(), 12, "undead", &[1, 6]);
    assert_eq!(when(&reps, "dog_warning")[0], 1);
    assert_eq!(r.sim().z_near.as_ref().unwrap().data[cell(&r, (x, y))], 0.0, "it is still there");

    let (r, _) = played(s.clone(), 1, "undead", &[]);
    let v = r.sim();
    let (near, far) = (&v.z_near.as_ref().unwrap().data, &v.z_far.as_ref().unwrap().data);
    let c = cell(&r, (x, y));
    assert!(v.z_cnt3.data[c] == 0.0 && near[c] >= 1.0 && far[c] >= 1.0);
    assert!((0..near.len()).all(|c| v.z_cnt3.data[c] <= near[c] && near[c] <= far[c]));

    let mut r = Run::new(s).unwrap();
    r.run_ticks(1, "fields").unwrap();
    assert!(reread(r.snapshot()).sim.z_near.is_none());
}

/// Thirteen of the dead 200 m from a roadblock, once it stands: it is overrun in the tick after they are counted.
#[test]
fn a_roadblock_is_overrun_once_they_are_counted() {
    let mut s = start(&["time.broadcast_after_infected=1", "time.alert_delay_hours=0.5"]);
    still(&mut s);
    let mut r = Run::new(s).unwrap();
    r.run_ticks(7, "undead").unwrap();
    let mut s = r.snapshot().clone();
    let at = (s.sim.posts[0].x as f32, s.sim.posts[0].y as f32);
    s.sim.H.asleep.data.fill(true);
    for p in around(at.0 + 200.0, at.1, 13, 30.0) {
        let z = undead(&mut s, p);
        s.sim.Z.interest.data[z] = 50.0;
    }
    let (r, _) = played(s.clone(), 1, "undead", &[]);
    let c = cell(&r, at);
    assert!(r.sim().z_cnt3.data[c] <= 12.0 && r.sim().z_near.as_ref().unwrap().data[c] > 12.0);
    let (_, reps) = played(s, 3, "undead", &[1]);
    assert_eq!(when(&reps, "roadblock_overrun"), [8]);
}

// ------------------------------------------------------------------ where they stand

/// Is (x, y) inside the outline of a building?
fn on_a_roof(r: &Run, x: f32, y: f32) -> bool {
    let w = &r.sim().walls;
    let d = |a: &Option<sim_core::state::codec::Nd<f64, 1>>, b: usize| a.as_ref().unwrap().data[b];
    (0..w.n.unwrap() as usize).any(|b| {
        let (dx, dy) = (f64::from(x) - d(&w.cx, b), f64::from(y) - d(&w.cy, b));
        let (c, s) = (d(&w.c, b), d(&w.s, b));
        (dx * c + dy * s).abs() < d(&w.hw, b) && (dy * c - dx * s).abs() < d(&w.hd, b)
    })
}

/// In East Navarro, where buildings have outlines, thirty of the dead stand in the middle of one, out of doors. The
/// sweep every ten ticks puts them out through the nearest wall. (Where outlines overlap one may be put out of one
/// building into the next: it is left there, and known to have been seen to.)
#[test]
fn nobody_stands_in_a_wall_for_long() {
    let mut s = start_of("configs/navarro_east.yaml", &[]).0;
    let spots: Vec<usize> = (0..s.sim.world.n_b as usize).filter(|&b| inland(&s, b, 1500.0)).take(30).collect();
    for &b in &spots {
        let at = middle(&s, b);
        undead(&mut s, at);
    }
    let still_in = |r: &Run| {
        let z = &r.sim().Z;
        let waits = |k: &usize| z.b.data[*k] < 0 && [Z_IDLE, Z_PRESS].contains(&z.state.data[*k]);
        (0..30).filter(waits).filter(|&k| on_a_roof(r, z.x.data[k], z.y.data[k])).collect::<Vec<_>>()
    };
    let (r, _) = played(s.clone(), 9, "undead", &[4]);
    let before = still_in(&r);
    assert!(!before.is_empty() && r.sim()._swept.is_none());
    let (r, _) = played(s, 10, "undead", &[5]);
    let (after, swept, z) = (still_in(&r), r.sim()._swept.as_ref().unwrap(), &r.sim().Z);
    assert!(after.len() < before.len());
    assert!(after.iter().all(|&k| (z.x.data[k], z.y.data[k]) == (swept.0.data[k], swept.1.data[k])));
}
