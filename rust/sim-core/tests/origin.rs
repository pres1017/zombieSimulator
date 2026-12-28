//! How an outbreak begins, and an ordinary day before it.

#[path = "common/mod.rs"]
mod common;

use std::path::PathBuf;

use common::{attached, resumed, root, state};

use serde_json::Value;
use sim_core::init::rules::Rules;
use sim_core::state::Snapshot;
use sim_core::tick::origin::{of, ORIGINS, SURPRISE};
use sim_core::tick::Run;

fn start(county: &str, sets: &[&str]) -> (Snapshot, Vec<u8>) {
    let sets: Vec<String> = sets.iter().map(ToString::to_string).collect();
    let config = PathBuf::from(format!("configs/{county}.yaml"));
    sim_core::start::from_config(&root(), Some(&config), &sets).unwrap()
}

fn begin(county: &str, sets: &[&str]) -> Run {
    let (snap, native) = start(county, sets);
    attached(snap, &native)
}

fn events(r: &mut Run, kind: &str) -> Vec<Value> {
    let all = r.snapshot().meta.events.iter().map(|e| serde_json::from_str::<Value>(e).unwrap());
    all.filter(|e| e["k"] == kind).collect()
}

fn infected(r: &Run) -> Vec<usize> {
    (0..r.sim().H.n as usize).filter(|&p| r.sim().H.infected.data[p]).collect()
}

const MORNING: [&str; 3] = ["run.start_hour=6", "run.outbreak_after_min=840", "infection.first_cases=6"];

/// A whole day of ordinary life first: until the evening nobody is infected and nothing walks, and
/// then it begins just as it was asked to.
#[test]
fn an_ordinary_day_comes_first() {
    for (k, origin) in ORIGINS.iter().enumerate() {
        let (o, seed) = (format!("run.origin={origin}"), format!("run.seed={}", k + 1));
        let mut r = begin("small", &[&MORNING[..], &[&o, &seed]].concat());
        assert_eq!(events(&mut r, "start")[0]["note"], "an ordinary day");
        r.run_ticks(168, "day").unwrap();
        assert!(infected(&r).is_empty() && r.sim().Z.n == 0, "{origin}: something began before its time");
        assert!((0..r.sim().H.n as usize).all(|p| r.sim().H.alive.data[p]), "{origin}: a quiet day");
        assert!(events(&mut r, "outbreak").is_empty());
        r.run_ticks(1, "day").unwrap();
        let began = events(&mut r, "outbreak");
        assert_eq!((began.len(), began[0]["t"].as_i64(), began[0]["origin"].as_str()), (1, Some(168), Some(*origin)));
        let bitten = events(&mut r, "bitten");
        let h = &r.sim().H;
        let all = infected(&r);
        match *origin {
            "emergency_room" => {
                let p = began[0]["a"].as_u64().unwrap() as usize;
                assert_eq!(i64::from(h.b.data[p]), r.sim().world.pois.0.iter().find(|x| x.0 == "hospital").unwrap().1);
                assert!(h.patient.data[p] && all.contains(&p) && all.len() == 6 && r.sim().patient_zero == p as i64);
            }
            "closed_doors" => {
                assert_eq!(all.len(), 6);
                assert!(all.iter().all(|&p| h.b.data[p] == h.home.data[p]));
                let homes: std::collections::BTreeSet<_> = all.iter().map(|&p| h.hh.data[p]).collect();
                assert_eq!(homes.len(), 6, "of different households");
            }
            "one_shift" => {
                let b = bitten[0]["bld"].as_i64().unwrap();
                assert_eq!(all.len(), 6);
                assert!(all.iter().all(|&p| i64::from(h.work.data[p]) == b && h.home.data[p] != h.work.data[p]));
            }
            "county_line" => assert!(all.is_empty() && r.sim().Z.n >= 3 && r.sim().Z.n < 9, "the first group only"),
            _ => assert_eq!((all.len(), r.sim().patient_zero), (1, all[0] as i64), "one, however bad it is to be"),
        }
        assert!(all
            .iter()
            .all(|&p| h.bitten_tick.data[p] == 168 && h.turn_tick.data[p] > 168 && !h.knows_bitten.data[p]));
    }
}

/// They keep coming, by the same road, and the county is not out of it before the last of them is in.
#[test]
fn the_undead_come_over_the_county_line_in_groups() {
    let mut r = begin("navarro_east", &["run.origin=county_line", "infection.first_cases=8", "run.seed=3"]);
    r.run_ticks(200, "day").unwrap();
    let all = events(&mut r, "walked_in");
    assert!(all.len() >= 3, "{all:?}");
    assert_eq!(all.iter().map(|e| e["n"].as_i64().unwrap()).sum::<i64>(), 12);
    assert!(all.iter().all(|e| e["exit"] == all[0]["exit"]), "from the same direction");
    let t: Vec<i64> = all.iter().map(|e| e["t"].as_i64().unwrap()).collect();
    assert!(t[0] == 0 && t.windows(2).all(|w| (12..=48).contains(&(w[1] - w[0]))), "one to four hours apart: {t:?}");
    let z = &r.sim().Z;
    assert!((0..12).all(|k| z.person.data[k] == -1 || z.turned_tick.data[k] > 0), "nobody from here");
}

/// The surprise is one of the five, another for another seed, and the first line of the log does not
/// give it away.
#[test]
fn a_surprise_is_one_of_them_and_does_not_say_which() {
    let mut seen = std::collections::BTreeSet::new();
    for seed in 1..=40 {
        seen.insert(of(SURPRISE, seed).unwrap());
    }
    assert_eq!(seen.len(), ORIGINS.len());
    assert!(of("meteor", 1).unwrap_err().to_string().contains("county_line"));
    let seed = (1..).find(|&s| of(SURPRISE, s).unwrap() == "emergency_room").unwrap();
    let mut r = begin("small", &["run.origin=surprise", &format!("run.seed={seed}"), "infection.first_cases=4"]);
    assert!(events(&mut r, "start")[0]["a"].is_null());
    r.run_ticks(1, "day").unwrap();
    assert_eq!((events(&mut r, "outbreak")[0]["origin"].as_str(), infected(&r).len()), (Some("emergency_room"), 4));
}

/// Stopped in the ordinary morning and gone on with, the same outbreak to the byte.
#[test]
fn saved_before_it_begins_it_begins_the_same() {
    for origin in ["emergency_room", "county_line"] {
        let (snap, native) = start("small", &[&MORNING[..], &[&format!("run.origin={origin}")]].concat());
        let mut whole = attached(snap.clone(), &native);
        whole.run_ticks(220, "day").unwrap();
        let mut first = attached(snap, &native);
        first.run_ticks(100, "day").unwrap();
        let mut rest = resumed(&mut first, &native);
        rest.run_ticks(120, "day").unwrap();
        assert!(state(&mut whole) == state(&mut rest), "{origin}");
    }
}

/// Numbers of the player's own: the same choices and seed are the same run to the byte, another seed is
/// another run, and one that was put away in between goes on by the same numbers.
#[test]
fn what_was_chosen_stays_chosen() {
    let mut own = Rules::of("severe", "small").unwrap();
    (own.bite, own.durability, own.origin, own.morning) = (0.5, 1.5, "closed_doors".into(), false);
    let begin = |seed: i64| {
        let sets = own.sets("small", vec![format!("run.seed={seed}")]).unwrap();
        start("small", &sets.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let (snap, native) = begin(4);
    let mut whole = attached(snap, &native);
    whole.run_ticks(160, "day").unwrap();
    let (snap, native) = begin(4);
    let mut first = attached(snap, &native);
    first.run_ticks(70, "day").unwrap();
    let mut rest = resumed(&mut first, &native);
    let bite = |r: &Run| r.cfg.f("infection.bite_infect_prob").unwrap();
    assert_eq!((bite(&whole), bite(&rest)), (0.5, 0.5));
    rest.run_ticks(90, "day").unwrap();
    assert!(state(&mut whole) == state(&mut rest));
    let (snap, native) = begin(5);
    let mut other = attached(snap, &native);
    other.run_ticks(160, "day").unwrap();
    assert!(state(&mut whole) != state(&mut other));
}
