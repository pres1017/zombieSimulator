//! Review numbers for the starting cast (aggregates only) and readable household descriptions.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde_json::{json, Value};

use super::super::sched::{Schedule, DAY};
use super::super::{Population, RelIndex, ADULT_AGE};
use super::{stat, Cast, VKind, STAT_NAMES};
use crate::state::generated::World;

fn r3(x: f64) -> Value {
    json!((x * 1000.0).round() / 1000.0)
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

fn pct(mut v: Vec<f64>, q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * q).round() as usize]
}

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub fn clock(minute: u32) -> String {
    format!("{} {:02}:{:02}", DAYS[(minute / DAY) as usize % 7], minute % DAY / 60, minute % 60)
}

fn dist(world: &World, a: i32, x: f32, y: f32) -> f64 {
    let (ax, ay) = (world.b.x.data[a as usize], world.b.y.data[a as usize]);
    f64::from(ax - x).hypot(f64::from(ay - y))
}

pub fn summary(world: &World, pop: &Population, _s: &Schedule, c: &Cast) -> Value {
    let n = pop.n() as f64;
    let mut why: BTreeMap<&str, u64> = BTreeMap::new();
    for p in &c.start {
        *why.entry(p.why.name()).or_default() += 1;
    }
    let asleep = c.start.iter().filter(|p| p.asleep).count();
    // how far from home people are (straight line), for those away from it
    let away: Vec<f64> = pop
        .people
        .iter()
        .zip(&c.start)
        .filter(|(p, at)| at.building != p.home && !at.why.patient())
        .map(|(p, at)| dist(world, p.home, at.x, at.y) / 1000.0)
        .collect();
    let households_apart = pop
        .households
        .iter()
        .filter(|h| !h.communal() && h.members.len() > 1)
        .filter(|h| h.members.iter().any(|&m| c.start[m as usize].building != c.start[h.members[0] as usize].building))
        .count();
    let multi = pop.households.iter().filter(|h| !h.communal() && h.members.len() > 1).count();
    let mean_stat: BTreeMap<&str, Value> = STAT_NAMES
        .iter()
        .enumerate()
        .map(|(k, name)| (*name, r3(mean(&c.residents.iter().map(|r| f64::from(r.stats[k])).collect::<Vec<_>>()))))
        .collect();
    let adults: Vec<&super::Resident> =
        pop.people.iter().zip(&c.residents).filter(|(p, _)| p.age >= ADULT_AGE).map(|(_, r)| r).collect();
    let weights: Vec<f64> = adults.iter().map(|r| f64::from(r.weight)).collect();
    let mut kinds: BTreeMap<&str, u64> = BTreeMap::new();
    for v in &c.vehicles {
        *kinds.entry(v.kind.name()).or_default() += 1;
    }
    let away_cars = c.vehicles.iter().filter(|v| v.driver.is_some()).count();
    let guns_home: i64 = c.supplies.iter().map(|s| i64::from(s.guns)).sum();
    let carried = c.residents.iter().filter(|r| r.gun > 0).count();
    let gun_homes = c.supplies.iter().filter(|s| s.guns > 0).count();
    let food: Vec<f64> = c
        .supplies
        .iter()
        .map(|s| f64::from(s.food) / pop.households[s.household as usize].members.len() as f64)
        .collect();
    let stocks = super::building_stocks(c);
    let shared_buildings = stocks.keys().filter(|&&b| c.supplies.iter().filter(|s| s.home == b).count() > 1).count();
    let hp = &c.hospital;
    let mut floors: BTreeMap<i8, u64> = BTreeMap::new();
    for &p in &hp.inpatients {
        *floors.entry(c.start[p as usize].floor).or_default() += 1;
    }
    json!({
        "start": clock(c.minute),
        "outbreak": c.scenario.outbreak,
        "where": why,
        "asleep_share": r3(asleep as f64 / n),
        "away_from_home_km": {"median": r3(pct(away.clone(), 0.5)), "p90": r3(pct(away.clone(), 0.9)), "max": r3(pct(away, 1.0))},
        "households_apart_share": r3(households_apart as f64 / multi.max(1) as f64),
        "mean_stats": mean_stat,
        "veterans": c.stats.veterans,
        "chronic": c.stats.chronic,
        "chronic_share_60_plus": r3(c.stats.chronic as f64
            / pop.people.iter().filter(|p| p.age >= 60).count().max(1) as f64),
        "adult_weight_kg": {"mean": r3(mean(&weights)), "p10": r3(pct(weights.clone(), 0.1)), "p90": r3(pct(weights, 0.9))},
        "melee_armed_share": r3(c.residents.iter().filter(|r| r.melee_w > 0).count() as f64 / n),
        "gear_wearers": c.residents.iter().filter(|r| r.gear != 0).count(),
        "two_way_radios": c.residents.iter().filter(|r| r.radio == 2).count(),
        "supplies": {
            "households": c.supplies.len(),
            "food_days_per_person": {"median": r3(pct(food.clone(), 0.5)), "p90": r3(pct(food, 0.9))},
            "homes_with_guns": gun_homes,
            "guns_at_home": guns_home,
            "guns_carried": carried,
            "dogs": c.supplies.iter().filter(|s| s.dogs > 0).count(),
            "radios": c.supplies.iter().filter(|s| s.radio).count(),
            "buildings_stocked": stocks.len(),
            "buildings_shared_by_households": shared_buildings,
        },
        "vehicles": {
            "count": c.vehicles.len(),
            "kinds": kinds,
            "per_household": r3(c.vehicles.len() as f64 / c.supplies.len().max(1) as f64),
            "households_without": c.stats.households_without_vehicle,
            "households_sharing_one": c.stats.households_sharing_one_vehicle,
            "away_with_driver": away_cars,
            "on_the_road": c.vehicles.iter().filter(|v| v.at < 0).count(),
            "rides": c.stats.rides,
            "semis": c.vehicles.iter().filter(|v| v.kind == VKind::Semi).count(),
        },
        "hospital": {
            "building": hp.building,
            "inpatients": hp.inpatients.len(),
            "emergency": hp.emergency.len(),
            "inpatient_floors": floors,
            "visitors": hp.visitors.len(),
            "visitors_refused": c.stats.visitors_refused,
            "patients_who_were_carers": c.stats.patient_carers,
            "patient_zero": hp.patient_zero,
            "patient_zero_note": hp.patient_zero_note,
        },
        "marina_known": c.stats.marina_known,
    })
}

/// One household at the start: who they are, where each is and why, who looks after the
/// children, the cars, and what the home holds.
pub fn describe(world: &World, pop: &Population, s: &Schedule, c: &Cast, h: u32) -> String {
    let hh = &pop.households[h as usize];
    let rel = RelIndex::new(pop);
    let mut o = String::new();
    let home = hh.home;
    let bname = |b: i32| -> String {
        if b < 0 {
            return "on the road".into();
        }
        let name = world.b_names.0.iter().find(|(k, _)| *k == i64::from(b)).map(|(_, v)| v.clone());
        match name {
            Some(n) => format!("{n} (#{b})"),
            None => format!("building #{b}"),
        }
    };
    let _ = writeln!(o, "Household {h} ({}) at {}, start {}", hh.kind.name(), bname(home), clock(c.minute));
    for &m in &hh.members {
        let p = &pop.people[m as usize];
        let r = &c.residents[m as usize];
        let at = c.start[m as usize];
        let plan = &s.plans[m as usize];
        let job = plan.job.as_ref().map_or(plan.activity.name().to_string(), |j| j.role.name().to_string());
        let rels: Vec<String> = rel
            .of(m)
            .iter()
            .filter(|(_, r, _)| r.kin() || *r == super::super::Rel::Housemate)
            .map(|(x, r, out)| {
                let word = match (r, *out) {
                    (super::super::Rel::Parent, false) => "child",
                    (super::super::Rel::Grandparent, false) => "grandchild",
                    _ => r.name(),
                };
                format!("{word} of #{x}")
            })
            .collect();
        let km = if at.building == home { 0.0 } else { dist(world, home, at.x, at.y) / 1000.0 };
        let _ = writeln!(
            o,
            "  #{m} {}, {} {}, {}: {}{}{} ({km:.1} km from home); nerve {:.1} fitness {:.1} {:.0} kg{}{}",
            p.display(),
            p.age,
            if p.sex == super::super::Sex::Male { "M" } else { "F" },
            job,
            if at.why == super::Why::Road { "" } else { at.why.name() },
            if at.building >= 0 {
                format!(" at {} floor {}", bname(at.building), at.floor)
            } else {
                "on the road".into()
            },
            if at.asleep { ", asleep" } else { "" },
            r.stats[stat::NERVE],
            r.stats[stat::FITNESS],
            r.weight,
            if r.chronic { ", chronic meds" } else { "" },
            if r.gun > 0 { ", carries a gun" } else { "" },
        );
        if !rels.is_empty() {
            let _ = writeln!(o, "     {}", rels.join(", "));
        }
        if let Some(l) = s.care.iter().find(|l| {
            l.child == m
                && super::super::sched::Block {
                    start: l.start,
                    len: l.len,
                    place: super::super::sched::Place::Home,
                    doing: super::super::sched::Doing::Work,
                }
                .covers(c.minute)
        }) {
            let _ = writeln!(o, "     in the care of #{} ({}) at {}", l.carer, l.kind.name(), bname(l.building));
        }
        if let Some((_, pt)) = c.hospital.visitors.iter().find(|x| x.0 == m) {
            let _ = writeln!(o, "     visiting #{pt} on floor {}", c.start[*pt as usize].floor);
        }
    }
    for v in c.vehicles.iter().filter(|v| v.household == h) {
        let _ = writeln!(
            o,
            "  {} owned by #{}: {}",
            v.kind.name(),
            v.owner,
            match v.driver {
                None => "parked at home".to_string(),
                Some(d) if v.at < 0 => format!("on the road with #{d}"),
                Some(d) => format!("with #{d} at {}", bname(v.at)),
            }
        );
    }
    if let Some(sp) = c.supplies.iter().find(|x| x.household == h) {
        let _ = writeln!(
            o,
            "  home: {:.0} person-days of food, {} gun(s) and {} rounds, dog {}, radio {}, {:.0} days of chronic meds",
            sp.food,
            sp.guns,
            sp.ammo,
            if sp.dogs > 0 { "yes" } else { "no" },
            if sp.radio { "yes" } else { "no" },
            sp.chronic
        );
    }
    o
}
