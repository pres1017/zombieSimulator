//! Parents and young children on a school day that turns bad: who fetches whom, who waits for whom, and what is known
//! of a child who is not there. Expected outcomes come from what a family would do and could know.

mod common;

use std::collections::BTreeSet;

use common::*;
use sim_core::pop::Rel;
use sim_core::state::codec::Dict;
use sim_core::state::Snapshot;
use sim_core::tick::Run;

const SCHOOL_DAY: [&str; 2] = ["run.start_day_of_week=0", "run.start_hour=10"];
const M_ESCAPED: i8 = 3;

/// (child under 13, its parents and guardians in the house), for the children who are away from home without one.
fn at_school(s: &Snapshot) -> Vec<(usize, Vec<usize>)> {
    let h = &s.sim.H;
    let (a, b, rel) = s.sim.ties.as_ref().unwrap();
    let of = [Rel::Parent.code(), Rel::Guardian.code()];
    let mut out = vec![];
    for k in (0..h.n as usize).filter(|&k| h.age.data[k] < 13 && h.b.data[k] >= 0 && h.b.data[k] != h.home.data[k]) {
        let ps: Vec<usize> = (0..a.data.len())
            .filter(|&x| b.data[x] == k as i32 && of.contains(&rel.data[x]))
            .map(|x| a.data[x] as usize)
            .filter(|&p| h.hh.data[p] == h.hh.data[k] && h.age.data[p] >= 18 && h.mobile.data[p])
            .collect();
        if !ps.is_empty() && ps.iter().all(|&p| h.b.data[p] != h.b.data[k]) {
            out.push((k, ps));
        }
    }
    out
}

fn learns(s: &mut Snapshot, p: usize) {
    let t = s.sim.tick as i32;
    let h = &mut s.sim.H;
    h.aware.data[p] = true;
    h.aware_tick.data[p] = t;
    h.decide_now.data[p] = true;
}

fn no_phones(s: &mut Snapshot) {
    s.sim.util.grid_down_tick = Some(s.sim.tick - 1000);
}

fn together(r: &Run, p: usize, k: usize) -> bool {
    let h = &r.sim().H;
    (h.b.data[p] >= 0 && h.b.data[p] == h.b.data[k])
        || (h.group.data[p] >= 0 && h.group.data[p] == h.group.data[k])
        || r.sim().actions.tow.data[k] == p as i32
}

/// Everybody in the county learns of it on a Monday at ten, with the phones out. No child is taken away from where
/// their people would come for them while a grown-up stays there; by the next morning nearly all of them are with
/// their own; and whoever went somewhere for a child had seen or been told where to.
#[test]
fn a_school_day_that_turns_bad() {
    let (mut s, native) = start_with(&SCHOOL_DAY);
    let kids = at_school(&s);
    assert!(kids.len() > 500, "{} children at school", kids.len());
    for p in 0..s.sim.H.n as usize {
        learns(&mut s, p);
    }
    no_phones(&mut s);
    let from: Vec<i32> = kids.iter().map(|x| s.sim.H.b.data[x.0]).collect();
    let first = s.sim.H.b.data.clone();
    let mut r = attached(s, &native);
    let mut fetched: BTreeSet<usize> = BTreeSet::new();
    let mut left: BTreeSet<usize> = BTreeSet::new();
    for step in 0..288 {
        if step == 40 {
            let mut twin = resumed(&mut r, &native);
            r.run_ticks(1, "day").unwrap();
            twin.run_ticks(1, "day").unwrap();
            assert!(state(&mut r) == state(&mut twin), "resumed, another run");
        } else {
            r.run_ticks(1, "day").unwrap();
        }
        let h = &r.sim().H;
        for (x, (k, ps)) in kids.iter().enumerate() {
            if h.mode.data[*k] == M_ESCAPED || ps.iter().any(|&p| together(&r, p, *k)) {
                fetched.insert(*k);
            } else if h.b.data[*k] != from[x] && !fetched.contains(k) && left.insert(*k) {
                // gone from there without their own: an elder sibling came, or was there too and left, or nobody grown was left
                let mut hh = h.hh_members[h.hh.data[*k] as usize].iter().map(|&q| q as usize);
                let own = hh.any(|q| {
                    q != *k
                        && h.age.data[q] >= 13
                        && (together(&r, q, *k) || first[q] == from[x] && h.b.data[q] != from[x])
                });
                let stays = |q: &usize| h.b.data[*q] == from[x] && h.age.data[*q] >= 18 && !h.dependent.data[*q];
                let n = (0..h.n as usize).filter(stays).count();
                assert!(own || n == 0, "{k} was taken from {} at {step} though {n} stayed", from[x]);
            }
        }
    }
    let share = fetched.len() as f64 / kids.len() as f64;
    assert!(share > 0.93, "{} of {} children with their own by the next morning", fetched.len(), kids.len());
}

/// The children at a school hear of it at two, their parents do not. Whoever comes at a quarter past three is told by
/// those who are there, and leaves with their child.
#[test]
fn whoever_comes_for_a_child_takes_them() {
    let (mut s, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=14"]);
    let kids = at_school(&s);
    let b = {
        let count = |b: i32| kids.iter().filter(|x| s.sim.H.b.data[x.0] == b).count();
        kids.iter().map(|x| s.sim.H.b.data[x.0]).max_by_key(|&b| (count(b), b)).unwrap()
    };
    for p in (0..s.sim.H.n as usize).filter(|&p| s.sim.H.b.data[p] == b).collect::<Vec<_>>() {
        learns(&mut s, p);
    }
    no_phones(&mut s);
    let there: Vec<_> = kids.into_iter().filter(|x| s.sim.H.b.data[x.0] == b).collect();
    let mut r = attached(s, &native);
    let (mut came, mut took) = (BTreeSet::new(), 0);
    let mut told = 0;
    for _ in 0..30 {
        let before: Vec<bool> = r.sim().H.aware.data.clone();
        r.run_ticks(1, "day").unwrap();
        let h = &r.sim().H;
        for (k, ps) in &there {
            for &p in ps {
                if h.b.data[p] == b && h.b.data[*k] == b && came.insert((p, *k)) {
                    assert!(h.aware.data[p], "{p} stands beside {k} and has heard nothing");
                    told += usize::from(!before[p]);
                }
            }
        }
    }
    let h = &r.sim().H;
    for &(p, k) in &came {
        assert!(!h.alive.data[k] || together(&r, p, k), "{p} came for {k} and is not with them");
        took += usize::from(h.b.data[k] != b);
    }
    assert!(came.len() > 20 && told > 20, "{} came, {told} were told there", came.len());
    assert!(took * 2 > came.len(), "{took} of {} left with their parent", came.len());
}

/// Children were taken on from school to houses elsewhere. A parent who comes to the school hears of it if word was
/// left, and goes there; if not, they never make for that house, but go home, and most look at the school again next
/// morning.
#[test]
fn where_the_child_has_gone_is_heard_not_known() {
    let (mut s, native) = start_with(&SCHOOL_DAY);
    no_phones(&mut s);
    let h = &s.sim.H;
    // parents alone with one child
    let pairs: Vec<(usize, usize)> = at_school(&s)
        .into_iter()
        .filter(|(k, ps)| {
            let grown = h.hh_members[h.hh.data[*k] as usize].iter().filter(|&&q| h.age.data[q as usize] >= 16).count();
            let kids = h.hh_members[h.hh.data[*k] as usize].len() - grown;
            grown == 1 && kids == 1 && h.b.data[ps[0]] == h.home.data[ps[0]] && h.nerve.data[ps[0]] > 4.0
        })
        .map(|(k, ps)| (k, ps[0]))
        .take(8)
        .collect();
    assert!(pairs.len() > 4, "{pairs:?}");
    // each child in some house with somebody grown in it who is no kin, not on the way
    let mut from = 0;
    let mut all = vec![];
    for (k, p) in pairs {
        let host = (from.max(p + 50)..h.n as usize)
            .find(|&q| h.age.data[q] > 30 && h.b.data[q] == h.home.data[q] && h.hh.data[q] != h.hh.data[k])
            .unwrap();
        from = host + 50;
        all.push((k, p, h.b.data[k], host, h.b.data[host]));
    }
    for q in 0..s.sim.H.n as usize {
        learns(&mut s, q);
    }
    for &(k, _, _, host, house) in &all {
        let (x, y) = (s.sim.H.x.data[host], s.sim.H.y.data[host]);
        (s.sim.H.b.data[k], s.sim.H.x.data[k], s.sim.H.y.data[k]) = (house, x, y);
        s.sim.H.floor.data[k] = 0;
    }
    let goes = |word: bool| {
        let mut s = s.clone();
        if word {
            let mut left: Vec<_> = all.iter().map(|a| ((a.0 as i64, i64::from(a.2)), i64::from(a.4))).collect();
            left.sort_unstable();
            s.sim.word_left = Some(Dict(left));
        }
        let mut r = attached(s, &native);
        let mut seen: Vec<(i32, bool, bool, i32)> = vec![(0, false, false, -1); all.len()];
        let mut said = vec![];
        for _ in 0..400 {
            let reps = r.run_ticks(1, "day").unwrap();
            said.extend(events(&reps, "word_of").into_iter().chain(events(&reps, "no_sign")));
            for (&(k, p, school, _, house), (to_school, to_house, found, was)) in all.iter().zip(&mut seen) {
                let h = &r.sim().H;
                *to_school += i32::from(h.b.data[p] == school && *was != school);
                *was = h.b.data[p];
                *to_house |= h.target_b.data[p] == house || h.b.data[p] == house;
                *found |= together(&r, p, k);
            }
        }
        (seen, said)
    };
    let (seen, said) = goes(true);
    let mut met = 0;
    for (&(_, p, _, _, house), &(n, there, found, _)) in all.iter().zip(&seen) {
        let heard = said.iter().any(|e| e["a"] == p && e["k"] == "word_of" && e["to"] == house && e["how"] == "left");
        assert_eq!((heard, there), (n > 0, n > 0), "{p}, at school {n} times: {said:?}");
        met += usize::from(found);
    }
    assert!(met * 4 >= all.len() * 3, "{met} of {} have their child again", all.len());
    let (seen, said) = goes(false);
    let mut again = 0;
    for (&(_, p, ..), &(n, there, ..)) in all.iter().zip(&seen) {
        // (the child may come home by themselves)
        assert!(!there, "{p} knows where to go: {said:?}");
        assert!(said.iter().filter(|e| e["a"] == p).all(|e| e["k"] == "no_sign"), "{said:?}");
        again += usize::from(n >= 2);
    }
    println!("{met} met, {again} looked again, of {}", all.len());
    assert!(again * 2 > all.len(), "{again} of {} look again", all.len());
}
