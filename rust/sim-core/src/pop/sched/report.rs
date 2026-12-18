//! Review output: aggregate statistics, the three snapshots and readable weekly schedules.
//! Everything here describes **planned** places; live movement is a later milestone.

use super::Fast;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::{
    building_of, Activity, CareKind, Doing, Place, Role, SchedProfile, Schedule, Sector, DAY, SNAPSHOTS, STEP,
};
use crate::pop::{Population, Sex};
use crate::state::generated::World;

fn r3(x: f64) -> Value {
    json!((x * 1000.0).round() / 1000.0)
}

fn pct(mut v: Vec<f64>, q: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() - 1) as f64 * q).round() as usize]
}

fn dist(world: &World, a: i32, b: i32) -> f64 {
    let (x, y) = (&world.b.x.data, &world.b.y.data);
    f64::from(x[a as usize] - x[b as usize]).len_to(f64::from(y[a as usize] - y[b as usize]))
}

/// Where a person is planned to be: a category and the building (None for mobile).
pub fn planned(pop: &Population, s: &Schedule, id: u32, minute: u32) -> (&'static str, Option<i32>) {
    let p = &pop.people[id as usize];
    match s.plans[id as usize].block_at(minute) {
        None => ("home", Some(p.home)),
        Some(b) => {
            let cat = match (b.doing, b.place) {
                (Doing::Work, Place::Mobile) => "mobile_work",
                (Doing::Work, Place::Home) => "home",
                (Doing::Work, _) => "work",
                (Doing::School, _) => "school",
                (Doing::ExtendedCare, _) => "school_care",
                (Doing::Childcare, _) => "childcare",
                (Doing::Handoff, _) => "with_neighbor_or_relative",
                (Doing::College, _) => "college",
                (Doing::Hospital, _) => "hospital",
            };
            (cat, building_of(b.place, p.home))
        }
    }
}

/// The three review snapshots.
pub fn snapshots(world: &World, pop: &Population, prof: &SchedProfile, s: &Schedule) -> Value {
    let _ = world;
    let mut out = serde_json::Map::new();
    let covered: BTreeMap<u32, Vec<&super::CareLink>> = s.care.iter().fold(BTreeMap::new(), |mut m, l| {
        m.entry(l.child).or_insert_with(Vec::new).push(l);
        m
    });
    for (name, minute) in SNAPSHOTS {
        let mut cats: BTreeMap<&str, u64> = BTreeMap::new();
        let mut where_: Vec<(&str, Option<i32>)> = vec![];
        for p in &pop.people {
            let w = planned(pop, s, p.id, minute);
            *cats.entry(w.0).or_insert(0) += 1;
            where_.push(w);
        }
        let mut separated = 0u64;
        let mut with_minor_separated = 0u64;
        let mut ordinary = 0u64;
        for hh in pop.households.iter().filter(|h| !h.communal()) {
            ordinary += 1;
            let places: BTreeSet<Option<i32>> = hh
                .members
                .iter()
                .map(|&m| match where_[m as usize] {
                    ("mobile_work", _) => Some(-2 - m as i32),
                    (_, b) => b,
                })
                .collect();
            if places.len() > 1 {
                separated += 1;
                if hh.members.iter().any(|&m| pop.people[m as usize].age < 18) {
                    with_minor_separated += 1;
                }
            }
        }
        let mut need = 0u64;
        let mut ok = 0u64;
        let mut by_kind: BTreeMap<&str, u64> = BTreeMap::new();
        for p in &pop.people {
            if pop.households[p.household as usize].communal() || !super::needs_supervision(prof, p.age, minute) {
                continue;
            }
            need += 1;
            if let Some(l) = covered.get(&p.id).and_then(|ls| {
                ls.iter().find(|l| {
                    let off = (minute + super::WEEK - u32::from(l.start)) % super::WEEK;
                    off < u32::from(l.len)
                })
            }) {
                ok += 1;
                *by_kind.entry(l.kind.name()).or_insert(0) += 1;
            }
        }
        let seats: u64 = s.campuses.iter().map(|c| u64::from(c.seats)).sum();
        let mut staff: BTreeMap<&str, u64> = BTreeMap::new();
        for (id, plan) in s.plans.iter().enumerate() {
            if let (Some(j), ("work", _)) = (&plan.job, where_[id]) {
                *staff.entry(j.role.sector().name()).or_insert(0) += 1;
            }
        }
        out.insert(
            name.into(),
            json!({
                "planned_places": cats,
                "households_apart": separated,
                "households_apart_share": r3(separated as f64 / ordinary.max(1) as f64),
                "households_with_minors_apart": with_minor_separated,
                "dependents_needing_an_adult": need,
                "dependents_covered": ok,
                "covered_by": by_kind,
                "students_at_school": cats.get("school").copied().unwrap_or(0) + cats.get("school_care").copied().unwrap_or(0),
                "school_seat_use": r3((cats.get("school").copied().unwrap_or(0)) as f64 / seats.max(1) as f64),
                "workers_on_site_by_sector": staff,
            }),
        );
    }
    Value::Object(out)
}

/// Aggregate statistics for review (no resident lists).
pub fn summary(world: &World, pop: &Population, prof: &SchedProfile, s: &Schedule) -> Value {
    let n = pop.n() as f64;
    let mut act: BTreeMap<&str, u64> = BTreeMap::new();
    for p in &s.plans {
        *act.entry(p.activity.name()).or_insert(0) += 1;
    }
    let workers: Vec<(u32, &super::Job)> =
        s.plans.iter().enumerate().filter_map(|(i, p)| p.job.as_ref().map(|j| (i as u32, j))).collect();
    let nw = workers.len() as f64;
    let mut sectors: BTreeMap<&str, Value> = BTreeMap::new();
    for sec in Sector::ALL {
        let of: Vec<&(u32, &super::Job)> = workers.iter().filter(|w| w.1.role.sector() == sec).collect();
        let onsite = of.iter().filter(|w| w.1.site >= 0).count();
        sectors.insert(
            sec.name(),
            json!({
                "workers": of.len(),
                "share": r3(of.len() as f64 / nw.max(1.0)),
                "budget": s.stats.sector_budget[sec.idx()],
                "on_site": onsite,
                "mobile_or_remote": of.len() - onsite,
                "shortfall": s.stats.sector_shortfall[sec.idx()],
                "taken_from_other_sectors": s.stats.sector_redistributed[sec.idx()],
            }),
        );
    }
    let mut roles: BTreeMap<&str, u64> = BTreeMap::new();
    let mut shifts: BTreeMap<&str, u64> = BTreeMap::new();
    for (_, j) in &workers {
        *roles.entry(j.role.name()).or_insert(0) += 1;
        let kind = match (j.pattern.legacy_shift(), j.pattern.weekdays_only(), j.pattern.start) {
            (2, _, _) => "night",
            (1, _, _) => "swing",
            (_, _, st) if st >= 1260 || st + j.pattern.len > 1440 => "night",
            (_, _, st) if st >= 780 => "evening",
            (_, true, _) => "weekday_day",
            _ => "day_with_weekends",
        };
        *shifts.entry(kind).or_insert(0) += 1;
    }
    let commute: Vec<f64> = workers
        .iter()
        .filter(|w| w.1.site >= 0)
        .map(|w| dist(world, pop.people[w.0 as usize].home, w.1.site) / 1000.0)
        .collect();
    let school_d: Vec<f64> = s
        .plans
        .iter()
        .enumerate()
        .filter(|(_, p)| p.school >= 0)
        .map(|(i, p)| dist(world, pop.people[i].home, p.school) / 1000.0)
        .collect();
    // for comparison: the nearest usable campus, ignoring grades and seats
    let nearest: Vec<f64> = s
        .plans
        .iter()
        .enumerate()
        .filter(|(_, p)| p.activity == Activity::Student)
        .filter_map(|(i, _)| {
            s.campuses
                .iter()
                .filter(|c| c.excluded.is_none())
                .map(|c| dist(world, pop.people[i].home, c.main) / 1000.0)
                .min_by(|a, b| a.partial_cmp(b).unwrap())
        })
        .collect();
    // essential sites: fewest on site per shift over the week
    let mut essential = BTreeMap::new();
    for key in
        ["hospital", "nursing_home", "sheriff", "fire_station", "radio_station", "depot", "main_pharmacy", "gunshop"]
    {
        if let Some(b) = super::sites::poi(world, key) {
            essential.insert(key.to_string(), json!(min_on_shift(s, b)));
        }
    }
    if s.water_plant >= 0 {
        essential.insert("water_plant".into(), json!(min_on_shift(s, s.water_plant)));
    }
    // 24/7 posts need every shift; the pharmacy and gun shop the day
    let empty_critical: Vec<String> = essential
        .iter()
        .filter(|(k, v)| {
            let a = v.as_array().unwrap();
            let shifts = if matches!(k.as_str(), "main_pharmacy" | "gunshop") { 1 } else { 3 };
            a.iter().take(shifts).any(|x| x.as_u64() == Some(0))
        })
        .map(|(k, _)| k.clone())
        .collect();
    let used = s.campuses.iter().filter(|c| c.enrolled > 0).count();
    let mut reasons: BTreeMap<&str, u64> = BTreeMap::new();
    for u in &s.unplaced {
        *reasons.entry(u.reason.as_str()).or_insert(0) += 1;
    }
    let mut kinds: BTreeMap<&str, u64> = BTreeMap::new();
    let mut minutes: BTreeMap<&str, u64> = BTreeMap::new();
    for l in &s.care {
        *kinds.entry(l.kind.name()).or_insert(0) += 1;
        *minutes.entry(l.kind.name()).or_insert(0) += u64::from(l.len);
    }
    let dependents: BTreeSet<u32> = s.care.iter().map(|l| l.child).collect();
    let solo_guardian_workers = pop
        .households
        .iter()
        .filter(|h| h.kind == crate::pop::Kind::OneGuardian)
        .filter(|h| h.members.iter().any(|&m| s.plans[m as usize].activity == Activity::Worker))
        .count();
    let female_workers = workers.iter().filter(|w| pop.people[w.0 as usize].sex == Sex::Female).count();
    let st = &s.stats;
    json!({
        "activities": act,
        "workers": workers.len(),
        "workers_share_of_residents": r3(nw / n),
        "workers_target": st.workers_target,
        "female_share_of_workers": r3(female_workers as f64 / nw.max(1.0)),
        "sectors": sectors,
        "roles": roles,
        "shift_kinds": shifts,
        "commute_km": {"median": r3(pct(commute.clone(), 0.5)), "p90": r3(pct(commute.clone(), 0.9)), "max": r3(pct(commute, 1.0))},
        "essential_min_on_shift": essential,
        "essential_absent": st.essential_absent,
        "essential_unmet": st.essential_unmet,
        "required_posts": s.posts.len(),
        "post_shortages": st.shortages,
        "relief_hires": st.substitutes,
        "empty_critical_sites": empty_critical,
        "water_plant": s.water_plant,
        "schools": {
            "campuses": s.campuses.len(),
            "campuses_used": used,
            "campuses_excluded": s.campuses.iter().filter(|c| c.excluded.is_some()).count(),
            "general_campuses": s.campuses.iter().filter(|c| c.general).count(),
            "estimated_size_campuses": s.campuses.iter().filter(|c| c.estimated).count(),
            "seats": s.campuses.iter().map(|c| u64::from(c.seats)).sum::<u64>(),
            "enrolled": s.campuses.iter().map(|c| u64::from(c.enrolled)).sum::<u64>(),
            "fullest_campus_use": r3(s.campuses.iter().filter(|c| c.seats > 0).map(|c| f64::from(c.enrolled) / f64::from(c.seats)).fold(0.0, f64::max)),
            "band_fallbacks": st.band_fallbacks,
            "siblings_split": st.split_siblings,
            "unplaced": s.unplaced.len(),
            "unplaced_reasons": reasons,
            "distance_km": {"median": r3(pct(school_d.clone(), 0.5)), "p90": r3(pct(school_d, 0.9))},
            "nearest_campus_km": {"median": r3(pct(nearest.clone(), 0.5)), "p90": r3(pct(nearest, 0.9))},
        },
        "childcare": {
            "centers": s.centers.len(),
            "centers_used": s.centers.iter().filter(|c| c.enrolled > 0).count(),
            "children": s.centers.iter().map(|c| u64::from(c.enrolled)).sum::<u64>(),
            "staff": roles.get(Role::ChildcareWorker.name()).copied().unwrap_or(0),
        },
        "care": {
            "dependents": dependents.len(),
            "links": s.care.len(),
            "links_by_kind": kinds,
            "hours_by_kind": minutes.iter().map(|(k, m)| (k.to_string(), json!(m / 60))).collect::<BTreeMap<_, _>>(),
            "unresolved_steps": st.unresolved_gaps,
            "one_guardian_homes_with_a_worker": solo_guardian_workers,
            "backups": s.backups.iter().map(|b| b.1).collect::<BTreeSet<_>>().len(),
            "repairs": {
                "school_care": st.repairs_extended,
                "childcare_center": st.repairs_center,
                "shift_swap": st.repairs_swap,
                "neighbor_or_relative": st.repairs_backup,
                "stopped_working": st.repairs_quit,
                "backfilled": st.backfills,
                "backfill_unfilled": st.backfill_unfilled,
            },
        },
        "snapshots": snapshots(world, pop, prof, s),
    })
}

/// Fewest workers on site on each shift (day 7-15, swing 15-23, night 23-7) over the week.
fn min_on_shift(s: &Schedule, b: i32) -> [u32; 3] {
    let mut out = [u32::MAX; 3];
    for d in 0..7u32 {
        // 11:00, 19:00 and 03:00 the next morning
        for (i, m) in [d * DAY + 660, d * DAY + 1140, d * DAY + DAY + 180].into_iter().enumerate() {
            let m = m % super::WEEK;
            let c = s
                .plans
                .iter()
                .filter(|p| {
                    p.job.as_ref().is_some_and(|j| j.site == b) && p.block_at(m).is_some_and(|x| x.doing == Doing::Work)
                })
                .count() as u32;
            out[i] = out[i].min(c);
        }
    }
    out
}

fn hm(m: u32) -> String {
    let m = m % DAY;
    format!("{}:{:02}", m / 60, m % 60)
}

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

fn place_name(world: &World, names: &BTreeMap<i64, String>, b: i32) -> String {
    let t = world.b.r#type.data[b as usize];
    match names.get(&i64::from(b)) {
        Some(n) => format!("{n} ({b})"),
        None => format!("{} {b}", btype_name(t)),
    }
}

fn btype_name(t: i8) -> &'static str {
    [
        "house",
        "apartment",
        "farmhouse",
        "cabin",
        "grocery",
        "store",
        "pharmacy",
        "gun shop",
        "hospital",
        "clinic",
        "school",
        "church",
        "office",
        "factory",
        "depot",
        "sheriff's office",
        "fire station",
        "gas station",
        "restaurant",
        "radio station",
        "motel",
        "nursing home",
        "bunker",
        "shed",
        "dock",
    ]
    .get(t as usize)
    .copied()
    .unwrap_or("building")
}

/// One household's week, readable: who does what where, and who looks after each child.
pub fn describe(world: &World, pop: &Population, s: &Schedule, h: u32) -> String {
    let names: BTreeMap<i64, String> = world.b_names.0.iter().cloned().collect();
    let hh = &pop.households[h as usize];
    let mut out = format!("Household {} ({}, {}):\n", hh.id, hh.kind.name(), place_name(world, &names, hh.home));
    for &m in &hh.members {
        let p = &pop.people[m as usize];
        let plan = &s.plans[m as usize];
        let what = match (&plan.job, plan.activity) {
            (Some(j), _) => {
                let at = match j.place {
                    Place::Building(b) => format!("at {}", place_name(world, &names, b)),
                    Place::Mobile => "on the road".into(),
                    Place::Home => "from home".into(),
                };
                let days: Vec<&str> = (0..7).filter(|d| j.pattern.days & (1 << d) != 0).map(|d| DAYS[d]).collect();
                format!(
                    "{} {at}, {} {}-{}",
                    j.role.name().replace('_', " "),
                    compact_days(&days),
                    hm(u32::from(j.pattern.start)),
                    hm(u32::from(j.pattern.start) + u32::from(j.pattern.len))
                )
            }
            (None, Activity::Student) if plan.school >= 0 => {
                format!("student at {}", place_name(world, &names, plan.school))
            }
            (None, a) => a.name().replace('_', " "),
        };
        let mut extra = vec![];
        for b in &plan.blocks {
            if matches!(b.doing, Doing::ExtendedCare | Doing::Childcare | Doing::College | Doing::Hospital)
                && b.start < DAY as u16
            {
                let at = building_of(b.place, p.home).map(|x| place_name(world, &names, x)).unwrap_or_default();
                extra.push(format!(
                    "{} {}-{} at {at}",
                    b.doing.name().replace('_', " "),
                    hm(u32::from(b.start)),
                    hm(u32::from(b.start) + u32::from(b.len))
                ));
            }
        }
        let handoffs: Vec<String> = plan
            .blocks
            .iter()
            .filter(|b| b.doing == Doing::Handoff)
            .map(|b| {
                format!(
                    "{} {}-{}",
                    DAYS[(u32::from(b.start) / DAY) as usize],
                    hm(u32::from(b.start)),
                    hm(u32::from(b.start) + u32::from(b.len))
                )
            })
            .collect();
        if !handoffs.is_empty() {
            let who = s.backups.iter().find(|x| x.0 == m).map(|x| x.1).unwrap();
            let bp = &pop.people[who as usize];
            extra.push(format!(
                "stays with {} {} ({}, neighbor or relative) {}",
                bp.given,
                bp.family,
                bp.age,
                handoffs.join(", ")
            ));
        }
        // who looks after them: distinct carers with total hours
        let mut carers: BTreeMap<(u32, CareKind), u32> = BTreeMap::new();
        for l in s.care.iter().filter(|l| l.child == m) {
            *carers.entry((l.carer, l.kind)).or_insert(0) += u32::from(l.len);
        }
        let mut top: Vec<((u32, CareKind), u32)> = carers.into_iter().collect();
        top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let care: Vec<String> = top
            .iter()
            .take(4)
            .map(|((c, k), mins)| {
                let cp = &pop.people[*c as usize];
                format!("{} {} ({}) {}h", cp.given, cp.family, k.name(), mins / 60)
            })
            .collect();
        let sex = if p.sex == Sex::Female { "F" } else { "M" };
        out.push_str(&format!("  {} {}, {} {sex}: {what}", p.given, p.family, p.age));
        if !extra.is_empty() {
            out.push_str(&format!("; {}", extra.join("; ")));
        }
        if !care.is_empty() {
            out.push_str(&format!(" | cared for by {}", care.join(", ")));
        }
        out.push('\n');
    }
    let _ = STEP;
    out
}

fn compact_days(d: &[&str]) -> String {
    match d.len() {
        7 => "daily".into(),
        5 if d == ["Mon", "Tue", "Wed", "Thu", "Fri"] => "Mon-Fri".into(),
        6 if d[0] == "Mon" && d[5] == "Sat" => "Mon-Sat".into(),
        _ => d.join("/"),
    }
}
