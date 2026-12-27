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
    let least = off.iter().map(|o| o.after).fold(1.0, f32::min);
    let most = off.iter().map(|o| o.after).fold(0.0, f32::max);
    assert!(least >= 0.33 && most < 1.0 && most - least > 0.1, "all at once: {off:?}");
    for (&z, &was) in others.iter().zip(&before).filter(|o| zz.alive.data[*o.0]) {
        let now = far(&r, z, x, y);
        assert!(if off.iter().any(|o| o.z as usize == z) { now < was } else { now == was }, "{z}: {was} to {now}");
    }
}

/// Two shoot at once, 320 m apart, with undead standing between them: what is told of each of those is the very
/// noise it goes after, the place and the one who fired, and that is the nearer of the two.
#[test]
fn of_two_shots_each_is_told_with_the_one_it_goes_after() {
    let (mut s, native) = start_with(&AFTERNOON);
    let (x, y) = field(&s, 400.0);
    let both = strangers(&s, 0, 2);
    for (k, &p) in both.iter().enumerate() {
        let side = if k == 0 { -1.0 } else { 1.0 };
        plain(&mut s, p);
        put_out(&mut s, p, x + 160.0 * side, y);
        let h = &mut s.sim.H;
        (h.gun.data[p], h.ammo.data[p], h.firearm.data[p], h.nerve.data[p]) = (2, 60, 9.0, 9.0);
        let z = undead(&mut s, x + 230.0 * side, y);
        aim(&mut s, z, p);
    }
    let between: Vec<usize> = (0..24)
        .map(|k| {
            let off = 15.0 + 2.0 * k as f32;
            let z = undead(&mut s, x + if k % 2 == 0 { off } else { -off }, y + 25.0);
            s.sim.Z.kind.data[z] = 0;
            z
        })
        .collect();
    minds(&mut s);
    let was: Vec<f32> = between.iter().map(|&z| s.sim.Z.x.data[z] - x).collect();
    let mut r = attached(s, &native);
    r.encounters_alone().unwrap();
    let (zz, shot) = (&r.sim().Z, shot_of(&r));
    let mut told = [0; 2];
    for h in r.startled().iter().chain(r.turned()) {
        let z = h.z as usize;
        assert_eq!((h.x, h.y, h.kind), (zz.lure_x.data[z], zz.lure_y.data[z], zz.lure_k.data[z]), "{h:?}");
        let Some(k) = between.iter().position(|&b| b == z) else { continue };
        let side = usize::from(was[k] > 0.0);
        assert!(h.gun && h.kind == shot, "{h:?}");
        assert_eq!(h.by, both[side] as i32, "{h:?} stood {} m to the side", was[k]);
        let (px, py) = (r.sim().H.x.data[both[side]], r.sim().H.y.data[both[side]]);
        assert!((h.x - px).hypot(h.y - py) < 1.0, "{h:?}, fired at {px}, {py}");
        told[side] += 1;
    }
    assert!(told.iter().all(|&n| n >= 5), "{told:?}");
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

/// The small county has no walls: a house is put up at (x, y), 12 m wide and 30 m long.
fn house(s: &mut Snapshot, x: f32, y: f32) {
    let one = |v: f64| Some(sim_core::state::codec::Nd { shape: [1], data: vec![v] });
    let w = &mut s.sim.walls;
    (w.on, w.n, w.rmax) = (true, Some(1), Some(16.2));
    (w.cx, w.cy) = (one(f64::from(x)), one(f64::from(y)));
    (w.c, w.s, w.hw, w.hd) = (one(1.0), one(0.0), one(6.0), one(15.0));
}

/// A house between two hides them from each other.
#[test]
fn walls_hide_people() {
    let (s, native) = start_with(&AFTERNOON);
    let (x, y) = field(&s, 400.0);
    let sees = |aside: f32| {
        let mut s = s.clone();
        house(&mut s, x, y);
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

/// Somebody it was after has gone behind a house. It goes on to where it saw them last, and the same way
/// wherever behind the house they are now; it does not keep them for its own over somebody it can see; and
/// a shot turns it as it turns one that is after nobody.
#[test]
fn it_loses_whoever_gets_behind_a_house() {
    let (s, native) = start_with(&AFTERNOON);
    let (x, y) = field(&s, 400.0);
    // (seen last at the near corner; now `at` from the middle of the house, 14 m past which it stands)
    let chase = |at: (f32, f32), other: Option<f32>| {
        let mut s = s.clone();
        house(&mut s, x, y);
        let ppl = strangers(&s, 0, 2);
        ppl.iter().for_each(|&p| plain(&mut s, p));
        put_out(&mut s, ppl[0], x - 8.0, y + 17.0);
        let z = undead(&mut s, x - 20.0, y);
        aim(&mut s, z, ppl[0]);
        put_out(&mut s, ppl[0], x + at.0, y + at.1);
        if let Some(d) = other {
            put_out(&mut s, ppl[1], x - 20.0 - d, y);
            s.sim.H.action.data[ppl[1]] = A_FLEE;
        }
        let mut r = attached(s, &native);
        r.run_ticks(1, "undead").unwrap();
        let zz = &r.sim().Z;
        let whom = ppl.iter().position(|&p| zz.state.data[z] == Z_PURSUE && zz.th.data[z] == p as i32);
        (whom, zz.tx.data[z] - x, zz.ty.data[z] - y)
    };
    let (one, two) = (chase((8.0, 0.0), None), chase((9.0, -9.0), None));
    assert_eq!((one.0, two.0), (None, None), "it follows them through the house");
    assert_eq!((one.1, one.2), (two.1, two.2), "it knows where behind the house they are");
    assert_eq!(chase((-20.0, 20.0), None).0, Some(0), "it loses somebody in plain view");
    // (18 m off to 34: not near enough to turn from somebody it does see)
    assert_eq!(chase((14.0, 0.0), Some(18.0)).0, Some(1), "somebody it can't see before somebody it can");
}

/// Nobody fights through a house: neither hands nor shots reach whoever is behind it.
#[test]
fn nobody_fights_through_a_house() {
    let (s, native) = start_with(&AFTERNOON);
    let (x, y) = field(&s, 400.0);
    let fights = |walls: bool, off: f32| {
        let mut s = s.clone();
        if walls {
            house(&mut s, x, y);
        }
        let p = strangers(&s, 0, 1)[0];
        plain(&mut s, p);
        put_out(&mut s, p, x + 8.0, y);
        let h = &mut s.sim.H;
        (h.gun.data[p], h.ammo.data[p], h.firearm.data[p], h.nerve.data[p]) = (2, 60, 9.0, 9.0);
        let z = undead(&mut s, x - off, y);
        aim(&mut s, z, p);
        minds(&mut s);
        let mut r = attached(s, &native);
        let n0 = r.snapshot().meta.events.len();
        r.encounters_alone().unwrap();
        r.snapshot().meta.events.len() > n0
    };
    assert!(fights(false, 8.0) && fights(false, 70.0), "no fight in the open");
    assert!(!fights(true, 8.0), "a fight through a house");
    assert!(!fights(true, 70.0), "shots through a house");
}

/// What one of the undead at the west side of a house does in the tick's fights, and to whom, when somebody
/// stands behind it and a friend of theirs in the open; and whom it is after when the tick is over.
#[derive(Default, Debug)]
struct Between {
    hidden: usize,
    friend: usize,
    after: Option<usize>,
}

/// The two can see each other. The one behind the house is 16 m from it, the friend 25. Neither can leave, and it
/// has no legs to go far, so that all of them are still there when the fights begin. (`before`: whom it was after.)
fn a_group_at_a_house(
    (s, native): &(Snapshot, Vec<u8>),
    walls: bool,
    before: Option<usize>,
    bit: bool,
    whole: bool,
) -> Between {
    let mut s = s.clone();
    let (x, y) = field(&s, 400.0);
    // (all of them in the same 100 m of the county's grid)
    let c = s.sim.sound.cell as f32;
    let (x, y) = ((x / c).floor() * c + 50.0, (y / c).floor() * c + 40.0);
    if walls {
        house(&mut s, x, y);
    }
    let ppl = strangers(&s, 0, 2);
    for (&p, at) in ppl.iter().zip([(8.0, 12.0), (0.0, 36.0)]) {
        plain(&mut s, p);
        put_out(&mut s, p, x + at.0, y + at.1);
        (s.sim.H.mobile.data[p], s.sim.H.aware.data[p]) = (false, true);
        s.sim.H.action.data[p] = A_FLEE;
    }
    if bit {
        bitten(&mut s, ppl[1]);
    }
    let z = undead(&mut s, x - 8.0, y + 12.0);
    (s.sim.Z.crawl.data[z], s.sim.Z.stride.data[z]) = (true, 0.03);
    if let Some(k) = before {
        aim(&mut s, z, ppl[k]);
    }
    minds(&mut s);
    let mut r = attached(s, native);
    if whole {
        r.run_ticks(1, "day").unwrap();
    } else {
        r.encounters_alone().unwrap();
    }
    let mut out = Between::default();
    for b in r.clashes().iter().flat_map(|c| &c.blows) {
        for (n, p) in [(&mut out.hidden, ppl[0]), (&mut out.friend, ppl[1])] {
            *n += usize::from([(b.by, b.at), (b.at, b.by)].contains(&(z as u32, p as u32)));
        }
    }
    let zz = &r.sim().Z;
    let th = (zz.state.data[z] == Z_PURSUE).then_some(zz.th.data[z]);
    out.after = ppl.iter().position(|&p| th == Some(p as i32));
    out
}

/// That one of a group is in plain view gives away nobody who has a house between: through a whole tick, whether
/// people can take care not to be seen or not, bitten or not, and whether it was after the friend or nobody.
#[test]
fn a_friend_in_the_open_gives_nobody_away_behind_a_house() {
    let (mut met, mut kept, mut open) = (0, 0, 0);
    for seed in 1..9 {
        let seed = format!("run.seed={seed}");
        for stealth in ["stealth.enabled=true", "stealth.enabled=false"] {
            let set = [seed.as_str(), stealth];
            let start = start_with(&[&AFTERNOON[..], &set[..]].concat());
            for (before, bit) in [(Some(1), false), (Some(1), true), (None, false), (Some(0), true)] {
                for whole in [true, false] {
                    let b = a_group_at_a_house(&start, true, before, bit, whole);
                    let case = format!("{set:?}, after {before:?}, bitten {bit}, whole tick {whole}: {b:?}");
                    assert_eq!(b.hidden, 0, "through the house: {case}");
                    // (that it has lost somebody it finds out before the fights, which are not the whole tick)
                    assert!(b.after != Some(0) || !whole && before == Some(0), "still after them: {case}");
                    met += usize::from(b.friend > 0);
                    kept += usize::from(b.after == Some(1));
                }
            }
            // (without the house it is the nearer of the two)
            open += a_group_at_a_house(&start, false, None, false, true).hidden;
        }
    }
    println!("{met} fights with the friend, {kept} times still after them, {open} blows without the house");
    assert!(met > 100 && kept > 80 && open > 20, "{met}, {kept}, {open}");
}

/// Of two with guns each fires at what they have before them, from where they stand.
#[test]
fn each_shooter_has_a_line_of_their_own() {
    let (s, native) = start_with(&AFTERNOON);
    let (x, y) = field(&s, 400.0);
    let c = s.sim.sound.cell as f32;
    let (x, y) = ((x / c).floor() * c + 50.0, (y / c).floor() * c + 40.0);
    let shots = |walls: bool, off: f32| {
        let mut s = s.clone();
        if walls {
            house(&mut s, x, y);
        }
        let ppl = strangers(&s, 0, 2);
        for (&p, at) in ppl.iter().zip([(8.0, 12.0), (0.0, 36.0)]) {
            plain(&mut s, p);
            put_out(&mut s, p, x + at.0, y + at.1);
            let h = &mut s.sim.H;
            (h.gun.data[p], h.ammo.data[p], h.firearm.data[p], h.nerve.data[p]) = (2, 60, 9.0, 9.0);
            h.aware.data[p] = true;
        }
        let z = undead(&mut s, x - off, y + 12.0);
        aim(&mut s, z, ppl[1]);
        minds(&mut s);
        let mut r = attached(s, &native);
        r.encounters_alone().unwrap();
        [0, 1].map(|k| 60 - r.sim().H.ammo.data[ppl[k]])
    };
    for off in [8.0, 45.0] {
        let (open, behind) = (shots(false, off), shots(true, off));
        assert!(open[0] > 0 || open[1] > 0, "nobody shoots at {off} m");
        assert!(behind[0] == 0 && behind[1] > 0, "{off} m: {behind:?}");
    }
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

/// One that has had its fill of those who run out of a door (three of them, or one it has bitten and who
/// lives) does not begin again with them in the street in the same five minutes.
#[test]
fn one_at_the_door_has_had_its_fill_outside_too() {
    let mut full = 0;
    for seed in 1..13 {
        let (mut s, native) = start_with(&[&AFTERNOON[..], &[&format!("run.seed={seed}")]].concat());
        let ppl = strangers(&s, 0, 13);
        let (b, away) = (s.sim.H.b.data[ppl[0]] as usize, s.sim.H.b.data[ppl[12]]);
        for &p in &ppl[..12] {
            plain(&mut s, p);
            put_in(&mut s, p, b);
        }
        let (x, y) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
        let z = undead(&mut s, x + 6.0, y);
        (s.sim.Z.tb.data[z], s.sim.Z.state.data[z]) = (b as i32, Z_PRESS);
        s.sim.b_pressure.data[b] = 1;
        minds(&mut s);
        let mut r = attached(s, &native);
        let n0 = r.snapshot().meta.events.len();
        for &p in &ppl[..12] {
            r.leave_for(p, away).unwrap();
        }
        let n1 = r.snapshot().meta.events.len();
        let caught = |e: &serde_json::Value| ["bitten", "scratched", "torn"].iter().any(|h| e["p"][0][5] == *h);
        let door = parse(&r.snapshot().meta.events[n0..n1], "combat");
        let lives = door.last().is_some_and(|e| r.sim().H.alive.data[e["p"][0][0].as_i64().unwrap() as usize]);
        let has = door.len() >= 3 || door.last().is_some_and(caught) && lives;
        r.encounters_alone().unwrap();
        let street = parse(&r.snapshot().meta.events[n1..], "combat");
        if has && r.sim().Z.alive.data[z] {
            full += 1;
            assert!(street.is_empty(), "seed {seed}: {} at the door, then {street:?}", door.len());
        }
        consistent(&r);
    }
    assert!(full >= 3, "only {full} had their fill");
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
