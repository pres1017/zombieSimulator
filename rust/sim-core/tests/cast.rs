//! B3b.3: the starting cast. Positive checks on generated counties, the brief's required cases
//! (marina boundary, missing lake POIs, two hospitalized relatives on different floors, no
//! outbreak, households without cars or sharing one, apartment buildings, determinism and name
//! independence) and negative controls that corrupt one fact each.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sim_core::init::stage;
use sim_core::pop::cast::{self, check, start, Cast, CastProfile, Place0, Scenario, Why};
use sim_core::pop::sched::{self, SchedProfile, Schedule, DAY};
use sim_core::pop::{self, file, NameTables, Population, Profile, RelIndex};
use sim_core::rng::{Generator, SeedSequence};
use sim_core::state::generated::World;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn small_world() -> World {
    stage::run(&root(), Some(Path::new("configs/small.yaml")), &[]).unwrap().world
}

fn people(w: &World, seed: i64) -> Population {
    pop::generate(w, &Profile::default(), &NameTables::bundled().unwrap(), seed, 10_000).unwrap()
}

fn build(w: &World, p: &Population, prof: &CastProfile, scen: &Scenario, seed: i64) -> (Schedule, Cast) {
    let mut s = sched::generate(w, p, &SchedProfile::default(), seed).unwrap();
    let c = cast::generate(w, p, &mut s, &SchedProfile::default(), prof, scen, seed).unwrap();
    (s, c)
}

fn sound(w: &World, p: &Population, s: &Schedule, prof: &CastProfile, c: &Cast) {
    let bad = check::violations(w, p, s, &SchedProfile::default(), prof, c);
    assert!(bad.is_empty(), "{} violations: {:?}", bad.len(), &bad[..bad.len().min(5)]);
    let sbad = sched::check::violations(w, p, &SchedProfile::default(), s);
    assert!(sbad.is_empty(), "schedule: {:?}", &sbad[..sbad.len().min(5)]);
}

fn weekday_morning() -> Scenario {
    Scenario { dow: 2, hour: 10.5, outbreak: true }
}

#[test]
fn small_county_starts_sound_at_two_hours() {
    let w = small_world();
    let p = people(&w, 1);
    let prof = CastProfile::default();
    for scen in [Scenario::default(), weekday_morning()] {
        let (s, c) = build(&w, &p, &prof, &scen, 1);
        sound(&w, &p, &s, &prof, &c);
        assert_eq!(c.minute, u32::from(scen.dow) * DAY + (scen.hour * 60.0) as u32);
        // everyone is where the (re-planned) week says, unless visiting a relative
        let away = c.start.iter().filter(|x| x.building != -1 && x.why != Why::Home).count();
        assert!(away > 0);
        // patients: inpatients, emergency, patient zero, all at the hospital
        assert_eq!(c.hospital.inpatients.len(), 16); // 95 per 57,200
        assert_eq!(c.hospital.emergency.len(), 3);
        assert!(c.hospital.patient_zero.is_some());
        // stats follow age: children are weaker, nobody under 12 is armed
        for (person, r) in p.people.iter().zip(&c.residents) {
            if person.age < 12 {
                assert_eq!(r.melee_w, 0);
            }
            assert_eq!(r.licensed, person.age >= 16);
        }
    }
    // a weekday morning has people at school and on the road for mobile work
    let (_, c) = build(&w, &p, &prof, &weekday_morning(), 1);
    let n = |why| c.start.iter().filter(|x| x.why == why).count();
    assert!(n(Why::School) > 1000 && n(Why::Work) > 1000, "school {} work {}", n(Why::School), n(Why::Work));
    assert!(n(Why::Road) > 0);
    assert!(c.start.iter().filter(|x| x.why == Why::Road).all(|x| x.building == -1));
}

/// The stays are written into the plans once; a second application is refused.
#[test]
fn hospital_exceptions_apply_exactly_once() {
    let w = small_world();
    let p = people(&w, 1);
    let prof = CastProfile::default();
    let (mut s, c) = build(&w, &p, &prof, &Scenario::default(), 1);
    assert_eq!(s.overrides.len(), c.hospital.stays.len());
    let err = cast::generate(&w, &p, &mut s, &SchedProfile::default(), &prof, &Scenario::default(), 1).unwrap_err();
    assert!(err.to_string().contains("already applied"), "{err}");
    // every patient has exactly one stay covering the start
    for &(person, _, _, _) in &c.hospital.stays {
        let stays = s.plans[person as usize].blocks.iter().filter(|b| b.doing == sched::Doing::Hospital).count();
        assert_eq!(stays, 1, "person {person}");
        assert!(s.plans[person as usize].block_at(c.minute).is_some_and(|b| b.doing == sched::Doing::Hospital));
    }
}

#[test]
fn deterministic_seeded_and_independent_of_names() {
    let w = small_world();
    let mut p = people(&w, 1);
    let prof = CastProfile::default();
    let (_, a) = build(&w, &p, &prof, &Scenario::default(), 1);
    let (_, b) = build(&w, &p, &prof, &Scenario::default(), 1);
    assert_eq!(a, b);
    let (_, other) = build(&w, &people(&w, 2), &prof, &Scenario::default(), 2);
    assert_ne!(cast::file::hash(&a), cast::file::hash(&other));
    for id in [0u32, 17, 400, 9000] {
        p.rename(id, "María José", "García López", Some("Majo"));
    }
    let (_, renamed) = build(&w, &p, &prof, &Scenario::default(), 1);
    assert_eq!(cast::file::hash(&a), cast::file::hash(&renamed));
}

/// Bodies and kit keep the Python identities of the `[seed, 22]` children 0 and 1
/// (`rng.spawn(1)[0]` twice from the population root).
#[test]
fn body_and_kit_streams_keep_their_identities() {
    let mut root = Generator::new(&[7, 22]);
    let spawned = root.spawn(2).unwrap();
    for (k, mut g) in spawned.into_iter().enumerate() {
        let mut ours = Generator::from_seed_seq(SeedSequence::with_spawn_key(&[7, 22], &[k as u64], 0));
        for _ in 0..4 {
            assert_eq!(g.next_u64(), ours.next_u64());
        }
    }
    assert_eq!(pop::STREAM_BODIES, 0);
    assert_eq!(pop::STREAM_KIT, 1);
}

#[test]
fn file_round_trip_is_exact() {
    let w = small_world();
    let p = people(&w, 1);
    let (s, c) = build(&w, &p, &CastProfile::default(), &weekday_morning(), 1);
    let bytes = file::encode_full(&p, Some(&s), Some(&c), None);
    let (p2, s2, c2) = file::decode_full(bytes.clone()).unwrap();
    assert_eq!(p, p2);
    assert_eq!(Some(&s), s2.as_ref());
    assert_eq!(Some(&c), c2.as_ref());
    assert_eq!(bytes, file::encode_full(&p2, s2.as_ref(), c2.as_ref(), None));
    // a B3b.2 file has no cast and still reads
    let (_, _, none) = file::decode_full(file::encode_with(&p, Some(&s), None)).unwrap();
    assert!(none.is_none());
}

// ------------------------------------------------------------ the marina rule

fn set_xy(w: &mut World, b: i32, x: f32, y: f32) {
    w.b.x.data[b as usize] = x;
    w.b.y.data[b as usize] = y;
}

#[test]
fn marina_knowledge_below_at_and_above_8_km() {
    let mut w = small_world();
    let p = people(&w, 1);
    let mar = sched::sites::poi(&w, "marina").expect("small map has a marina");
    let isl = sched::sites::poi(&w, "island_cabin").expect("small map has an island cabin");
    let who = p.people.iter().find(|x| x.age >= 18).unwrap();
    let home = who.home;
    let prof = CastProfile::default();
    // the home 1 km from everything else's marina position: move the marina relative to it
    set_xy(&mut w, home, 1000.0, 1000.0);
    let knows = |w: &World| start::marina_knowledge(w, &p, &prof).iter().any(|&(q, b)| q == who.id && b == mar);
    for (mx, expect) in [(8999.99f32, true), (9000.0, false), (9000.01, false), (8000.0, true), (9001.0, false)] {
        set_xy(&mut w, mar, mx, 1000.0);
        assert_eq!(knows(&w), expect, "marina at {} m", mx - 1000.0);
    }
    // exactly 8000 m is not "within" (Python: `< 8000`)
    set_xy(&mut w, mar, 9000.0, 1000.0);
    assert!(!knows(&w));
    // a resident who knows learns both places, sorted, once
    set_xy(&mut w, mar, 8999.99, 1000.0);
    let k = start::marina_knowledge(&w, &p, &prof);
    let mine: Vec<i32> = k.iter().filter(|x| x.0 == who.id).map(|x| x.1).collect();
    let mut both = vec![isl, mar];
    both.sort();
    assert_eq!(mine, both);
    // the full cast agrees with the rule (the check recomputes it)
    let (s, c) = build(&w, &p, &prof, &Scenario::default(), 1);
    sound(&w, &p, &s, &prof, &c);
    assert!(c.known.iter().any(|&(q, b)| q == who.id && b == mar));
}

fn drop_poi(w: &mut World, key: &str) {
    w.pois.0.retain(|(k, _)| k != key);
}

#[test]
fn missing_lake_pois_teach_nothing() {
    let w0 = small_world();
    let p = people(&w0, 1);
    let prof = CastProfile::default();
    assert!(!start::marina_knowledge(&w0, &p, &prof).is_empty());
    for gone in [&["marina"][..], &["island_cabin"], &["marina", "island_cabin"]] {
        let mut w = w0.clone();
        for k in gone {
            drop_poi(&mut w, k);
        }
        let (s, c) = build(&w, &p, &prof, &Scenario::default(), 1);
        assert!(c.known.is_empty(), "{gone:?}");
        assert_eq!(c.stats.marina_known, 0);
        sound(&w, &p, &s, &prof, &c);
    }
}

// ------------------------------------------------------------ hospital

#[test]
fn visitors_go_to_their_own_relatives_floor() {
    let w = small_world();
    let p = people(&w, 1);
    let prof = CastProfile::default();
    let (s, c) = build(&w, &p, &prof, &Scenario::default(), 1);
    // in a generated county: visitors exist, patients use several floors, each visitor is on
    // the floor of the patient they came for (the check verifies kinship and freedom too)
    assert!(!c.hospital.visitors.is_empty());
    let floors: std::collections::BTreeSet<i8> =
        c.hospital.inpatients.iter().map(|&x| c.start[x as usize].floor).collect();
    assert!(floors.len() >= 2, "inpatient floors {floors:?}");
    for &(v, pt) in &c.hospital.visitors {
        assert_eq!(c.start[v as usize].floor, c.start[pt as usize].floor);
        assert_eq!(c.start[v as usize].building, c.hospital.building);
    }
    sound(&w, &p, &s, &prof, &c);
}

/// Two hospitalized relatives on different floors: each visitor is sent to the relative they
/// came to see, never to the first patient's floor (the Python generator's bug).
#[test]
fn two_hospitalized_relatives_on_different_floors() {
    let w = small_world();
    let p = people(&w, 3);
    let prof = CastProfile { visitors_per_patient: 1, ..CastProfile::default() };
    let (s, c) = build(&w, &p, &prof, &Scenario::default(), 3);
    let rel = RelIndex::new(&p);
    let hosp = c.hospital.building;
    let free_at_home = |x: u32| c.start[x as usize].why == Why::Home && !c.start[x as usize].asleep;
    // partners A and B (adults, at home), and a third adult relative of both who is free
    let mut found = None;
    'outer: for h in &p.households {
        let adults: Vec<u32> = h.members.iter().copied().filter(|&m| p.people[m as usize].age >= 18).collect();
        for &a in &adults {
            for &b in &adults {
                if a >= b || !rel.between(a, b).contains(&pop::Rel::Partner) {
                    continue;
                }
                let kin = |x: u32, y: u32| rel.of(x).iter().any(|&(o, r, _)| o == y && r.kin());
                for &v in &adults {
                    if v != a && v != b && kin(v, a) && kin(v, b) && free_at_home(v) {
                        found = Some((a, b, v));
                        break 'outer;
                    }
                }
            }
        }
    }
    let (a, b, v) = found.expect("a couple with a grown child at home");
    let floors = i64::from(w.b.floors.data[hosp as usize]);
    assert!(floors >= 3, "the small hospital has {floors} floors");
    let mut out: Vec<Place0> = c.start.clone();
    out[a as usize] = Place0 { building: hosp, x: 0.0, y: 0.0, floor: 2, asleep: false, why: Why::Inpatient };
    out[b as usize] = Place0 { building: hosp, x: 0.0, y: 0.0, floor: 1, asleep: false, why: Why::Inpatient };
    // patients listed B first, then A: the shared relative goes to B (floor 1), not A's floor
    let mut hs = cast::HospitalStart { building: hosp, inpatients: vec![b, a], ..Default::default() };
    let mut g = Generator::new(&[1, 2]);
    let mut stats = cast::CastStats::default();
    start::visitors(&p, &rel, &s, &prof, c.minute, &mut out, &mut hs, &mut g, &mut stats).unwrap();
    let mine: BTreeMap<u32, u32> = hs.visitors.iter().copied().collect();
    let saw = *mine.get(&v).expect("the relative visits");
    assert_eq!(out[v as usize].floor, out[saw as usize].floor);
    for (&vis, &pt) in &mine {
        assert_eq!(out[vis as usize].floor, out[pt as usize].floor, "visitor {vis} of {pt}");
    }
    // A has a visitor too when anyone else of the family is free; whoever came for A is on 2
    if let Some((x, _)) = hs.visitors.iter().find(|x| x.1 == a) {
        assert_eq!(out[*x as usize].floor, 2);
    }
    // outside visiting hours nobody comes
    let mut hs2 = cast::HospitalStart { building: hosp, inpatients: vec![b, a], ..Default::default() };
    let mut out2 = c.start.clone();
    start::visitors(&p, &rel, &s, &prof, 4 * DAY + 23 * 60, &mut out2, &mut hs2, &mut g, &mut stats).unwrap();
    assert!(hs2.visitors.is_empty());
}

#[test]
fn no_outbreak_preselects_no_patient_zero() {
    let w = small_world();
    let p = people(&w, 1);
    let prof = CastProfile::default();
    let (_, with) = build(&w, &p, &prof, &Scenario::default(), 1);
    let calm = Scenario { outbreak: false, ..Scenario::default() };
    let (s, c) = build(&w, &p, &prof, &calm, 1);
    sound(&w, &p, &s, &prof, &c);
    assert_eq!(c.hospital.patient_zero, None);
    assert!(c.hospital.patient_zero_note.contains("no outbreak"));
    assert!(c.start.iter().all(|x| x.why != Why::PatientZero));
    // the ordinary hospital census is the same either way
    assert_eq!(c.hospital.inpatients, with.hospital.inpatients);
    assert_eq!(c.hospital.emergency, with.hospital.emergency);
    assert_eq!(c.hospital.stays.len() + 1, with.hospital.stays.len());
    // patient zero, when there is one, is an adult man in the emergency room, awake
    let pz = with.hospital.patient_zero.unwrap();
    let at = with.start[pz as usize];
    assert_eq!((at.why, at.floor, at.asleep, at.building), (Why::PatientZero, 0, false, with.hospital.building));
    // no hospital on the map: nobody admitted, no patient zero, still sound
    let mut w2 = w.clone();
    drop_poi(&mut w2, "hospital");
    let (s2, c2) = build(&w2, &p, &prof, &Scenario::default(), 1);
    assert!(c2.hospital.inpatients.is_empty() && c2.hospital.patient_zero.is_none());
    sound(&w2, &p, &s2, &prof, &c2);
}

// ------------------------------------------------------------ vehicles and supplies

#[test]
fn households_without_cars() {
    let w = small_world();
    let p = people(&w, 1);
    let prof = CastProfile::default();
    let (_, c) = build(&w, &p, &prof, &weekday_morning(), 1);
    let with: std::collections::BTreeSet<u32> = c.vehicles.iter().map(|v| v.household).collect();
    let carless: Vec<u32> =
        p.households.iter().filter(|h| !h.communal() && !with.contains(&h.id)).map(|h| h.id).collect();
    assert_eq!(carless.len() as u64, c.stats.households_without_vehicle);
    assert!(!carless.is_empty());
    // nobody from a carless household drives anything
    for v in &c.vehicles {
        if let Some(d) = v.driver {
            assert!(!carless.contains(&p.people[d as usize].household));
        }
    }
    // a county with no cars at all: everyone away by car got a ride, the cast is sound
    let none = CastProfile { vehicle_share: 0.0, second_vehicle_share: 0.0, ..CastProfile::default() };
    let (s, c0) = build(&w, &p, &none, &weekday_morning(), 1);
    assert!(c0.vehicles.is_empty());
    assert!(c0.stats.rides > 0);
    sound(&w, &p, &s, &none, &c0);
}

#[test]
fn households_sharing_one_car() {
    let w = small_world();
    let p = people(&w, 1);
    let prof = CastProfile::default();
    let (s, c) = build(&w, &p, &prof, &weekday_morning(), 1);
    sound(&w, &p, &s, &prof, &c);
    let mut per: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (k, v) in c.vehicles.iter().enumerate() {
        per.entry(v.household).or_default().push(k);
    }
    let shared: Vec<usize> =
        per.values().filter(|v| v.len() == 1).map(|v| v[0]).filter(|&k| c.drivers_of(&p, k).len() >= 2).collect();
    assert_eq!(shared.len() as u64, c.stats.households_sharing_one_vehicle);
    assert!(!shared.is_empty());
    // every licensed member may drive it; whoever has it is one of them; nobody has two
    let mut seen_two_away = false;
    for &k in &shared {
        let v = &c.vehicles[k];
        let drivers = c.drivers_of(&p, k);
        assert!(drivers.contains(&v.owner));
        if let Some(d) = v.driver {
            assert!(drivers.contains(&d));
            assert_eq!(c.start[d as usize].building, v.at);
        } else {
            assert_eq!(v.at, v.home);
        }
        let away = drivers
            .iter()
            .filter(|&&d| matches!(c.start[d as usize].why, Why::Work | Why::College | Why::Road))
            .count();
        if away >= 2 {
            seen_two_away = true;
        }
    }
    assert!(seen_two_away, "some shared car has two drivers out at once");
    // the owner keeps their own car when they are out
    for v in c.vehicles.iter().filter(|v| v.driver.is_some()) {
        let o = c.start[v.owner as usize];
        if v.driver != Some(v.owner) {
            let owner_drove = c.vehicles.iter().any(|x| x.driver == Some(v.owner));
            let owner_out = matches!(o.why, Why::Work | Why::College | Why::Road | Why::School | Why::Visitor)
                && o.building != v.home;
            assert!(!owner_out || owner_drove || o.building >= 0, "owner left without their car");
        }
    }
}

#[test]
fn apartment_households_keep_separate_supplies_and_floors() {
    let w = small_world();
    let p = people(&w, 1);
    let prof = CastProfile::default();
    let (s, c) = build(&w, &p, &prof, &Scenario::default(), 1);
    sound(&w, &p, &s, &prof, &c);
    let mut by_b: BTreeMap<i32, Vec<u32>> = BTreeMap::new();
    for h in p.households.iter().filter(|h| !h.communal()) {
        by_b.entry(h.home).or_default().push(h.id);
    }
    let shared: Vec<(&i32, &Vec<u32>)> = by_b.iter().filter(|(_, v)| v.len() >= 2).collect();
    assert!(!shared.is_empty(), "the small map has apartment buildings");
    let stocks = cast::building_stocks(&c);
    for (&b, hs) in shared {
        // one record per household, never one per building or two per household
        let recs: Vec<&cast::Supplies> = c.supplies.iter().filter(|x| x.home == b).collect();
        assert_eq!(recs.len(), hs.len());
        let food: f32 = recs.iter().map(|x| x.food).sum();
        assert!((stocks[&b].food - food).abs() < 1e-3 * food.max(1.0));
        // each household at home shares its own floor
        for &h in hs {
            let at_home: Vec<i8> = p.households[h as usize]
                .members
                .iter()
                .filter(|&&m| c.start[m as usize].building == b)
                .map(|&m| c.start[m as usize].floor)
                .collect();
            assert!(at_home.windows(2).all(|x| x[0] == x[1]), "household {h} split across floors {at_home:?}");
        }
    }
    // communal residents get no household stocks
    for h in p.households.iter().filter(|h| h.communal()) {
        assert!(c.supplies.iter().all(|x| x.household != h.id));
    }
}

#[test]
fn supervised_children_are_with_their_carer() {
    let w = small_world();
    let p = people(&w, 1);
    let prof = CastProfile::default();
    for scen in [Scenario::default(), weekday_morning(), Scenario { dow: 5, hour: 2.0, outbreak: true }] {
        let (s, c) = build(&w, &p, &prof, &scen, 1);
        let mut checked = 0;
        for person in &p.people {
            if sched::needs_supervision(&SchedProfile::default(), person.age, c.minute) {
                let l = start::link_at(&s, person.id, c.minute).expect("a responsible adult");
                let (a, b) = (c.start[person.id as usize], c.start[l.carer as usize]);
                assert_eq!((a.building, a.floor), (b.building, b.floor));
                checked += 1;
            }
        }
        assert!(checked > 500);
        // at 2 AM nearly everyone at home is asleep, by day almost nobody
        let asleep = c.start.iter().filter(|x| x.asleep).count() as f64 / p.n() as f64;
        if scen.hour == 2.0 {
            assert!(asleep > 0.8, "{asleep}");
        } else if scen.hour == 10.5 {
            assert!(asleep < 0.05, "{asleep}");
        }
    }
}

// ------------------------------------------------------------ negative controls

#[test]
fn negative_controls_each_fire() {
    let w = small_world();
    let p = people(&w, 1);
    let prof = CastProfile::default();
    let (s, c) = build(&w, &p, &prof, &Scenario::default(), 1);
    let sp = SchedProfile::default();
    assert!(check::violations(&w, &p, &s, &sp, &prof, &c).is_empty());
    let fires = |c2: &Cast, needle: &str| {
        let v = check::violations(&w, &p, &s, &sp, &prof, c2);
        assert!(v.iter().any(|x| x.contains(needle)), "expected {needle:?} in {:?}", &v[..v.len().min(5)]);
    };
    // a visitor on the wrong floor
    let mut x = c.clone();
    let (v, _) = x.hospital.visitors[0];
    x.start[v as usize].floor = (x.start[v as usize].floor + 1) % 2;
    fires(&x, "floor");
    // a supervised child away from their carer
    let mut x = c.clone();
    let child = p.people.iter().find(|q| q.age < 5 && start::link_at(&s, q.id, c.minute).is_some()).unwrap().id;
    x.start[child as usize].floor = 7;
    fires(&x, "child");
    // a household stocked twice
    let mut x = c.clone();
    let dup = x.supplies[0].clone();
    x.supplies.push(dup);
    fires(&x, "stocked twice");
    // a vehicle owned by someone of another household
    let mut x = c.clone();
    x.vehicles[0].owner = x.vehicles.iter().find(|v| v.household != x.vehicles[0].household).unwrap().owner;
    fires(&x, "not a licensed member");
    // patient zero in a no-outbreak scenario
    let mut x = c.clone();
    x.scenario.outbreak = false;
    x.minute = x.scenario.minute();
    fires(&x, "no outbreak");
    // an extra lake fact
    let mut x = c.clone();
    x.known.push((0, 0));
    fires(&x, "lake facts");
    // a patient sent home
    let mut x = c.clone();
    let pt = x.hospital.inpatients[0];
    x.start[pt as usize].building = p.people[pt as usize].home;
    fires(&x, "patient");
    // someone not where their plan says
    let mut x = c.clone();
    let q = p.people.iter().find(|q| c.start[q.id as usize].why == Why::Home && q.age > 30).unwrap().id;
    x.start[q as usize].building = (p.people[q as usize].home + 1) % w.n_b as i32;
    fires(&x, "planned");
    // a deputy without a duty weapon
    let mut x = c.clone();
    let (jobs, _, _) = s.b1_columns(&p);
    let dep = jobs.iter().position(|&j| j == sched::legacy::J_DEPUTY).unwrap();
    x.residents[dep].gun = 0;
    x.residents[dep].ammo = 0;
    fires(&x, "duty weapon");
    // asleep at work
    let mut x = c.clone();
    let wk = x.start.iter().position(|s| s.why == Why::Work).unwrap();
    x.start[wk].asleep = true;
    fires(&x, "asleep at work");
}

#[test]
fn profile_and_scenario_settings_apply_and_unknown_ones_fail() {
    use sim_core::init::py::Py;
    let cfg = |k: &str, v: Py| Py::Dict(vec![(Py::Str("cast".into()), Py::Dict(vec![(Py::Str(k.into()), v)]))]);
    let p = CastProfile::from_config(&cfg("marina_m", Py::Float(6000.0))).unwrap();
    assert_eq!(p.marina_m, 6000.0);
    assert!(CastProfile::from_config(&cfg("marina_km", Py::Float(6.0))).is_err());
    assert!(CastProfile::from_config(&cfg("vehicle_share", Py::Float(1.5))).is_err());
    let run = |k: &str, v: Py| Py::Dict(vec![(Py::Str("run".into()), Py::Dict(vec![(Py::Str(k.into()), v)]))]);
    assert!(!Scenario::from_config(&run("outbreak", Py::Bool(false))).unwrap().outbreak);
    assert_eq!(Scenario::from_config(&run("start_hour", Py::Float(6.25))).unwrap().minute(), 4 * DAY + 375);
    assert!(Scenario::from_config(&run("start_day_of_week", Py::Int(7))).is_err());
    assert!(Scenario::from_config(&run("start_hour", Py::Float(24.0))).is_err());
}

// ------------------------------------------------------------ review 6405091503

fn hospital_stream(seed: u64) -> Generator {
    Generator::from_seed_seq(SeedSequence::with_spawn_key(&[seed, 22], &[cast::STREAM_HOSPITAL], 0))
}

/// Deputies on shift are admitted at the start; `reconcile` hires relief for the sheriff's
/// minimum. The relief deputies are equipped from the reconciled plans: duty handgun, 45 rounds,
/// and the household gun stays where it was (one per household at most).
#[test]
fn a_relief_deputy_hired_after_admissions_gets_the_duty_weapon() {
    let w = small_world();
    let p = people(&w, 1);
    let prof = CastProfile::default();
    let sp = SchedProfile::default();
    let scen = Scenario { outbreak: false, ..Scenario::default() };
    let minute = scen.minute();
    let mut s = sched::generate(&w, &p, &sp, 1).unwrap();
    let (before, _, _) = s.b1_columns(&p);
    let hosp = sched::sites::poi(&w, "hospital").unwrap();
    // every deputy on duty at the start comes into the emergency room
    let on_duty: Vec<u32> = (0..p.n() as u32)
        .filter(|&i| {
            let plan = &s.plans[i as usize];
            plan.job.as_ref().is_some_and(|j| j.role == sched::Role::Deputy)
                && plan.block_at(minute).is_some_and(|b| b.doing == sched::Doing::Work)
        })
        .collect();
    assert!(!on_duty.is_empty());
    let hs = cast::HospitalStart {
        building: hosp,
        emergency: on_duty.clone(),
        stays: on_duty.iter().map(|&d| (d, hosp, minute as u16, 360)).collect(),
        patient_zero_note: "no outbreak".into(),
        ..Default::default()
    };
    let c = cast::generate_with(&w, &p, &mut s, &sp, &prof, &scen, 1, hs, hospital_stream(1)).unwrap();
    assert!(s.stats.substitutes > 0, "the sheriff's minimum needed relief");
    let (after, _, _) = s.b1_columns(&p);
    let relief: Vec<usize> =
        (0..p.n()).filter(|&i| after[i] == sched::legacy::J_DEPUTY && before[i] != sched::legacy::J_DEPUTY).collect();
    assert!(!relief.is_empty());
    for &i in &relief {
        assert_eq!((c.residents[i].gun, c.residents[i].ammo), (1, 45), "relief deputy {i}");
    }
    // relief deputies' stats follow the post too (the deputy modifiers raise nerve)
    let mean = |ids: &[usize]| ids.iter().map(|&i| f64::from(c.residents[i].stats[0])).sum::<f64>() / ids.len() as f64;
    assert!(mean(&relief) > 5.0, "relief deputies' nerve {}", mean(&relief));
    // household guns are conserved: one at most per household, at home or carried
    for x in &c.supplies {
        let carried = p.households[x.household as usize]
            .members
            .iter()
            .filter(|&&m| c.residents[m as usize].gun > 0 && after[m as usize] != sched::legacy::J_DEPUTY)
            .count();
        assert!(i64::from(x.guns) + carried as i64 <= 1);
    }
    sound(&w, &p, &s, &prof, &c);
}

/// The second vehicle is conditional on the first.
#[test]
fn a_second_vehicle_needs_a_first() {
    let w = small_world();
    let p = people(&w, 1);
    for (first, second) in [(0.0, 1.0), (1.0, 0.0), (1.0, 1.0)] {
        let prof = CastProfile { vehicle_share: first, second_vehicle_share: second, ..CastProfile::default() };
        let (s, c) = build(&w, &p, &prof, &Scenario::default(), 1);
        sound(&w, &p, &s, &prof, &c);
        let mut per: BTreeMap<u32, usize> = BTreeMap::new();
        for v in &c.vehicles {
            *per.entry(v.household).or_default() += 1;
        }
        let mut two_driver_homes = 0;
        for h in p.households.iter().filter(|h| !h.communal()) {
            let drivers = h.members.iter().filter(|&&m| c.residents[m as usize].licensed).count();
            let n = per.get(&h.id).copied().unwrap_or(0);
            let want = match (first > 0.0, second > 0.0) {
                (false, _) => 0,
                (true, false) => usize::from(drivers > 0),
                (true, true) => drivers.min(2),
            };
            assert_eq!(n, want, "household {} with {drivers} drivers at ({first}, {second})", h.id);
            two_driver_homes += usize::from(drivers >= 2);
        }
        assert!(two_driver_homes > 0);
    }
}

/// The start hour is truncated to its minute: just before midnight stays on the start weekday,
/// on Friday and on Sunday (the week's last minute), and people are placed by that minute's plan.
#[test]
fn a_start_just_before_midnight_stays_on_its_day() {
    let w = small_world();
    let p = people(&w, 1);
    let prof = CastProfile::default();
    for dow in [4u8, 6] {
        let scen = Scenario { dow, hour: 23.999, outbreak: true };
        let last = u32::from(dow) * DAY + DAY - 1;
        assert_eq!(scen.minute(), last);
        let (s, c) = build(&w, &p, &prof, &scen, 1);
        sound(&w, &p, &s, &prof, &c);
        assert_eq!(c.minute, last);
        // everyone at work is on a block covering 23:59 of that day, and the plan at the day's
        // midnight would have given a different set
        let at_work: Vec<u32> = (0..p.n() as u32).filter(|&i| c.start[i as usize].why == Why::Work).collect();
        let planned_work = |m: u32| {
            (0..p.n() as u32)
                .filter(|&i| s.plans[i as usize].block_at(m).is_some_and(|b| b.doing == sched::Doing::Work))
                .collect::<Vec<u32>>()
        };
        assert_eq!(at_work, planned_work(last));
        assert_ne!(at_work, planned_work(u32::from(dow) * DAY));
        assert!(!at_work.is_empty());
    }
    // a whole hour is that minute exactly
    assert_eq!(Scenario { dow: 0, hour: 7.0, outbreak: true }.minute(), 420);
}

/// Admissions that would need an adult at the hospital are refused before generation; a
/// 16-year-old inpatient (no supervision) is placed as an inpatient.
#[test]
fn supervised_admissions_are_refused_and_older_teens_are_patients() {
    let w = small_world();
    let p = people(&w, 1);
    let sp = SchedProfile::default();
    let young = CastProfile { patient_min_age: 10, ..CastProfile::default() };
    let mut s = sched::generate(&w, &p, &sp, 1).unwrap();
    let err = cast::generate(&w, &p, &mut s, &sp, &young, &Scenario::default(), 1).unwrap_err();
    assert!(err.to_string().contains("patient_min_age"), "{err}");
    assert!(s.overrides.is_empty(), "nothing was applied");
    let hosp = sched::sites::poi(&w, "hospital").unwrap();
    let scen = Scenario { outbreak: false, ..Scenario::default() };
    let minute = scen.minute() as u16;
    // an 11-year-old as the only emergency admission: refused
    let kid = p.people.iter().find(|q| q.age == 11).unwrap().id;
    let hs = cast::HospitalStart {
        building: hosp,
        emergency: vec![kid],
        stays: vec![(kid, hosp, minute, 240)],
        ..Default::default()
    };
    let prof = CastProfile::default();
    let err = cast::generate_with(&w, &p, &mut s, &sp, &prof, &scen, 1, hs, hospital_stream(1)).unwrap_err();
    assert!(err.to_string().contains("would need an adult"), "{err}");
    assert!(s.overrides.is_empty());
    // a supervised inpatient (8) is refused the same way
    let small_kid = p.people.iter().find(|q| q.age == 8).unwrap().id;
    assert!(sched::needs_supervision(&sp, 8, u32::from(minute)));
    let hs = cast::HospitalStart {
        building: hosp,
        inpatients: vec![small_kid],
        stays: vec![(small_kid, hosp, minute - 600, 2000)],
        ..Default::default()
    };
    assert!(cast::generate_with(&w, &p, &mut s, &sp, &prof, &scen, 1, hs, hospital_stream(1)).is_err());
    // a 16-year-old inpatient is fine: an inpatient above the ground floor, fitness capped
    let teen = p.people.iter().find(|q| q.age == 16).unwrap().id;
    let hs = cast::HospitalStart {
        building: hosp,
        inpatients: vec![teen],
        stays: vec![(teen, hosp, minute - 600, 2000)],
        ..Default::default()
    };
    let c = cast::generate_with(&w, &p, &mut s, &sp, &prof, &scen, 1, hs, hospital_stream(1)).unwrap();
    let at = c.start[teen as usize];
    assert_eq!((at.why, at.building), (Why::Inpatient, hosp));
    assert!(at.floor >= 1);
    assert!(c.residents[teen as usize].stats[1] <= 2.5);
    sound(&w, &p, &s, &prof, &c);
}
