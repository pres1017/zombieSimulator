//! Integrity checks for a schedule. Every generated schedule must pass; tests corrupt one fact
//! at a time to prove each check fires.

use std::collections::BTreeMap;

use super::{btype, building_of, Activity, Block, Doing, Place, Role, SchedProfile, Schedule, STEP, STEPS};
use crate::pop::{Population, ADULT_AGE};
use crate::state::generated::World;

/// Building types a role may work in (None: mobile or remote only).
fn role_types(r: Role) -> &'static [i8] {
    use btype::*;
    match r {
        Role::FactoryWorker => &[FACTORY],
        Role::RetailClerk => &[GROCERY, STORE, GUNSHOP, GAS, PHARMACY],
        Role::GunShopOwner => &[GUNSHOP],
        Role::Teacher | Role::SchoolStaff => &[SCHOOL],
        Role::CollegeStaff => &[SCHOOL],
        Role::ChildcareWorker => &[CHURCH],
        Role::Doctor | Role::Nurse => &[HOSPITAL, CLINIC, NURSING],
        Role::HospitalStaff => &[HOSPITAL],
        Role::ClinicStaff => &[CLINIC, OFFICE],
        Role::CareAide => &[NURSING],
        Role::Pharmacist => &[PHARMACY],
        Role::Farmer | Role::FarmHand => &[FARMHOUSE],
        Role::Deputy => &[SHERIFF],
        Role::Firefighter => &[FIRE],
        Role::RadioStaff => &[RADIO],
        Role::WaterOperator => &[
            FACTORY, OFFICE, STORE, HOUSE, APARTMENT, FARMHOUSE, CABIN, GROCERY, PHARMACY, GUNSHOP, HOSPITAL, CLINIC,
            SCHOOL, CHURCH, DEPOT, SHERIFF, FIRE, GAS, RESTAURANT, RADIO, MOTEL, NURSING,
        ],
        Role::DepotWorker => &[DEPOT],
        Role::OfficeWorker => &[OFFICE],
        Role::ChurchStaff => &[CHURCH],
        Role::FoodService => &[RESTAURANT],
        Role::Hospitality => &[MOTEL],
        Role::HomeCareAide | Role::PublicWorks | Role::Trucker | Role::Tradesperson | Role::Remote => &[],
        Role::Mechanic => &[GAS],
    }
}

fn overlap(a: &Block, b: &Block) -> bool {
    a.overlaps(b)
}

/// Every violation found, in words (empty when the schedule is sound).
pub fn violations(world: &World, pop: &Population, prof: &SchedProfile, s: &Schedule) -> Vec<String> {
    let mut v = vec![];
    let n = pop.n();
    if s.plans.len() != n {
        v.push(format!("{} plans for {n} residents", s.plans.len()));
        return v;
    }
    let nb = world.n_b as i32;
    let btype_of = |b: i32| world.b.r#type.data[b as usize];
    let campus_of: BTreeMap<i32, usize> = s.campuses.iter().enumerate().map(|(i, c)| (c.main, i)).collect();
    let mut enrolled = vec![0u32; s.campuses.len()];
    for (id, (p, plan)) in pop.people.iter().zip(&s.plans).enumerate() {
        let communal = pop.households[p.household as usize].communal();
        let ok_age = match plan.activity {
            Activity::Resident => communal,
            Activity::Preschool => !communal && p.age < 5,
            Activity::Student => !communal && (5..=ADULT_AGE).contains(&p.age),
            _ => !communal && p.age >= ADULT_AGE,
        };
        if !ok_age {
            v.push(format!("person {id}: activity {} at age {}", plan.activity.name(), p.age));
        }
        if (plan.activity == Activity::Worker) != plan.job.is_some() {
            v.push(format!(
                "person {id}: activity {} with job {:?}",
                plan.activity.name(),
                plan.job.as_ref().map(|j| j.role)
            ));
        }
        if let Some(j) = &plan.job {
            let (lo, hi) = j.role.ages();
            if !(lo..=hi).contains(&p.age) {
                v.push(format!("person {id}: {} at age {}", j.role.name(), p.age));
            }
            match j.place {
                Place::Building(b) => {
                    if b != j.site || b < 0 || b >= nb {
                        v.push(format!("person {id}: works in building {b}, site {}", j.site));
                    } else if !role_types(j.role).contains(&btype_of(b)) {
                        v.push(format!("person {id}: {} in a building of type {}", j.role.name(), btype_of(b)));
                    }
                }
                _ => {
                    if j.site != -1 {
                        v.push(format!("person {id}: mobile or remote work with site {}", j.site));
                    }
                }
            }
            // the job's pattern, less any shift that touches a hospital stay (the stay wins)
            let stays: Vec<Block> = plan.blocks.iter().copied().filter(|b| b.doing == Doing::Hospital).collect();
            let mut want: Vec<Block> = j
                .pattern
                .blocks(j.place, Doing::Work)
                .into_iter()
                .filter(|w| stays.iter().all(|h| !w.overlaps(h)))
                .collect();
            want.sort();
            let have: Vec<Block> = plan.blocks.iter().copied().filter(|b| b.doing == Doing::Work).collect();
            if have != want {
                v.push(format!("person {id}: work blocks differ from the job's pattern"));
            }
        } else if plan.blocks.iter().any(|b| b.doing == Doing::Work) {
            v.push(format!("person {id}: work blocks without a job"));
        }
        for (i, a) in plan.blocks.iter().enumerate() {
            if a.len == 0 || u32::from(a.start) >= super::WEEK {
                v.push(format!("person {id}: empty or out-of-week block"));
            }
            if let Place::Building(b) = a.place {
                if b < 0 || b >= nb {
                    v.push(format!("person {id}: block in building {b}"));
                }
            }
            for b in &plan.blocks[i + 1..] {
                if overlap(a, b) {
                    v.push(format!("person {id}: overlapping blocks at {} and {}", a.start, b.start));
                }
            }
        }
        if plan.activity == Activity::Student {
            if plan.school >= 0 {
                match campus_of.get(&plan.school) {
                    Some(&c) => enrolled[c] += 1,
                    None => v.push(format!("person {id}: school {} is not a campus", plan.school)),
                }
            } else if !s.unplaced.iter().any(|u| u.person == id as u32) {
                v.push(format!("person {id}: student without a school or a recorded reason"));
            }
        } else if plan.school >= 0 {
            v.push(format!("person {id}: school {} but activity {}", plan.school, plan.activity.name()));
        }
    }
    for (c, cp) in s.campuses.iter().enumerate() {
        if enrolled[c] != cp.enrolled {
            v.push(format!("campus {}: {} students, {} recorded", cp.main, enrolled[c], cp.enrolled));
        }
        if enrolled[c] > cp.seats {
            v.push(format!("campus {}: {} students for {} seats", cp.main, enrolled[c], cp.seats));
        }
    }
    // concurrency: workers on site, campus occupancy, centers
    let mut occ: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
    let mut kids: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
    let mut units: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
    let mut staff: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
    for (id, plan) in s.plans.iter().enumerate() {
        for b in &plan.blocks {
            let Place::Building(site) = b.place else { continue };
            let add = |m: &mut BTreeMap<i32, Vec<u32>>, x: u32| {
                let o = m.entry(site).or_insert_with(|| vec![0; STEPS]);
                for k in b.steps() {
                    o[k] += x;
                }
            };
            match b.doing {
                Doing::Work => {
                    add(&mut occ, 1);
                    if plan.job.as_ref().is_some_and(|j| j.role.supervises()) {
                        add(&mut staff, 1);
                    }
                }
                Doing::School | Doing::ExtendedCare => add(&mut kids, 1),
                Doing::Childcare => {
                    add(&mut kids, 1);
                    add(&mut units, super::work::care_units(prof, pop.people[id].age));
                }
                _ => {}
            }
        }
    }
    let essential: std::collections::BTreeSet<i32> =
        ["hospital", "nursing_home", "sheriff", "fire_station", "radio_station", "depot", "main_pharmacy", "gunshop"]
            .iter()
            .filter_map(|k| super::sites::poi(world, k))
            .chain(std::iter::once(s.water_plant))
            .collect();
    let campus_main: std::collections::BTreeSet<i32> = s.campuses.iter().map(|c| c.main).collect();
    let center_seats: BTreeMap<i32, u32> = s.centers.iter().map(|c| (c.building, c.seats)).collect();
    for (&site, o) in &occ {
        let t = btype_of(site);
        let cap = world.b.cap.data[site as usize].max(0) as f64;
        let limit = if campus_main.contains(&site) || center_seats.contains_key(&site) {
            continue;
        } else if t == btype::SCHOOL {
            ((0.3 * cap).floor() as u32).max(1)
        } else {
            ((prof.onsite_share.get(t as usize).copied().unwrap_or(0.0) * cap).floor() as u32).max(1)
        };
        let peak = *o.iter().max().unwrap();
        if peak > limit && !essential.contains(&site) {
            v.push(format!("building {site}: {peak} workers on site at once, limit {limit}"));
        }
    }
    for c in &s.campuses {
        let proxy = c.seats + c.staff_space;
        let k = kids.get(&c.main);
        let w = occ.get(&c.main);
        let st = staff.get(&c.main);
        for step in 0..STEPS {
            let kk = k.map_or(0, |x| x[step]);
            let ww = w.map_or(0, |x| x[step]);
            if kk + ww > proxy {
                v.push(format!("campus {}: {} people at step {step}, room for {proxy}", c.main, kk + ww));
                break;
            }
            let ss = st.map_or(0, |x| x[step]);
            if kk > 0 && ss * prof.class_size < kk {
                v.push(format!("campus {}: {kk} students and {ss} staff at step {step}", c.main));
                break;
            }
        }
    }
    for c in &s.centers {
        let k = kids.get(&c.building);
        let u = units.get(&c.building);
        let st = staff.get(&c.building);
        for step in 0..STEPS {
            let kk = k.map_or(0, |x| x[step]);
            if kk > c.seats {
                v.push(format!("center {}: {kk} children for {} seats", c.building, c.seats));
                break;
            }
            let need = u.map_or(0, |x| x[step]);
            let have = st.map_or(0, |x| x[step]) * 1000;
            if need > have {
                v.push(format!("center {}: staff for {have} care units, {need} needed at step {step}", c.building));
                break;
            }
        }
    }
    // care links: carer and child at the same place for every step of the link
    let at = |id: u32, minute: u32| -> (Option<i32>, Option<Doing>) {
        let p = &pop.people[id as usize];
        let plan = &s.plans[id as usize];
        match plan.block_at(minute) {
            Some(b) => (building_of(b.place, p.home), Some(b.doing)),
            None => (Some(p.home), None),
        }
    };
    let mut covered: BTreeMap<u32, Vec<bool>> = BTreeMap::new();
    for l in &s.care {
        if pop.people[l.carer as usize].age < ADULT_AGE || l.carer == l.child {
            v.push(format!("care link {} <- {}: carer is not an adult", l.child, l.carer));
            continue;
        }
        let cov = covered.entry(l.child).or_insert_with(|| vec![false; STEPS]);
        let mut k = u32::from(l.start);
        while k < u32::from(l.start) + u32::from(l.len) {
            let m = k % super::WEEK;
            cov[(m / STEP) as usize] = true;
            let (cb, _) = at(l.child, m);
            let (ab, ad) = at(l.carer, m);
            if cb != Some(l.building) || ab != Some(l.building) || ad.is_some_and(|d| d != Doing::Work) {
                v.push(format!("care link {} <- {} at minute {m}: not at the same place", l.child, l.carer));
                break;
            }
            k += STEP;
        }
    }
    // required posts: every post below its minimum is reported, and nothing else is
    let short = super::care::shortages(s);
    if short != s.stats.shortages {
        v.push(format!("required posts: {} short, {} reported", short.len(), s.stats.shortages.len()));
    }
    for p in &pop.people {
        if pop.households[p.household as usize].communal() || p.age >= prof.supervise_nights_below {
            continue;
        }
        let cov = covered.get(&p.id);
        let missing = (0..STEPS)
            .filter(|&k| super::needs_supervision(prof, p.age, k as u32 * STEP) && !cov.is_some_and(|c| c[k]))
            .count();
        if missing > 0 {
            v.push(format!("child {}: {missing} steps without a responsible adult", p.id));
        }
    }
    v
}
