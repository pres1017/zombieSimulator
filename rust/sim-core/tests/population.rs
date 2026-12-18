//! B3b.1: residents, households, relationships and names (the native generator).
//! Positive checks on a generated county and negative controls that corrupt one fact each.

use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::{
    self, check, file, Edge, Household, Kind, NameTables, Person, Population, Profile, Rel, RelIndex, Relations, Sex,
};
use sim_core::state::generated::World;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn world(cfg: &str, sets: &[&str]) -> stage::Stages {
    let sets: Vec<String> = sets.iter().map(|s| s.to_string()).collect();
    stage::run(&root(), Some(Path::new(cfg)), &sets).unwrap()
}

fn small() -> (World, Population) {
    let st = world("configs/small.yaml", &[]);
    let p = pop::generate(&st.world, &Profile::default(), &NameTables::bundled().unwrap(), 1, 10_000).unwrap();
    (st.world, p)
}

fn has(v: &[String], needle: &str) -> bool {
    v.iter().any(|x| x.contains(needle))
}

#[test]
fn small_county_is_sound_and_follows_the_profile() {
    let (w, p) = small();
    let bad = check::violations(&p, Some(&w));
    assert!(bad.is_empty(), "{:?}", &bad[..bad.len().min(5)]);
    assert_eq!(p.n(), 10_000);
    let band = |lo: u16, hi: u16| p.people.iter().filter(|x| x.age >= lo && x.age <= hi).count();
    // exact budgets: 6.5 / 18.8 / 56.7 / 18.0 percent of 10,000
    assert_eq!((band(0, 4), band(5, 17), band(18, 64), band(65, 200)), (650, 1880, 5670, 1800));
    let female = p.people.iter().filter(|x| x.sex == Sex::Female).count() as f64 / 1e4;
    assert!((0.49..0.53).contains(&female), "female share {female}");
    // single guardians are mostly but not only women (an all-male result is a regression)
    let s = file::summary(&p);
    let ogf = s["one_guardian_female_share"].as_f64().unwrap();
    assert!((0.55..0.92).contains(&ogf), "one-guardian female share {ogf}");
    let og = s["one_guardian_homes"].as_u64().unwrap();
    assert!(og > 100);
    // the old generator always made the first adult male; here guardians of both sexes lead
    let minors_homes = s["homes_with_minors_share"].as_f64().unwrap();
    assert!((0.33..0.43).contains(&minors_homes), "{minors_homes}");
    assert_eq!(s["names"]["within_home_collisions"], 0);
    let shared = s["names"]["full_name_shared_share"].as_f64().unwrap();
    assert!(shared < 0.2, "full-name collisions {shared}");
    assert!(s["names"]["mixed_surname_homes"].as_u64().unwrap() > 0);
    // every kind of home appears
    for k in [
        Kind::Solo,
        Kind::Partners,
        Kind::OneGuardian,
        Kind::TwoGuardians,
        Kind::Blended,
        Kind::Multigenerational,
        Kind::Grandparents,
        Kind::Housemates,
        Kind::AdultFamily,
        Kind::Communal,
    ] {
        assert!(p.households.iter().any(|h| h.kind == k), "no {k:?} household");
    }
    // nursing residents are their own households at the nursing POI and not in household sizes
    let communal: Vec<&Household> = p.households.iter().filter(|h| h.communal()).collect();
    assert_eq!(communal.len(), 80);
    assert!(communal.iter().all(|h| h.members.len() == 1 && p.people[h.members[0] as usize].age >= 65));
}

#[test]
fn every_minor_has_an_adult_at_home_and_parents_are_plausible() {
    let (_, p) = small();
    let idx = RelIndex::new(&p);
    for x in p.people.iter().filter(|x| x.is_minor()) {
        let g: Vec<u32> =
            idx.of(x.id).iter().filter(|(_, r, out)| *r == Rel::Guardian && !*out).map(|(o, _, _)| *o).collect();
        assert!(!g.is_empty(), "minor {} has no guardian", x.id);
        for o in g {
            let gp = &p.people[o as usize];
            assert!(gp.age >= 18 && gp.household == x.household);
        }
    }
    for e in p.edges.iter().filter(|e| e.rel == Rel::Parent) {
        let gap = i32::from(p.people[e.a as usize].age) - i32::from(p.people[e.b as usize].age);
        assert!(check::PARENT_GAP.contains(&gap));
    }
}

#[test]
fn generation_is_deterministic_and_seeded() {
    let st = world("configs/small.yaml", &[]);
    let t = NameTables::bundled().unwrap();
    let a = pop::generate(&st.world, &Profile::default(), &t, 3, 10_000).unwrap();
    let b = pop::generate(&st.world, &Profile::default(), &t, 3, 10_000).unwrap();
    assert_eq!(a, b);
    assert_eq!(file::encode(&a, None), file::encode(&b, None));
    let c = pop::generate(&st.world, &Profile::default(), &t, 4, 10_000).unwrap();
    assert_ne!(file::structure_hash(&a), file::structure_hash(&c));
}

#[test]
fn file_round_trip_is_exact_with_unicode_names() {
    let (_, mut p) = small();
    p.rename(0, "María José", "García López", None);
    p.rename(1, "Nguyễn", "O\u{2019}Neal", Some("Ngu"));
    let bytes = file::encode(&p, Some(serde_json::json!({"wall_s": 1.0})));
    let back = file::decode(bytes).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.people[0].family, "García López");
    assert_eq!(back.people[1].preferred.as_deref(), Some("Ngu"));
}

/// Names are presentation: renaming a resident or swapping the name tables leaves every age,
/// home, household and relationship (and so every later gameplay draw) where it was.
#[test]
fn names_move_only_naming_data() {
    let st = world("configs/small.yaml", &[]);
    let t = NameTables::bundled().unwrap();
    let a = pop::generate(&st.world, &Profile::default(), &t, 1, 10_000).unwrap();
    let mut r = a.clone();
    r.rename(17, "Ximena", "De la Garza", None);
    assert_eq!(file::structure_hash(&r), file::structure_hash(&a));
    assert_ne!(file::names_hash(&r), file::names_hash(&a));
    assert_eq!(r.provenance.renamed, vec![17]);

    // a tiny replacement table: only the names (and their provenance) change
    let tiny = NameTables::parse(TINY_GIVEN, TINY_SURNAMES, "", "fixture").unwrap();
    let b = pop::generate(&st.world, &Profile::default(), &tiny, 1, 10_000).unwrap();
    let strip_named =
        |p: &Population| p.edges.iter().filter(|e| e.rel != Rel::NamedAfter).copied().collect::<Vec<Edge>>();
    assert_eq!(file::structure_hash(&b), file::structure_hash(&a));
    assert_eq!(strip_named(&b), strip_named(&a));
    for (x, y) in a.people.iter().zip(&b.people) {
        assert_eq!((x.age, x.sex, x.household, x.home), (y.age, y.sex, y.household, y.home));
    }
    assert_ne!(file::names_hash(&b), file::names_hash(&a));
    assert_ne!(b.provenance.name_tables, a.provenance.name_tables);
}

// a deliberately poor table: one dominant name per sex forces the sibling-name guard to work
const TINY_GIVEN: &str = "Ana\tF\t1000000\t1000000\t1000000\t1000000\t1000000\t1000000\t1000000\t1000000\t1000000\t1000000\t1000000\t0\t0\t0\t0\t0\t0
Beatriz\tF\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Carmen\tF\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Dolores\tF\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Elena\tF\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Flor\tF\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Gloria\tF\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Hilda\tF\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Ines\tF\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Juana\tF\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Kayla\tF\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Lena\tF\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Adam\tM\t1000000\t1000000\t1000000\t1000000\t1000000\t1000000\t1000000\t1000000\t1000000\t1000000\t1000000\t0\t0\t0\t0\t0\t0
Bruno\tM\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Caleb\tM\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Diego\tM\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Ethan\tM\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Felix\tM\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Gabe\tM\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Hugo\tM\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Ivan\tM\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Jesse\tM\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Kyle\tM\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
Liam\tM\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t1\t0\t0\t0\t0\t0\t0
";
const TINY_SURNAMES: &str = "Smith\t10\t10\t10\t10\t10\t10\nGarcía López\t1\t1\t1\t1\t1\t5\n";

#[test]
fn duplicate_sibling_names_are_prevented() {
    let st = world("configs/small.yaml", &[]);
    let tiny = NameTables::parse(TINY_GIVEN, TINY_SURNAMES, "", "fixture").unwrap();
    let p = pop::generate(&st.world, &Profile::default(), &tiny, 1, 10_000).unwrap();
    assert!(p.stats.sibling_name_retries > 0);
    assert!(p.stats.sibling_name_alternates > 0, "the dominant name should force the deterministic alternate");
    let s = file::summary(&p);
    assert_eq!(s["names"]["within_home_collisions"], 0, "{}", s["names"]);
    // the guard is deterministic
    let q = pop::generate(&st.world, &Profile::default(), &tiny, 1, 10_000).unwrap();
    assert_eq!(file::names_hash(&p), file::names_hash(&q));
    // compound family names survive whole (never split on the last space)
    assert!(p.people.iter().any(|x| x.family.starts_with("García López")));
}

#[test]
fn unrelated_households_can_share_a_building() {
    let mut st = world("configs/small.yaml", &[]);
    let r = st.world.residences.data.clone();
    // three apartment slots in one building, one in another
    st.world.residences.data = vec![r[0], r[0], r[0], r[1]];
    st.world.residences.shape = [4];
    st.world.pois.0.retain(|(k, _)| k != "nursing_home");
    let p = pop::generate(&st.world, &Profile::default(), &NameTables::bundled().unwrap(), 5, 8).unwrap();
    let v = check::violations(&p, Some(&st.world));
    assert!(
        v.is_empty(),
        "{v:?}\n{}",
        (0..p.households.len() as u32).map(|h| file::describe(&p, h)).collect::<String>()
    );
    let same: Vec<&Household> = p.households.iter().filter(|h| h.home == r[0]).collect();
    assert!(same.len() >= 2, "expected apartments in building {}", r[0]);
    for e in &p.edges {
        assert_eq!(p.people[e.a as usize].household, p.people[e.b as usize].household, "{e:?} crosses households");
    }
}

fn person(id: u32, age: u16, sex: Sex, hh: u32, home: i32, given: &str, family: &str) -> Person {
    Person { id, age, sex, household: hh, home, given: given.into(), family: family.into(), preferred: None }
}

/// A mother and her adult son who lives on his own across town: kinship crosses addresses,
/// and nothing about the son's household changes.
fn cross_address() -> Population {
    Population {
        people: vec![
            person(0, 61, Sex::Female, 0, 10, "Rosa", "Treviño"),
            person(1, 34, Sex::Male, 1, 20, "Mateo", "Treviño"),
        ],
        households: vec![
            Household { id: 0, home: 10, kind: Kind::Solo, members: vec![0] },
            Household { id: 1, home: 20, kind: Kind::Solo, members: vec![1] },
        ],
        edges: vec![Edge::new(0, 1, Rel::Parent)],
        relations: Relations::Known,
        provenance: Default::default(),
        stats: Default::default(),
    }
}

#[test]
fn family_can_live_at_another_address() {
    let p = cross_address();
    assert!(check::violations(&p, None).is_empty(), "{:?}", check::violations(&p, None));
    let idx = RelIndex::new(&p);
    assert_eq!(idx.between(0, 1), vec![Rel::Parent]);
    assert!(file::describe(&p, 1).contains("child of Rosa (lives elsewhere)"));
}

#[test]
fn negative_controls_each_fire() {
    let base = cross_address();
    // invalid household reference
    let mut p = base.clone();
    p.people[1].household = 7;
    assert!(has(&check::violations(&p, None), "household 7 does not exist"));
    // membership that disagrees with the person
    let mut p = base.clone();
    p.households[0].members.push(1);
    assert!(has(&check::violations(&p, None), "listed in 2 households"));
    // an orphaned minor
    let mut p = base.clone();
    p.people[1].age = 9;
    p.edges.clear();
    assert!(has(&check::violations(&p, None), "minor 1 has no adult"));
    // a parent cycle
    let mut p = base.clone();
    p.edges.push(Edge::new(1, 0, Rel::Parent));
    p.edges.sort();
    assert!(has(&check::violations(&p, None), "cycle"));
    // implausible gap and a self link
    let mut p = base.clone();
    p.people[1].age = 55;
    p.edges.push(Edge::new(1, 1, Rel::Partner));
    p.edges.sort();
    let v = check::violations(&p, None);
    assert!(has(&v, "6 years older") && has(&v, "to themself"), "{v:?}");
    // housemates in different homes; symmetric edge stored high-low
    let mut p = base.clone();
    p.edges.push(Edge { a: 1, b: 0, rel: Rel::Housemate });
    p.edges.sort();
    let v = check::violations(&p, None);
    assert!(has(&v, "do not share a household") && has(&v, "not stored low-high"), "{v:?}");
    // a guardian who is a minor
    let mut p = base;
    p.people[0].age = 16;
    p.people[1].age = 3;
    p.people[1].household = 0;
    p.people[1].home = 10;
    p.households = vec![Household { id: 0, home: 10, kind: Kind::OneGuardian, members: vec![0, 1] }];
    p.edges = vec![Edge::new(0, 1, Rel::Guardian)];
    let v = check::violations(&p, None);
    assert!(has(&v, "guardian 0 is a minor") && has(&v, "has no adult"), "{v:?}");
}

#[test]
fn b1_import_reports_relationships_unknown() {
    let (w, p) = small();
    let (first, last, age, male, hh, home, members) = p.b1_columns();
    let imp = Population::from_b1(&first, &last, &age, &male, &hh, &home, &members).unwrap();
    assert_eq!(imp.relations, Relations::Unknown);
    assert!(imp.edges.is_empty(), "kinship must not be inferred from a shared address");
    assert!(imp.households.iter().all(|h| h.kind == Kind::Unknown));
    assert!(check::violations(&imp, Some(&w)).is_empty());
    assert_ne!(file::structure_hash(&imp), file::structure_hash(&p));
    // the B1 columns themselves are the same
    assert_eq!(imp.b1_columns(), p.b1_columns());
    // claiming known relationships with no edges is caught (minors without guardians)
    let mut bad = imp;
    bad.relations = Relations::Known;
    assert!(has(&check::violations(&bad, None), "has no adult responsible"));
}

#[test]
fn impossible_scenarios_are_refused_with_a_reason() {
    let mut st = world("configs/small.yaml", &[]);
    let t = NameTables::bundled().unwrap();
    let r = st.world.residences.data[0];
    st.world.residences.data = vec![];
    st.world.residences.shape = [0];
    let e = pop::generate(&st.world, &Profile::default(), &t, 1, 100).unwrap_err().to_string();
    assert!(e.contains("no residence slots"), "{e}");
    st.world.residences.data = vec![r; 3];
    st.world.residences.shape = [3];
    let e = pop::generate(&st.world, &Profile::default(), &t, 1, 400).unwrap_err().to_string();
    assert!(e.contains("do not fit"), "{e}");
    let e = pop::generate(&st.world, &Profile::default(), &t, 1, 0).unwrap_err().to_string();
    assert!(e.contains("at least one resident"), "{e}");
}

#[test]
fn profile_overrides_apply_and_unknown_settings_fail() {
    let st = world("configs/small.yaml", &["population.minor_household_share=0.5"]);
    let prof = Profile::from_config(&st.config_after).unwrap();
    assert_eq!(prof.minor_household_share, 0.5);
    assert_ne!(prof.hash(), Profile::default().hash());
    let st = world("configs/small.yaml", &["population.nonsense=1"]);
    assert!(Profile::from_config(&st.config_after).unwrap_err().to_string().contains("unknown setting"));
    let st = world("configs/small.yaml", &["population.size_weights=[1,1]"]);
    assert!(Profile::from_config(&st.config_after).is_err());
}

#[test]
fn east_navarro_has_no_nursing_home_and_invents_none() {
    let st = world("configs/navarro_east.yaml", &[]);
    let p = pop::generate(&st.world, &Profile::default(), &NameTables::bundled().unwrap(), 1, 8_922).unwrap();
    assert!(check::violations(&p, Some(&st.world)).is_empty());
    assert!(!p.households.iter().any(|h| h.communal()));
    assert_eq!(p.n(), 8_922);
}

/// Review regression (PR 8): a plan with too many minors is relaxed, not dropped. Four
/// residents (one minor, three adults) in one home, every minor home a grandparents plan.
#[test]
fn an_oversized_minor_plan_is_relaxed_not_dropped() {
    let mut st = world("configs/small.yaml", &[]);
    let r = st.world.residences.data[0];
    st.world.residences.data = vec![r];
    st.world.residences.shape = [1];
    let prof = Profile {
        grandparent_care_share: 1.0,
        young_adult_child_share: 0.0,
        minor_household_share: 1.0,
        ..Profile::default()
    };
    // eight residents (2 minors, 6 adults): the grandparents plan runs out of guardian and
    // elder roles and must take more grown grandchildren rather than drop the only home
    for seed in 0..40 {
        let t = NameTables::bundled().unwrap();
        let p =
            pop::generate(&st.world, &prof, &t, seed, 8).unwrap_or_else(|e| panic!("8 residents, seed {seed}: {e}"));
        assert_eq!(p.n(), 8);
        assert_eq!(p.households.len(), 1);
        let band = |lo: u16, hi: u16| p.people.iter().filter(|x| x.age >= lo && x.age <= hi).count();
        assert_eq!([band(0, 4), band(5, 17), band(18, 64), band(65, 200)], [1, 1, 5, 1], "seed {seed}");
        let v = check::violations(&p, Some(&st.world));
        assert!(v.is_empty(), "8 residents, seed {seed}: {v:?}");
        let idx = RelIndex::new(&p);
        for m in p.people.iter().filter(|x| x.is_minor()) {
            let g: Vec<u32> =
                idx.of(m.id).iter().filter(|(_, r, out)| *r == Rel::Guardian && !*out).map(|(o, _, _)| *o).collect();
            assert!(!g.is_empty() && g.iter().all(|&o| p.people[o as usize].age >= 18), "seed {seed}");
        }
        assert_eq!(p, pop::generate(&st.world, &prof, &t, seed, 8).unwrap(), "seed {seed} repeat");
    }
    for seed in 0..40 {
        let p = pop::generate(&st.world, &prof, &NameTables::bundled().unwrap(), seed, 4)
            .unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert_eq!(p.n(), 4);
        assert_eq!(p.households.len(), 1);
        let v = check::violations(&p, Some(&st.world));
        assert!(v.is_empty(), "seed {seed}: {v:?}");
        let minors: Vec<&Person> = p.people.iter().filter(|x| x.is_minor()).collect();
        assert_eq!(minors.len(), 1);
        let idx = RelIndex::new(&p);
        let g: Vec<u32> = idx
            .of(minors[0].id)
            .iter()
            .filter(|(_, r, out)| *r == Rel::Guardian && !*out)
            .map(|(o, _, _)| *o)
            .collect();
        assert!(!g.is_empty() && g.iter().all(|&o| p.people[o as usize].age >= 18), "seed {seed}");
    }
}
