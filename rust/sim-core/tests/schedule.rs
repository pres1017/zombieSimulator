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

// ---- review of PR #9: hospital stays, relief, backups -------------------------------------

/// No plan has two blocks at the same minute, and nobody works during their own hospital stay.
fn no_overlap_no_patient_work(s: &Schedule) {
    for (id, plan) in s.plans.iter().enumerate() {
        for (i, a) in plan.blocks.iter().enumerate() {
            for b in &plan.blocks[i + 1..] {
                assert!(!a.overlaps(b), "person {id}: {a:?} overlaps {b:?}");
            }
        }
        let stays: Vec<&Block> = plan.blocks.iter().filter(|b| b.doing == Doing::Hospital).collect();
        for w in plan.blocks.iter().filter(|b| b.doing == Doing::Work) {
            assert!(stays.iter().all(|h| !w.overlaps(h)), "person {id} works during a hospital stay");
        }
    }
}

fn link_at(s: &Schedule, child: u32, minute: u32) -> Option<sched::CareLink> {
    s.care.iter().copied().find(|l| l.child == child && (minute + WEEK - u32::from(l.start)) % WEEK < u32::from(l.len))
}

fn has_dependents(p: &Population, h: u32) -> bool {
    p.households[h as usize].members.iter().any(|&m| p.people[m as usize].age < 16)
}

#[test]
fn a_swap_never_puts_a_patient_back_on_duty() {
    let (w, p, mut s) = small();
    let rel = RelIndex::new(&p);
    let prof = SchedProfile::default();
    let hosp = sched::sites::poi(&w, "hospital").unwrap();
    // a solo guardian of a child under 12 at the smallest site (and role) that also has an
    // evening coworker
    let mut pick: Option<(usize, u32, u32, u32, Vec<u32>)> = None;
    for h in p.households.iter().filter(|h| h.kind == Kind::OneGuardian && h.members.len() == 2) {
        let (g, c) = (h.members[0], h.members[1]);
        let Some(j) = s.plans[g as usize].job.as_ref() else { continue };
        if p.people[c as usize].age >= 12 || j.site < 0 || j.role.supervises() || !sched::responsible_for(&rel, g, c) {
            continue;
        }
        let group: Vec<u32> = (0..s.plans.len() as u32)
            .filter(|&x| {
                x != g && s.plans[x as usize].job.as_ref().is_some_and(|k| k.site == j.site && k.role == j.role)
            })
            .collect();
        let late = group.iter().copied().find(|&x| {
            let k = s.plans[x as usize].job.as_ref().unwrap();
            k.pattern.start >= 840 && k.pattern != j.pattern && !has_dependents(&p, p.people[x as usize].household)
        });
        if let Some(o) = late {
            if pick.as_ref().is_none_or(|x| group.len() < x.0) {
                pick = Some((group.len(), h.id, g, o, group));
            }
        }
    }
    let (_, h, g, o, group) = pick.expect("a solo guardian with an evening coworker");
    // the guardian takes the evening shift, the coworker the guardian's day shift
    let (pg, po) =
        (s.plans[g as usize].job.as_ref().unwrap().pattern, s.plans[o as usize].job.as_ref().unwrap().pattern);
    s.set_pattern(g, po);
    s.set_pattern(o, pg);
    care::replan(&w, &p, &rel, &prof, &mut s, &[h, p.people[o as usize].household]);
    sound(&w, &p, &s);
    // now every coworker is in hospital all week: none of them can swap back
    for &x in &group {
        care::hospitalize(&w, &p, &rel, &prof, &mut s, x, hosp, 0, WEEK as u16);
    }
    s.set_pattern(g, po);
    care::replan(&w, &p, &rel, &prof, &mut s, &[h]);
    for &x in &group {
        assert!(!s.plans[x as usize].blocks.iter().any(|b| b.doing == Doing::Work), "patient {x} back on duty");
    }
    no_overlap_no_patient_work(&s);
    sound(&w, &p, &s);
}

#[test]
fn a_hospitalized_jobseeker_is_never_hired_as_backfill() {
    let (w, p, mut s) = small();
    let rel = RelIndex::new(&p);
    let hosp = sched::sites::poi(&w, "hospital").unwrap();
    // a solo guardian on the road (no coworkers to swap with) with a child under 12
    let (h, g, c) = p
        .households
        .iter()
        .filter(|h| h.kind == Kind::OneGuardian && h.members.len() == 2)
        .find_map(|h| {
            let (g, c) = (h.members[0], h.members[1]);
            let j = s.plans[g as usize].job.as_ref()?;
            (j.place == Place::Mobile && p.people[c as usize].age < 12 && sched::responsible_for(&rel, g, c))
                .then_some((h.id, g, c))
        })
        .expect("a solo guardian with a mobile job");
    let role = s.plans[g as usize].job.as_ref().unwrap().role;
    let (lo, hi) = role.ages();
    // the first jobseekers backfill would try are all in hospital this week
    let mut seekers: Vec<u32> = p
        .people
        .iter()
        .filter(|x| {
            x.household != h
                && (lo..=hi.min(64)).contains(&x.age)
                && s.plans[x.id as usize].activity == Activity::Seeking
                && !has_dependents(&p, x.household)
        })
        .map(|x| x.id)
        .collect();
    seekers.truncate(5);
    assert!(!seekers.is_empty());
    let prof = SchedProfile { backup_reach_m: 0.0, ..SchedProfile::default() };
    for &x in &seekers {
        care::hospitalize(&w, &p, &rel, &prof, &mut s, x, hosp, 0, WEEK as u16);
    }
    // nights on the road: no center is open, no coworker, no backup in reach: the guardian quits
    let quits = (s.stats.repairs_quit, s.stats.backfills);
    s.set_pattern(g, Pattern::new(0b111_1111, 1380, 480));
    care::replan(&w, &p, &rel, &prof, &mut s, &[h]);
    assert_eq!(s.stats.repairs_quit, quits.0 + 1, "the guardian stops working");
    assert_eq!(s.stats.backfills, quits.1 + 1, "the job is backfilled");
    assert!(s.plans[g as usize].job.is_none());
    let new = s
        .plans
        .iter()
        .position(|x| {
            x.job.as_ref().is_some_and(|j| j.role == role && j.pattern.start == 1380 && j.pattern.days == 0x7f)
        })
        .unwrap() as u32;
    assert!(!seekers.contains(&new), "a patient was hired");
    for &x in &seekers {
        assert!(s.plans[x as usize].job.is_none(), "patient {x} has a job");
    }
    assert!(link_at(&s, c, 2 * DAY + 120).is_some(), "the child has an adult on Wednesday night");
    no_overlap_no_patient_work(&s);
    sound(&w, &p, &s);
}

/// The gun shop owner who alone covers `day`, in a household without dependents.
fn gun_shop_owner(p: &Population, s: &Schedule, shop: i32) -> (u32, u32) {
    let owners: Vec<u32> = (0..s.plans.len() as u32)
        .filter(|&x| s.plans[x as usize].job.as_ref().is_some_and(|j| j.role == Role::GunShopOwner && j.site == shop))
        .collect();
    for d in 0..7u32 {
        let on: Vec<u32> = owners
            .iter()
            .copied()
            .filter(|&x| s.plans[x as usize].job.as_ref().unwrap().pattern.days & (1 << d) != 0)
            .collect();
        if on.len() == 1 && !has_dependents(p, p.people[on[0] as usize].household) {
            return (on[0], d);
        }
    }
    panic!("no day with a single gun shop owner");
}

fn on_duty(s: &Schedule, site: i32, role: Role, minute: u32) -> Vec<u32> {
    (0..s.plans.len() as u32)
        .filter(|&x| {
            let pl = &s.plans[x as usize];
            pl.job.as_ref().is_some_and(|j| j.role == role && j.site == site)
                && pl.block_at(minute).is_some_and(|b| b.doing == Doing::Work && b.place == Place::Building(site))
        })
        .collect()
}

#[test]
fn a_hospitalized_gun_shop_owner_gets_relief_or_is_reported() {
    let (w, p, s0) = small();
    let rel = RelIndex::new(&p);
    let prof = SchedProfile::default();
    let hosp = sched::sites::poi(&w, "hospital").unwrap();
    let shop = sched::sites::poi(&w, "gunshop").unwrap();
    assert!(s0.stats.shortages.is_empty(), "{:?}", s0.stats.shortages);
    let (o, d) = gun_shop_owner(&p, &s0, shop);
    let noon = d * DAY + 720;
    assert_eq!(on_duty(&s0, shop, Role::GunShopOwner, noon), vec![o]);

    // with someone eligible: a relief owner covers exactly the missed shift
    let mut s = s0.clone();
    care::hospitalize(&w, &p, &rel, &prof, &mut s, o, hosp, (d * DAY) as u16, DAY as u16);
    let on = on_duty(&s, shop, Role::GunShopOwner, noon);
    assert_eq!(on.len(), 1);
    assert_ne!(on[0], o, "the patient is not at the shop");
    assert_eq!(s.plans[o as usize].place_at(noon), Place::Building(hosp));
    assert_eq!(s.stats.substitutes, s0.stats.substitutes + 1);
    let relief = s.plans[on[0] as usize].job.as_ref().unwrap();
    assert_eq!(relief.pattern, Pattern::new(1 << d, 540, 480));
    assert!(s.stats.shortages.is_empty(), "{:?}", s.stats.shortages);
    no_overlap_no_patient_work(&s);
    sound(&w, &p, &s);

    // with nobody eligible (everyone without a job is now a carer): the shortage is reported
    let mut s = s0.clone();
    for plan in s.plans.iter_mut() {
        if matches!(plan.activity, Activity::Seeking | Activity::NotWorking | Activity::Retired) {
            plan.activity = Activity::Carer;
        }
    }
    care::hospitalize(&w, &p, &rel, &prof, &mut s, o, hosp, (d * DAY) as u16, DAY as u16);
    assert!(on_duty(&s, shop, Role::GunShopOwner, noon).is_empty());
    assert_eq!(s.stats.shortages.len(), 1, "{:?}", s.stats.shortages);
    assert!(has(&s.stats.shortages, "gunshop") && has(&s.stats.shortages, "gun_shop_owner"));
    no_overlap_no_patient_work(&s);
    sound(&w, &p, &s);
    // negative control: an unreported shortage is a violation
    s.stats.shortages.clear();
    assert!(has(&check::violations(&w, &p, &prof, &s), "required posts"));
}

#[test]
fn a_child_in_hospital_is_looked_after_there_and_the_stay_wins() {
    let (w, p, mut s) = small();
    let rel = RelIndex::new(&p);
    let prof = SchedProfile::default();
    let hosp = sched::sites::poi(&w, "hospital").unwrap();
    let medic = |s: &Schedule, x: u32| {
        s.plans[x as usize].job.as_ref().is_some_and(|j| matches!(j.role, Role::Doctor | Role::Nurse) && j.site == hosp)
    };
    // a 3-year-old in childcare on Monday morning: in hospital Monday 10:00-11:00
    let c = (0..s.plans.len() as u32)
        .find(|&x| {
            p.people[x as usize].age == 3
                && s.plans[x as usize].block_at(570).is_some_and(|b| b.doing == Doing::Childcare)
                && s.plans[x as usize].block_at(675).is_some_and(|b| b.doing == Doing::Childcare)
        })
        .expect("a 3-year-old in childcare on Monday");
    care::hospitalize(&w, &p, &rel, &prof, &mut s, c, hosp, 600, 60);
    let plan = &s.plans[c as usize];
    assert_eq!(plan.block_at(599).unwrap().doing, Doing::Childcare, "before the stay");
    assert_eq!(plan.block_at(600).unwrap().doing, Doing::Hospital);
    assert_eq!(plan.block_at(659).unwrap().doing, Doing::Hospital);
    assert_eq!(plan.block_at(660).unwrap().doing, Doing::Childcare, "after the stay");
    for m in [600, 630, 645] {
        let l = link_at(&s, c, m).expect("a carer in hospital");
        assert_eq!((l.kind, l.building), (CareKind::Hospital, hosp));
        assert!(medic(&s, l.carer));
    }
    assert_eq!(link_at(&s, c, 595).unwrap().kind, CareKind::Center);
    assert_eq!(link_at(&s, c, 660).unwrap().kind, CareKind::Center);
    // a child at home overnight, in hospital Sunday 23:00 to Monday 01:00 (across midnight)
    let k = (0..s.plans.len() as u32)
        .find(|&x| {
            p.people[x as usize].age < 12
                && x != c
                && s.plans[x as usize].block_at(WEEK - 120).is_none()
                && s.plans[x as usize].block_at(90).is_none()
        })
        .unwrap();
    care::hospitalize(&w, &p, &rel, &prof, &mut s, k, hosp, (WEEK - 60) as u16, 120);
    for m in [WEEK - 60, WEEK - 15, 0, 45] {
        let l = link_at(&s, k, m).expect("a carer across midnight");
        assert_eq!((l.kind, l.building), (CareKind::Hospital, hosp), "minute {m}");
        assert!(medic(&s, l.carer));
    }
    assert_eq!(link_at(&s, k, WEEK - 75).unwrap().kind, CareKind::Household);
    assert_eq!(link_at(&s, k, 60).unwrap().kind, CareKind::Household);
    no_overlap_no_patient_work(&s);
    sound(&w, &p, &s);

    // a stay somewhere with no doctor or nurse on duty is reported, never covered by a handoff
    let church = s.centers[0].building;
    let mut s2 = s.clone();
    care::hospitalize(&w, &p, &rel, &prof, &mut s2, c, church, 2 * DAY as u16 + 1320, 60);
    assert!(s2.stats.unresolved_gaps > 0);
    assert!(has(&check::violations(&w, &p, &prof, &s2), &format!("child {c}:")));
    no_overlap_no_patient_work(&s2);
}

#[test]
fn a_backup_working_from_home_is_checked_by_the_same_rule() {
    let (w, p, mut s) = small();
    let rel = RelIndex::new(&p);
    let hosp = sched::sites::poi(&w, "hospital").unwrap();
    let bxy = |b: i32| (f64::from(w.b.x.data[b as usize]), f64::from(w.b.y.data[b as usize]));
    // a solo guardian with a child aged 5-11 whose nearest adult neighbor works remotely
    let mut found = None;
    for h in p.households.iter().filter(|h| h.kind == Kind::OneGuardian && h.members.len() == 2) {
        let (g, c) = (h.members[0], h.members[1]);
        if !(5..12).contains(&p.people[c as usize].age) || !sched::responsible_for(&rel, g, c) {
            continue;
        }
        let (hx, hy) = bxy(h.home);
        let mut near: Vec<(f64, u32)> = p
            .people
            .iter()
            .filter(|x| x.age >= 21 && x.household != h.id && !p.households[x.household as usize].communal())
            .map(|x| {
                let (x2, y2) = bxy(x.home);
                (((x2 - hx).powi(2) + (y2 - hy).powi(2)).sqrt(), x.id)
            })
            .collect();
        near.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let (d1, r) = near[0];
        let remote = s.plans[r as usize].job.as_ref().is_some_and(|j| j.place == Place::Home);
        if remote && near[1].0 > d1 + 50.0 && !has_dependents(&p, p.people[r as usize].household) {
            found = Some((h.id, g, c, r, (d1 + near[1].0) / 2.0));
            break;
        }
    }
    let (_, g, c, r, reach) = found.expect("a household whose nearest neighbor works remotely");
    // the neighbor works from home on Saturday too; the guardian is in hospital Saturday 9-17
    s.set_pattern(r, Pattern::new(0b111_1111, 540, 480));
    let prof = SchedProfile { backup_reach_m: reach, ..SchedProfile::default() };
    let sat = 5 * DAY;
    care::hospitalize(&w, &p, &rel, &prof, &mut s, g, hosp, (sat + 540) as u16, 480);
    let l = link_at(&s, c, sat + 600).expect("the child has a carer on Saturday");
    assert!(p.people[l.carer as usize].age >= 18 && l.carer != g);
    assert_eq!(
        Some(l.building),
        sched::building_of(s.plans[c as usize].place_at(sat + 600), p.people[c as usize].home)
    );
    // the only adult in reach works from home then: a valid backup for a school-age child
    assert_eq!((l.kind, l.carer), (CareKind::Backup, r));
    assert_eq!(s.plans[r as usize].block_at(sat + 600).map(|b| (b.doing, b.place)), Some((Doing::Work, Place::Home)));
    assert!(s.backups.contains(&(c, r)));
    no_overlap_no_patient_work(&s);
    sound(&w, &p, &s);
}

// ---- re-review of PR #9: center ratio by time of day, backups and swaps -------------------

/// Care units in use and staff on duty at a center, step by step: always within ratio.
fn center_within_ratio(p: &Population, s: &Schedule, center: i32) {
    let prof = SchedProfile::default();
    for step in 0..sched::STEPS {
        let m = step as u32 * STEP;
        let units: u32 = (0..s.plans.len())
            .filter(|&x| {
                s.plans[x]
                    .block_at(m)
                    .is_some_and(|b| b.doing == Doing::Childcare && b.place == Place::Building(center))
            })
            .map(|x| sched::work::care_units(&prof, p.people[x].age))
            .sum();
        let staff = on_duty(s, center, Role::ChildcareWorker, m).len() as u32;
        assert!(units <= staff * 1000, "center {center} at step {step}: {units} units, {staff} staff");
    }
}

#[test]
fn a_center_admits_by_the_staff_on_duty_at_each_step() {
    let (w, p, mut s) = small();
    let rel = RelIndex::new(&p);
    let prof = SchedProfile::default();
    let hosp = sched::sites::poi(&w, "hospital").unwrap();
    let late_staff = |s: &Schedule, c: i32| -> Vec<u32> {
        (0..s.plans.len() as u32)
            .filter(|&x| {
                s.plans[x as usize].job.as_ref().is_some_and(|j| {
                    j.role == Role::ChildcareWorker && j.site == c && j.pattern == sched::work::CENTER_LATE
                })
            })
            .collect()
    };
    // the busiest center in the late afternoon (Monday 16:30)
    let m = 990;
    let attending = |s: &Schedule, c: i32| {
        (0..s.plans.len())
            .filter(|&x| {
                s.plans[x].block_at(m).is_some_and(|b| b.doing == Doing::Childcare && b.place == Place::Building(c))
            })
            .count()
    };
    let c = s.centers.iter().map(|x| x.building).max_by_key(|&c| (attending(&s, c), -c)).unwrap();
    let late = late_staff(&s, c);
    assert!(late.len() >= 2 && attending(&s, c) > 0, "center {c}: {} late staff", late.len());
    // every late worker but one goes into hospital for the week
    for &x in &late[1..] {
        care::hospitalize(&w, &p, &rel, &prof, &mut s, x, hosp, 0, WEEK as u16);
        center_within_ratio(&p, &s, c);
        sound(&w, &p, &s);
    }
    // then the caregiver of a preschooler at home on Monday afternoon (nearest to the center)
    // is in hospital Monday 16:00-17:00
    let (cx, cy) = (w.b.x.data[c as usize], w.b.y.data[c as usize]);
    let kid = (0..s.plans.len() as u32)
        .filter(|&x| p.people[x as usize].age < 5 && s.plans[x as usize].block_at(m).is_none())
        .filter_map(|x| link_at(&s, x, m).filter(|l| l.kind == CareKind::Household).map(|l| (x, l.carer)))
        .min_by_key(|&(x, _)| {
            let h = p.people[x as usize].home as usize;
            (((w.b.x.data[h] - cx).powi(2) + (w.b.y.data[h] - cy).powi(2)) as i64, x)
        })
        .unwrap();
    care::hospitalize(&w, &p, &rel, &prof, &mut s, kid.1, hosp, 960, 60);
    let l = link_at(&s, kid.0, m).expect("the preschooler has an adult on Monday at 16:30");
    assert_ne!(l.carer, kid.1);
    for x in s.centers.iter().map(|x| x.building).collect::<Vec<_>>() {
        center_within_ratio(&p, &s, x);
    }
    no_overlap_no_patient_work(&s);
    sound(&w, &p, &s);
}

#[test]
fn a_swap_never_takes_away_a_backup_promised_to_a_neighbor() {
    let (w, p, mut s) = small();
    let rel = RelIndex::new(&p);
    let prof = SchedProfile::default();
    let hosp = sched::sites::poi(&w, "hospital").unwrap();
    let (sat, sun) = (5 * DAY, 6 * DAY);
    let post_sites: Vec<i32> = s.posts.iter().map(|x| x.site).collect();
    let promised = |s: &Schedule, x: u32| s.backups.iter().any(|b| b.1 == x);
    // A works on site, shares a home with one other adult G and a child under 12; coworker C
    // (same site and role) has no dependents
    let mut found = None;
    'outer: for h in p.households.iter().filter(|h| !h.communal()) {
        let adults: Vec<u32> = h.members.iter().copied().filter(|&x| p.people[x as usize].age >= 18).collect();
        let kid = h.members.iter().copied().find(|&x| p.people[x as usize].age < 12);
        let Some(kid) = kid else { continue };
        if adults.len() != 2 {
            continue;
        }
        for (i, &a) in adults.iter().enumerate() {
            let g = adults[1 - i];
            let Some(j) = s.plans[a as usize].job.clone() else { continue };
            if j.site < 0 || j.role.supervises() || post_sites.contains(&j.site) || promised(&s, a) {
                continue;
            }
            if s.plans[g as usize].block_at(sun + 600).is_some() || s.plans[g as usize].job.is_some() {
                continue;
            }
            let group = s.plans.iter().filter(|x| x.job.as_ref().is_some_and(|k| k.site == j.site && k.role == j.role));
            if group.count() > 4 {
                continue;
            }
            let co = (0..s.plans.len() as u32).find(|&x| {
                x != a
                    && !promised(&s, x)
                    && !has_dependents(&p, p.people[x as usize].household)
                    && s.plans[x as usize].job.as_ref().is_some_and(|k| k.site == j.site && k.role == j.role)
            });
            if let Some(co) = co {
                found = Some((h.id, a, g, kid, co));
                break 'outer;
            }
        }
    }
    let (ha, a, g, kid, co) = found.expect("a two-adult home with a worker on site");
    // a neighbor's child, at home on Saturday morning
    let k = (0..s.plans.len() as u32)
        .find(|&x| {
            let hx = p.people[x as usize].household;
            (5..12).contains(&p.people[x as usize].age)
                && hx != ha
                && hx != p.people[co as usize].household
                && s.plans[x as usize].block_at(sat + 600).is_none()
                && !s.backups.iter().any(|b| b.0 == x)
        })
        .unwrap();
    let hk = p.people[k as usize].household;
    // A works Sunday 9-12 and has promised Saturday 9-12 to the neighbor's child; C works Saturday 9-12
    // every other coworker shares A's shift, so the only swap on offer is C's Saturday
    let job = s.plans[a as usize].job.clone().unwrap();
    let mut homes = vec![ha, hk];
    for x in 0..s.plans.len() as u32 {
        if s.plans[x as usize].job.as_ref().is_some_and(|j| j.site == job.site && j.role == job.role) {
            let days = if x == co { 1 << 5 } else { 1 << 6 };
            s.set_pattern(x, Pattern::new(days, 540, 180));
            homes.push(p.people[x as usize].household);
        }
    }
    let mut bl = s.plans[k as usize].blocks.clone();
    bl.push(Block {
        start: (sat + 540) as u16,
        len: 180,
        place: Place::Building(p.people[a as usize].home),
        doing: Doing::Handoff,
    });
    s.plans[k as usize].set_blocks(bl);
    s.backups.push((k, a));
    s.backups.sort();
    care::replan(&w, &p, &rel, &prof, &mut s, &homes);
    sound(&w, &p, &s);
    let l = link_at(&s, k, sat + 600).unwrap();
    assert_eq!((l.kind, l.carer), (CareKind::Backup, a));
    // G is in hospital Sunday 9-12: A's own child needs someone, but A keeps the Saturday promise
    care::hospitalize(&w, &p, &rel, &prof, &mut s, g, hosp, (sun + 540) as u16, 180);
    let l = link_at(&s, k, sat + 600).expect("the neighbor's child keeps a carer on Saturday");
    assert_eq!((l.kind, l.carer, l.building), (CareKind::Backup, a, p.people[a as usize].home));
    assert!(s.plans[a as usize].block_at(sat + 600).is_none(), "A is home on Saturday morning");
    let l = link_at(&s, kid, sun + 600).expect("A's child has a carer on Sunday");
    assert!(p.people[l.carer as usize].age >= 18 && l.carer != g);
    let here = sched::building_of(s.plans[kid as usize].place_at(sun + 600), p.people[kid as usize].home);
    assert_eq!(Some(l.building), here);
    no_overlap_no_patient_work(&s);
    sound(&w, &p, &s);
}
