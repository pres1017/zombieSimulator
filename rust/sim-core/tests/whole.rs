//! Phase 3 C5.5: whole ticks. Every stage of the tick, closed as `Sim.step` closes it, over 1, 12,
//! 288 and 1,440 consecutive ticks of an outbreak in the small county; the daily record and the
//! end of a run.

mod common;

use common::*;
use sim_core::state::Snapshot;

/// Five days of an outbreak from patient zero. At 1, 12, 288 and 1,440 ticks the run is the same,
/// to the byte, as one saved and resumed at the mark before. No tick is partial and nothing is
/// left for a later milestone; the county is counted once a day and everybody is in the count.
#[test]
fn five_whole_days() {
    let (s, native) = start_as(&["strain.virulence=2.5", "infection.first_cases=4"]);
    let n = s.sim.H.n;
    let mut r = attached(s, &native);
    let mut from = 0;
    let mut days = vec![];
    for mark in [1, 12, 288, 1440] {
        let mut twin = resumed(&mut r, &native);
        let reps = std::thread::scope(|t| {
            let twin = t.spawn(|| twin.run_ticks(mark - from, "day").map(|_| ()));
            let reps = r.run_ticks(mark - from, "day").unwrap();
            twin.join().unwrap().unwrap();
            reps
        });
        days.extend(events(&reps, "day"));
        assert_eq!(r.sim().tick, mark);
        assert!(state(&mut r) == state(&mut twin), "resumed at {from}, another run by {mark}");
        consistent(&r);
        groups_agree(&r);
        from = mark;
    }
    let p = &r.snapshot().meta.provenance;
    assert!(p.get("partial_ticks").is_none() && p.get("deferred_work").is_none(), "{p}");
    let c = &r.sim().curve;
    assert_eq!((c.len(), days.len()), (5, 5));
    for (k, (x, e)) in c.iter().zip(&days).enumerate() {
        assert_eq!((x.tick, e["t"].as_i64()), (288 * (k as i64 + 1), Some(x.tick)));
        assert_eq!(x.living + x.infected + x.dead + x.escaped, n, "somebody was not counted on day {}", x.day);
        assert_eq!((e["living"].as_i64(), e["zombies"].as_i64()), (Some(x.living), Some(x.zombies)));
    }
    assert!(c.windows(2).all(|w| w[0].dead <= w[1].dead));
    assert!(c[4].dead > 0 && c[4].aware > 0 && c[4].zombies > 0, "no outbreak: {:?}", c[4]);
}

/// The first day of an outbreak, for the small: a grandparent who has them for the evening does not
/// go home at midnight because the date has changed, and a sitter who hears what is happening
/// takes a child along rather than leave them. Nobody under ten is by themselves for an hour.
/// (Before, a three-year-old was alone for eight hours, and two sisters for seven.)
/// (A child who was bitten, or is in a building with the dead, was not left: those they were with
/// died or were driven out.)
/// And nobody under sixteen leads a group in which there is a grown-up who can walk.
#[test]
fn nobody_small_is_left_alone() {
    let (s, native) = start_as(&["strain.virulence=2.5", "infection.first_cases=4"]);
    let n = s.sim.H.n as usize;
    let mut r = attached(s, &native);
    let mut alone = vec![0; n];
    for _ in 0..288 {
        r.run_ticks(1, "day").unwrap();
        let h = &r.sim().H;
        let lost = |p: usize| h.infected.data[p] || r.sim().z_in_b.data[h.b.data[p] as usize] > 0;
        let mut minded = std::collections::HashSet::new();
        minded.extend((0..n).filter(|&p| h.alive.data[p] && h.age.data[p] >= 13).map(|p| h.b.data[p]));
        for p in (0..n).filter(|&p| h.age.data[p] < 10) {
            let by_themselves = h.alive.data[p] && h.b.data[p] >= 0 && !minded.contains(&h.b.data[p]) && !lost(p);
            alone[p] = if by_themselves { alone[p] + 1 } else { 0 };
            assert!(alone[p] < 12, "{p}, {}, alone at {} for an hour at {}", h.age.data[p], h.b.data[p], r.sim().tick);
        }
        for (gid, g) in &r.sim().social.groups.0 {
            let Ok(l) = usize::try_from(g.leader) else { continue };
            let fit = |m: usize| h.alive.data[m] && h.age.data[m] >= 18 && h.mobile.data[m];
            let grown = g.members.iter().find(|&&m| fit(m as usize));
            let child = h.alive.data[l] && h.age.data[l] < 16;
            assert!(!child || grown.is_none(), "{l}, {}, leads {grown:?} in {gid} at {}", h.age.data[l], r.sim().tick);
        }
    }
}

/// The stages of a tick only close as a whole tick when all of them ran.
#[test]
fn a_tick_with_a_stage_missing_is_not_whole() {
    let (s, native) = start_with(&[]);
    let mut r = attached(s, &native);
    r.world_stage().unwrap();
    assert!(r.day_stage().is_err());
}

/// Once a day the county is asked whether either side has run out. With none of the dead left and
/// nobody bitten it is over, and it ends once; one bite or one of the dead and it is not; on a
/// day without an outbreak it never was a question.
#[test]
fn how_it_ends() {
    // patient zero never was bitten: an outbreak that has burnt out
    let burnt_out = |sets: &[&str]| {
        let (mut s, native) = start_as(sets);
        s.sim.H.infected.data.fill(false);
        tick_to(&mut s, 2 * 288 - 1);
        (s, native)
    };
    let stop = "run.stop_when_decided=true";
    let run = |s: Snapshot, native: &[u8]| {
        let mut r = attached(s, native);
        let out = events(&r.run_ticks(1, "day").unwrap(), "outcome");
        let out: Vec<String> = out.iter().map(|e| e["outcome"].as_str().unwrap().to_string()).collect();
        (r, out)
    };

    let (s, native) = burnt_out(&[stop]);
    let (mut r, out) = run(s, &native);
    assert_eq!(out, ["zombies_gone"]);
    assert_eq!(r.sim().ended.as_ref().map(|e| (e.outcome.as_str(), e.day)), Some(("zombies_gone", 2)));
    assert!(r.over().unwrap());
    let mut again = r.snapshot().clone();
    tick_to(&mut again, 3 * 288 - 1);
    assert!(run(again, &native).1.is_empty(), "it ended twice");

    // people are left and nobody asked to stop there: the county goes on
    let (s, native) = burnt_out(&[]);
    let (r, out) = run(s, &native);
    assert!(out == ["zombies_gone"] && !r.over().unwrap());

    let (mut s, native) = burnt_out(&[stop]);
    let p = strangers(&s, 0, 1)[0];
    let h = &mut s.sim.H;
    (h.infected.data[p], h.bitten_tick.data[p], h.turn_tick.data[p]) = (true, 500, 5000);
    let (r, out) = run(s, &native);
    assert!(out.is_empty() && !r.over().unwrap(), "over with someone bitten");

    let (mut s, native) = burnt_out(&[stop]);
    spawn(&mut s, 0.0, 0.0);
    let (r, out) = run(s, &native);
    assert!(out.is_empty() && !r.over().unwrap(), "over with the dead still about");

    let (mut s, native) = start_with(&[stop]);
    tick_to(&mut s, 2 * 288 - 1);
    let (r, out) = run(s, &native);
    assert!(out.is_empty() && !r.over().unwrap(), "an ordinary day ended");

    let (mut s, native) = burnt_out(&[]);
    s.sim.H.alive.data.fill(false);
    s.sim.H.mode.data.fill(M_DEAD);
    let (r, out) = run(s, &native);
    assert!(out == ["wiped_out"] && r.over().unwrap());
}
