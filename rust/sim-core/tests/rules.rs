//! What a player sets for a new run by hand, over a named outbreak.

use std::path::{Path, PathBuf};

use serde_json::json;
use sim_core::init::rules::{Rules, BEGINNINGS, KINDS};
use sim_core::init::severity::SEVERITIES;
use sim_core::init::{py::Py, stage};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn played(r: &Rules, seed: i64) -> Py {
    let sets = r.sets("small", vec![format!("run.seed={seed}")]).unwrap();
    stage::run(&root(), Some(Path::new("configs/small.yaml")), &sets).unwrap().config_after
}

fn at(c: &Py, k: &str) -> f64 {
    c.path(k).and_then(|v| v.as_f64()).unwrap_or_else(|| panic!("{k}"))
}

/// Untouched, a named outbreak is just what it was before there were rules.
#[test]
fn a_named_outbreak_as_it_comes_adds_nothing() {
    for s in &SEVERITIES {
        for county in ["small", "navarro"] {
            let r = Rules::read(&json!({"severity": s.key}), county).unwrap();
            assert_eq!(r, Rules::of(s.key, county).unwrap());
            assert_eq!(r.sets(county, vec![]).unwrap(), sim_core::init::severity::with(s.key, county, vec![]).unwrap());
            let t = r.tell(county).unwrap();
            assert_eq!((t["name"].as_str(), t["changed"].as_array().unwrap().len()), (Some(s.name), 0));
        }
    }
}

/// And what comes with it that no slider shows is said: with these two that is all that differs.
#[test]
fn what_no_slider_shows_is_said() {
    let said = |key: &str, origin: &str| {
        let r = Rules::read(&json!({"severity": key, "origin": origin}), "navarro").unwrap();
        r.tell("navarro").unwrap()["besides"].as_array().unwrap().iter().map(|x| x.to_string()).collect::<String>()
    };
    let (hard, severe) = (said("hard_won", "emergency_room"), said("severe", "emergency_room"));
    assert!(hard.contains("Guard") && !severe.contains("Guard"), "{hard} {severe}");
    assert!(severe.contains("16 people") && hard.contains("8 people"));
    assert!(said("catastrophic", "patient_zero").contains("one person"));
    // (how many it began with would tell how it began)
    assert!(!said("severe", "surprise").contains("at first"));
}

/// What the screen shows for a named outbreak is about what its strains come to.
#[test]
fn what_is_shown_is_what_the_strains_come_to() {
    for s in &SEVERITIES {
        let r = Rules::of(s.key, "small").unwrap();
        for (key, shown) in [("encounter.zombie_toughness", r.durability), ("specials.runner", r.shares[0])] {
            let mean = (1..=40).map(|k| at(&played(&r, k), key).ln()).sum::<f64>() / 40.0;
            let off = (mean.exp() / shown).ln().abs();
            assert!(off < 0.12, "{} {key}: {} for {shown}", s.key, mean.exp());
        }
    }
}

/// What was changed is played to the letter, whatever the seed; the rest is the strain's still.
#[test]
fn what_is_set_by_hand_no_strain_moves() {
    let set = json!({"severity": "severe", "bite": 0.4, "durability": 1.5, "shares": {"runner": 0.3}});
    let r = Rules::read(&set, "small").unwrap();
    assert_eq!(r.changed("small").unwrap(), ["bite", "durability", "shares"]);
    assert_eq!(r.tell("small").unwrap()["name"], "Custom");
    let own = Rules::of("severe", "small").unwrap();
    for seed in 1..=3 {
        let (c, was) = (played(&r, seed), played(&own, seed));
        assert_eq!(at(&c, "infection.bite_infect_prob"), 0.4);
        assert_eq!(at(&c, "encounter.zombie_toughness"), 1.5);
        for (k, x) in KINDS.iter().zip(r.shares) {
            assert_eq!(at(&c, &format!("specials.{}", k.0)), x, "{}", k.0);
        }
        for k in ["zombies.pursue_mps", "zombies.push_strength", "infection.scratch_carries"] {
            assert_eq!(at(&c, k), at(&was, k), "{k} was not touched");
        }
    }
    // set back to what it was, it is the named outbreak again
    let back = Rules { bite: own.bite, durability: own.durability, shares: own.shares, ..r };
    assert_eq!(back, own);
    assert!(back.changed("small").unwrap().is_empty());
}

/// How it begins and the day before it are choices of their own: they make nothing Custom.
#[test]
fn a_beginning_goes_with_any_name() {
    for (key, _, about) in BEGINNINGS {
        let set = json!({"severity": "severe", "origin": key, "morning": true});
        let r = Rules::read(&set, "small").unwrap();
        assert!(!about.is_empty() && r.changed("small").unwrap().is_empty());
        let c = played(&r, 1);
        assert_eq!((at(&c, "run.start_hour"), at(&c, "run.outbreak_after_min")), (6.0, 840.0));
        assert_eq!(sim_core::tick::origin::asked(&c, 5.0).unwrap(), (key.to_string(), 168));
        assert_eq!(
            (r.tell("small").unwrap()["origin"].as_str(), &r.tell("small").unwrap()["name"]),
            (Some(key), &json!("Severe"))
        );
    }
}

#[test]
fn what_cannot_be_is_refused() {
    let no = |v| Rules::read(&v, "small").unwrap_err();
    assert!(no(json!({"severity": "mild"})).contains("hard_won"));
    assert!(no(json!({"severity": "severe", "bite": 1.2})).contains("bite"));
    assert!(no(json!({"severity": "severe", "scratch": -0.1})).contains("scratch"));
    assert!(no(json!({"severity": "severe", "durability": 0})).contains("Durability"));
    assert!(no(json!({"severity": "severe", "shares": {"howler": -0.01}})).contains("howlers"));
    assert!(no(json!({"severity": "severe", "shares": {"runner": 0.7, "lurker": 0.4}})).contains("more than there are"));
    assert!(no(json!({"severity": "severe", "shares": {"giant": 0.1}})).contains("giant"));
    assert!(no(json!({"severity": "severe", "origin": "meteor"})).contains("meteor"));
    assert!(no(json!({"severity": "severe", "speed": 2})).contains("speed"));
    let all = json!({"severity": "severe", "shares": {"runner": 0.5, "lurker": 0.3, "howler": 0.2, "brute": 0}});
    assert_eq!(Rules::read(&all, "small").unwrap().standard(), 0.0, "all of them special is allowed");
    // with none at all, their shares do not matter
    let off = Rules::read(&json!({"severity": "severe", "specials": false}), "small").unwrap();
    assert_eq!((off.standard(), off.changed("small").unwrap()), (1.0, vec!["specials"]));
}
