//! The outbreaks a player can ask for by name.

use std::path::{Path, PathBuf};

use sim_core::init::severity::{of, with, SEVERITIES};
use sim_core::init::stage;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// How each trait of the strain came out: its value in the configuration the run is played with.
fn drawn(key: &str, seed: i64) -> Vec<f64> {
    let sets = with(key, "small", vec![format!("run.seed={seed}")]).unwrap();
    let cfg = stage::run(&root(), Some(Path::new("configs/small.yaml")), &sets).unwrap().config_after;
    ["encounter.zombie_toughness", "zombies.push_strength", "encounter.bite_mult", "zombies.pursue_mps"]
        .iter()
        .map(|k| cfg.path(k).and_then(|v| v.as_f64()).unwrap())
        .collect()
}

/// Whatever the seed, a worse outbreak has worse undead: together, their toughness, strength, grip
/// and speed never cross over from one name to another.
#[test]
fn a_name_means_the_same_for_every_seed() {
    let all = |key: &str| (1..=12).map(|s| drawn(key, s).iter().product::<f64>()).collect::<Vec<_>>();
    let (mild, severe, worst) = (all("contained"), all("severe"), all("catastrophic"));
    let most = |v: &[f64]| v.iter().copied().fold(f64::MIN, f64::max);
    let least = |v: &[f64]| v.iter().copied().fold(f64::MAX, f64::min);
    assert!(most(&mild) < least(&severe), "{mild:?} {severe:?}");
    assert!(most(&severe) < least(&worst), "{severe:?} {worst:?}");
    // and still no two seeds are quite alike
    let mut v = severe;
    v.sort_by(f64::total_cmp);
    assert!(v.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn names_are_known_and_can_be_overruled() {
    assert!(with("mild", "small", vec![]).unwrap_err().contains("hard_won"));
    let s = with("severe", "navarro", vec!["strain.virulence=1".into()]).unwrap();
    assert_eq!(s.last().unwrap(), "strain.virulence=1", "what is asked for by hand wins");
    assert!(SEVERITIES.iter().all(|s| of(s.key).is_some_and(|x| x.name == s.name) && !s.about.is_empty()));
}
