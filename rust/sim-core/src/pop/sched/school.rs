//! School places. Students (5-17, plus the age-18 exception) are seated household by household
//! in a seeded order. Each student's choice scores a campus with seats by distance plus
//! `band_penalty_m` for every year the student is outside its grades, so a 13-year-old in a town
//! whose map has no middle school goes to the nearby high school rather than across the county
//! (`band_fallbacks` counts these). Siblings share one campus whose grades fit them all when it
//! is no more than 2 km farther than the farthest sibling's own choice; otherwise they split.
//! Seats are never exceeded; a student who cannot be seated is recorded with the reason and gets
//! supervised care at home instead.

use super::Fast;
use super::{Activity, Block, Doing, Pattern, Place, SchedProfile, Schedule, Unplaced, WEEKDAYS};
use crate::pop::Population;
use crate::rng::Generator;
use crate::state::generated::World;

/// Siblings go to one campus when it is at most this much farther than they would go alone.
const SIBLING_SLACK_M: f64 = 2000.0;

/// School day: Monday to Friday 7:45-15:15.
pub const SCHOOL_DAY: Pattern = Pattern::new(WEEKDAYS, 465, 450);

pub fn enroll(world: &World, pop: &Population, prof: &SchedProfile, g: &mut Generator, sched: &mut Schedule) {
    let b = &world.b;
    let xy = |i: i32| (f64::from(b.x.data[i as usize]), f64::from(b.y.data[i as usize]));
    let mut order: Vec<u32> = pop.households.iter().filter(|h| !h.communal()).map(|h| h.id).collect();
    g.shuffle(&mut order);
    let mut left: Vec<u32> = sched.campuses.iter().map(|c| c.seats).collect();
    // (ages, usable, main) of each campus
    let info: Vec<((u16, u16), bool, i32)> =
        sched.campuses.iter().map(|c| (c.ages, c.excluded.is_none(), c.main)).collect();
    let all_excluded = info.iter().all(|c| !c.1);
    let nc = info.len();
    let mut enrolled = vec![0u32; nc];
    for h in order {
        let hh = &pop.households[h as usize];
        let students: Vec<u32> =
            hh.members.iter().copied().filter(|&m| sched.plans[m as usize].activity == Activity::Student).collect();
        if students.is_empty() {
            continue;
        }
        let (hx, hy) = xy(hh.home);
        let dist: Vec<f64> = info
            .iter()
            .map(|c| {
                let (cx, cy) = xy(c.2);
                (cx - hx).len_to(cy - hy)
            })
            .collect();
        let fits = |c: usize, age: u16| info[c].0 .0 <= age && age <= info[c].0 .1;
        let usable = |c: usize| info[c].1 && dist[c] <= prof.school_reach_m;
        let best = |ok: &dyn Fn(usize) -> bool, score: &dyn Fn(usize) -> f64| {
            (0..nc)
                .filter(|&c| usable(c) && ok(c))
                .min_by(|&a, &c| score(a).partial_cmp(&score(c)).unwrap().then(a.cmp(&c)))
        };
        let k = students.len() as u32;
        let ages: Vec<u16> = students.iter().map(|&s| pop.people[s as usize].age).collect();
        // years outside a campus's grades cost band_penalty_m each
        let off = |c: usize, age: u16| {
            let (lo, hi) = info[c].0;
            f64::from(lo.saturating_sub(age) + age.saturating_sub(hi)) * prof.band_penalty_m
        };
        let solo = |left: &[u32], age: u16| best(&|c| left[c] > 0, &|c| dist[c] + off(c, age));
        // siblings share a campus whose grades fit them all when it is about as near as the
        // farthest sibling's own best choice
        let worst_alone = ages.iter().filter_map(|&a| solo(&left, a).map(|c| dist[c] + off(c, a))).fold(0.0, f64::max);
        let together = best(&|c| left[c] >= k && ages.iter().all(|&a| fits(c, a)), &|c| dist[c])
            .filter(|&c| k > 1 && dist[c] <= worst_alone + SIBLING_SLACK_M);
        let mut chosen: Vec<Option<usize>> = vec![None; students.len()];
        if let Some(c) = together {
            chosen.iter_mut().for_each(|x| *x = Some(c));
            left[c] -= k;
        } else {
            for (i, &age) in ages.iter().enumerate() {
                let c = solo(&left, age);
                if let Some(c) = c {
                    left[c] -= 1;
                    if !fits(c, age) {
                        sched.stats.band_fallbacks += 1;
                    }
                }
                chosen[i] = c;
            }
            let distinct: std::collections::BTreeSet<usize> = chosen.iter().flatten().copied().collect();
            if k > 1 && (distinct.len() > 1 || chosen.iter().any(Option::is_none)) {
                sched.stats.split_siblings += 1;
            }
        }
        for (i, &s) in students.iter().enumerate() {
            let plan = &mut sched.plans[s as usize];
            match chosen[i] {
                Some(c) => {
                    let main = info[c].2;
                    plan.school = main;
                    plan.set_blocks(SCHOOL_DAY.blocks(Place::Building(main), Doing::School));
                    enrolled[c] += 1;
                }
                None => {
                    let any = (0..nc).any(usable);
                    let reason = if all_excluded {
                        "the map has no usable school".to_string()
                    } else if !any {
                        format!("no school within {:.0} km", prof.school_reach_m / 1000.0)
                    } else {
                        "every school within reach is full".to_string()
                    };
                    sched.unplaced.push(Unplaced { person: s, reason });
                }
            }
        }
    }
    sched.unplaced.sort_by_key(|u| u.person);
    for (c, e) in enrolled.into_iter().enumerate() {
        sched.campuses[c].enrolled = e;
    }
}

/// The school-day blocks of a campus (for staff checks).
pub fn school_blocks(main: i32) -> Vec<Block> {
    SCHOOL_DAY.blocks(Place::Building(main), Doing::School)
}
