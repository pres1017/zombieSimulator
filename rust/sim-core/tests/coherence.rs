//! What the 100-day audit of phase 3 D found that no story should hold: a relative's death nobody
//! ever tells of, trips back and forth between two clinics, a reunited family of strangers,
//! families who follow each other in circles, deputies who never stand at a post, and people who
//! decide day after day to leave and never do. Each a scene on the small county's native start.

mod common;

use common::*;
use sim_core::state::generated::SimPostsItem;
use sim_core::state::Snapshot;
use sim_core::tick::Run;

const D_KILLED: i8 = 2;
const D_ILLNESS: i8 = 6;
const B_CLINIC: i8 = 9;

/// Three grown people of one household, tied by blood or marriage.
fn a_family(s: &Snapshot) -> (usize, usize, usize) {
    let h = &s.sim.H;
    let t = s.sim.ties.as_ref().unwrap();
    let grown = |&p: &usize| h.alive.data[p] && h.mobile.data[p] && !h.dependent.data[p] && h.age.data[p] >= 18;
    let tied = |a: usize, b: usize| {
        (0..t.0.data.len()).any(|k| {
            let pair = (t.0.data[k] as usize, t.1.data[k] as usize);
            (pair == (a, b) || pair == (b, a)) && (0..=6).contains(&t.2.data[k])
        })
    };
    h.hh_members
        .iter()
        .map(|m| m.iter().map(|&q| q as usize).filter(grown).collect::<Vec<_>>())
        .find(|m| m.len() == 3 && tied(m[0], m[1]) && tied(m[0], m[2]) && tied(m[1], m[2]))
        .map(|m| (m[0], m[1], m[2]))
        .expect("no family of three grown people")
}

/// Everyone still, so that only word gets about.
fn hold_still(s: &mut Snapshot) {
    s.sim.H.next_decide.data.iter_mut().for_each(|x| *x = 1_000_000);
    s.sim.H.decide_now.data.iter_mut().for_each(|x| *x = false);
}

/// Killed while a son across town knows nothing of any of this: his mother, who finds out where it
/// happened, rings him while the phones work, and from then on he knows that something is wrong. With the
/// phones dead he doesn't hear until she comes to him. A death that has nothing to do with the dead
/// is grieved, but is no warning.
#[test]
fn every_relative_is_told() {
    let (snap, native) = start_with(&["mood.break_prob_per_hour=0"]);
    let (dead, home, elsewhere) = a_family(&snap);
    let scene = |cause: i8, phones: bool| {
        let mut s = snap.clone();
        let (far, near, own) = (stronghold(&mut s, 0), stronghold(&mut s, 1), stronghold(&mut s, 2));
        for (p, b) in [(dead, far), (home, near), (elsewhere, own)] {
            plain(&mut s, p);
            put_in(&mut s, p, b);
        }
        s.sim.H.aware.data[elsewhere] = false;
        if !phones {
            s.sim.util.grid_down_tick = Some(0);
        }
        hold_still(&mut s);
        tick_to(&mut s, 600);
        let mut r = attached(s, &native);
        r.kill(dead, cause).unwrap();
        // the one at home comes to where it happened, and knows
        edit(&mut r, |s| put_in(s, home, far));
        r
    };
    let heard = |r: &mut Run, hours: usize| {
        let mut out = vec![];
        for _ in 0..hours * 2 {
            let rep = r.social_alone().unwrap();
            out.extend(events(&[rep], "grief").into_iter().filter(|e| e["b"] == dead as u64));
            edit(r, |s| {
                let t = s.sim.tick + 6;
                tick_to(s, t);
                hold_still(s);
            });
        }
        out
    };
    let mut r = scene(D_KILLED, true);
    let ev = heard(&mut r, 24);
    let of = |p: usize| ev.iter().filter(|e| e["a"] == p as u64).collect::<Vec<_>>();
    assert_eq!((of(home).len(), of(elsewhere).len()), (1, 1), "{ev:?}");
    let call = of(elsewhere)[0];
    assert_eq!((call["phone"].as_bool(), call["heard"].as_u64()), (Some(true), Some(home as u64)));
    assert!(of(home)[0]["phone"].is_null(), "rang themselves");
    assert!(r.sim().H.aware.data[elsewhere], "heard who the dead had killed and thinks nothing is wrong");
    groups_agree(&r);
    // a death of the ordinary kind
    let mut r = scene(D_ILLNESS, true);
    let ev = heard(&mut r, 24);
    assert!(ev.iter().any(|e| e["a"] == elsewhere as u64));
    assert!(!r.sim().H.aware.data[elsewhere], "an illness told them of the outbreak");
    // no phones: they never hear, until the one who knows is under their roof
    let mut r = scene(D_KILLED, false);
    assert!(heard(&mut r, 24).iter().all(|e| e["a"] != elsewhere as u64), "knew without word");
    edit(&mut r, |s| {
        let b = s.sim.H.b.data[elsewhere] as usize;
        put_in(s, home, b);
        s.sim.H.asleep.data[home] = false;
        s.sim.H.asleep.data[elsewhere] = false;
    });
    assert!(heard(&mut r, 1).iter().any(|e| e["a"] == elsewhere as u64), "never told");
    assert!(r.sim().H.aware.data[elsewhere]);
}

/// Someone hurt, in a town whose clinics have no staff left, with medicine on the shelves or
/// without: they try each once, and don't come back to any for days.
#[test]
fn nobody_shuttles_between_empty_clinics() {
    let (start, native) = start_with(&["mood.break_prob_per_hour=0"]);
    for stock in [0.0, 60.0] {
        let mut s = start.clone();
        let p = strangers(&s, 0, 1)[0];
        let home = s.sim.H.b.data[p] as usize;
        for q in 0..s.sim.H.n as usize {
            s.sim.H.medical.data[q] = 0.0;
            s.sim.H.job.data[q] = 0;
        }
        let wb = &mut s.sim.world.b;
        wb.meds.data.iter_mut().for_each(|x| *x = 0.0);
        wb.chronic.data.iter_mut().for_each(|x| *x = 0.0);
        // (two clinics a short walk apart)
        let (x, y) = (wb.x.data[home], wb.y.data[home]);
        let near = |b: usize| (wb.x.data[b] - x).hypot(wb.y.data[b] - y);
        let mut two: Vec<usize> = (0..wb.x.data.len()).filter(|&b| b != home && near(b) > 150.0).collect();
        two.sort_by(|&a, &b| near(a).total_cmp(&near(b)));
        two.truncate(2);
        for &b in &two {
            (wb.r#type.data[b], wb.meds.data[b], wb.chronic.data[b]) = (B_CLINIC, stock, 10.0 * stock);
        }
        tick_to(&mut s, 12 * 12);
        hold_still(&mut s);
        plain(&mut s, p);
        put_in(&mut s, p, home);
        s.sim.H.food.data[p] = 5.0;
        s.sim.H.water.data[p] = 5.0;
        let mut r = attached(s, &native);
        let (mut came, mut last) = (vec![], home as i32);
        for _ in 0..100 {
            // (the wound stays as it is: nobody treats it)
            edit(&mut r, |s| {
                s.sim.H.injury.data[p] = 4.0;
                s.sim.H.wound_inf.data[p] = true;
                s.sim.last_treated.data[p] = -9999;
                s.sim.H.next_decide.data[p] = 0;
            });
            r.attach_plans(sim_core::tick::routine::Plans::read(native.clone(), "test").unwrap()).unwrap();
            r.run_ticks(1, "interiors").unwrap();
            let at = r.sim().H.b.data[p];
            if at >= 0 && at != last && two.contains(&(at as usize)) {
                came.push(at);
            }
            last = if at >= 0 { at } else { -1 };
        }
        eprintln!("shelves {stock}: came to {came:?}");
        assert!(came.len() >= 2, "went nowhere: nothing tested");
        for b in two {
            assert!(came.iter().filter(|&&x| x == b as i32).count() <= 1, "back at {b}: {came:?}");
        }
    }
}

/// A family who learned of the outbreak apart and are now under one roof: one group, the smaller
/// joining the larger. Not where they don't trust each other, nor while one is out on an errand.
#[test]
fn a_reunited_family_is_one_group() {
    let (snap, native) = start_with(&["mood.break_prob_per_hour=0"]);
    let (a, m, kin) = a_family(&snap);
    let others: Vec<usize> = strangers(&snap, 0, 12)
        .into_iter()
        .filter(|&p| ![a, m, kin].contains(&p) && snap.sim.H.hh.data[a] != snap.sim.H.hh.data[p])
        .take(1)
        .collect();
    let scene = |f: &dyn Fn(&mut Snapshot, usize)| {
        let mut s = snap.clone();
        let b = stronghold(&mut s, 0);
        hold_still(&mut s);
        for p in [a, m, kin, others[0]] {
            plain(&mut s, p);
            put_in(&mut s, p, b);
        }
        for (gid, who) in [(1i64, vec![a, m]), (2, vec![kin])] {
            let mut g = group(gid, who[0], b);
            g.members = who.iter().map(|&p| p as i64).collect();
            who.iter().for_each(|&p| s.sim.H.group.data[p] = gid as i32);
            s.sim.social.groups.0.push((gid, g));
        }
        s.sim.social.next_gid = 3;
        for p in [a, m, kin] {
            for q in [a, m, kin] {
                if p != q {
                    set_trust(&mut s, p, q, 7.0);
                }
            }
        }
        tick_to(&mut s, 2 * 288 + 9);
        f(&mut s, b);
        let mut r = attached(s, &native);
        r.social_alone().unwrap();
        groups_agree(&r);
        consistent(&r);
        let g = |p: usize| r.sim().H.group.data[p];
        assert_eq!(g(others[0]), -1, "a stranger joined them");
        (g(a), g(m), g(kin))
    };
    assert_eq!(scene(&|_, _| {}), (1, 1, 1));
    let on_their_own = |s: &mut Snapshot, _: usize| {
        s.sim.H.group.data[kin] = -1;
        s.sim.social.groups.0.pop();
    };
    assert_eq!(scene(&on_their_own), (1, 1, 1));
    let apart = |s: &mut Snapshot, _: usize| {
        let far = stronghold(s, 1);
        put_in(s, kin, far);
    };
    assert_eq!(scene(&apart), (1, 1, 2), "joined from across town");
    assert_eq!(scene(&|s, _| set_trust(s, kin, a, 1.0)), (1, 1, 2), "joined someone they don't trust");
}

/// A girl of eleven with every gift of a leader and her brother of three, and their mother, who has none:
/// the mother leads, whether she finds them where they hold out or whoever led them all is killed. A mother
/// who has to be carried does not, and without one the girl leads her brother.
/// (Before, she followed the girl, who then left the brother behind for being slow.)
#[test]
fn a_child_does_not_lead_her_mother() {
    let (snap, native) = start_with(&["mood.break_prob_per_hour=0"]);
    let (mother, girl, boy) = a_family(&snap);
    let scene = |together: bool, carried: bool| {
        let mut s = snap.clone();
        let b = stronghold(&mut s, 0);
        hold_still(&mut s);
        let father = strangers(&s, 0, 9).into_iter().find(|p| ![mother, girl, boy].contains(p)).unwrap();
        let mut all = vec![girl, boy, mother];
        all.extend(together.then_some(father));
        for &p in &all {
            plain(&mut s, p);
            put_in(&mut s, p, b);
            (s.sim.H.leadership.data[p], s.sim.H.nerve.data[p]) = (1.0, 1.0);
        }
        (s.sim.H.leadership.data[girl], s.sim.H.nerve.data[girl]) = (10.0, 10.0);
        (s.sim.H.age.data[mother], s.sim.H.age.data[girl], s.sim.H.age.data[boy]) = (38, 11, 3);
        s.sim.H.mobile.data[mother] = !carried;
        s.sim.H.dependent.data[boy] = true;
        let sides = if together { vec![vec![father, girl, boy, mother]] } else { vec![vec![girl, boy], vec![mother]] };
        for (k, who) in sides.iter().enumerate() {
            let gid = k as i64 + 1;
            let mut g = group(gid, who[0], b);
            g.members = who.iter().map(|&p| p as i64).collect();
            who.iter().for_each(|&p| s.sim.H.group.data[p] = gid as i32);
            s.sim.social.groups.0.push((gid, g));
        }
        s.sim.social.next_gid = 3;
        for &p in &all {
            for &q in all.iter().filter(|q| **q != p) {
                set_trust(&mut s, p, q, 7.0);
            }
        }
        tick_to(&mut s, 2 * 288 + 9);
        let mut r = attached(s, &native);
        if together {
            r.kill(father, 2).unwrap();
        } else {
            r.social_alone().unwrap();
        }
        groups_agree(&r);
        consistent(&r);
        let g = |p: usize| r.sim().H.group.data[p];
        assert!(g(girl) >= 0 && g(girl) == g(mother) && g(girl) == g(boy), "not one group: nothing tested");
        let of = r.sim().social.groups.0.iter().find(|x| x.0 == i64::from(g(girl))).unwrap();
        of.1.leader as usize
    };
    for together in [false, true] {
        assert_eq!(scene(together, false), mother, "together before: {together}");
        assert_eq!(scene(together, true), girl, "together before: {together}");
    }
}

/// A couple out of the car, she who drove going first; but the group looks to him, and she means
/// to follow: she follows him, and he no longer follows her. (Two who follow each other walk in circles until
/// they die of thirst: 48 of Navarro's survivors after six days.)
#[test]
fn whoever_leads_follows_nobody() {
    let (mut s, native) = start_with(&["mood.break_prob_per_hour=0", "run.start_day_of_week=0", "run.start_hour=10"]);
    let ppl = strangers(&s, 0, 2);
    let (he, she) = (ppl[0], ppl[1]);
    let g = group(1, he, 0);
    hold_still(&mut s);
    let (x, y) = (s.sim.H.x.data[he] + 60.0, s.sim.H.y.data[he]);
    for p in [he, she] {
        plain(&mut s, p);
        put_out(&mut s, p, x, y);
        s.sim.H.group.data[p] = 1;
        s.sim.H.moving.data[p] = true;
    }
    let mut g = g;
    g.members = vec![he as i64, she as i64];
    s.sim.social.groups.0.push((1, g));
    s.sim.social.next_gid = 2;
    s.sim.H.action.data[she] = 23;
    s.sim.actions.tow.data[he] = she as i32;
    s.sim.H.dest_x.data[she] = x + 500.0;
    s.sim.H.dest_y.data[she] = y;
    s.sim.H.dest_x.data[he] = x + 500.0;
    s.sim.H.dest_y.data[he] = y;
    s.sim.H.decide_now.data[she] = true;
    tick_to(&mut s, 24);
    let mut r = attached(s, &native);
    let (mut led, mut from) = (false, (x, y));
    for _ in 0..36 {
        r.run_ticks(1, "interiors").unwrap();
        consistent(&r);
        let tow = &r.sim().actions.tow.data;
        led |= tow[she] == he as i32;
        from = (r.sim().H.x.data[he], r.sim().H.y.data[he]);
    }
    assert!(led, "he never led her: nothing tested");
    assert!((from.0 - x).hypot(from.1 - y) > 100.0, "three hours on they are where they were");
}

/// Two roadblocks and three deputies: whoever has reached a post stays there, though the other
/// one is now the emptier.
#[test]
fn a_deputy_stays_at_the_post() {
    let (mut s, native) = start_with(&["run.start_day_of_week=0", "run.start_hour=10"]);
    let ppl = strangers(&s, 0, 3);
    let (x, y) = (s.sim.H.x.data[ppl[0]] as f64, s.sim.H.y.data[ppl[0]] as f64);
    let posts = [(x + 300.0, y), (x - 300.0, y)];
    for (px, py) in posts {
        s.sim.posts.push(SimPostsItem { edges: vec![], x: px, y: py, staff: 0 });
    }
    hold_still(&mut s);
    for &p in &ppl {
        plain(&mut s, p);
        put_out(&mut s, p, x as f32, y as f32);
        s.sim.H.job.data[p] = 5;
        s.sim.H.nerve.data[p] = 10.0;
        s.sim.H.group.data[p] = -1;
        (s.sim.H.food.data[p], s.sim.H.water.data[p]) = (5.0, 5.0);
        s.sim.H.decide_now.data[p] = true;
    }
    let mut r = attached(s, &native);
    let mut chose = vec![vec![]; 3];
    for _ in 0..144 {
        let ev = events(&r.run_ticks(1, "interiors").unwrap(), "decide");
        for e in ev.iter().filter(|e| e["pick"] == "guard") {
            assert!(e["tgt"].is_null(), "a post is not a building");
            let k = ppl.iter().position(|&p| e["a"] == p as u64).unwrap();
            let post = e["post"].as_u64().unwrap();
            if chose[k].last() != Some(&post) {
                chose[k].push(post);
            }
        }
    }
    eprintln!("posts {chose:?}");
    assert!(chose.iter().filter(|c| !c.is_empty()).count() >= 2, "nobody went: nothing tested");
    assert!(chose.iter().all(|c| c.len() <= 2), "back and forth between the posts: {chose:?}");
    let stood = r.sim().posts.iter().map(|p| p.staff).sum::<i64>();
    assert!(stood >= 1, "nobody at either post");
}

/// A household out of food whose grandmother can't walk, and no car: nobody decides to move them
/// all somewhere else, day after day, without going. One goes for food, leaves the water they
/// had in the pack behind (with it they'd have no room for a can), and comes back with some.
#[test]
fn one_goes_when_one_cannot() {
    let (mut s, native) = start_with(&["mood.break_prob_per_hour=0"]);
    let (p, frail, _) = a_family(&s);
    let b = stronghold(&mut s, 0);
    hold_still(&mut s);
    for q in [p, frail] {
        plain(&mut s, q);
        put_in(&mut s, q, b);
        s.sim.H.group.data[q] = 1;
        s.sim.H.hunger.data[q] = 1.0;
        s.sim.H.water.data[q] = 6.0;
    }
    (s.sim.H.mobile.data[frail], s.sim.H.action.data[frail]) = (false, 23);
    let mut g = group(1, p, b);
    g.members = vec![p as i64, frail as i64];
    s.sim.social.groups.0.push((1, g));
    s.sim.social.next_gid = 2;
    // (days in; food only in the shops)
    let shops = s.sim.supplies.shops.data.clone();
    shops.iter().for_each(|&q| s.sim.world.b.food.data[q as usize] = 60.0);
    tick_to(&mut s, 4 * 288 + 150);
    s.sim.H.decide_now.data[p] = true;
    let mut r = attached(s, &native);
    let (mut out, mut back, mut chose) = (false, false, vec![]);
    for _ in 0..288 {
        if r.sim().H.next_decide.data[p] > r.sim().tick as i32 + 12 {
            edit(&mut r, |s| s.sim.H.next_decide.data[p] = s.sim.tick as i32 + 12);
            r.attach_plans(sim_core::tick::routine::Plans::read(native.clone(), "test").unwrap()).unwrap();
        }
        let reps = r.run_ticks(1, "interiors").unwrap();
        let ev = events(&reps, "decide");
        let here = r.sim().H.b.data[p] == b as i32;
        chose.extend(ev.iter().filter(|e| e["a"] == p as u64).map(|e| (e["pick"].as_str().unwrap().to_string(), here)));
        out |= !here;
        back |= out && here;
        if back {
            break;
        }
    }
    eprintln!("chose {chose:?}");
    assert!(out, "nobody ever went: {chose:?}");
    assert!(back, "left them there: {chose:?}");
    assert_eq!(r.sim().H.b.data[frail], b as i32);
    let food = r.sim().H.food.data[p] + r.sim().world.b.food.data[b] + r.sim().H.food.data[frail];
    assert!(food > 2.0, "for nothing: {food}");
}

/// Someone with a young child at home would go for the child, whoever else they are with (`tests/apart.rs`).
fn looks_for_a_child(s: &Snapshot, p: usize) -> bool {
    let h = &s.sim.H;
    h.hh_members[h.hh.data[p] as usize].iter().any(|&q| q as usize != p && h.age.data[q as usize] < 16)
}

/// Following someone means going where they are: one left standing in the street, whose leader is
/// at the group's own place, walks there. (They stood where they were for up to six days.)
#[test]
fn a_follower_left_behind_catches_up() {
    let (mut s, native) = start_with(&["mood.break_prob_per_hour=0", "run.start_day_of_week=0", "run.start_hour=10"]);
    let ppl: Vec<usize> = strangers(&s, 0, 400).into_iter().filter(|&p| !looks_for_a_child(&s, p)).take(2).collect();
    let (he, she) = (ppl[0], ppl[1]);
    let b = stronghold(&mut s, 0);
    let mut g = group(1, he, b);
    g.members = vec![he as i64, she as i64];
    hold_still(&mut s);
    for p in [he, she] {
        plain(&mut s, p);
        s.sim.H.group.data[p] = 1;
        s.sim.H.food.data[p] = 5.0;
        s.sim.H.water.data[p] = 5.0;
    }
    put_in(&mut s, he, b);
    let (x, y) = (s.sim.H.x.data[he] + 400.0, s.sim.H.y.data[he]);
    put_out(&mut s, she, x, y);
    s.sim.social.groups.0.push((1, g));
    s.sim.social.next_gid = 2;
    set_trust(&mut s, she, he, 8.0);
    s.sim.H.action.data[she] = 23;
    s.sim.H.decide_now.data[she] = true;
    tick_to(&mut s, 24);
    let mut r = attached(s, &native);
    for _ in 0..36 {
        r.run_ticks(1, "interiors").unwrap();
        consistent(&r);
    }
    assert_eq!(r.sim().H.b.data[she], b as i32, "three hours on she isn't with him");
}

/// Two couples who don't know each other under one roof, with nothing left to eat: that he is out
/// for food for his wife and himself doesn't keep the others in. (Whole shelters sat waiting on one stranger's shopping.)
#[test]
fn a_strangers_errand_keeps_nobody_in() {
    let (mut s, native) = start_with(&["mood.break_prob_per_hour=0"]);
    // (people who live alone: nobody elsewhere to go and look for)
    let alone = |s: &Snapshot, p: usize| s.sim.H.hh.data.iter().filter(|&&x| x == s.sim.H.hh.data[p]).count() == 1;
    let ppl: Vec<usize> = strangers(&s, 0, 400).into_iter().filter(|&p| alone(&s, p)).take(4).collect();
    let b = stronghold(&mut s, 0);
    hold_still(&mut s);
    let mut all = vec![];
    for k in [0, 1] {
        let mut g = group(k as i64 + 1, ppl[k], b);
        g.members = vec![ppl[k] as i64, ppl[k + 2] as i64];
        g.members.sort_unstable();
        all.push((k as i64 + 1, g));
        for p in [ppl[k], ppl[k + 2]] {
            s.sim.H.group.data[p] = k as i32 + 1;
        }
    }
    s.sim.social.groups.0.extend(all);
    s.sim.social.next_gid = 3;
    for &p in &ppl {
        plain(&mut s, p);
        put_in(&mut s, p, b);
        s.sim.H.hunger.data[p] = 1.0;
        s.sim.H.food.data[p] = 0.0;
        s.sim.H.water.data[p] = 1.0;
    }
    let shops = s.sim.supplies.shops.data.clone();
    // (food at one shop, half an hour away or more, so that he is gone a while)
    let away = |q: usize| {
        let wb = &s.sim.world.b;
        (wb.x.data[q] - wb.x.data[b]).hypot(wb.y.data[q] - wb.y.data[b])
    };
    let far: Vec<bool> = shops.iter().map(|&q| away(q as usize) > 1500.0).collect();
    for (&q, far) in shops.iter().zip(far) {
        s.sim.world.b.food.data[q as usize] = if far { 60.0 } else { 0.0 };
        if !far {
            s.sim.world.b.r#type.data[q as usize] = 0;
        }
    }
    // (at several times of day, since she may think of something else to do than going for food)
    let mut went = 0;
    for later in 0..8 {
        let mut s = s.clone();
        tick_to(&mut s, 4 * 288 + 150 + later);
        s.sim.H.decide_now.data[ppl[0]] = true;
        let mut r = attached(s, &native);
        let out = |r: &Run, p: usize| r.sim().intents.of.0.iter().any(|(q, _)| *q == p as i64);
        r.run_ticks(1, "interiors").unwrap();
        if !out(&r, ppl[0]) {
            continue;
        }
        edit(&mut r, |s| s.sim.H.decide_now.data[ppl[1]] = true);
        r.attach_plans(sim_core::tick::routine::Plans::read(native.clone(), "test").unwrap()).unwrap();
        let reps = r.run_ticks(1, "interiors").unwrap();
        if events(&reps, "decide").iter().any(|e| e["a"] == ppl[1] as u64 && e["pick"] == "scavenge") {
            assert_ne!(
                r.sim().H.action.data[ppl[1]],
                sim_core::tick::decide::A_STAY,
                "she waits for him, who is out for his own"
            );
            went += 1;
        }
    }
    assert!(went > 0, "nobody else thought of food: nothing tested");
}

/// Someone learns at home at night that something is wrong: they wake the whole family, upstairs
/// too, and whoever leaves leaves with them. (A deputy drove out of the county with his son and rang the
/// boy's mother, asleep in the same house, from the road; a third of the families who got out
/// had left someone so.)
#[test]
fn a_family_wakes_before_it_goes() {
    let (snap, native) = start_with(&["mood.break_prob_per_hour=0"]);
    let mut asked = 0;
    for k in 0..10 {
        let mut s = snap.clone();
        let h = &s.sim.H;
        let own = |m: &Vec<i64>| {
            let m: Vec<usize> = m.iter().map(|&q| q as usize).collect();
            (m.len() >= 3 && m.iter().all(|&q| h.alive.data[q] && h.mobile.data[q])).then_some(m)
        };
        let Some(all) = h.hh_members.iter().filter_map(own).nth(k * 5) else { break };
        let home = s.sim.H.home.data[all[0]] as usize;
        hold_still(&mut s);
        for &q in &all {
            put_in(&mut s, q, home);
            s.sim.H.asleep.data[q] = true;
            s.sim.H.aware.data[q] = false;
        }
        let first = *all.iter().find(|&&q| s.sim.H.age.data[q] >= 18).unwrap();
        s.sim.H.asleep.data[first] = false;
        tick_to(&mut s, 60);
        // a neighbour who saw one of them is at the door, and tells whoever is up
        let guest = strangers(&s, 300 + k, 1)[0];
        put_in(&mut s, guest, home);
        let n = s.sim.H.n as usize;
        s.sim.H.asleep.data[guest] = false;
        s.sim.H.aware.data[guest] = true;
        s.sim.util.grid_down_tick = Some(0); // (no phones)
        let how = || sim_core::state::codec::Nd { shape: [n], data: vec![0; n] };
        s.sim.aware_how.get_or_insert_with(how).data[guest] = 1;
        let mut r = attached(s, &native);
        for _ in 0..12 {
            r.run_ticks(1, "interiors").unwrap();
            if r.sim().H.aware.data[first] {
                break;
            }
        }
        let h = &r.sim().H;
        if !h.aware.data[first] {
            continue;
        }
        asked += 1;
        let kin = |a: usize, b: usize| {
            let (x, y, _) = r.sim().ties.as_ref().unwrap();
            x.data.iter().zip(&y.data).any(|(&x, &y)| [(x, y), (y, x)].contains(&(a as i32, b as i32)))
        };
        for &q in all.iter().filter(|&&q| q != first && kin(first, q) && h.b.data[q] == home as i32) {
            assert!(h.aware.data[q] && h.group.data[q] == h.group.data[first], "{first} let {q} sleep");
        }
    }
    assert!(asked > 4, "{asked}");
}

/// A father at a stranger's door with two children he leads and a brother close behind on the way to
/// the same door: all of them are let in, or none is. Two more of the family, as near to the door
/// as the brother, are out for something at another house, one sent there and one of his own accord:
/// whatever the host says, they keep their group and go on, and nobody has turned them away.
#[test]
fn whoever_opens_the_door_takes_in_the_family() {
    let (snap, native) = start_with(&["mood.break_prob_per_hour=0", "run.start_day_of_week=0", "run.start_hour=10"]);
    let (mut taken, mut refused) = (0, 0);
    for k in 0..24 {
        let mut s = snap.clone();
        let ppl: Vec<usize> =
            strangers(&s, 0, 400).into_iter().filter(|&p| !looks_for_a_child(&s, p)).skip(5 * k).take(7).collect();
        let (he, she, son, brother) = (ppl[0], ppl[1], ppl[2], ppl[3]);
        let (host, out) = (ppl[4], [ppl[5], ppl[6]]);
        let b = s.sim.H.home.data[host] as usize;
        let elsewhere = s.sim.H.home.data[out[0]] as usize;
        assert_ne!(b, elsewhere);
        let wb = &s.sim.world.b;
        if (wb.x.data[b] - wb.x.data[elsewhere]).hypot(wb.y.data[b] - wb.y.data[elsewhere]) < 800.0 {
            continue; // (they would be there in one tick)
        }
        let mut g = group(1, he, b);
        g.members = [he, she, son, brother, out[0], out[1]].map(|p| p as i64).to_vec();
        g.base_b = -1;
        hold_still(&mut s);
        for p in ppl.iter().copied() {
            plain(&mut s, p);
        }
        for q in s.sim.H.hh_members[s.sim.H.hh.data[host] as usize].clone() {
            put_in(&mut s, q as usize, b);
        }
        s.sim.H.compassion.data[host] = if k % 2 == 0 { 10.0 } else { 0.0 };
        let (x, y) = (s.sim.world.b.x.data[b], s.sim.world.b.y.data[b]);
        for (p, off, to) in [
            (he, 20.0, b),
            (she, 20.0, b),
            (son, 20.0, b),
            (brother, 120.0, b),
            (out[0], 100.0, elsewhere),
            (out[1], 100.0, elsewhere),
        ] {
            put_out(&mut s, p, x + off, y);
            s.sim.H.aware.data[p] = true;
            s.sim.H.group.data[p] = 1;
            s.sim.H.moving.data[p] = true;
            s.sim.H.target_b.data[p] = to as i32;
            (s.sim.H.dest_x.data[p], s.sim.H.dest_y.data[p]) = (s.sim.world.b.x.data[to], s.sim.world.b.y.data[to]);
            s.sim.H.action.data[p] = 11;
            if p == she || p == son {
                s.sim.actions.tow.data[p] = he as i32;
                s.sim.H.action.data[p] = 23;
            }
        }
        s.sim.H.action.data[out[0]] = 31; // (an errand)
        s.sim.H.action.data[out[1]] = 9; // (after food)
        s.sim.social.groups.0.push((1, g));
        s.sim.social.next_gid = 2;
        tick_to(&mut s, 24);
        let mut r = attached(s, &native);
        let reps = r.run_ticks(1, "walk").unwrap();
        let answer = |what: &str| events(&reps, what).iter().any(|e| e["a"] == host as u64 && e["b"] == he as u64);
        let (yes, no) = (answer("took_in"), answer("refused"));
        if !yes && !no {
            continue;
        }
        let s = r.sim();
        let h = &s.H;
        let turned_away = |p: usize| s._host_refused.0.iter().any(|(key, _)| *key == (host as i64, p as i64));
        for p in [he, she, son, brother] {
            assert_eq!(h.group.data[p] == h.group.data[host], yes, "{p}, one of the family at the door");
            assert_eq!(turned_away(p), no, "{p}, one of the family at the door");
        }
        for (p, action) in out.into_iter().zip([31, 9]) {
            assert_eq!((h.group.data[p], h.action.data[p]), (1, action), "{p} was only passing");
            assert_eq!(h.target_b.data[p], elsewhere as i32, "{p} was only passing");
            assert!(!turned_away(p), "{p} never knocked");
        }
        taken += usize::from(yes);
        refused += usize::from(no);
        // and the brother, who reaches the door after them, comes in to them
        r.run_ticks(3, "interiors").unwrap();
        consistent(&r);
        let h = &r.sim().H;
        if yes && h.alive.data[brother] {
            for p in [she, son, brother] {
                assert_eq!((h.b.data[p], h.group.data[p]), (b as i32, h.group.data[he]), "{p} was left out");
            }
        }
    }
    assert!(taken > 2 && refused > 2, "{taken} {refused}");
}

/// Two days and a half of a bad outbreak, everyone's choices written down: whoever the dead turn
/// back on the way to a place may try it again, but not a third time that afternoon. (Eleven people
/// went for the same door four to seven times in a row in these hours, in again and out again.) Their
/// own home is another matter: nobody gives up getting back there.
#[test]
fn nobody_keeps_going_for_a_door_they_cant_reach() {
    let (s, native) = start_as(&["run.seed=3", "strain.virulence=2.5", "infection.first_cases=6"]);
    let home = s.sim.H.home.data.clone();
    let mut r = attached(s, &native);
    let reps = r.run_ticks(700, "interiors").unwrap();
    // of each person: what they went for last, when, how often again, and if they were driven off it
    let mut last: std::collections::HashMap<u64, ((String, u64), u64, u32, bool)> = Default::default();
    let (mut most, mut tries) = ((0, 0), 0);
    for e in events(&reps, "decide") {
        let (p, t, pick) = (e["a"].as_u64().unwrap(), e["t"].as_u64().unwrap(), e["pick"].as_str().unwrap());
        if ["flee", "hide", "freeze", "stay"].contains(&pick) {
            if let Some(x) = last.get_mut(&p).filter(|_| e["danger"].as_f64().unwrap() >= 2.0) {
                x.3 = true;
            }
        } else if let Some(b) = e["tgt"].as_u64().filter(|&b| home[p as usize] as u64 != b) {
            let key = (pick.to_string(), b);
            match last.get_mut(&p) {
                Some(x) if x.0 == key && x.3 && t - x.1 <= 36 => {
                    *x = (key, t, x.2 + 1, false);
                    tries += 1;
                    most = most.max((x.2, p));
                }
                _ => drop(last.insert(p, (key, t, 0, false))),
            }
        }
    }
    eprintln!("{tries} second tries, the most by one person {most:?}");
    assert!(tries > 20, "nobody tried again: nothing tested");
    assert!(most.0 <= 2, "person {} went for the same place {} times more", most.1, most.0);
}
