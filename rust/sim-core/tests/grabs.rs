//! Phase 3G, part 2: a lunge that lands takes hold, and the teeth come only after it. Scenes in an open field
//! of the small county, by day: people far apart, each with some of the undead on them.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use sim_core::state::Snapshot;
use sim_core::tick::blows::{Arm, Blow, Came, Clash, Deed};
use sim_core::tick::{Run, StageReport};

const A_FIGHT: i8 = 6;
const AFTERNOON: [&str; 2] = ["run.start_day_of_week=2", "run.start_hour=14"];

/// (so that there is somebody held to look at)
const OFTEN: &str = "encounter.bite_mult=6";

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

/// Whoever pulled one of the undead off somebody is on record with it, as often as they did, and nobody else.
fn told_who_helped(said: &StageReport, all: &[Clash]) {
    let mut did: BTreeMap<(u64, u64), u64> = BTreeMap::new();
    for b in all.iter().flat_map(|c| &c.blows).filter(|b| b.deed == Deed::Pull && b.came == Came::Staggered) {
        *did.entry((b.by.into(), b.of.into())).or_default() += 1;
    }
    let lines = events(std::slice::from_ref(said), "pulled_off");
    let n = |e: &serde_json::Value, k: &str| e[k].as_u64().unwrap();
    for (two, times) in &did {
        let of: Vec<_> = lines.iter().filter(|e| (n(e, "a"), n(e, "b")) == *two).collect();
        // (a blow can get it off them too)
        assert!(of.len() == 1 && n(of[0], "n") >= *times, "{two:?} {times}: {of:?}");
    }
    for e in lines.iter().filter(|e| e["how"] == "hands") {
        assert!(did.contains_key(&(n(e, "a"), n(e, "b"))), "{e}");
    }
}

/// 49 fights of `n` people like any other against `k` of the undead, 90 m apart, each person as `set` leaves
/// them; over `seeds` runs. All that was fought. (`reach`: how surely a lunge lands.)
fn fights(reach: &str, n: usize, k: usize, seeds: u32, set: impl Fn(&mut Snapshot, usize, usize)) -> Vec<Clash> {
    let mut all = vec![];
    for seed in 0..seeds {
        let seed = format!("run.seed={}", 11 + seed);
        let (mut s, native) = start_with(&[AFTERNOON[0], AFTERNOON[1], &seed, reach]);
        let (x, y) = field(&s, 460.0);
        let ppl = strangers(&s, 0, 49 * n);
        for (g, them) in ppl.chunks(n).enumerate() {
            let (cx, cy) = (x + 90.0 * (g % 7) as f32 - 270.0, y + 90.0 * (g / 7) as f32 - 270.0);
            for (j, &p) in them.iter().enumerate() {
                plain(&mut s, p);
                put_out(&mut s, p, cx + j as f32, cy);
                s.sim.H.action.data[p] = A_FIGHT;
                // (each knows what they are and goes for the head)
                s.sim.H.threats_survived.data[p] = 5.0;
                set(&mut s, p, j);
            }
            for j in 0..k {
                spawn(&mut s, cx + 1.0 + j as f32, cy + 3.0);
            }
        }
        let mut r: Run = attached(s, &native);
        let said = r.encounters_alone().unwrap();
        told_who_helped(&said, r.clashes());
        all.extend(r.clashes().iter().filter(|c| c.blows.iter().any(|b| b.round < 9)).cloned());
    }
    assert!(all.len() as u32 >= 45 * seeds, "{} fights", all.len());
    all
}

/// Of the times somebody was held, how often it came to teeth, nails or worse.
fn bitten_of_held(all: &[Clash]) -> f64 {
    let count = |f: &dyn Fn(&Blow) -> bool| all.iter().flat_map(|c| &c.blows).filter(|b| f(b)).count() as f64;
    let held = count(&|b| b.deed == Deed::Lunge && b.came == Came::Held);
    println!("{held} held");
    assert!(held > 40.0, "only {held} were held");
    let first = |c: &Clash, p: u32| c.blows.iter().any(|b| b.deed == Deed::Bite && b.at == p);
    let hurt = all.iter().flat_map(|c| c.people.iter().map(move |p| first(c, p.id))).filter(|b| *b).count() as f64;
    let caught = |c: &Clash, p: u32| c.blows.iter().any(|b| b.deed == Deed::Lunge && b.at == p && b.came == Came::Held);
    hurt / all.iter().flat_map(|c| c.people.iter().map(move |p| caught(c, p.id))).filter(|b| *b).count() as f64
}

/// Nobody is bitten by one that did not have hold of them, since the round before; nobody who is held takes
/// aim; whoever lets go lets go.
#[test]
fn first_the_hands_then_the_teeth() {
    let mut all = fights(OFTEN, 2, 2, 2, |_, _, _| {});
    all.extend(fights(OFTEN, 1, 2, 2, |s, p, _| {
        (s.sim.H.gun.data[p], s.sim.H.ammo.data[p]) = (2, 60);
    }));
    let (mut bites, mut held_ones) = (0, 0);
    for c in &all {
        let mut holds: std::collections::BTreeMap<u32, (u32, u8)> = Default::default();
        for b in &c.blows {
            match (b.deed, b.came) {
                (Deed::Lunge, Came::Held) => {
                    assert!(holds.insert(b.by, (b.at, b.round)).is_none(), "{} has hold twice: {c:?}", b.by);
                    held_ones += 1;
                }
                (Deed::Lunge, _) => assert!(!holds.contains_key(&b.by), "lunges with its hands full: {c:?}"),
                (Deed::Bite, _) => {
                    let (p, since) = holds[&b.by];
                    assert!(p == b.at && since < b.round, "{c:?}");
                    if b.came == Came::Killed {
                        holds.retain(|_, h| h.0 != p);
                    }
                    bites += 1;
                }
                (Deed::Shot | Deed::Swing | Deed::Reload, _) => {
                    let held = holds.values().any(|h| h.0 == b.by && h.1 < b.round);
                    let at_it = holds.get(&b.at).is_some_and(|h| h.0 == b.by);
                    assert!(!held || at_it && b.arm == Arm::Handgun, "fires or swings while held: {b:?} in {c:?}");
                    if b.came >= Came::Staggered {
                        holds.remove(&b.at);
                    }
                }
                (Deed::Struggle | Deed::Pull, Came::Staggered) => {
                    let (p, _) = holds.remove(&b.at).expect("held by nothing");
                    assert_eq!(p, if b.deed == Deed::Pull { b.of } else { b.by });
                }
                _ => {}
            }
        }
    }
    assert!(bites > 30 && held_ones > 60, "{bites} bites, {held_ones} held");
}

/// The more have hold of somebody, the seldomer they get loose; a strong one oftener than a weak one; and
/// somebody beside them makes the difference.
#[test]
fn getting_loose() {
    // (bad at hitting, so that a fight is not over before anybody is held)
    let none = |s: &mut Snapshot, p: usize, _: usize| s.sim.H.melee.data[p] = 0.0;
    let [one, two, three] = [1, 2, 3].map(|k| bitten_of_held(&fights(OFTEN, 1, k, 4, none)));
    let fit = |f: f32| {
        move |s: &mut Snapshot, p: usize, _: usize| {
            (s.sim.H.fitness.data[p], s.sim.H.melee.data[p]) = (f, 0.0);
        }
    };
    let (weak, strong) =
        (bitten_of_held(&fights(OFTEN, 1, 1, 5, fit(1.0))), bitten_of_held(&fights(OFTEN, 1, 1, 5, fit(10.0))));
    // (three beside them, and as many of the undead)
    let helped = bitten_of_held(&fights(OFTEN, 4, 1, 5, none));
    println!("bitten of those held: by one {one:.2}, of two {two:.2}, of three {three:.2}; weak {weak:.2}, strong {strong:.2}; helped {helped:.2}");
    assert!(one < two && two < three, "{one:.2} {two:.2} {three:.2}");
    assert!(strong < weak - 0.1, "{strong:.2} {weak:.2}");
    assert!(helped < one - 0.2, "{helped:.2} {one:.2}");
}

/// Somebody with a rifle and one of the undead reaching for them hits less often than before it did, and hurried.
#[test]
fn a_gun_at_arms_length() {
    let rifle = |s: &mut Snapshot, p: usize, _: usize| {
        (s.sim.H.gun.data[p], s.sim.H.ammo.data[p], s.sim.H.firearm.data[p]) = (4, 90, 8.0);
    };
    let all = fights("encounter.bite_mult=1", 1, 3, 6, rifle);
    // (in the first round nothing has reached for them yet)
    let (mut free, mut pressed) = ((0, 0), (0, 0));
    for c in &all {
        for b in c.blows.iter().filter(|b| b.deed == Deed::Shot) {
            let reached = c.blows.iter().any(|o| o.deed == Deed::Lunge && o.round + 1 == b.round);
            let n = if b.round == 0 { &mut free } else { &mut pressed };
            if b.round == 0 || reached {
                n.0 += 1;
                n.1 += usize::from(b.came != Came::Nothing);
            }
        }
    }
    let rate = |n: (usize, usize)| n.1 as f64 / n.0 as f64;
    println!("free {free:?} {:.2}, pressed {pressed:?} {:.2}", rate(free), rate(pressed));
    assert!(free.0 > 100 && pressed.0 > 40);
    assert!(rate(pressed) < 0.85 * rate(free));
}

/// How a fight ended for whoever was held in it.
#[derive(Default, Debug)]
struct Ends {
    loose: usize,
    helped: usize,
    dead: usize,
    /// Still held after the fourth round, and by more than one.
    longer: usize,
    many: usize,
    /// Somebody still on their feet had struggled in vain in the fourth round.
    in_vain: usize,
    /// It came to the very last round for somebody.
    capped: usize,
    /// The last round of all.
    round: u8,
}

/// Follows every grip from blow to blow: each is broken by something that is on record, or whom it had is dead. After
/// the fourth round there are only struggles, help and teeth. `last`: the very last round there can be.
fn every_grip_ends(all: &[Clash], last: u8) -> Ends {
    let mut e = Ends::default();
    for c in all.iter().filter(|c| c.more == 0) {
        let mut holds: BTreeMap<u32, u32> = BTreeMap::new();
        let mut counted = false;
        for b in &c.blows {
            if b.round >= 4 {
                if !counted {
                    counted = true;
                    assert!(!holds.is_empty(), "it goes on and nobody is held: {c:?}");
                    let of = |p: u32| holds.values().filter(|h| **h == p).count();
                    e.longer += 1;
                    e.many += usize::from(holds.values().any(|p| of(*p) > 1));
                    let vain =
                        |b: &&Blow| b.round == 3 && b.deed == Deed::Struggle && holds.values().any(|p| *p == b.by);
                    e.in_vain += usize::from(c.blows.iter().any(|b| vain(&b)));
                }
                let of = match b.deed {
                    Deed::Struggle => b.by,
                    Deed::Pull => b.of,
                    Deed::Bite | Deed::Feed => b.at,
                    // (a blade at one that has somebody else, or a pistol against the one that has them)
                    Deed::Swing | Deed::Shot => *holds.get(&b.at).expect("fires or strikes at one that holds nobody"),
                    d => panic!("{d:?} after the fourth round: {c:?}"),
                };
                assert!(b.deed != Deed::Shot || of == b.by && b.arm == Arm::Handgun, "takes aim: {c:?}");
                // (or whoever lies there is left to one that did not have hold of them)
                let left = b.deed == Deed::Feed && b.came == Came::Killed && holds.is_empty();
                assert!(left || holds.values().any(|p| *p == of), "{b:?}: {c:?}");
            }
            match (b.deed, b.came) {
                (Deed::Lunge, Came::Held) => _ = holds.insert(b.by, b.at),
                (Deed::Struggle | Deed::Shot | Deed::Pull | Deed::Swing, came) if came >= Came::Staggered => {
                    if holds.remove(&b.at).is_some() {
                        *(if matches!(b.deed, Deed::Struggle) { &mut e.loose } else { &mut e.helped }) += 1;
                    }
                }
                (Deed::Bite | Deed::Feed, Came::Killed) => {
                    holds.retain(|_, p| *p != b.at);
                    e.dead += 1;
                    e.capped += usize::from(b.round == last);
                }
                _ => {}
            }
        }
        assert!(holds.is_empty(), "somebody is held and it is over: {holds:?} {c:?}");
        e.round = e.round.max(c.blows.iter().map(|b| b.round).max().unwrap_or(0));
    }
    assert!(e.round <= last, "{e:?}");
    e
}

/// No fight ends with somebody held: whoever struggled in vain in the fourth round goes on, against one or several, with
/// help or without it.
#[test]
fn nobody_is_held_when_it_is_over() {
    let weak = |s: &mut Snapshot, p: usize, _: usize| s.sim.H.melee.data[p] = 0.0;
    let alone = every_grip_ends(&fights(OFTEN, 1, 1, 3, weak), 15);
    let several = every_grip_ends(&fights(OFTEN, 1, 3, 3, weak), 15);
    let helped = every_grip_ends(&fights(OFTEN, 3, 3, 3, weak), 15);
    println!("alone {alone:?}\nseveral {several:?}\nhelped {helped:?}");
    assert!(alone.in_vain > 5 && alone.loose > 5 && alone.dead > 5 && alone.many == 0);
    assert!(several.many > 5 && several.longer > 10);
    assert!(helped.helped > 10 && helped.longer > 5);
}

/// If they are at it for as long as there is, whoever is still held then is overpowered, and that is on record: they are
/// not let go of without a word.
#[test]
fn whoever_is_held_in_the_very_last_round_does_not_get_away() {
    let weak = |s: &mut Snapshot, p: usize, _: usize| s.sim.H.melee.data[p] = 0.0;
    // (one more round, so that many come to it; the strongest grip and the weakest of teeth)
    let mut all = vec![];
    for seed in 0..3 {
        let seed = format!("run.seed={}", 11 + seed);
        let sets = [AFTERNOON[0], AFTERNOON[1], &seed, OFTEN, "encounter.held_rounds=1"];
        let (mut s, native) = start_with(&sets);
        let (x, y) = field(&s, 460.0);
        for (g, p) in strangers(&s, 0, 49).into_iter().enumerate() {
            let (cx, cy) = (x + 90.0 * (g % 7) as f32 - 270.0, y + 90.0 * (g / 7) as f32 - 270.0);
            plain(&mut s, p);
            put_out(&mut s, p, cx, cy);
            s.sim.H.action.data[p] = A_FIGHT;
            weak(&mut s, p, 0);
            (0..2).for_each(|j| _ = spawn(&mut s, cx + 1.0 + j as f32, cy + 3.0));
        }
        let mut r: Run = attached(s, &native);
        r.encounters_alone().unwrap();
        // (whoever the last round leaves alive has got loose in it; the others are dead in the run, too)
        for b in r.clashes().iter().flat_map(|c| &c.blows).filter(|b| b.round == 4 && b.came == Came::Killed) {
            assert!(!r.snap.sim.H.alive.data[b.at as usize]);
        }
        all.extend(r.clashes().iter().cloned());
    }
    let e = every_grip_ends(&all, 4);
    println!("{e:?}");
    assert!(e.capped > 10 && e.loose > 0 && e.round == 4);
    // (a bite in it is always followed by the end)
    for c in &all {
        for b in c.blows.iter().filter(|b| b.round == 4 && b.deed == Deed::Bite && b.came != Came::Killed) {
            assert!(c.blows.iter().any(|o| o.round == 4 && o.at == b.at && o.came == Came::Killed), "{c:?}");
        }
    }
}

/// Many against many: more comes to nothing than is kept of a fight, but every attempt of whoever is held to get loose is
/// on record, for whoever draws it, and so is the first shot of each.
#[test]
fn in_a_crowd_every_struggle_is_on_record() {
    let (mut vain, mut left_out) = (0, 0);
    for seed in 0..3 {
        let seed = format!("run.seed={}", 11 + seed);
        let (mut s, native) = start_with(&[AFTERNOON[0], AFTERNOON[1], &seed]);
        let (x, y) = field(&s, 460.0);
        for (j, p) in strangers(&s, 0, 30).into_iter().enumerate() {
            plain(&mut s, p);
            put_out(&mut s, p, x + (j % 6) as f32, y + (j / 6) as f32);
            s.sim.H.action.data[p] = A_FIGHT;
            s.sim.H.melee.data[p] = 0.0;
        }
        for j in 0..70 {
            spawn(&mut s, x - 2.0 + (j % 10) as f32, y + 6.0 + (j / 10) as f32);
        }
        let mut r: Run = attached(s, &native);
        r.encounters_alone().unwrap();
        for c in r.clashes().iter().filter(|c| c.more > 0) {
            left_out += c.more;
            let after = |b: &&Blow| b.deed == Deed::Struggle && b.came == Came::Nothing;
            vain += c.blows.iter().skip(160).filter(after).count();
            // (who has hold of whom when a round begins; those who have struggled once can, until they go down)
            let (mut holds, mut can): (BTreeMap<u32, u32>, BTreeSet<u32>) = Default::default();
            for round in 0..=c.blows.iter().map(|b| b.round).max().unwrap() {
                let own = || c.blows.iter().filter(|b| b.round == round);
                for p in holds.values().filter(|p| can.contains(p)) {
                    let tries = own().filter(|b| b.deed == Deed::Struggle && b.by == *p).count();
                    assert_eq!(tries, 1, "{p} in round {round}: {c:?}");
                }
                for b in own() {
                    match (b.deed, b.came) {
                        (Deed::Struggle, _) => _ = can.insert(b.by),
                        (_, Came::Felled | Came::Killed) => _ = can.remove(&b.at),
                        _ => {}
                    }
                    match (b.deed, b.came) {
                        (Deed::Lunge, Came::Held) => _ = holds.insert(b.by, b.at),
                        (_, Came::Killed) => holds.retain(|_, p| *p != b.at),
                        (d, came) if !d.of_the_undead() && came >= Came::Staggered => _ = holds.remove(&b.at),
                        _ => {}
                    }
                }
            }
        }
    }
    println!("{left_out} left out, {vain} in vain after the first 160");
    assert!(left_out > 0 && vain > 10, "{left_out} left out, {vain} in vain");
}

/// What another bite does in the rounds after the fourth can be made less for a trial (`encounter.held_hurt`). As it
/// comes it is as bad as ever; and the four rounds, who is caught and the very last round stay as they are.
#[test]
fn the_later_rounds_hurt_less_only_if_it_is_asked_for() {
    let run = |more: &[&str]| {
        let sets = [&[AFTERNOON[0], AFTERNOON[1], "run.seed=11", OFTEN], more].concat();
        let (mut s, native) = start_with(&sets);
        let (x, y) = field(&s, 460.0);
        for (g, p) in strangers(&s, 0, 49).into_iter().enumerate() {
            let (cx, cy) = (x + 90.0 * (g % 7) as f32 - 270.0, y + 90.0 * (g / 7) as f32 - 270.0);
            plain(&mut s, p);
            put_out(&mut s, p, cx, cy);
            s.sim.H.action.data[p] = A_FIGHT;
            s.sim.H.melee.data[p] = 0.0;
            (0..2).for_each(|j| _ = spawn(&mut s, cx + 1.0 + j as f32, cy + 3.0));
        }
        let mut r: Run = attached(s, &native);
        r.encounters_alone().unwrap();
        r.clashes().to_vec()
    };
    let (own, same, less) = (run(&[]), run(&["encounter.held_hurt=1"]), run(&["encounter.held_hurt=0.5"]));
    assert_eq!(own, same);
    assert_ne!(own, less);
    // (up to the first fight that goes on for longer, and the first rounds of that, nothing is different)
    let k = own.iter().position(|c| c.blows.iter().any(|b| b.round >= 4)).expect("a longer one");
    assert_eq!(own[..k], less[..k]);
    let early = |c: &Clash| c.blows.iter().copied().filter(|b| b.round < 4).collect::<Vec<Blow>>();
    assert_eq!(early(&own[k]), early(&less[k]));
    every_grip_ends(&less, 15);
}
