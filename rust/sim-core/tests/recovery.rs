//! Phase 3 D.1: ordinary life after the all-clear. One week in the small county, everyone in it
//! having lived through an outbreak that is over (the scene), and what may happen to that.

mod common;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use common::*;
use sim_core::state::Snapshot;
use sim_core::tick::recovery::{self, EASING, EMERGENCY, ORDINARY};
use sim_core::tick::Run;

const V_PARKED: i8 = 0;
const DAY: i64 = 288;

/// The households the scene is about.
#[derive(Clone)]
struct Cast {
    /// fled to a stranger's house; nothing is wrong with their own
    displaced: Vec<usize>,
    /// the same, and their own home has its door broken in
    homeless: Vec<usize>,
    /// lost one of theirs, and it weighs on them
    bereaved: Vec<usize>,
    dead: usize,
    /// a small child the outbreak left at a stranger's, both parents at home
    child: usize,
}

struct Week {
    native: Vec<u8>,
    cast: Cast,
    /// per day at noon: (ordinary, easing, at work or school, hungry)
    days: Vec<[usize; 4]>,
    /// the tick each was first seen to live ordinary days
    since: BTreeMap<usize, i64>,
    events: Vec<String>,
    /// the run at noon of the fourth day (half way back) and at the end
    half: Vec<u8>,
    end: Vec<u8>,
    homeless_home: usize,
    never_home: bool,
}

fn load(b: &[u8], native: &[u8]) -> Run {
    let fx = sim_core::fixture::Fixture::parse(b.to_vec()).unwrap();
    attached(Snapshot::from_fixture(&fx).unwrap(), native)
}

fn here(r: &Run) -> Vec<usize> {
    let h = &r.sim().H;
    (0..h.n as usize).filter(|&p| h.alive.data[p] && h.mode.data[p] != 3).collect()
}

/// Wednesday 06:00 on the small county's native start, the outbreak behind everyone: they all
/// know of it, are at home, and the all-clear was given this morning. One in five is hungry.
fn aftermath(sets: &[&str]) -> (Snapshot, Vec<u8>, Cast) {
    let (mut s, native) =
        start_with(&[&["run.start_day_of_week=2", "run.start_hour=6", "mood.break_prob_per_hour=0"], sets].concat());
    s.sim.alert_tick = 0;
    s.sim.recovery.on_tick = 0;
    let h = &mut s.sim.H;
    for p in 0..h.n as usize {
        h.aware.data[p] = true;
        h.fear.data[p] = 1.0;
        h.action.data[p] = 1;
        // (nobody leaves the county over an outbreak that is over)
        h.next_decide.data[p] = (2 * DAY) as i32 + (p % 72) as i32;
        h.decide_now.data[p] = false;
        h.hunger.data[p] = if p % 5 == 0 { 1.8 } else { 0.0 };
    }
    let grown = |s: &Snapshot, m: &[i32]| {
        let h = &s.sim.H;
        m.len() == 3
            && m.iter().all(|&q| {
                let q = q as usize;
                let fit = h.alive.data[q] && h.mobile.data[q] && !h.dependent.data[q] && !h.patient.data[q];
                fit && h.age.data[q] >= 18 && h.b.data[q] == h.home.data[q]
            })
    };
    let hhs: Vec<Vec<usize>> = s
        .sim
        .H
        .hh_members
        .iter()
        .filter(|m| grown(&s, &m.iter().map(|&q| q as i32).collect::<Vec<_>>()))
        .map(|m| m.iter().map(|&q| q as usize).collect())
        .collect();
    let [displaced, homeless, bereaved] = [hhs[0].clone(), hhs[3].clone(), hhs[6].clone()];
    // (they stay with neighbours of the same kind of house)
    for (who, with) in [(&displaced, hhs[1][0]), (&homeless, hhs[4][0])] {
        let b = s.sim.H.home.data[with] as usize;
        who.iter().for_each(|&p| put_in(&mut s, p, b));
    }
    let child = {
        let h = &s.sim.H;
        let at_home = |q: usize| h.alive.data[q] && h.b.data[q] == h.home.data[q] && !h.patient.data[q];
        let m = h.hh_members.iter().find(|m| {
            let ages: Vec<i16> = m.iter().map(|&q| h.age.data[q as usize]).collect();
            ages.len() == 3
                && ages[..2].iter().all(|&a| a >= 22)
                && ages[2] < 6
                && m.iter().all(|&q| at_home(q as usize))
        });
        m.expect("no such family")[2] as usize
    };
    let b = s.sim.H.home.data[hhs[2][0]] as usize;
    put_in(&mut s, child, b);
    let home = s.sim.H.home.data[homeless[0]] as usize;
    s.sim.b_breached.data[home] = true;
    let dead = bereaved[2];
    s.sim.b_occ.data[s.sim.H.b.data[dead] as usize] -= 1;
    let h = &mut s.sim.H;
    (h.alive.data[dead], h.mode.data[dead], h.b.data[dead]) = (false, M_DEAD, -1);
    let mourners: Vec<i64> = bereaved[..2].iter().map(|&p| p as i64).collect();
    s.sim.news.knows.0.push((dead as i64, sim_core::state::codec::Set(mourners)));
    for &p in &bereaved[..2] {
        s.sim.mood.shock.data[p] = 5.0;
    }
    (s, native, Cast { displaced, homeless, bereaved, dead, child })
}

/// The week, played once.
fn week() -> &'static Week {
    static W: OnceLock<Week> = OnceLock::new();
    W.get_or_init(|| {
        let (s, native, cast) = aftermath(&[]);
        let homeless_home = s.sim.H.home.data[cast.homeless[0]] as usize;
        let mut r = attached(s, &native);
        let (mut days, mut since, mut events, mut half) = (vec![], BTreeMap::new(), vec![], vec![]);
        let mut never_home = true;
        // (to eight in the morning, when the Guard's round is over)
        while r.sim().tick < 7 * DAY + 24 {
            for rep in r.run_ticks(1, "day").unwrap() {
                events.extend(rep.events);
            }
            let s = r.sim();
            never_home &= !cast.homeless.iter().any(|&p| s.H.b.data[p] == homeless_home as i32);
            if s.tick % 12 == 2 {
                for p in here(&r) {
                    if recovery::life(s, p) == ORDINARY {
                        since.entry(p).or_insert(s.tick);
                    }
                }
            }
            // noon, six hours into each of these days
            if s.tick % DAY == 72 {
                let all = here(&r);
                let n = |f: &dyn Fn(usize) -> bool| all.iter().filter(|&&p| f(p)).count();
                let pl = r.plans().unwrap();
                days.push([
                    n(&|p| recovery::ordinary(s, p)),
                    n(&|p| recovery::life(s, p) == EASING),
                    n(&|p| {
                        let b = s.H.b.data[p];
                        b >= 0
                            && b != s.H.home.data[p]
                            && pl.want(p, s.tick).0 == sim_core::tick::routine::Loc::In(b)
                            && recovery::ordinary(s, p)
                    }),
                    n(&|p| s.H.hunger.data[p] > 1.0),
                ]);
                if days.len() == 4 {
                    half = state(&mut r);
                }
            }
        }
        let end = state(&mut r);
        Week { native, cast, days, since, events, half, end, homeless_home, never_home }
    })
}

/// Nobody's life changes the morning of the all-clear, nor everyone's on any one day after; within
/// the week most live ordinary days, are at work or at school, and have eaten.
#[test]
fn ordinary_life_comes_back_a_day_at_a_time() {
    let w = week();
    let all = here(&load(&w.end, &w.native)).len();
    eprintln!("{:?} of {all}", w.days);
    assert_eq!(w.days[0][0] + w.days[1][0], 0, "no quiet days yet");
    let between = w.days.iter().filter(|d| (all / 50..all * 9 / 10).contains(&d[0])).count();
    assert!(between >= 2, "it took {between} days");
    assert!(w.days.windows(2).all(|d| d[1][0] - d[0][0] < all * 2 / 3), "overnight");
    let last = w.days.last().unwrap();
    assert!(last[0] > all * 3 / 4, "{} of {all} live ordinary days", last[0]);
    assert!(last[2] > 1500, "{} at work or school", last[2]);
    assert!(w.days[0][3] > 1000 && last[3] < w.days[0][3] / 10, "hungry: {:?}", w.days);
    let kinds = |k: &str| parse(&w.events, k);
    for k in ["place_opens", "place_resumes", "school_reopens", "back_to_work", "back_to_school"] {
        assert!(!kinds(k).is_empty(), "nothing told of {k}");
    }
    assert!(kinds("set_back").is_empty() && kinds("place_set_back").is_empty());
    // told once each, not day by day
    let mut first: Vec<i64> = kinds("back_to_work")
        .iter()
        .flat_map(|e| e["people"].as_array().unwrap().iter().map(|p| p.as_i64().unwrap()).collect::<Vec<_>>())
        .collect();
    let n = first.len();
    first.sort_unstable();
    first.dedup();
    assert_eq!(first.len(), n, "someone went back to work twice");
}

/// Those with a home to go back to go back to it, and it is told; those whose door is broken in
/// stay where they are, and live from there.
#[test]
fn home_when_it_is_safe() {
    let w = week();
    let r = load(&w.end, &w.native);
    let told = parse(&w.events, "home_again");
    let hears = |p: usize| told.iter().any(|e| e["people"].as_array().unwrap().contains(&(p as i64).into()));
    assert!(w.cast.displaced.iter().filter(|&&p| hears(p)).count() >= 2, "the displaced are home again");
    assert!(w.never_home && !w.cast.homeless.iter().any(|&p| hears(p)), "nobody goes in at a broken door");
    let s = r.sim();
    assert!(s.b_breached.data[w.homeless_home]);
    // (whoever was late to hear of it, or put off going from one day to the next, is home four days on, or has
    // settled where they are)
    let mut r = load(&w.end, &w.native);
    r.run_ticks(4 * DAY, "day").unwrap();
    let base = r.sim().recovery.base.as_ref().unwrap();
    assert!(
        w.cast.homeless.iter().any(|&p| recovery::life(r.sim(), p) == ORDINARY && base.data[p] >= 0),
        "they live ordinary days from the house they are at"
    );
    let h = &r.sim().H;
    for &p in &w.cast.displaced {
        assert!(h.b.data[p] == h.home.data[p] || recovery::life(r.sim(), p) == ORDINARY, "{p} is at {}", h.b.data[p]);
    }
}

/// A small child left at a stranger's across town: a parent goes for them, and it is told.
#[test]
fn a_child_is_brought_home() {
    let w = week();
    let k = w.cast.child as i64;
    let r = load(&w.end, &w.native);
    let h = &r.sim().H;
    let theirs = |p: &serde_json::Value| h.hh.data[p.as_i64().unwrap() as usize] == h.hh.data[k as usize];
    // (as part of an ordinary day, or before that because the child is not with them)
    let fetch = parse(&w.events, "fetch_child").iter().any(|e| e["child"] == k && theirs(&e["a"]));
    let sought = parse(&w.events, "decide").iter().any(|e| e["pick"] == "reunite" && theirs(&e["a"]));
    assert!(fetch || sought, "nobody went for the child");
    let told = parse(&w.events, "home_again");
    let home = told.iter().any(|e| e["people"].as_array().unwrap().contains(&k.into()));
    assert!(home, "{k} is at {}, home {}", h.b.data[k as usize], h.home.data[k as usize]);
}

/// The dead stay dead, and grief is carried into ordinary days: the bereaved come back later than
/// their neighbours, and still mourn when they do.
#[test]
fn what_happened_is_not_undone() {
    let w = week();
    let r = load(&w.end, &w.native);
    let s = r.sim();
    assert!(!s.H.alive.data[w.cast.dead]);
    let mut all: Vec<i64> = w.since.values().copied().collect();
    all.sort_unstable();
    let median = all[all.len() / 2];
    for &p in &w.cast.bereaved[..2] {
        assert!(w.since.get(&p).is_none_or(|&t| t >= median + DAY), "{p} at {:?}, others {median}", w.since.get(&p));
        assert!(s.mood.shock.data[p] > 0.5, "{p} has put it behind them: {}", s.mood.shock.data[p]);
        assert!(s.H.aware.data[p]);
    }
}

/// Stopped half way and gone on from the save: the same day, to the last bit.
#[test]
fn stopped_and_gone_on() {
    let w = week();
    let mut a = load(&w.half, &w.native);
    assert!(a.sim().recovery.life.as_ref().unwrap().data.contains(&EASING));
    for n in [1, 95] {
        a.run_ticks(n, "day").unwrap();
    }
    let mut b = load(&w.half, &w.native);
    for _ in 0..4 {
        b.run_ticks(24, "day").unwrap();
        b = resumed(&mut b, &w.native);
    }
    assert!(state(&mut a) == state(&mut b), "a save in the middle changed the day");
}

/// The dead in the street outside a family who are back to their days: that family is in the middle
/// of it again at once, and told of; people elsewhere aren't. It is a while before the family
/// trusts the quiet again, and it takes longer than the first time.
#[test]
fn the_dead_come_back() {
    let w = week();
    let mut r = load(&w.end, &w.native);
    let s = r.sim();
    let fam = |p: usize| s.H.hh_members[s.H.hh.data[p] as usize].iter().map(|&q| q as usize).collect::<Vec<_>>();
    let home = |p: usize| recovery::life(s, p) == ORDINARY && s.H.b.data[p] == s.H.home.data[p];
    let p =
        here(&r).into_iter().find(|&p| s.H.age.data[p] >= 30 && fam(p).len() >= 3 && fam(p).iter().all(|&q| home(q)));
    let p = p.expect("no family at home");
    let fam = fam(p);
    let before = here(&r).into_iter().filter(|&q| recovery::life(r.sim(), q) == ORDINARY).count();
    let b = s.H.b.data[p] as usize;
    let (x, y) = (s.world.b.x.data[b], s.world.b.y.data[b]);
    let mut zs = vec![];
    edit(&mut r, |s| {
        for k in 0..3 {
            zs.push(spawn(s, x + 12.0 + k as f32, y));
        }
        // (awake, and looking out)
        fam.iter().for_each(|&q| s.sim.H.asleep.data[q] = false);
    });
    let mut r = load(&state(&mut r), &w.native);
    let mut evs = vec![];
    for _ in 0..6 {
        evs.extend(r.run_ticks(1, "day").unwrap().into_iter().flat_map(|x| x.events));
    }
    let s = r.sim();
    assert!(fam.iter().any(|&q| recovery::life(s, q) == EMERGENCY), "nobody at that house minds");
    assert!(!parse(&evs, "set_back").is_empty());
    let after = here(&r).into_iter().filter(|&q| recovery::life(s, q) == ORDINARY).count();
    assert!(after * 10 > before * 7, "{before} before, {after} after: the county panicked");
    let hit: Vec<usize> = fam.into_iter().filter(|&q| s.H.alive.data[q] && recovery::life(s, q) == EMERGENCY).collect();
    let q = hit[0];
    assert_eq!(s.recovery.setbacks.as_ref().unwrap().data[q], 1);
    // the Guard deals with them within the hour; the family don't go to work the next morning
    edit(&mut r, |s| s.sim.Z.alive.data.iter_mut().for_each(|a| *a = false));
    let mut r = load(&state(&mut r), &w.native);
    let until = r.sim().tick + DAY;
    while r.sim().tick < until {
        r.run_ticks(1, "day").unwrap();
        assert_ne!(recovery::life(r.sim(), q), ORDINARY, "as if nothing had happened");
    }
}

/// Many of the dead in a town that had opened: it shuts, its people stay in or are on their guard,
/// its schools and workplaces are closed, and the other towns' are not.
#[test]
fn a_town_shuts_again() {
    let w = week();
    let mut r = load(&w.end, &w.native);
    let (k, n) = {
        let s = r.sim();
        let d = |x: f64, y: f64, t: usize| (s.world.towns[t].x - x).hypot(s.world.towns[t].y - y);
        // the busiest town
        let mut n = vec![0; s.world.towns.len()];
        for p in here(&r) {
            let b = s.H.home.data[p] as usize;
            let (x, y) = (f64::from(s.world.b.x.data[b]), f64::from(s.world.b.y.data[b]));
            let near = (0..n.len()).min_by(|&a, &b| d(x, y, a).total_cmp(&d(x, y, b))).unwrap();
            n[near] += 1;
        }
        let k = (0..n.len()).max_by_key(|&k| n[k]).unwrap();
        (k, n[k])
    };
    let t = r.sim().world.towns[k].clone();
    let open = |r: &Run| r.sim().recovery.places.as_ref().unwrap().0.iter().filter(|x| x.1.opened >= 0).count();
    let before = open(&r);
    let sites = r.sim().recovery.open.as_ref().unwrap().0.len();
    edit(&mut r, |s| {
        for j in 0..(n / 300).max(30) {
            spawn(s, (t.x + (j % 10) as f64 * 5.0) as f32, (t.y + (j / 10) as f64 * 5.0) as f32);
        }
    });
    let mut r = load(&state(&mut r), &w.native);
    let mut evs = vec![];
    for _ in 0..14 {
        evs.extend(r.run_ticks(1, "day").unwrap().into_iter().flat_map(|x| x.events));
    }
    let shut = parse(&evs, "place_set_back");
    assert_eq!(shut.len(), 1, "{shut:?}");
    assert_eq!(shut[0]["place"].as_str(), Some(t.name.as_str()));
    assert_eq!(open(&r), before - 1, "the other towns go on");
    assert!(r.sim().recovery.open.as_ref().unwrap().0.len() < sites);
}

/// While the dead are about nobody goes back to anything, all-clear or not, and with the switch
/// off nobody does afterwards either.
#[test]
fn not_while_it_goes_on() {
    let play = |sets: &[&str], dead: bool| {
        let (mut s, native, _) = aftermath(sets);
        if dead {
            // (the all-clear hasn't been given)
            s.sim.recovery.on_tick = -1;
            for t in s.sim.world.towns.clone() {
                (0..12).for_each(|k| {
                    spawn(&mut s, (t.x + 1500.0 + f64::from(k) * 9.0) as f32, t.y as f32);
                });
            }
        }
        let mut r = attached(s, &native);
        // (only the mornings: nobody has to meet any of them for this)
        for d in 0..5 {
            edit(&mut r, |s| {
                tick_to(s, d * DAY);
                sated(s);
            });
            r = load(&state(&mut r), &native);
            r.needs_alone().unwrap();
        }
        r.sim().recovery.life.as_ref().map_or(0, |l| l.data.iter().filter(|&&x| x != EMERGENCY).count())
    };
    let quiet = play(&[], false);
    assert!(quiet > 3000, "{quiet} were coming back by the fifth morning");
    assert_eq!(play(&[], true), 0);
    assert_eq!(play(&["recovery.ordinary_life=false"], false), 0);
}

/// Couples past working age, at home and living ordinary days, and the one car they have there.
fn families(r: &Run) -> impl Iterator<Item = (usize, i32)> + '_ {
    let s = r.sim();
    let busy = |v: usize| s.V.occ.0.iter().any(|x| x.0 == v as i64);
    (0..s.V.n as usize).filter_map(move |v| {
        let hh = usize::try_from(s.V.hh.data[v]).ok()?;
        let m = &s.H.hh_members[hh];
        let home = s.H.home.data[m[0] as usize];
        let alone = s.V.hh.data.iter().filter(|&&h| h == hh as i32).count() == 1;
        let fit = |&q: &i64| {
            let q = q as usize;
            let ok = s.H.alive.data[q] && s.H.mobile.data[q];
            ok && s.H.age.data[q] >= 62 && recovery::life(s, q) == ORDINARY && s.H.b.data[q] == home
        };
        let ok = alone && !busy(v) && s.V.state.data[v] == V_PARKED && s.V.b.data[v] == home;
        (ok && m.len() == 2 && m.iter().all(fit)).then_some((v, home))
    })
}

/// The car a family left across town in the outbreak, its tank dry: one of them walks there with a
/// can, and it stands at home again. (And it is out of the lane it was left in.)
#[test]
fn the_car_is_fetched() {
    let w = week();
    let mut r = load(&w.end, &w.native);
    let (v, home) = families(&r).next().expect("no such family");
    let e = {
        let s = r.sim();
        let wb = &s.world.b;
        let (hx, hy) = (wb.x.data[home as usize], wb.y.data[home as usize]);
        let mid = |e: usize| {
            let (a, b) = (s.world.e_u.data[e] as usize, s.world.e_v.data[e] as usize);
            (
                (s.world.node_x.data[a] + s.world.node_x.data[b]) / 2.0,
                (s.world.node_y.data[a] + s.world.node_y.data[b]) / 2.0,
            )
        };
        let by_a_house = |x: f32, y: f32| {
            (0..wb.x.data.len()).any(|b| !s.b_breached.data[b] && (wb.x.data[b] - x).hypot(wb.y.data[b] - y) < 200.0)
        };
        (0..s.world.e_u.data.len())
            .find(|&e| {
                let (x, y) = mid(e);
                (400.0..4000.0).contains(&(x - hx).hypot(y - hy)) && by_a_house(x, y)
            })
            .map(|e| (e, mid(e)))
            .expect("no such road")
    };
    edit(&mut r, |s| {
        let vv = &mut s.sim.V;
        vv.parked_at.0.iter_mut().for_each(|x| x.1.retain(|&o| o != v as i64));
        (vv.state.data[v], vv.b.data[v], vv.fuel.data[v]) = (4, -1, 0.0);
        (vv.x.data[v], vv.y.data[v], vv.edge.data[v]) = (e.1 .0, e.1 .1, e.0 as i32);
        match s.sim.traffic.q.0.iter_mut().find(|x| x.0 == e.0 as i64) {
            Some(q) => q.1.push_back(v as i64),
            None => panic!("no queue on that road"),
        }
    });
    let mut r = load(&state(&mut r), &w.native);
    let mut evs = vec![];
    for _ in 0..4 * DAY {
        evs.extend(r.run_ticks(1, "day").unwrap().into_iter().flat_map(|x| x.events));
        if r.sim().V.b.data[v] == home {
            break;
        }
    }
    let s = r.sim();
    assert_eq!((s.V.state.data[v], s.V.b.data[v]), (V_PARKED, home), "{:?}", parse(&evs, "fetches_car"));
    assert!(s.V.fuel.data[v] > 2.0);
    assert!(parse(&evs, "fetches_car").iter().any(|e| e["v"] == v as i64));
    assert!(!s.traffic.q.0.iter().any(|q| q.1.contains(&(v as i64))), "still in a lane");
}

/// The car stands at the house next door, a little way off it. That is no journey, and going there
/// and back on foot again and again would never bring it: it is simply back at home.
#[test]
fn a_car_next_door_is_brought_round() {
    let w = week();
    let mut r = load(&w.end, &w.native);
    let near = |s: &sim_core::state::Sim, v: usize| {
        let (wb, home) = (&s.world.b, s.V.b.data[v] as usize);
        let far = |b: usize| (wb.x.data[b] - wb.x.data[home]).hypot(wb.y.data[b] - wb.y.data[home]);
        (0..wb.x.data.len()).find(|&b| b != home && !s.b_breached.data[b] && far(b) < 60.0)
    };
    let (v, home, next) = families(&r).find_map(|(v, home)| Some((v, home, near(r.sim(), v)?))).expect("no neighbours");
    edit(&mut r, |s| {
        let (wb, vv) = (&s.sim.world.b, &mut s.sim.V);
        (vv.x.data[v], vv.y.data[v]) = (wb.x.data[home as usize] + 200.0, wb.y.data[home as usize]);
        vv.b.data[v] = next as i32;
        let lot = &mut vv.parked_at.0;
        lot.iter_mut().for_each(|x| x.1.retain(|&o| o != v as i64));
        match lot.iter_mut().find(|x| x.0 == next as i64) {
            Some(x) => x.1.push(v as i64),
            None => lot.push((next as i64, vec![v as i64])),
        }
    });
    let mut r = load(&state(&mut r), &w.native);
    let mut told = 0;
    for _ in 0..5 * DAY {
        let evs: Vec<_> = r.run_ticks(1, "day").unwrap().into_iter().flat_map(|x| x.events).collect();
        told += parse(&evs, "fetches_car").iter().filter(|e| e["v"] == v as i64).count();
        if r.sim().V.b.data[v] == home {
            break;
        }
    }
    assert_eq!(r.sim().V.b.data[v], home);
    assert_eq!(told, 0);
}

/// Parents who fetch their only child from school in the afternoon, and what they do on a day
/// when that child is dead: they don't stand at the gate.
#[test]
fn nobody_waits_for_a_dead_child() {
    let w = week();
    let mut r = load(&w.end, &w.native);
    let pairs: Vec<(usize, usize, i32)> = {
        let (s, pl) = (r.sim(), r.plans().unwrap());
        let at = |p: usize, t: i64| match pl.want(p, t).0 {
            sim_core::tick::routine::Loc::In(b) => b,
            _ => -1,
        };
        let day = s.tick..s.tick + 10 * 12;
        let fetched = |k: usize| {
            let (h, m) = (&s.H, &s.H.hh_members[s.H.hh.data[k] as usize]);
            let site = h.b.data[k];
            if !(4..11).contains(&h.age.data[k]) || recovery::life(s, k) != ORDINARY || site == h.home.data[k] {
                return None;
            }
            let end = day.clone().find(|&t| at(k, t) != site)?;
            let (a, _) = pl.carer_at(k, end)?;
            let only = m.iter().filter(|&&q| h.age.data[q as usize] < 16).count() == 1;
            let ours = h.hh.data[a] == h.hh.data[k] && recovery::life(s, a) == ORDINARY;
            (only && ours && day.clone().all(|t| at(a, t) != site)).then_some((a, k, site))
        };
        here(&r).into_iter().filter_map(fetched).collect()
    };
    let gone = |r: &mut Run| {
        let mut went = std::collections::BTreeSet::new();
        let mut cars = std::collections::BTreeSet::new();
        for _ in 0..10 * 12 {
            let evs: Vec<_> = r.run_ticks(1, "day").unwrap().into_iter().flat_map(|x| x.events).collect();
            // (nor is it for the child that somebody fetches the car they left there)
            cars.extend(
                parse(&evs, "fetches_car").iter().map(|e| (e["a"].as_u64().unwrap() as usize, e["bld"].as_i64())),
            );
            let there =
                |x: &&(usize, usize, i32)| r.sim().H.b.data[x.0] == x.2 && !cars.contains(&(x.0, Some(x.2.into())));
            went.extend(pairs.iter().filter(there).map(|x| x.0));
        }
        went.len()
    };
    let alive = gone(&mut load(&w.end, &w.native));
    edit(&mut r, |s| {
        for &(_, k, site) in &pairs {
            s.sim.b_occ.data[site as usize] -= 1;
            let h = &mut s.sim.H;
            (h.alive.data[k], h.mode.data[k], h.b.data[k]) = (false, M_DEAD, -1);
        }
    });
    let dead = gone(&mut load(&state(&mut r), &w.native));
    eprintln!("{alive} of {} went; {dead} for a dead child", pairs.len());
    assert!(alive >= 20 && dead == 0, "{alive} of {} went; {dead} for a dead child", pairs.len());
}

/// Whoever goes for a car goes from the house they live at: nobody at work walks home in the
/// middle of the day for the second car, which stands where it belongs.
#[test]
fn a_car_at_home_is_not_missing() {
    let w = week();
    let mut r = load(&w.end, &w.native);
    let mut seen = 0;
    for _ in 0..DAY {
        let (at, home, base) = {
            let s = r.sim();
            (s.H.b.data.to_vec(), s.H.home.data.to_vec(), s.recovery.base.as_ref().map(|b| b.data.to_vec()))
        };
        let evs: Vec<_> = r.run_ticks(1, "day").unwrap().into_iter().flat_map(|x| x.events).collect();
        for e in parse(&evs, "fetches_car") {
            let p = e["a"].as_i64().unwrap() as usize;
            let house = base.as_ref().map_or(-1, |b| b[p]);
            assert_eq!(at[p], if house >= 0 { house } else { home[p] }, "{e}");
            seen += 1;
        }
    }
    assert!(seen > 0, "nobody went for a car");
}

/// Hurt and at a stranger's house: they go home as anybody else does, and heal there, instead of
/// living on as if the dead were at the door.
#[test]
fn the_hurt_go_home_too() {
    let (mut s, native, _) = aftermath(&["run.seed=2"]);
    let h = &s.sim.H;
    let whole = |m: &[i64]| {
        m.len() == 2
            && m.iter().map(|&q| q as usize).all(|q| {
                let fit = h.alive.data[q] && h.mobile.data[q] && !h.dependent.data[q] && !h.patient.data[q];
                fit && (25..60).contains(&h.age.data[q]) && h.b.data[q] == h.home.data[q]
            })
    };
    let two: Vec<Vec<i64>> = h.hh_members.iter().filter(|m| whole(m)).take(12).cloned().collect();
    // (each at the next one's neighbours)
    let hurt: Vec<usize> = two[..6].iter().map(|m| m[0] as usize).collect();
    let at: Vec<usize> = two[6..].iter().map(|m| h.home.data[m[0] as usize] as usize).collect();
    for (&p, &b) in hurt.iter().zip(&at) {
        put_in(&mut s, p, b);
        s.sim.H.injury.data[p] = 4.0;
        s.sim.H.wound_inf.data[p] = true;
    }
    let mut r = attached(s, &native);
    r.run_ticks(6 * DAY, "day").unwrap();
    let h = &r.sim().H;
    // (one or two leave the county before they hear that it is over: mode 3)
    let here: Vec<usize> = hurt.into_iter().filter(|&p| h.mode.data[p] != 3).collect();
    let home = here.iter().filter(|&&p| h.b.data[p] == h.home.data[p]).count();
    assert!(here.len() >= 4 && home + 1 >= here.len(), "{home} of the {} still here are at home", here.len());
}

/// Children whose household has no grown-up left are taken in for good, together, by someone who can;
/// they live there from then on and go to school from there. Those whose parents are only gone over
/// the county line wait for them.
#[test]
fn children_with_nobody_left_are_taken_in_for_good() {
    let (mut s, native, _) = aftermath(&[]);
    let families: Vec<Vec<usize>> = {
        let h = &s.sim.H;
        let two = |m: &&Vec<i64>| {
            let ages: Vec<i16> = m.iter().map(|&q| h.age.data[q as usize]).collect();
            let home =
                m.iter().all(|&q| h.b.data[q as usize] == h.home.data[q as usize] && !h.patient.data[q as usize]);
            home && ages.len() == 4
                && ages.iter().filter(|&&a| a >= 22).count() == 2
                && ages.iter().filter(|&&a| (6..13).contains(&a)).count() == 2
        };
        h.hh_members.iter().filter(two).take(2).map(|m| m.iter().map(|&q| q as usize).collect()).collect()
    };
    let [lost, waiting] = &families[..] else { panic!("no two such families") };
    let kids = |s: &Snapshot, m: &[usize]| m.iter().copied().filter(|&p| s.sim.H.age.data[p] < 13).collect::<Vec<_>>();
    let (theirs, others) = (kids(&s, lost), kids(&s, waiting));
    for (m, mode) in [(lost, M_DEAD), (waiting, 3)] {
        for &p in m.iter().filter(|p| !theirs.contains(p) && !others.contains(p)) {
            s.sim.b_occ.data[s.sim.H.b.data[p] as usize] -= 1;
            let h = &mut s.sim.H;
            (h.alive.data[p], h.mode.data[p], h.b.data[p]) = (mode == 3, mode, -1);
        }
    }
    let old = s.sim.H.home.data[theirs[0]];
    let mut r = attached(s, &native);
    let mut events = vec![];
    let mut half = None;
    let mut school = false;
    while r.sim().tick < 8 * DAY {
        for rep in r.run_ticks(1, "day").unwrap() {
            events.extend(rep.events);
        }
        if half.is_none() && !parse(&events, "for_good").is_empty() {
            half = Some(state(&mut r));
        }
        school |= parse(&events, "back_to_school")
            .iter()
            .any(|e| e["people"].as_array().unwrap().iter().any(|q| theirs.contains(&(q.as_u64().unwrap() as usize))));
    }
    let all = parse(&events, "for_good");
    let told: Vec<_> = all.iter().filter(|e| e["people"][0].as_u64() == Some(theirs[0] as u64)).collect();
    assert_eq!(told.len(), 1, "{all:?}");
    assert_eq!(told[0]["people"].as_array().unwrap().len(), 2, "brothers and sisters stay together");
    let by = told[0]["a"].as_u64().unwrap() as usize;
    let h = &r.sim().H;
    assert!(h.alive.data[by] && h.age.data[by] >= 21 && !lost.contains(&by));
    for &k in &theirs {
        assert_eq!((h.hh.data[k], h.home.data[k]), (h.hh.data[by], h.home.data[by]));
        assert!(h.hh_members[h.hh.data[k] as usize].contains(&(k as i64)));
        assert!(h.alive.data[k] && h.home.data[k] != old && recovery::life(r.sim(), k) == ORDINARY, "{k}");
        assert_eq!(h.b.data[k], h.home.data[k], "in bed at six, where they live now");
    }
    assert!(school, "and to school from there");
    let was = &r.sim().H.hh_members[r.sim().H.hh.data[others[0]] as usize];
    assert!(others.iter().all(|&k| was.contains(&(k as i64))), "their parents may come back");
    // stopped the moment after and gone on with, the same to the byte
    let mut again = load(&half.unwrap(), &native);
    let left = r.sim().tick - again.sim().tick;
    again.run_ticks(left, "day").unwrap();
    assert!(state(&mut again) == state(&mut r));
}
