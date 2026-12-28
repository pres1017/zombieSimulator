//! Phase 3 C5.4, second half: strain and breakdowns, errands sent out, scouts, word of deaths and of
//! food to spare, and the rooms everyone is in (tick/mood.rs, errands.rs, scout.rs, news.rs,
//! surplus.rs, rooms.rs): scenarios on the small county's native start.

mod common;

use common::*;
use sim_core::state::Snapshot;
use sim_core::tick::Run;

/// The enclave at a stronghold, `n` strangers and food for `days`, the social stage about to run at
/// `tick % 72 == at`, by day.
fn holdout(sets: &[&str], n: usize, days: f32, at: i64) -> (Run, Vec<u8>, usize, Vec<usize>) {
    let mut all = vec!["scarcity.enabled=false", "social.clearing=false", "rule.enabled=false"];
    all.extend(sets);
    let (mut r, native, b, ppl) = enclave(&all, n, days);
    edit(&mut r, |s| {
        s.sim.alert_tick = 0;
        tick_to(s, 11 * 288 + at);
    });
    (r, native, b, ppl)
}

fn food_at(r: &Run, b: usize) -> f32 {
    r.sim().world.b.food.data[b]
}

/// A mother or father alone with a small child, and that child.
fn parent_and_child(s: &Snapshot, not: &[usize]) -> (usize, usize) {
    families(s, not, 1)[0]
}

fn families(s: &Snapshot, not: &[usize], n: usize) -> Vec<(usize, usize)> {
    let h = &s.sim.H;
    let fam = h.hh_members.iter().filter_map(|m| {
        let kid = m.iter().map(|&q| q as usize).find(|&q| h.alive.data[q] && h.age.data[q] < 10)?;
        let up = m.iter().map(|&q| q as usize).find(|&q| h.alive.data[q] && (25..60).contains(&h.age.data[q]))?;
        (!not.contains(&up)).then_some((up, kid))
    });
    let fam: Vec<_> = fam.take(n).collect();
    assert_eq!(fam.len(), n);
    fam
}

// ------------------------------------------------------------------ mood

/// People at the end of their strength break, each in their own way and once in days; nobody
/// leaves a child with no one of theirs, and what a binge eats comes off the shelf.
#[test]
fn breaking_down() {
    let (mut r, _, b, ppl) = holdout(&["mood.break_prob_per_hour=1"], 24, 20.0, 4);
    let fams = families(r.snapshot(), &ppl, 10);
    let parents: Vec<usize> = fams.iter().map(|x| x.0).collect();
    edit(&mut r, |s| {
        for &(up, kid) in &fams {
            for p in [up, kid] {
                plain(s, p);
                put_in(s, p, b);
            }
            s.sim.H.dependent.data[kid] = true;
        }
        for &p in ppl.iter().chain(&parents) {
            s.sim.mood.strain.data[p] = 10.0;
            s.sim.mood.broke.data[p] = -10_000;
            (s.sim.H.hunger.data[p], s.sim.H.independence.data[p]) = (2.0, 10.0);
        }
    });
    let shelf = food_at(&r, b);
    let first = r.social_alone().unwrap();
    let ev = events(&[first], "breakdown");
    assert_eq!(ev.len(), ppl.len() + parents.len(), "someone held up");
    let how = |k: &str| ev.iter().filter(|e| e["how"] == k).collect::<Vec<_>>();
    assert!(!how("walk_off").is_empty() && !how("binge").is_empty() && !how("shut_down").is_empty());
    let ate: f64 = how("binge").iter().map(|e| e["food"].as_f64().unwrap()).sum();
    assert!((f64::from(shelf - food_at(&r, b)) - ate).abs() < 0.1 * ev.len() as f64, "{ate} off the shelf");
    let gid = enclave_at(&r, b).gid;
    for e in how("walk_off") {
        let p = e["a"].as_u64().unwrap() as usize;
        assert!(!parents.contains(&p), "left the child behind");
        assert_ne!(i64::from(r.sim().H.group.data[p]), gid);
    }
    for e in how("shut_down") {
        let p = e["a"].as_u64().unwrap() as usize;
        let until = r.sim().mood.shut_until.data[p];
        assert!(i64::from(until) > r.sim().tick + 100 && r.sim().H.next_decide.data[p] == until);
    }
    groups_agree(&r);
    // an hour later: nobody again
    edit(&mut r, |s| {
        s.sim.tick += 12;
        s.meta.tick = s.sim.tick;
        ppl.iter().chain(&parents).for_each(|&p| s.sim.mood.strain.data[p] = 10.0);
    });
    assert!(events(&[r.social_alone().unwrap()], "breakdown").is_empty(), "twice in a day");
}

/// A couple in different groups find each other only if one could know where the other is.
#[test]
fn a_couple_needs_word_of_each_other() {
    let (mut r, _, _, [pa, pb]) = two_enclaves(&["mood.together=true", "mood.break_prob_per_hour=0"]);
    let (i, j) = (pa[4].min(pb[4]), pa[4].max(pb[4]));
    edit(&mut r, |s| {
        tick_to(s, 11 * 288 + 3);
        s.sim.util.grid_down_tick = Some(288); // (the phones are long dead)
        s.sim.mood.partner.data[i] = j as i32;
        s.sim.mood.partner.data[j] = i as i32;
        s.sim.H.radio.data[i] = 0;
        s.sim.H.radio.data[j] = 0;
    });
    let mut on_air = Run::new(r.snapshot().clone()).unwrap();
    assert!(events(&[r.social_alone().unwrap()], "with_partner").is_empty(), "knew without word");
    edit(&mut on_air, |s| {
        s.sim.H.radio.data[i] = 2;
        s.sim.H.radio.data[j] = 2;
    });
    let ev = events(&[on_air.social_alone().unwrap()], "with_partner");
    assert_eq!(ev.len(), 1);
    assert_eq!(on_air.sim().H.group.data[i], on_air.sim().H.group.data[j]);
    groups_agree(&on_air);
}

// ------------------------------------------------------------------ news of a death

/// Word of a death travels with people: family elsewhere grieve only when someone who knows is
/// awake under the same roof, or when they come to where it happened.
#[test]
fn grief_waits_for_word() {
    let (mut s, native) = start_with(&["mood.break_prob_per_hour=0"]);
    let (far, near) = (stronghold(&mut s, 0), stronghold(&mut s, 1));
    let (dead, kin) = {
        let h = &s.sim.H;
        let m = h.hh_members.iter().find(|m| m.iter().filter(|&&q| h.age.data[q as usize] >= 25).count() >= 2);
        let v: Vec<usize> = m.unwrap().iter().map(|&q| q as usize).filter(|&q| h.age.data[q] >= 25).take(2).collect();
        (v[0], v[1])
    };
    let teller = strangers(&s, 0, 3).into_iter().find(|&p| p != dead && p != kin).unwrap();
    for (p, b) in [(dead, far), (teller, far), (kin, near)] {
        plain(&mut s, p);
        put_in(&mut s, p, b);
    }
    tick_to(&mut s, 600);
    let mut r = attached(s, &native);
    r.kill(dead, 2).unwrap();
    let grieving = |r: &mut Run| events(&[r.social_alone().unwrap()], "grief").iter().any(|e| e["a"] == kin as u64);
    assert!(!grieving(&mut r), "knew at once");
    // someone who was there comes, asleep on their feet: nothing yet; then they wake
    edit(&mut r, |s| {
        put_in(s, teller, near);
        s.sim.H.asleep.data[teller] = true;
    });
    assert!(!grieving(&mut r), "told in their sleep");
    let mut goes = Run::new(r.snapshot().clone()).unwrap();
    edit(&mut r, |s| s.sim.H.asleep.data[teller] = false);
    assert!(grieving(&mut r), "never told");
    assert!(!grieving(&mut r), "told twice");
    // or they go there and find out for themselves
    edit(&mut goes, |s| put_in(s, kin, far));
    assert!(grieving(&mut goes), "didn't find out where it happened");
}

/// Two people grow fond of each other under one roof. One of them had a partner elsewhere, who is dead: until
/// word of that comes, they are not free to love anybody else, since as far as they know they still have them.
#[test]
fn nobody_loves_again_before_they_know() {
    let sets = ["mood.break_prob_per_hour=0", "mood.talk_prob=1", "mood.love=50", "mood.love_trust=1"];
    let (mut s, native) = start_with(&sets);
    let (far, near) = (stronghold(&mut s, 0), stronghold(&mut s, 1));
    let ppl = strangers(&s, 0, 200);
    let (i, j) = {
        let h = &s.sim.H;
        let fits = |i: usize, j: usize| {
            h.hh.data[i] != h.hh.data[j]
                && (h.age.data[i] - h.age.data[j]).abs() <= 12
                && h.age.data[i].min(h.age.data[j]) >= 18
        };
        (1..ppl.len()).find_map(|k| fits(ppl[0], ppl[k]).then_some((ppl[0], ppl[k]))).unwrap()
    };
    let dead = ppl.iter().copied().find(|&q| q != i && q != j && s.sim.H.hh.data[q] != s.sim.H.hh.data[i]).unwrap();
    for (p, b) in [(dead, far), (i, near), (j, near)] {
        plain(&mut s, p);
        put_in(&mut s, p, b);
    }
    // (an hour at which people talk)
    tick_to(&mut s, 596);
    s.sim.mood.drawn_to.data[i] = 2;
    s.sim.mood.drawn_to.data[j] = 2;
    (s.sim.H.aware.data[i], s.sim.H.aware.data[j]) = (true, true);
    (s.sim.mood.partner.data[i], s.sim.mood.partner.data[dead]) = (dead as i32, i as i32);
    let mut r = attached(s, &native);
    r.kill(dead, 2).unwrap();
    let couple = |r: &mut Run, n: usize| {
        (0..n).any(|_| {
            edit(r, |s| {
                common::set_trust(s, i, j, 9.0);
                common::set_trust(s, j, i, 9.0);
            });
            let ev = events(&[r.social_alone().unwrap()], "together");
            ev.iter().any(|e| [i as u64, j as u64].iter().any(|p| e["a"] == *p || e["b"] == *p))
        })
    };
    assert!(!couple(&mut r, 60), "in love again, with a partner they take to be alive");
    // word comes
    edit(&mut r, |s| s.sim.news.pending.0.retain(|x| x.0 != i as i64));
    assert!(couple(&mut r, 60), "never free again");
}

/// Whoever shut somebody out feels it when they learn of the death: never if nobody tells them, two days later
/// if that is when word comes, at once if they are there. And only if it came of what they did, within the day.
/// Put away between the door and the news, or with somebody writing it all down, it is the same.
#[test]
fn guilt_waits_for_word() {
    let (mut s, native) = start_with(&["mood.break_prob_per_hour=0"]);
    let (far, near) = (stronghold(&mut s, 0), stronghold(&mut s, 1));
    let ppl = strangers(&s, 0, 3);
    let (dead, teller, host) = (ppl[0], ppl[1], ppl[2]);
    for (p, b) in [(dead, far), (teller, far), (host, near)] {
        plain(&mut s, p);
        put_in(&mut s, p, b);
    }
    tick_to(&mut s, 600);
    let why = "shut the door on them";
    s.sim.intents.shut_out.0.push((dead as i64, (590, host as i64, why.into())));
    let start = s;
    let felt = |ev: &[serde_json::Value]| ev.iter().filter(|e| e["a"] == host as u64).cloned().collect::<Vec<_>>();
    let social = |r: &mut Run| felt(&events(&[r.social_alone().unwrap()], "guilt"));
    let on = |r: &mut Run, tick: i64| edit(r, |s| tick_to(s, tick));

    // (put away after the death, and after every step; somebody writing it down)
    let mut ends = vec![];
    for (saved, watched) in [(false, false), (true, false), (false, true)] {
        let step = |r: &mut Run| {
            if saved {
                *r = resumed(r, &native);
            }
            if watched {
                r.record();
            }
        };
        let mut r = attached(start.clone(), &native);
        step(&mut r);
        let log = r.kill(dead, 2).unwrap();
        assert!(felt(&parse(&log, "guilt")).is_empty(), "knew at once");
        for tick in [603, 700, 900, 1170] {
            on(&mut r, tick);
            step(&mut r);
            assert!(social(&mut r).is_empty(), "nobody has told them by {tick}");
            assert!(r.sim().intents.guilt.0.is_empty());
        }
        let never = state(&mut r);
        edit(&mut r, |s| put_in(s, teller, near));
        step(&mut r);
        let ev = social(&mut r);
        assert_eq!(ev.len(), 1, "told, and feels nothing");
        let e = &ev[0];
        assert_eq!(
            (&e["b"], &e["why"], &e["heard"], &e["late"]),
            (&dead.into(), &why.into(), &teller.into(), &570.into())
        );
        assert_eq!(r.sim().intents.guilt.0, [(host as i64, (1170, dead as i64, why.to_string()))]);
        assert!(r.sim().intents.shut_out.0.is_empty() && social(&mut r).is_empty(), "twice");
        ends.push((never, state(&mut r)));
    }
    assert!(ends.iter().all(|e| *e == ends[0]), "another run once saved or watched");

    // they are there
    let mut there = start.clone();
    put_in(&mut there, host, far);
    let mut r = attached(there, &native);
    let ev = felt(&parse(&r.kill(dead, 2).unwrap(), "guilt"));
    assert!(ev.len() == 1 && ev[0]["heard"].is_null(), "{ev:?}");
    // or it was days ago, and no doing of theirs
    let mut old = start.clone();
    old.sim.intents.shut_out.0[0].1 .0 = 200;
    put_in(&mut old, teller, near);
    let mut r = attached(old, &native);
    r.kill(dead, 2).unwrap();
    edit(&mut r, |s| put_in(s, host, far));
    assert!(social(&mut r).is_empty() && r.sim().intents.guilt.0.is_empty());
}

// ------------------------------------------------------------------ errands

/// When the food runs down one person goes for more, not a parent whose child nobody else minds;
/// what they bring back comes off a shelf somewhere; and a place found bare is known to be bare
/// at home. Saved with the runner out and resumed, the same to the byte.
#[test]
fn someone_goes_for_food() {
    for bare in [false, true] {
        let (mut r, native, b, ppl) = holdout(&["mood.break_prob_per_hour=0"], 16, 1.0, 41);
        let (up, kid) = parent_and_child(r.snapshot(), &ppl);
        edit(&mut r, |s| {
            for p in [up, kid] {
                plain(s, p);
                put_in(s, p, b);
            }
            // (too young to come along)
            (s.sim.H.dependent.data[kid], s.sim.H.mobile.data[kid]) = (true, false);
            s.sim.H.fitness.data[up] = 10.0;
            s.sim.H.nerve.data[up] = 10.0;
            // (nobody else goes anywhere of their own accord)
            s.sim.H.next_decide.data.iter_mut().for_each(|x| *x = 1_000_000);
            s.sim.H.decide_now.data.iter_mut().for_each(|x| *x = false);
            if bare {
                let shops = s.sim.supplies.shops.data.clone();
                shops.iter().for_each(|&q| s.sim.world.b.food.data[q as usize] = 0.0);
            }
        });
        let ev = events(&[r.social_alone().unwrap()], "errand");
        assert_eq!((ev.len(), ev[0]["what"].as_str()), (1, Some("food")));
        let p = ev[0]["a"].as_u64().unwrap() as usize;
        let to = ev[0]["to"].as_i64().unwrap();
        assert!(p != up, "left the child behind");
        r = attached(r.snapshot().clone(), &native);
        let mut reps = r.run_ticks(2, "interiors").unwrap();
        let mut twin = resumed(&mut r, &native);
        let there = food(&r);
        reps.extend(go_on(&mut r, &native, 300, |r| r.sim().intents.of.0.iter().all(|x| x.0 != p as i64)));
        let n = r.sim().tick - twin.sim().tick;
        twin.run_ticks(n, "interiors").unwrap();
        assert!(state(&mut r) == state(&mut twin), "a resumed run went another way");
        let end = events(&reps, "errand_end");
        let end = end.iter().find(|e| e["a"] == p as u64).unwrap_or_else(|| panic!("{p}: {end:?}"));
        assert!(food(&r) <= there + 1e-3, "food from nowhere");
        if bare {
            assert_eq!(end["outcome"], "empty");
            let dry = &r.sim().bare.as_ref().unwrap().0;
            let told = ppl
                .iter()
                .filter(|&&q| q != p && dry.iter().any(|x| x.0 == q as i64 && x.1 .0.iter().any(|y| y.0 == (to, 1))));
            assert!(told.count() >= 4, "they'd walk to the same shelves");
        } else {
            assert_eq!(end["outcome"], "back");
            assert!(end["got"].as_f64().unwrap() > 0.0);
        }
    }
}

/// The dead stand about the house of somebody sent out for food, who goes back in to the others as
/// soon as they see them, and waits for the dead to move off. (They went out and in again every
/// half hour from morning to night. For their own old home, as here, nothing ever stopped them.)
#[test]
fn turned_back_at_the_door() {
    let (mut r, native, b, _) = holdout(&["mood.break_prob_per_hour=0"], 16, 1.0, 41);
    edit(&mut r, |s| s.sim.H.nerve.data.iter_mut().for_each(|x| *x = 3.0));
    let ev = events(&[r.social_alone().unwrap()], "errand");
    let (p, to) = (ev[0]["a"].as_u64().unwrap() as usize, ev[0]["to"].as_i64().unwrap() as i32);
    let (x, y) = (r.sim().world.b.x.data[b], r.sim().world.b.y.data[b]);
    let ring: Vec<(f32, f32)> =
        (0..6).map(|k| (k as f32 * 1.047).sin_cos()).map(|(s, c)| (x + 90.0 * c, y + 90.0 * s)).collect();
    let mut dead = vec![];
    edit(&mut r, |s| {
        s.sim.H.home.data[p] = to;
        dead.extend(ring.iter().map(|q| spawn(s, q.0, q.1)));
    });
    let (mut out, mut was) = (0, true);
    for _ in 0..180 {
        edit(&mut r, |s| {
            for (&z, q) in dead.iter().zip(&ring) {
                let zz = &mut s.sim.Z;
                (zz.x.data[z], zz.y.data[z], zz.b.data[z], zz.alive.data[z]) = (q.0, q.1, -1, true);
            }
            let h = &mut s.sim.H;
            (h.alive.data[p], h.infected.data[p], h.injury.data[p]) = (true, false, 0.0);
        });
        r = attached(r.snapshot().clone(), &native);
        r.run_ticks(1, "interiors").unwrap();
        let home = r.sim().H.b.data[p] == b as i32;
        out += usize::from(was && !home);
        was = home;
    }
    assert!((1..=3).contains(&out), "went out {out} times in fifteen hours");
}

/// What the errands sent out now by `ppl` would be: (what, who goes, where to).
fn sent_now(
    r: &mut Run,
    native: &[u8],
    ppl: &[usize],
    tick: i64,
    f: impl FnOnce(&mut Snapshot),
) -> Vec<(String, usize, usize)> {
    let mut s = r.snapshot().clone();
    tick_to(&mut s, tick);
    f(&mut s);
    let ev = events(&[attached(s, native).social_alone().unwrap()], "errand");
    let n = |e: &serde_json::Value, k: &str| e[k].as_u64().unwrap() as usize;
    let run = |e: &serde_json::Value| (e["what"].as_str().unwrap().to_string(), n(e, "a"), n(e, "to"));
    ev.iter().map(run).filter(|x| ppl.contains(&x.1)).collect()
}

/// A farm with nothing to eat and a working well: word that there is no food there is no word about
/// the water, which the others still go there for; and no food today is not no food for good, not
/// for the runner either. (review of #27)
#[test]
fn no_food_there_but_a_well() {
    let (mut r, native, b, ppl) = holdout(&["mood.break_prob_per_hour=0", "humans.run_min_haul=0.5"], 16, 1.0, 41);
    edit(&mut r, |s| {
        s.sim.H.next_decide.data.iter_mut().for_each(|x| *x = 1_000_000);
        s.sim.H.decide_now.data.iter_mut().for_each(|x| *x = false);
    });
    let ev = events(&[r.social_alone().unwrap()], "errand");
    let (p, farm) = (ev[0]["a"].as_u64().unwrap() as usize, ev[0]["to"].as_u64().unwrap() as usize);
    edit(&mut r, |s| {
        // nothing to eat anywhere (so they go on from the farm), and the only well is the farm's
        let w = &mut s.sim.world.b;
        w.food.data.iter_mut().for_each(|x| *x = 0.0);
        w.well.data.iter_mut().for_each(|x| *x = false);
        w.lakeside.data.iter_mut().for_each(|x| *x = false);
        w.well.data[farm] = true;
        s.sim.b_near_water.data.iter_mut().for_each(|x| *x = false);
        s.sim.supplies.shelf_water.data.iter_mut().for_each(|x| *x = 0.0);
        s.sim.util.water_on = false;
    });
    r = attached(r.snapshot().clone(), &native);
    let reps = go_on(&mut r, &native, 300, |r| r.sim().intents.of.0.iter().all(|x| x.0 != p as i64));
    let end = events(&reps, "errand_end");
    let end = end.iter().find(|e| e["a"] == p as u64).unwrap();
    assert_eq!(end["outcome"], "empty");
    let went: Vec<u64> =
        events(&reps, "scavenged").iter().filter(|e| e["a"] == p as u64).map(|e| e["bld"].as_u64().unwrap()).collect();
    assert!(went.len() > 1 && went[0] == farm as u64, "went straight home: {went:?}");
    assert!(went[1..].iter().all(|&x| x != farm as u64), "the same shelves twice: {went:?}");
    let stops = &r.sim().intents.stops.as_ref().unwrap().0;
    assert!(stops.iter().all(|x| x.0 != p as i64), "still shut out after the errand: {stops:?}");
    // resumed here, they remember the same
    assert!(state(&mut r) == state(&mut resumed(&mut r, &native)));

    let now = r.sim().tick;
    let at = |days: i64| (now / 72 + 1) * 72 + 41 + days * 288;
    let only = |s: &mut Snapshot, who: &[usize], what: &str| {
        // (every other household has plenty: only so many are seen to at a time)
        s.sim.H.food.data.iter_mut().chain(s.sim.H.water.data.iter_mut()).for_each(|x| *x = 20.0);
        s.sim.world.b.water.data[b] = 0.0;
        for &q in &ppl {
            s.sim.H.mobile.data[q] = who.contains(&q);
            s.sim.H.asleep.data[q] = false;
            let short = |k: &str| if k == what { 0.0 } else { 20.0 };
            (s.sim.H.food.data[q], s.sim.H.water.data[q]) = (short("food"), short("water"));
        }
    };
    let others: Vec<usize> = ppl.iter().copied().filter(|&q| q != p).collect();
    assert_eq!(r.sim().H.b.data[p], b as i32);
    for who in [&others[..], &[p]] {
        let runs = sent_now(&mut r, &native, &ppl, at(0), |s| only(s, who, "water"));
        assert_eq!((runs[0].0.as_str(), runs[0].2), ("water", farm), "they forgot the well: {runs:?}");
        let runs = sent_now(&mut r, &native, &ppl, at(1), |s| only(s, who, "food"));
        assert!(runs.iter().all(|x| x.2 != farm), "back to the same shelves: {runs:?}");
        // (there are other places as good to try: one of these days it is the farm again)
        let runs: Vec<_> =
            (4..10).flat_map(|d| sent_now(&mut r, &native, &ppl, at(d), |s| only(s, who, "food"))).collect();
        assert!(runs.iter().any(|x| x.0 == "food" && x.2 == farm), "never again: {runs:?}");
    }

    // two wells, and more people than anyone can carry water for: from one to the other, and then
    // on or home rather than round again, though neither ran out
    edit(&mut r, |s| {
        only(s, &[p], "water");
        let w = &mut s.sim.world.b;
        let far = |x: usize| (w.x.data[x] - w.x.data[farm]).hypot(w.y.data[x] - w.y.data[farm]);
        let other = |&x: &usize| x != farm && x != b && w.food.data[x] == 0.0 && (100.0..1500.0).contains(&far(x));
        let next = s.sim.supplies.shops.data.iter().map(|&x| x as usize).find(other).unwrap();
        w.well.data[next] = true;
        tick_to(s, at(0) + 72); // (by day, with everyone up)
    });
    r = attached(r.snapshot().clone(), &native);
    let mut reps = r.run_ticks(1, "interiors").unwrap();
    assert!(events(&reps, "errand").iter().any(|e| e["a"] == p as u64 && e["what"] == "water"));
    reps.extend(go_on(&mut r, &native, 300, |r| r.sim().intents.of.0.iter().all(|x| x.0 != p as i64)));
    let mut went: Vec<u64> =
        events(&reps, "scavenged").iter().filter(|e| e["a"] == p as u64).map(|e| e["bld"].as_u64().unwrap()).collect();
    let n = went.len();
    went.sort();
    went.dedup();
    assert!(n > 1 && went.len() == n, "to the same well twice: {n} stops at {went:?}");
}

/// Hundreds of people out of medicine, whom nobody can do anything for, and after them (by number,
/// and by the little they have left) one whose husband or wife could go: they go. 200 who live off
/// what is in the house don't hold them up at all; 400 whose own has been to every pharmacy, for a
/// few passes at most. (review of #27: the first 200 took every turn there was)
#[test]
fn every_patient_gets_a_turn() {
    for helpless in [200usize, 400] {
        let (mut s, native) = start_with(&["mood.break_prob_per_hour=0"]);
        s.sim.alert_tick = 0;
        let h = &s.sim.H;
        let two = |m: &Vec<i64>| {
            let up = |&&q: &&i64| {
                let q = q as usize;
                h.alive.data[q] && (20..60).contains(&h.age.data[q]) && h.mobile.data[q] && !h.dependent.data[q]
            };
            let v: Vec<usize> = m.iter().filter(up).map(|&q| q as usize).take(2).collect();
            (v.len() == 2).then(|| (v[0], v[1]))
        };
        let couples: Vec<(usize, usize)> = h.hh_members.iter().filter_map(two).take(helpless + 1).collect();
        assert_eq!(couples.len(), helpless + 1);
        assert!(couples.windows(2).all(|x| x[0].0 < x[1].0));
        s.sim.H.chronic.data.fill(false);
        let pharm: Vec<i64> = s.sim.supplies.pharm.data.clone();
        let mut been = vec![];
        let mut homes = std::collections::BTreeSet::new();
        for (k, &(q, mate)) in couples.iter().enumerate() {
            let b = s.sim.H.home.data[q] as usize;
            for p in [q, mate] {
                plain(&mut s, p);
                put_in(&mut s, p, b);
                s.sim.H.aware.data[p] = true;
                s.sim.H.asleep.data[p] = false;
                (s.sim.H.food.data[p], s.sim.H.water.data[p]) = (30.0, 30.0);
            }
            s.sim.H.chronic.data[q] = true;
            s.sim.H.chronic_days.data[q] = match k {
                _ if k < helpless => 0.0,
                200 => 1.5,
                _ => 0.9,
            };
            s.sim.world.b.chronic.data[b] = 0.0;
            homes.insert(b);
            if k < helpless {
                if helpless == 200 {
                    s.sim.world.b.chronic.data[b] = 30.0;
                } else {
                    let dry = pharm.iter().map(|&b| ((b, 2), 0)).collect();
                    been.push((mate as i64, sim_core::state::codec::Dict(dry)));
                }
            }
        }
        let (q, mate) = couples[helpless];
        s.sim.world.b.chronic.data[s.sim.H.home.data[q] as usize] = 0.0;
        been.sort_by_key(|x| x.0);
        s.sim.bare = Some(sim_core::state::codec::Dict(been));
        s.sim.H.next_decide.data.iter_mut().for_each(|x| *x = 1_000_000);
        let mut sent = vec![];
        for pass in 0..11 {
            tick_to(&mut s, 41 + 72 * pass);
            let mut r = attached(s.clone(), &native);
            let ev = events(&[r.social_alone().unwrap()], "errand");
            sent.extend(ev.iter().filter(|e| e["what"] == "meds").map(|e| (pass, e["a"].as_u64().unwrap() as usize)));
            s = r.snapshot().clone();
        }
        eprintln!("{helpless} others: {sent:?}");
        assert!(sent.iter().any(|x| x.1 == mate), "{q}'s medicine: nobody ever went, of {helpless} others");
        assert!(sent.iter().all(|x| x.1 == mate), "sent where there was nothing to be had");
        if helpless == 200 {
            assert_eq!(sent[0].0, 0, "kept waiting by people who need nothing");
        }
    }
}

/// A base filled up by others while they were out does not shut out its own.
#[test]
fn home_is_never_full_to_its_own() {
    let (mut r, native, b, ppl) = holdout(&["mood.break_prob_per_hour=0"], 16, 1.0, 41);
    edit(&mut r, |s| {
        s.sim.H.next_decide.data.iter_mut().for_each(|x| *x = 1_000_000);
        s.sim.H.decide_now.data.iter_mut().for_each(|x| *x = false);
    });
    let ev = events(&[r.social_alone().unwrap()], "errand");
    let p = ev[0]["a"].as_u64().unwrap() as usize;
    edit(&mut r, |s| {
        s.sim.world.b.cap.data[b] = 3;
        assert!(!s.sim.H.moving.data[p] || s.sim.H.b.data[p] != b as i32 || ppl.contains(&p));
    });
    let reps = go_on(&mut r, &native, 300, |r| r.sim().intents.of.0.iter().all(|x| x.0 != p as i64));
    assert!(events(&reps, "no_room").iter().all(|e| e["a"] != p as u64), "shut out of their own home");
    assert_eq!(r.sim().H.b.data[p], b as i32);
}

// ------------------------------------------------------------------ scouts

/// A scout goes to where family would expect the missing one to be, which has nothing to do with
/// where they are; finds them there or doesn't; and comes back to say so.
#[test]
fn a_scout_looks_where_family_would() {
    let sets =
        ["scout.p_family=5", "scout.min_stealth=0", "scout.min_nerve=0", "scout.range_m=60000", "mood.enabled=false"];
    let trip = |elsewhere: bool| {
        let (mut r, native, b, ppl) = holdout(&sets, 16, 40.0, 53);
        let (one, other) = {
            let h = &r.sim().H;
            let m = h.hh_members.iter().find(|m| {
                let up = m.iter().filter(|&&q| (25..60).contains(&h.age.data[q as usize]) && h.alive.data[q as usize]);
                up.count() == 2 && m.iter().all(|q| !ppl.contains(&(*q as usize)))
            });
            let v: Vec<usize> = m.unwrap().iter().map(|&q| q as usize).filter(|&q| h.age.data[q] >= 25).collect();
            (v[0], v[1])
        };
        edit(&mut r, |s| {
            let home = s.sim.H.home.data[one] as usize;
            plain(s, one);
            plain(s, other);
            put_in(s, one, b);
            // (the others' own people have been looked for already)
            s.sim.scout.sought.0 = (0..s.sim.H.n).filter(|&q| q != other as i64).map(|q| (q, 9)).collect();
            let at = if elsewhere { stronghold(s, 3) } else { home };
            put_in(s, other, at);
            s.sim.H.next_decide.data.iter_mut().for_each(|x| *x = 1_000_000);
            s.sim.H.decide_now.data.iter_mut().for_each(|x| *x = false);
        });
        let ev = events(&[r.social_alone().unwrap()], "errand");
        let e = ev.iter().find(|e| e["bld"] == b as u64 && e["what"] == "scout").expect("a scout").clone();
        assert_eq!((e["why"].as_str(), e["about"].as_u64()), (Some("family"), Some(other as u64)));
        let p = e["a"].as_u64().unwrap() as usize;
        let reps = go_on(&mut r, &native, 400, |r| r.sim().intents.of.0.iter().all(|x| x.0 != p as i64));
        let end = events(&reps, "errand_end").into_iter().find(|x| x["a"] == e["a"]).expect("an end");
        (e["to"].clone(), end["found"].as_str().unwrap_or("").to_string(), end["outcome"].clone())
    };
    let (there, gone) = (trip(false), trip(true));
    assert_eq!(there.0, gone.0, "went by where they really were");
    assert!(["alive", "safe"].contains(&there.1.as_str()), "{there:?}");
    assert_eq!(gone.1, "gone");
    assert_eq!((there.2.as_str(), gone.2.as_str()), (Some("back"), Some("back")));
}

// ------------------------------------------------------------------ word of food to spare

/// Nobody goes to trade on nothing unless they are nearly out; word that an enclave has food to
/// spare, a few days old, sends someone, and says how old it is and whose it is. What the other
/// place really has decides nothing until they get there.
#[test]
fn trade_goes_by_word() {
    let set_out = |days: f32, word: Option<i64>, stock: f32| {
        let (mut r, _, [a, b], [pa, pb]) = two_enclaves(&["social.raid_food_days_threshold=0"]);
        edit(&mut r, |s| {
            s.sim.H.compassion.data[pa[0]] = 8.0;
            s.sim.world.b.food.data[a] = days * 16.0;
            s.sim.world.b.food.data[b] = stock;
            if let Some(n) = word {
                use sim_core::state::codec::Dict;
                let rep = (DAY11 - 2 * 288, n, pb[2] as i64);
                s.sim.social.stocked = Some(Dict(vec![(pa[3] as i64, Dict(vec![(b as i64, rep)]))]));
            }
        });
        let ev = events(&[r.social_daily_alone().unwrap()], "errand");
        ev.into_iter().find(|e| e["what"] == "trade" && e["to"] == b as u64)
    };
    assert!(set_out(20.0, None, 60_000.0).is_none(), "how did they know?");
    let desperate = set_out(1.0, None, 60_000.0).expect("someone goes to ask");
    assert!(desperate.get("word").is_none() && desperate["stocked"] == 1);
    let e = set_out(20.0, Some(500), 0.0).expect("someone goes on the word of it");
    assert_eq!((e["word"].as_i64(), e["word_days"].as_i64(), e["stocked"].as_i64()), (Some(500), Some(2), Some(0)));
    assert!(e["word_from"].is_u64());
    assert!(set_out(1.0, Some(0), 60_000.0).is_none(), "went where there was nothing two days ago");
}

// ------------------------------------------------------------------ rooms

/// Everyone inside is in a room and nobody outside is: the sick in a bedroom with whoever sits
/// with them, the locked away behind the smallest lock, and the dead in with the people, but not
/// one shut in, nor through a lock. Nothing but the rooms changes.
#[test]
fn everyone_has_a_room() {
    let (mut s, native) = start_with(&[]);
    let house = (0..s.sim.world.n_b as usize)
        .find(|&b| {
            let (h, wb) = (&s.sim.H, &s.sim.world.b);
            wb.r#type.data[b] == 0
                && wb.floors.data[b] == 1
                && (0..h.n as usize).filter(|&p| h.home.data[p] == b as i32 && h.age.data[p] >= 25).count() >= 2
                && (0..h.n as usize).filter(|&p| h.home.data[p] == b as i32).count() >= 4
        })
        .unwrap();
    let live: Vec<usize> = (0..s.sim.H.n as usize).filter(|&p| s.sim.H.home.data[p] == house as i32).collect();
    for &p in &live {
        put_in(&mut s, p, house);
        s.sim.H.asleep.data[p] = false;
    }
    let guest = strangers(&s, 5, 1)[0];
    put_in(&mut s, guest, house);
    tick_to(&mut s, 60); // (nobody is at table)
    let mut r = attached(s, &native);
    let (sick, carer) = (live[0], live[1]);
    edit(&mut r, |s| {
        s.sim.know.fever.0 = vec![sick as i64];
        s.sim.know.carer.0 = vec![(carer as i64, sick as i64)];
        s.sim.actions.isolated.data[guest] = true;
    });
    let before = r.snapshot().clone();
    r.interiors_alone().unwrap();
    let room = |r: &mut Run, p: usize| r.room_of(p).unwrap().unwrap_or_default();
    assert!(room(&mut r, sick).contains("bedroom"));
    assert_eq!(room(&mut r, carer), room(&mut r, sick));
    assert_eq!(room(&mut r, guest), "bathroom");
    assert_eq!(room(&mut r, live[2]), "living room");
    for p in 0..r.sim().H.n as usize {
        let h = &r.sim().H;
        let inside = h.alive.data[p] && h.mode.data[p] == M_INSIDE && h.b.data[p] >= 0;
        assert_eq!(inside, r.room_of(p).unwrap().is_some(), "{p}");
    }
    let mut after = r.snapshot().clone();
    after.sim.interiors = before.sim.interiors.clone();
    assert!(after.encode("t").unwrap() == before.encode("t").unwrap(), "the rooms changed something else");
    // outside, nobody is in a room
    let mut out = Run::new(r.snapshot().clone()).unwrap();
    edit(&mut out, |s| put_out(s, guest, 0.0, 0.0));
    out.interiors_alone().unwrap();
    assert_eq!(out.sim().interiors.h.data[guest], -1);
    // one of the dead comes in by the front, and goes for the living room, not the bathroom; one shut
    // in stays where it is
    edit(&mut r, |s| {
        s.sim.H.asleep.data[live[2]] = false;
        for (k, st) in [(0, 5), (1, 6)] {
            let z = spawn(s, 0.0, 0.0);
            (s.sim.Z.b.data[z], s.sim.Z.state.data[z]) = (house as i32, st);
            assert_eq!(z as i64 + 1, s.sim.Z.n, "{k}");
        }
        s.sim.know.carer.0.clear();
        s.sim.know.fever.0.clear();
        // everyone awake is in the kitchen: it is noon
        tick_to(s, (12.0 * 12.0 - s.sim.start_min / 5.0) as i64 + 288);
        while s.sim.tick % 3 != 0 {
            s.sim.tick += 1;
            s.meta.tick += 1;
        }
    });
    r.interiors_alone().unwrap();
    assert_eq!(room(&mut r, live[2]), "kitchen");
    let (x, n) = (&r.sim().interiors, r.sim().Z.n as usize);
    let kitchen = x.h.data[live[2]];
    assert_eq!(x.z.data[n - 2], kitchen);
    assert_ne!(x.z.data[n - 1], kitchen, "walked out of where it was shut in");
}
