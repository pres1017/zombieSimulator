//! B3b.2: weekly work, school and care plans. Positive checks on generated counties, the
//! brief's failure cases, and negative controls that corrupt one fact each.

use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::sched::{
    self, care, check, Activity, Block, CareKind, Doing, Pattern, Place, Role, SchedProfile, Schedule, DAY, STEP, WEEK,
};
use sim_core::pop::{self, file, Kind, NameTables, Population, Profile, RelIndex};
use sim_core::state::generated::World;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn world(cfg: &str, sets: &[&str]) -> stage::Stages {
    let sets: Vec<String> = sets.iter().map(|s| s.to_string()).collect();
    stage::run(&root(), Some(Path::new(cfg)), &sets).unwrap()
}

fn people(w: &World, seed: i64, n: i64) -> Population {
    pop::generate(w, &Profile::default(), &NameTables::bundled().unwrap(), seed, n).unwrap()
}

fn small() -> (World, Population, Schedule) {
    let st = world("configs/small.yaml", &[]);
    let p = people(&st.world, 1, 10_000);
    let s = sched::generate(&st.world, &p, &SchedProfile::default(), 1).unwrap();
    (st.world, p, s)
}

fn sound(w: &World, p: &Population, s: &Schedule) {
    let bad = check::violations(w, p, &SchedProfile::default(), s);
    assert!(bad.is_empty(), "{} violations: {:?}", bad.len(), &bad[..bad.len().min(5)]);
    assert_eq!(s.stats.unresolved_gaps, 0);
}

fn has(v: &[String], needle: &str) -> bool {
    v.iter().any(|x| x.contains(needle))
}

#[test]
fn small_county_is_sound_and_follows_the_profile() {
    let (w, p, s) = small();
    sound(&w, &p, &s);
    let workers = s.plans.iter().filter(|x| x.job.is_some()).count();
    assert_eq!(workers, 4200, "42% of 10,000 residents work");
    // preschoolers are never unemployed; only adults work, seek work or care
    for (person, plan) in p.people.iter().zip(&s.plans) {
        if person.age < 5 && !p.households[person.household as usize].communal() {
            assert_eq!(plan.activity, Activity::Preschool);
        }
        if matches!(plan.activity, Activity::Seeking | Activity::Worker | Activity::Carer) {
            assert!(person.age >= 18);
        }
    }
    // the factory share is not the old generator's 76%
    let factory = s.plans.iter().filter(|x| x.job.as_ref().is_some_and(|j| j.role == Role::FactoryWorker)).count();
    assert!((factory as f64) < 0.2 * workers as f64, "factory workers {factory}");
    // legacy columns stay in their frozen types and ranges; -1 never indexes a building
    let (job, shift, work) = s.b1_columns(&p);
    assert!(job.iter().all(|&j| (0..=21).contains(&j)));
    assert!(shift.iter().all(|&x| (-1..=2).contains(&x)));
    assert!(work.iter().all(|&b| b == -1 || (0..w.n_b as i32).contains(&b)));
    // every student is seated or has a recorded reason; every used campus is staffed
    assert!(s.unplaced.is_empty());
    assert!(s.campuses.iter().all(|c| c.enrolled <= c.seats));
    // preschoolers whose adults work have staffed childcare
    assert!(s.centers.iter().map(|c| c.enrolled).sum::<u32>() > 0);
    assert!(s.care.iter().any(|l| l.kind == CareKind::Center));
    let summary = sched::report::summary(&w, &p, &SchedProfile::default(), &s);
    for snap in ["fri_10", "fri_20", "sat_10"] {
        let x = &summary["snapshots"][snap];
        assert_eq!(x["dependents_covered"], x["dependents_needing_an_adult"], "{snap}");
    }
    assert!(summary["empty_critical_sites"].as_array().unwrap().is_empty());
}

#[test]
fn schedules_are_deterministic_seeded_and_ignore_names() {
    let (w, mut p, s) = small();
    let again = sched::generate(&w, &p, &SchedProfile::default(), 1).unwrap();
    assert_eq!(s, again);
    let other = sched::generate(&w, &p, &SchedProfile::default(), 2).unwrap();
    assert_ne!(sched::file::hash(&s), sched::file::hash(&other));
    // names are presentation: renaming people leaves every plan unchanged
    for id in [0u32, 17, 400, 9000] {
        p.rename(id, "María José", "García López", Some("Majo"));
    }
    let renamed = sched::generate(&w, &p, &SchedProfile::default(), 1).unwrap();
    assert_eq!(sched::file::hash(&s), sched::file::hash(&renamed));
}

#[test]
fn file_round_trip_is_exact() {
    let (_, p, s) = small();
    let bytes = file::encode_with(&p, Some(&s), None);
    let (p2, s2) = file::decode_with(bytes.clone()).unwrap();
    assert_eq!(p, p2);
    assert_eq!(Some(&s), s2.as_ref());
    assert_eq!(bytes, file::encode_with(&p2, s2.as_ref(), None));
    // a B3b.1 file has no schedule and still reads
    let (_, none) = file::decode_with(file::encode(&p, None)).unwrap();
    assert!(none.is_none());
}

#[test]
fn no_usable_school_gives_supervised_care_with_a_reason() {
    let st = world("configs/small.yaml", &[]);
    let p = people(&st.world, 1, 10_000);
    let prof = SchedProfile { min_class: 100_000, ..SchedProfile::default() };
    let s = sched::generate(&st.world, &p, &prof, 1).unwrap();
    assert!(s.campuses.iter().all(|c| c.excluded.is_some() && c.enrolled == 0));
    let students = s.plans.iter().filter(|x| x.activity == Activity::Student).count();
    assert_eq!(s.unplaced.len(), students);
    assert!(s.unplaced.iter().all(|u| u.reason == "the map has no usable school"));
    let bad = check::violations(&st.world, &p, &prof, &s);
    assert!(bad.is_empty(), "{:?}", &bad[..bad.len().min(5)]);
    assert_eq!(s.stats.unresolved_gaps, 0);
    // children at home all day need more help than usual
    assert!(s.stats.repairs_quit + s.stats.repairs_backup + s.stats.repairs_swap > 0);
}

#[test]
fn a_tiny_school_beside_a_large_one_is_never_overfilled() {
    let mut st = world("configs/small.yaml", &[]);
    let names: std::collections::BTreeMap<i64, String> = st.world.b_names.0.iter().cloned().collect();
    let b = &mut st.world.b;
    let big = (0..st.world.n_b as usize).find(|&i| b.r#type.data[i] == 10).unwrap();
    let tiny = (big + 1..st.world.n_b as usize).find(|&i| b.r#type.data[i] == 10).unwrap();
    assert_ne!(names.get(&(big as i64)), names.get(&(tiny as i64)));
    // 500 m away: two schools, not one campus
    b.x.data[tiny] = b.x.data[big] + 500.0;
    b.y.data[tiny] = b.y.data[big];
    b.cap.data[tiny] = 16;
    let p = people(&st.world, 1, 10_000);
    let s = sched::generate(&st.world, &p, &SchedProfile::default(), 1).unwrap();
    sound(&st.world, &p, &s);
    let t = s.campuses.iter().find(|c| c.main == tiny as i32).unwrap();
    let g = s.campuses.iter().find(|c| c.main == big as i32).unwrap();
    assert!(t.seats > 0 && t.seats < 16, "tiny campus seats {}", t.seats);
    assert_eq!(t.enrolled, t.seats, "the tiny school fills");
    assert!(t.enrolled <= t.seats && g.enrolled <= g.seats);
    // and it has an adult during class
    assert!(s.plans.iter().any(|x| x.job.as_ref().is_some_and(|j| j.site == tiny as i32 && j.role == Role::Teacher)));
}

#[test]
fn night_shifts_cross_midnight_and_the_week() {
    let (w, p, s) = small();
    let night = Pattern::new(sched::days_off(0), 1380, 480); // Wed-Sun nights 23:00-07:00
    let blocks = night.blocks(Place::Mobile, Doing::Work);
    let sunday = blocks.iter().find(|b| u32::from(b.start) / DAY == 6).unwrap();
    assert!(sunday.covers(120), "Sunday 23:00 runs to Monday 02:00");
    assert!(!sunday.covers(8 * 60));
    // a night worker is away at 03:00 the next morning
    let (id, plan) = s
        .plans
        .iter()
        .enumerate()
        .find(|(_, x)| x.job.as_ref().is_some_and(|j| j.pattern.start == 1380 && j.pattern.days & (1 << 4) != 0))
        .unwrap();
    let sat3 = 5 * DAY + 180;
    assert_ne!(plan.place_at(sat3), Place::Home, "person {id}");
    // no child of a night worker is left with them at 03:00
    for l in s.care.iter().filter(|l| l.carer == id as u32) {
        let end = u32::from(l.start) + u32::from(l.len);
        assert!(!(u32::from(l.start)..end).contains(&sat3) && !(u32::from(l.start)..end).contains(&(sat3 + WEEK)));
    }
    sound(&w, &p, &s);
}

/// A one-guardian home where the guardian works on site and a child under 12 lives, with a
/// coworker (same site and role) on an evening or night shift.
fn solo_worker_with_child(p: &Population, s: &Schedule) -> (u32, u32, u32, u32) {
    let rel = RelIndex::new(p);
    for h in p.households.iter().filter(|h| h.kind == Kind::OneGuardian && h.members.len() == 2) {
        let (g, c) = (h.members[0], h.members[1]);
        let Some(j) = s.plans[g as usize].job.as_ref() else { continue };
        if p.people[c as usize].age >= 12 || j.site < 0 || j.role.supervises() || !sched::responsible_for(&rel, g, c) {
            continue;
        }
        let late = s.plans.iter().position(|x| {
            x.job.as_ref().is_some_and(|k| k.site == j.site && k.role == j.role && k.pattern.start >= 840)
        });
        if let Some(o) = late {
            return (h.id, g, c, o as u32);
        }
    }
    panic!("no solo working guardian with an evening coworker");
}

#[test]
fn a_solo_guardian_moved_to_a_late_shift_still_has_care_for_the_child() {
    let (w, p, mut s) = small();
    let (h, g, c, o) = solo_worker_with_child(&p, &s);
    // the guardian trades shifts with an evening coworker (same site: no overbooking)
    let (pg, po) =
        (s.plans[g as usize].job.as_ref().unwrap().pattern, s.plans[o as usize].job.as_ref().unwrap().pattern);
    s.set_pattern(g, po);
    s.set_pattern(o, pg);
    let rel = RelIndex::new(&p);
    let prof = SchedProfile::default();
    let late = u32::from(po.start) + 120;
    let day = (0..7).find(|d| po.days & (1 << d) != 0).unwrap();
    let minute = day * DAY + late;
    let before = (s.stats.repairs_swap, s.stats.repairs_backup, s.stats.repairs_quit, s.stats.repairs_center);
    care::replan(&w, &p, &rel, &prof, &mut s, &[h, p.people[o as usize].household]);
    let after = (s.stats.repairs_swap, s.stats.repairs_backup, s.stats.repairs_quit, s.stats.repairs_center);
    assert_ne!(before, after, "a repair was needed");
    // during the late shift the child has an adult in the same place
    if sched::needs_supervision(&prof, p.people[c as usize].age, minute) {
        let at = |l: &&sched::CareLink| (u32::from(l.start)..u32::from(l.start) + u32::from(l.len)).contains(&minute);
        assert!(s.care.iter().filter(|l| l.child == c).any(|l| at(&l)), "child {c} has a carer at {minute}");
    }
    sound(&w, &p, &s);
}

#[test]
fn a_carer_in_hospital_is_replaced_and_children_stay_covered() {
    let (w, p, mut s) = small();
    let rel = RelIndex::new(&p);
    // a preschooler looked after at home by an adult who does not work outside
    let (carer, child) = s
        .care
        .iter()
        .filter(|l| l.kind == CareKind::Household && p.people[l.child as usize].age < 5)
        .map(|l| (l.carer, l.child))
        .find(|&(a, _)| s.plans[a as usize].job.is_none() && s.plans[a as usize].activity != Activity::Retired)
        .unwrap();
    let hosp = sched::sites::poi(&w, "hospital").unwrap();
    care::hospitalize(&w, &p, &rel, &SchedProfile::default(), &mut s, carer, hosp, 0, WEEK as u16);
    assert_eq!(s.plans[carer as usize].place_at(4 * DAY + 600), Place::Building(hosp));
    assert!(s.care.iter().all(|l| l.carer != carer), "the patient cares for nobody");
    assert!(s.care.iter().any(|l| l.child == child));
    sound(&w, &p, &s);
    // a childcare worker in hospital: the center keeps enough staff (one spare per shift)
    let staff = s.plans.iter().position(|x| x.job.as_ref().is_some_and(|j| j.role == Role::ChildcareWorker)).unwrap();
    care::hospitalize(&w, &p, &rel, &SchedProfile::default(), &mut s, staff as u32, hosp, 0, WEEK as u16);
    sound(&w, &p, &s);
    assert_eq!(s.overrides.len(), 2);
}

#[test]
fn an_absent_essential_site_is_reported_not_invented() {
    let mut st = world("configs/small.yaml", &[]);
    let hosp = sched::sites::poi(&st.world, "hospital").unwrap();
    st.world.pois.0.retain(|(k, _)| k != "hospital");
    let p = people(&st.world, 1, 10_000);
    let s = sched::generate(&st.world, &p, &SchedProfile::default(), 1).unwrap();
    sound(&st.world, &p, &s);
    assert!(has(&s.stats.essential_absent, "hospital"));
    // the building still employs people as an ordinary health site, but no essential post
    // is reserved for it, and no -1 is ever used as a building
    let (_, _, work) = s.b1_columns(&p);
    assert!(work.iter().all(|&b| b >= -1));
    let summary = sched::report::summary(&st.world, &p, &SchedProfile::default(), &s);
    assert!(summary["essential_min_on_shift"].get("hospital").is_none());
    let _ = hosp;
    // East Navarro has no nursing home, radio station or depot
    let east = world("configs/navarro_east.yaml", &[]);
    let pe = people(&east.world, 1, 8922);
    let se = sched::generate(&east.world, &pe, &SchedProfile::default(), 1).unwrap();
    sound(&east.world, &pe, &se);
    for k in ["nursing_home", "radio_station", "depot"] {
        assert!(has(&se.stats.essential_absent, k), "{k}");
    }
}

#[test]
fn negative_controls_each_fire() {
    let (w, p, s) = small();
    let prof = SchedProfile::default();
    let fires = |s: &Schedule, needle: &str| {
        let v = check::violations(&w, &p, &prof, s);
        assert!(has(&v, needle), "expected {needle:?}, got {:?}", &v[..v.len().min(3)]);
    };
    let worker = s.plans.iter().position(|x| x.job.as_ref().is_some_and(|j| j.site >= 0)).unwrap();
    let student = s.plans.iter().position(|x| x.school >= 0).unwrap();
    let toddler = s.plans.iter().position(|x| x.activity == Activity::Preschool).unwrap();
    // a preschooler labeled as seeking work
    let mut x = s.clone();
    x.plans[toddler].activity = Activity::Seeking;
    fires(&x, "activity seeking_work");
    // a job whose building index is -1
    let mut x = s.clone();
    x.plans[worker].job.as_mut().unwrap().site = -1;
    fires(&x, "works in building");
    // a factory worker in a school
    let mut x = s.clone();
    let j = x.plans[worker].job.as_mut().unwrap();
    let school = s.campuses[0].main;
    j.role = Role::FactoryWorker;
    j.site = school;
    j.place = Place::Building(school);
    let pat = j.pattern;
    x.set_pattern(worker as u32, pat);
    fires(&x, "factory_worker in a building of type 10");
    // a student at a building that is no campus
    let mut x = s.clone();
    x.plans[student].school = s.plans[worker].job.as_ref().unwrap().site;
    fires(&x, "is not a campus");
    // an overbooked campus
    let mut x = s.clone();
    x.campuses[0].seats = x.campuses[0].enrolled - 1;
    fires(&x, "seats");
    // overlapping blocks
    let mut x = s.clone();
    let b = x.plans[student].blocks[0];
    x.plans[student].blocks.push(Block { start: b.start + 30, ..b });
    fires(&x, "overlapping blocks");
    // a care link whose carer is somewhere else
    let mut x = s.clone();
    let l = x.care.iter_mut().find(|l| l.kind == CareKind::Household).unwrap();
    l.carer = worker as u32;
    let _ = l;
    fires(&x, "not at the same place");
    // a care gap: a child's link removed
    let mut x = s.clone();
    let child = x.care[0].child;
    x.care.retain(|l| l.child != child);
    fires(&x, "without a responsible adult");
    // a care link by a minor
    let mut x = s.clone();
    x.care[0].carer = x.care[0].child;
    fires(&x, "carer is not an adult");
    let _ = STEP;
}

#[test]
fn an_imported_roster_without_relationships_is_refused() {
    let (w, p, _) = small();
    let (f, l, a, m, hh, home, mem) = p.b1_columns();
    let imported = Population::from_b1(&f, &l, &a, &m, &hh, &home, &mem).unwrap();
    let e = sched::generate(&w, &imported, &SchedProfile::default(), 1).unwrap_err();
    assert!(e.to_string().contains("known relationships"));
}

#[test]
fn profile_overrides_apply_and_unknown_settings_fail() {
    let st = world("configs/small.yaml", &["schedule.employed_share=0.3", "water.operators=9"]);
    let prof = SchedProfile::from_config(&st.config_after).unwrap();
    assert_eq!(prof.employed_share, 0.3);
    assert_eq!(prof.water_operators, 9);
    let p = people(&st.world, 1, 10_000);
    let s = sched::generate(&st.world, &p, &prof, 1).unwrap();
    assert_eq!(s.plans.iter().filter(|x| x.job.is_some()).count(), 3000);
    assert_eq!(s.plans.iter().filter(|x| x.job.as_ref().is_some_and(|j| j.role == Role::WaterOperator)).count(), 9);
    let st = world("configs/small.yaml", &["schedule.no_such_thing=1"]);
    assert!(SchedProfile::from_config(&st.config_after).is_err());
    let st = world("configs/small.yaml", &["schedule.employed_share=1.5"]);
    assert!(SchedProfile::from_config(&st.config_after).is_err());
}
