//! Parents and young children on a school day that turns bad: who fetches whom, who waits for whom, and what is known
//! of a child who is not there. Expected outcomes come from what a family would do and could know.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use sim_core::pop::Rel;
use sim_core::state::codec::Dict;
use sim_core::state::Snapshot;
use sim_core::tick::Run;

const SCHOOL_DAY: [&str; 2] = ["run.start_day_of_week=0", "run.start_hour=10"];
const M_ESCAPED: i8 = 3;

/// (child under 13, its parents and guardians in the house), for the children who are away from home without one.
fn at_school(s: &Snapshot) -> Vec<(usize, Vec<usize>)> {
    aged_at_school(s, 0..13)
}

/// The same for children of these ages.
fn aged_at_school(s: &Snapshot, ages: std::ops::Range<i16>) -> Vec<(usize, Vec<usize>)> {
    let h = &s.sim.H;
    let (a, b, rel) = s.sim.ties.as_ref().unwrap();
    let of = [Rel::Parent.code(), Rel::Guardian.code()];
    let mut out = vec![];
    for k in (0..h.n as usize)
        .filter(|&k| ages.contains(&h.age.data[k]) && h.b.data[k] >= 0 && h.b.data[k] != h.home.data[k])
    {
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

/// (parent, child) -> where the parent has heard the child is.
fn leads(r: &Run) -> BTreeMap<(i64, i64), i64> {
    r.sim().whereabouts.iter().flat_map(|d| d.0.iter().copied()).collect()
}

/// `p` can see `k`: under one roof, in one car, in one group.
fn sees(r: &Run, p: usize, k: usize) -> bool {
    let h = &r.sim().H;
    together(r, p, k) || (h.veh.data[p] >= 0 && h.veh.data[p] == h.veh.data[k])
}

/// Two parents, each somewhere else, and one child at school when everybody learns of it. One of the two is at the
/// school and has the child at once; the other has heard that the child is in some house. With the phones out they go
/// and look there, whatever has become of the child meanwhile; with the phones working they are called, and go to where
/// they are told. What a parent has heard is never forgotten before they see the child, look there or hear otherwise,
/// in this run and in one carried on from a save.
#[test]
fn one_parent_has_the_child_and_the_other_has_not_heard() {
    let (mut s, native) = start_with(&SCHOOL_DAY);
    let h = &s.sim.H;
    let mut from = 0;
    let mut all = vec![];
    for (k, mut ps) in at_school(&s) {
        ps.sort_unstable();
        ps.dedup();
        let of = &h.hh_members[h.hh.data[k] as usize];
        let grown = of.iter().filter(|&&q| h.age.data[q as usize] >= 16).count();
        let [a, b] = ps.as_slice() else { continue };
        if grown != 2 || of.len() != 3 || h.nerve.data[*b] < 4.0 || h.b.data[*b] < 0 || h.b.data[*a] < 0 {
            continue;
        }
        // a house with somebody grown in it who is no kin
        let host = (from.max(b + 50)..h.n as usize)
            .find(|&q| h.age.data[q] > 30 && h.b.data[q] == h.home.data[q] && h.hh.data[q] != h.hh.data[k])
            .unwrap();
        from = host + 50;
        all.push((k, *a, *b, h.b.data[host]));
        if all.len() == 8 {
            break;
        }
    }
    assert!(all.len() > 5, "{all:?}");
    for q in 0..s.sim.H.n as usize {
        learns(&mut s, q);
    }
    let mut heard: Vec<_> = vec![];
    for &(k, a, b, house) in &all {
        let at = s.sim.H.b.data[k];
        let (x, y) = (s.sim.H.x.data[k], s.sim.H.y.data[k]);
        (s.sim.H.b.data[a], s.sim.H.x.data[a], s.sim.H.y.data[a]) = (at, x, y);
        s.sim.H.floor.data[a] = s.sim.H.floor.data[k];
        heard.push(((b as i64, k as i64), i64::from(house)));
    }
    heard.sort_unstable();
    s.sim.whereabouts = Some(Dict(heard));
    for phones in [false, true] {
        let mut s = s.clone();
        if !phones {
            no_phones(&mut s);
        }
        let mut r = attached(s, &native);
        let (mut went, mut called) = (BTreeSet::new(), BTreeSet::new());
        let mut had = BTreeSet::new();
        let mut open: BTreeSet<usize> = all.iter().map(|x| x.2).collect();
        for step in 0..150 {
            let before = leads(&r);
            let reps = if step == 15 {
                let mut twin = resumed(&mut r, &native);
                let reps = r.run_ticks(1, "day").unwrap();
                twin.run_ticks(1, "day").unwrap();
                assert!(state(&mut r) == state(&mut twin), "resumed, another run");
                reps
            } else {
                r.run_ticks(1, "day").unwrap()
            };
            let now = leads(&r);
            let mut said = events(&reps, "word_of");
            said.extend(events(&reps, "no_sign"));
            for &(k, a, b, house) in &all {
                if sees(&r, a, k) {
                    had.insert(k);
                }
                let told = said.iter().find(|e| e["a"] == b);
                if told.is_some_and(|e| e["how"] == "phone") {
                    assert!(phones, "over dead phones: {told:?}");
                    called.insert(b);
                }
                if r.sim().H.b.data[b] == house {
                    went.insert(b);
                }
                if told.is_some() || sees(&r, b, k) || r.sim().H.b.data[b] == house || !r.sim().H.alive.data[b] {
                    open.remove(&b);
                }
                let pair = (b as i64, k as i64);
                assert!(
                    !open.contains(&b) || now.get(&pair) == before.get(&pair),
                    "{b} no longer looks for {k} at {house} at {step}, and nobody has told them"
                );
            }
        }
        assert!(had.len() + 1 >= all.len(), "{} with the first parent", had.len());
        println!("phones {phones}: {} went to look, {} were called, of {}", went.len(), called.len(), all.len());
        if phones {
            assert!(called.len() * 3 > all.len() * 2, "{called:?} of {all:?}");
        } else {
            assert!(went.len() * 3 > all.len() * 2, "{went:?} of {all:?}");
        }
    }
}

/// All over the county on such a day, phones or none: whatever a parent has heard of a child holds until they are with
/// the child, look there, are told otherwise, or find that nobody knows and go to where the child was last.
#[test]
fn what_a_parent_has_heard_holds_until_they_learn_otherwise() {
    for phones in [false, true] {
        let (mut s, native) = start_with(&SCHOOL_DAY);
        for p in 0..s.sim.H.n as usize {
            learns(&mut s, p);
        }
        if !phones {
            no_phones(&mut s);
        }
        let mut r = attached(s, &native);
        let (mut kept, mut gone) = (0, 0);
        for step in 0..288 {
            let before = leads(&r);
            let reps = r.run_ticks(1, "day").unwrap();
            let now = leads(&r);
            let mut told: BTreeSet<(i64, i64)> = BTreeSet::new();
            for e in events(&reps, "word_of").into_iter().chain(events(&reps, "no_sign")) {
                let also = e["also"].as_array().cloned().unwrap_or_default();
                let of = std::iter::once(&e["b"]).chain(&also);
                told.extend(of.filter_map(|k| Some((e["a"].as_i64()?, k.as_i64()?))));
            }
            for (&(p, k), &b) in &before {
                if now.get(&(p, k)) == Some(&b) {
                    kept += 1;
                    continue;
                }
                gone += 1;
                let (pu, ku) = (p as usize, k as usize);
                let there = b >= 0 && r.sim().H.b.data[pu] == b as i32;
                assert!(
                    told.contains(&(p, k)) || sees(&r, pu, ku) || there || b == -1,
                    "{p} knew {k} to be at {b} until {step}, phones {phones}"
                );
            }
        }
        println!("phones {phones}: {kept} kept from tick to tick, {gone} not");
        assert!(kept > 1000 && gone > 20, "{kept} {gone}");
    }
}

/// One child of the family is at school when everybody learns of it, the rest are at home, and the phones are out. A
/// parent who sets out for the child goes to the school, be the child 12, 14 or 15, and nobody who means to go stays
/// sitting at home; in this run and in one carried on from a save.
#[test]
fn an_older_child_is_looked_for_where_they_are_too() {
    for age in [12, 14, 15] {
        let (mut s, native) = start_with(&[&SCHOOL_DAY[..], &["run.log_decisions=all"]].concat());
        no_phones(&mut s);
        let mut all: Vec<(usize, Vec<usize>, i32)> = vec![];
        let mut homes = BTreeSet::new();
        for (k, mut ps) in aged_at_school(&s, age..age + 1) {
            let h = &s.sim.H;
            let of: Vec<usize> = h.hh_members[h.hh.data[k] as usize].iter().map(|&q| q as usize).collect();
            let young = of.iter().filter(|&&q| h.age.data[q] < 16 || h.dependent.data[q]).count();
            ps.sort_unstable();
            ps.dedup();
            if young > 1 || ps.iter().all(|&p| h.nerve.data[p] < 4.0) || !homes.insert(h.home.data[k]) {
                continue;
            }
            let (home, school) = (h.home.data[k] as usize, h.b.data[k]);
            of.into_iter().filter(|&q| q != k).for_each(|q| put_in(&mut s, q, home));
            // (whoever could walk home would meet them there)
            s.sim.H.mobile.data[k] = false;
            all.push((k, ps, school));
            if all.len() == 8 {
                break;
            }
        }
        assert!(all.len() > 4, "{} families with a child of {age} at school", all.len());
        for q in 0..s.sim.H.n as usize {
            learns(&mut s, q);
        }
        let mut r = attached(s, &native);
        let (mut meant, mut came) = (BTreeSet::new(), BTreeSet::new());
        for step in 0..60 {
            let reps = if step == 3 {
                let mut twin = resumed(&mut r, &native);
                let reps = r.run_ticks(1, "day").unwrap();
                twin.run_ticks(1, "day").unwrap();
                assert!(state(&mut r) == state(&mut twin), "resumed, another run");
                reps
            } else {
                r.run_ticks(1, "day").unwrap()
            };
            let went: BTreeSet<i64> = events(&reps, "decide")
                .iter()
                .filter(|e| e["pick"] == "reunite")
                .filter_map(|e| e["a"].as_i64())
                .collect();
            let h = &r.sim().H;
            for (k, ps, school) in &all {
                for &p in ps {
                    if came.contains(k) || !h.alive.data[p] {
                        continue;
                    }
                    if went.contains(&(p as i64)) {
                        meant.insert(*k);
                        assert!(
                            h.b.data[p] != h.home.data[p] || h.moving.data[p],
                            "{p} means to go for {k}, {age}, and stays at home at {step}"
                        );
                    }
                    if h.b.data[p] == *school {
                        came.insert(*k);
                    }
                }
            }
        }
        println!("{age}: a parent set out for {} of {} and came to {}", meant.len(), all.len(), came.len());
        assert!(meant.len() * 3 > all.len() * 2, "{meant:?} of {all:?}");
        assert!(came.len() * 4 >= meant.len() * 3, "{came:?} of {meant:?}");
    }
}
