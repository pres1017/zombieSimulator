//! Phase 3G, part 4: what people do with one of the undead in the room, who rises unable to walk, and
//! with whom it begins.

mod common;

use std::collections::HashSet;

use common::*;

const Z_INSIDE: i8 = 5;
const A_STAY: i8 = 1;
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
