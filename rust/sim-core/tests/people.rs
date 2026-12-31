//! Phase 3G, part 4: what people do with one of the undead in the room, who rises unable to walk, and
//! with whom it begins.

mod common;

use std::collections::HashSet;

use common::*;
use sim_core::state::Snapshot;
use sim_core::tick::blows::{Blow, Deed};
use sim_core::tick::Run;

const Z_INSIDE: i8 = 5;
const A_STAY: i8 = 1;
const A_HIDE: i8 = 7;
const A_FREEZE: i8 = 8;
const A_FOLLOW: i8 = 23;

/// With one of the undead on their floor for more than a tick, people run, hide, freeze or fight. They do not
/// sit there, nor wait for somebody who does nothing either.
#[test]
fn nobody_sits_by_with_the_dead_in_the_house() {
    let (mut by, mut all) = (0, 0);
    for seed in ["run.seed=5", "run.seed=6"] {
        let (s, native) = start_as(&[seed, "strain.virulence=1"]);
        let mut r = attached(s, &native);
        let mut were: HashSet<usize> = HashSet::new();
        for _ in 0..150 {
            r.run_ticks(1, "day").unwrap();
            let (z, h) = (&r.sim().Z, &r.sim().H);
            let inside = |k: &usize| z.alive.data[*k] && z.b.data[*k] >= 0 && z.state.data[*k] == Z_INSIDE;
            let are: HashSet<usize> = (0..z.n as usize).filter(inside).collect();
            let on: HashSet<(i32, i8)> = are.intersection(&were).map(|&k| (z.b.data[k], z.floor.data[k])).collect();
            for p in (0..h.n as usize).filter(|&p| h.alive.data[p] && h.mode.data[p] == M_INSIDE) {
                let free = h.aware.data[p] && !h.asleep.data[p] && h.mobile.data[p];
                if free && on.contains(&(h.b.data[p], h.floor.data[p])) {
                    all += 1;
                    by += usize::from([A_STAY, A_FOLLOW].contains(&h.action.data[p]));
                }
            }
            were = are;
        }
    }
    println!("{by} of {all}");
    assert!(all > 200 && by * 5 < all, "{by} of {all} sit by");
}

/// Nine households of three with nobody armed or bold, each hiding from one of the undead on their floor that has
/// got at them already: the run, and who they are.
fn found_out(set: impl Fn(&mut Snapshot, usize)) -> (Run, Vec<usize>) {
    let (mut s, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=14", "run.seed=3"]);
    let ppl = strangers(&s, 0, 27);
    let empty = |s: &Snapshot, b: usize| {
        s.sim.world.b.floors.data[b] == 1 && s.sim.H.home.data.iter().chain(&s.sim.H.b.data).all(|&x| x != b as i32)
    };
    let mut houses: Vec<usize> = (0..s.sim.world.n_b as usize).filter(|&b| empty(&s, b)).take(9).collect();
    if houses.len() < 9 {
        // (no empty ones: their own, with nobody else at home)
        houses = ppl.chunks(3).map(|c| s.sim.H.home.data[c[0]] as usize).collect();
        let away = |x: i32| houses.contains(&(x as usize));
        let gone: Vec<usize> =
            (0..s.sim.H.n as usize).filter(|&p| s.sim.H.b.data[p] >= 0 && away(s.sim.H.b.data[p])).collect();
        for p in gone {
            s.sim.H.alive.data[p] = false;
            s.sim.H.mode.data[p] = M_DEAD;
            s.sim.H.b.data[p] = -1;
        }
    }
    for (them, &b) in ppl.chunks(3).zip(&houses) {
        for &p in them {
            plain(&mut s, p);
            put_in(&mut s, p, b);
            s.sim.H.nerve.data[p] = 4.0;
            s.sim.H.action.data[p] = A_HIDE;
            // (they know what these are)
            s.sim.H.threats_survived.data[p] = 5.0;
            set(&mut s, p);
        }
        let (x, y) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
        let z = spawn(&mut s, x, y);
        let tick = s.sim.tick as i32;
        s.sim.z_in_b.data[b] += 1;
        let zz = &mut s.sim.Z;
        (zz.b.data[z], zz.floor.data[z], zz.state.data[z]) = (b as i32, 0, Z_INSIDE);
        (zz.th.data[z], zz.fed_t.data[z]) = (them[0] as i32, tick);
    }
    (attached(s, &native), ppl)
}

/// Whoever has been found does not go on hiding while one of the undead gets at them: they strike back or run,
/// with a gun or without, and within the hour it is over one way or the other.
#[test]
fn whoever_is_found_stops_hiding() {
    let (mut r, ppl) = found_out(|_, _| {});
    let (mut hid, mut all, mut blows) = (0, 0, 0);
    let mut left = 0;
    for t in 0..12 {
        r.run_ticks(1, "day").unwrap();
        let of = |b: &&Blow| b.deed == Deed::Swing && ppl.contains(&(b.by as usize));
        blows += r.clashes().iter().flat_map(|c| &c.blows).filter(of).count();
        let (z, h) = (&r.sim().Z, &r.sim().H);
        let with =
            |p: usize| (0..z.n as usize).any(|k| z.alive.data[k] && z.b.data[k] >= 0 && z.b.data[k] == h.b.data[p]);
        let still: Vec<usize> = ppl.iter().copied().filter(|&p| h.alive.data[p] && with(p)).collect();
        if t < 6 {
            all += still.len();
            hid += still.iter().filter(|&&p| h.action.data[p] == A_HIDE).count();
        }
        left = still.len();
    }
    println!("{hid} of {all} hide, {blows} blows, {left} left");
    assert!(hid <= 2, "{hid} of {all} go on hiding");
    // (most run; how many blows it takes those who do not is luck)
    assert!(blows > 0, "nobody strikes back");
    assert!(left <= 3, "{left} of 27 are still in there with it after an hour");
}

/// Somebody already torn up does not live through one mauling after another.
#[test]
fn nobody_is_mauled_for_ever() {
    let (mut r, ppl) = found_out(|s, p| {
        s.sim.H.part.data[p * 6..p * 6 + 6].fill(0.9);
        s.sim.H.injury.data[p] = 9.0;
        s.sim.H.action.data[p] = A_FREEZE;
    });
    r.run_ticks(24, "day").unwrap();
    let (z, h) = (&r.sim().Z, &r.sim().H);
    let with = |p: usize| (0..z.n as usize).any(|k| z.alive.data[k] && z.b.data[k] >= 0 && z.b.data[k] == h.b.data[p]);
    let dead = ppl.iter().filter(|&&p| !h.alive.data[p]).count();
    let there = ppl.iter().filter(|&&p| h.alive.data[p] && with(p)).count();
    println!("{dead} dead, {there} still there");
    // (nine of the undead: the others of each house get away from it)
    assert!(dead >= 3 && there <= 3, "{dead} dead, {there} of 27 still there with it");
}

/// Most of those who were too weak to walk in life walk when they rise; the others crawl.
#[test]
fn most_of_the_bedridden_rise_walking() {
    let (mut s, native) = start_with(&["run.start_hour=10"]);
    let ppl = strangers(&s, 0, 200);
    let h = &mut s.sim.H;
    for &p in &ppl {
        (h.mobile.data[p], h.age.data[p]) = (false, 60);
        (h.infected.data[p], h.bitten_tick.data[p], h.turn_tick.data[p]) = (true, 0, 1);
    }
    let mut r = attached(s, &native);
    r.run_ticks(4, "day").unwrap();
    let z = &r.sim().Z;
    let (n, crawl) = (z.n as usize, z.crawl.data[..z.n as usize].iter().filter(|c| **c).count());
    assert!(n > 150, "{n} rose");
    assert!((15..=40).contains(&(crawl * 100 / n)), "{crawl} of {n} crawl");
}

/// Asked for four first cases, a run begins with the man in the ambulance and three others, grown-ups at home in
/// different households; the rest of the county is as it is with one.
#[test]
fn it_can_begin_with_several() {
    let begins = |n: &str| start_as(&["run.seed=4", n]).0;
    let (one, four) = (begins("infection.first_cases=1"), begins("infection.first_cases=4"));
    let ill = |s: &sim_core::state::Snapshot| -> Vec<usize> {
        (0..s.sim.H.n as usize).filter(|&p| s.sim.H.infected.data[p]).collect()
    };
    let (a, b) = (ill(&one), ill(&four));
    assert!(a.len() == 1 && b.len() == 4 && b.contains(&a[0]), "{a:?} {b:?}");
    let h = &four.sim.H;
    let homes: HashSet<i32> = b.iter().map(|&p| h.hh.data[p]).collect();
    assert_eq!(homes.len(), 4);
    for &p in b.iter().filter(|p| **p != a[0]) {
        assert!(h.b.data[p] == h.home.data[p] && h.age.data[p] >= 18 && h.turn_tick.data[p] > 0);
        assert!(!h.knows_bitten.data[p] && !h.aware.data[p]);
    }
    assert_eq!(parse(&four.meta.events, "bitten").len(), 3);
    assert!(one.sim.H.x.data == h.x.data && one.sim.H.nerve.data == h.nerve.data);
}
