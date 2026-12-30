//! Crowds and fear: how many go behind one leader and who goes with whom when a crowd breaks up, and what somebody
//! does in the street who has not the nerve to run. Expected outcomes come from what people would do.

mod common;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use common::*;
use sim_core::state::Snapshot;
use sim_core::tick::Run;

/// Those who walk behind each leader, the leader with them.
fn parties(r: &Run) -> BTreeMap<usize, Vec<usize>> {
    let s = r.sim();
    let mut all: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for p in 0..s.H.n as usize {
        let l = s.actions.tow.data[p];
        if l >= 0 && s.H.alive.data[p] && s.H.mode.data[p] == M_WALK {
            all.entry(l as usize).or_insert_with(|| vec![l as usize]).push(p);
        }
    }
    all
}

/// Everybody's relatives and those they live with.
fn own(s: &Snapshot) -> Vec<BTreeSet<usize>> {
    let h = &s.sim.H;
    let mut of: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); h.n as usize];
    let (a, b, rel) = s.sim.ties.as_ref().unwrap();
    for k in (0..a.data.len()).filter(|&k| rel.data[k] <= 6) {
        let (p, q) = (a.data[k] as usize, b.data[k] as usize);
        of[p].insert(q);
        of[q].insert(p);
    }
    for (p, own) in of.iter_mut().enumerate() {
        own.extend(h.hh_members[h.hh.data[p] as usize].iter().map(|&q| q as usize));
        own.insert(p);
    }
    of
}

fn one_family(of: &[BTreeSet<usize>], all: &[usize]) -> bool {
    let mut seen = BTreeSet::from([all[0]]);
    let mut next = vec![all[0]];
    while let Some(p) = next.pop() {
        next.extend(all.iter().copied().filter(|q| of[p].contains(q) && seen.insert(*q)));
    }
    seen.len() == all.len()
}

fn ids(e: &serde_json::Value, key: &str) -> Vec<usize> {
    e[key].as_array().into_iter().flatten().map(|x| x.as_u64().unwrap() as usize).collect()
}

/// Five days of a severe outbreak. Nobody walks at the head of a crowd: more than twelve are one family, a band that is
/// led out of danger, a raid, or have children with them who are on their own. When a crowd breaks up nobody is left
/// out, families stay together, and every group has a grown-up to decide for it who can walk. In the street nobody who is too frightened to run moves from the spot,
/// but for those somebody of their own takes along or who slip out of reach at the last moment; and the next thing they
/// do is not to stand there again.
#[test]
fn no_crowd_walks_as_one_and_fear_holds_people() {
    let (s, native) =
        start_as(&["strain.virulence=2.5", "infection.first_cases=8", "run.seed=3", "run.log_decisions=all"]);
    let of = own(&s);
    let mut r = attached(s, &native);
    let (mut most, mut leaves, mut breaks) = (0, 0, 0);
    let (mut held, mut taken, mut slips) = (0, 0, 0);
    let mut last: HashMap<usize, i64> = HashMap::new();
    let mut crowds: HashMap<usize, i64> = HashMap::new();
    for t in 0..1440 {
        let mut twin = (t == 700).then(|| resumed(&mut r, &native));
        let was = r.sim().clone();
        let reps = r.run_ticks(1, "day").unwrap();
        if let Some(twin) = &mut twin {
            twin.run_ticks(1, "day").unwrap();
            assert!(state(&mut r) == state(twin), "resumed, another run");
        }
        let now = r.sim();
        let kind = |p: usize| {
            let g = i64::from(now.H.group.data[p]);
            now.social.groups.0.iter().find(|x| x.0 == g).map_or("", |x| x.1.kind.as_str())
        };
        for (l, all) in parties(&r) {
            let raid = kind(l) == "raid";
            // (children who have nobody of theirs there stay with whoever leads them, however many they are)
            let age = |q: usize| now.H.age.data[q];
            let lone = |q: &&usize| age(**q) < 16 && !all.iter().any(|&p| age(p) >= 16 && of[**q].contains(&p));
            let fine = all.len() - all.iter().filter(lone).count() <= 12
                || all.len() <= 15 && kind(l) == "band"
                || raid
                || one_family(&of, &all);
            // (they can come out of a house as one: before they have gone on for five minutes they part)
            let first = !fine && crowds.insert(l, t).is_none_or(|b| b < t - 1);
            assert!(fine || first, "{l} walks at the head of {} at {t}, {}", all.len(), kind(l));
            most = most.max(if raid || first { 0 } else { all.len() });
        }
        let groups = events(&reps, "group_formed");
        for e in events(&reps, "parted") {
            let a = e["a"].as_u64().unwrap() as usize;
            let mut each = vec![[vec![a], ids(&e, "people")].concat()];
            if e["left"].is_null() {
                breaks += 1;
                for l in ids(&e, "also") {
                    let g = groups.iter().find(|g| g["what"] == "parted" && g["a"].as_u64() == Some(l as u64));
                    each.push(ids(g.expect("a group of their own"), "members"));
                }
                let n: usize = each.iter().map(Vec::len).sum();
                assert_eq!(Some(n as u64), e["n"].as_u64(), "somebody was left out: {e}");
            } else {
                leaves += 1;
            }
            for (k, g) in each.iter().enumerate() {
                let rest = each.iter().enumerate().filter(|x| x.0 != k).flat_map(|x| x.1);
                let torn: Vec<_> = rest.filter(|q| g.iter().any(|p| of[*p].contains(q))).collect();
                assert!(torn.is_empty(), "{torn:?} without their own at {t}: {e}");
                let grown = |p: &usize| was.H.age.data[*p] >= 16 && was.H.mobile.data[*p];
                assert!(k == 0 || g.iter().any(grown), "nobody to decide for {g:?} at {t}");
            }
        }
        let decided = events(&reps, "decide");
        let thought = |p: usize| decided.iter().any(|e| e["a"].as_u64() == Some(p as u64));
        let of_mind = |p: usize| {
            now.H.action.data[p] != was.H.action.data[p] || now.H.next_decide.data[p] > was.H.next_decide.data[p]
        };
        for (&p, _) in last.iter().filter(|x| *x.1 == t - 1) {
            let there = was.H.alive.data[p] && was.H.mode.data[p] == M_WALK && was.actions.tow.data[p] < 0;
            // (others can have a task for them, too, and then they are off)
            let does = now.H.moving.data[p] || of_mind(p);
            assert!(
                !there || !was.H.mobile.data[p] || thought(p) || does,
                "{p} stands there for more than five minutes at {t}"
            );
        }
        last.retain(|&p, _| thought(p) || !of_mind(p) && !now.H.moving.data[p]);
        for e in &decided {
            let p = e["a"].as_u64().unwrap() as usize;
            if !e["froze"].is_boolean() {
                last.remove(&p); // (they have thought of something else)
                continue;
            }
            let street = |s: &sim_core::state::generated::Sim| s.H.mode.data[p] == M_WALK && s.H.b.data[p] < 0;
            if !street(&was) || !street(now) {
                continue;
            }
            if e["froze"] == false {
                taken += 1;
                continue;
            }
            held += 1;
            let gone = (now.H.x.data[p] - was.H.x.data[p]).hypot(now.H.y.data[p] - was.H.y.data[p]);
            // (a child on its own is taken along by whoever finds it)
            let found = now.actions.tow.data[p] >= 0;
            // (and one who is about to be grabbed may still get out of reach, `encounter::break_away`: forty meters, once)
            let slipped = (gone - 40.0).abs() < 0.01;
            slips += usize::from(!found && slipped);
            assert!(found || slipped || gone < 1.0, "{p} is too frightened to run and goes {gone} m at {t}");
            let before = last.insert(p, t);
            assert!(before.is_none_or(|b| t - b > 3), "{p} stands there again at {t}, as at {before:?}");
        }
    }
    consistent(&r);
    eprintln!("{most} at most, {leaves} left a crowd, {breaks} broke up; {held} held, {taken} taken along");
    assert!(leaves > 3 && breaks > 0 && held > 9 && taken > 0);
    assert!(slips * 100 < held, "{slips} of {held} got out of reach");
}

/// Pairs on their way by day, each in front of the home of the first, with one of the undead 45 m off, and the first,
/// whom the other follows, has no nerve left. How many of all pairs chose to freeze, and how many of those walked on.
fn a_fright(pairs: &[(usize, usize)], s: &Snapshot, native: &[u8]) -> (usize, usize) {
    let mut s = s.clone();
    let far = s.sim.sound.nx as f32 * s.sim.sound.cell as f32 / 2.0;
    for (k, &(l, f)) in pairs.iter().enumerate() {
        let at = s.sim.H.home.data[l] as usize;
        let (x, y) = (s.sim.world.b.x.data[at] + 25.0, s.sim.world.b.y.data[at] + 25.0);
        for p in [l, f] {
            plain(&mut s, p);
            let h = &mut s.sim.H;
            (h.mode.data[p], h.b.data[p], h.moving.data[p], h.rode.data[p]) = (M_WALK, -1, true, -1);
            (h.x.data[p], h.y.data[p], h.speed.data[p]) = (x, y, 1.3);
            (h.dest_x.data[p], h.dest_y.data[p], h.target_b.data[p]) = (far, far, -1);
            h.group.data[p] = 9000 + k as i32;
        }
        let h = &mut s.sim.H;
        h.action.data[f] = 23;
        (h.nerve.data[l], h.fear.data[l], h.action.data[l]) = (0.0, 10.0, 11);
        (h.next_decide.data[l], h.decide_now.data[l]) = (0, true);
        s.sim.actions.tow.data[f] = l as i32;
        let mut g = group(9000 + k as i64, l, at);
        (g.members, g.base_b) = (vec![l as i64, f as i64], -1);
        s.sim.social.groups.0.push((g.gid, g));
        spawn(&mut s, x + 45.0, y);
    }
    let mut r = attached(s, native);
    let reps = r.run_ticks(1, "day").unwrap();
    let of = events(&reps, "decide");
    let froze: Vec<usize> = pairs
        .iter()
        .map(|x| x.0)
        .filter(|&l| of.iter().any(|e| e["a"].as_u64() == Some(l as u64) && e["pick"] == "freeze"))
        .collect();
    let went = froze.iter().filter(|&&l| r.sim().H.moving.data[l]).count();
    (froze.len(), went)
}

/// Somebody who is too frightened to run stands there, whoever was following them. With their wife or their husband
/// beside them the same people are taken along, every one.
#[test]
fn whoever_walks_with_their_own_is_taken_along() {
    let (s, native) = start_with(&["run.start_day_of_week=2", "run.start_hour=14"]);
    let h = &s.sim.H;
    let fit = |p: usize| (18..60).contains(&h.age.data[p]) && h.mobile.data[p] && !h.dependent.data[p];
    let mut couples = vec![];
    for of in &h.hh_members {
        let grown: Vec<usize> = of.iter().map(|&p| p as usize).filter(|&p| fit(p)).collect();
        if grown.len() == 2 && couples.len() < 40 {
            couples.push((grown[0], grown[1]));
        }
    }
    let n = couples.len();
    let strangers: Vec<_> = (0..n).map(|k| (couples[k].0, couples[(k + n / 2) % n].1)).collect();
    let (froze, went) = a_fright(&strangers, &s, &native);
    assert!(froze > 10 && went == 0, "{froze} of {n} froze, and {went} of those walked on");
    let (froze, went) = a_fright(&couples, &s, &native);
    assert!(froze > 10 && went == froze, "{froze} of {n} froze, and {went} of those were taken along");
}
