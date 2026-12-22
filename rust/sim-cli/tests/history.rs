//! `zsim history`: every question it takes, asked of a short run, and asked again at a moment in
//! the middle of it, which must tell nothing of what came after.

use std::path::Path;
use std::process::Command;

fn zsim(args: &[&str]) -> (bool, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let o = Command::new(env!("CARGO_BIN_EXE_zsim")).args(args).current_dir(root).output().unwrap();
    (o.status.success(), String::from_utf8(o.stdout).unwrap() + &String::from_utf8_lossy(&o.stderr))
}

#[test]
fn every_question_has_an_answer() {
    let dir = std::env::temp_dir().join(format!("zsim-history-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let d = dir.to_str().unwrap();
    let log = dir.with_extension("log");
    let l = log.to_str().unwrap();
    let (ok, out) = zsim(&["run", d, "--new", "--config", "configs/small.yaml", "--ticks", "60", "--log", l]);
    assert!(ok, "{out}");
    let lines: Vec<serde_json::Value> =
        std::fs::read_to_string(&log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let death = lines.iter().find(|e| e["k"] == "death").unwrap();
    let (t, who, b) = (death["t"].as_i64().unwrap(), death["a"].to_string(), death["bld"].to_string());
    let group = lines.iter().find(|e| e["k"] == "group_formed").unwrap()["g"].to_string();
    let z = lines.iter().find(|e| e["k"] == "turned").unwrap()["z"].to_string();
    let town = death["place"].as_str().unwrap();
    let before = t.to_string();
    let after = (t + 1).to_string();

    for q in [
        vec!["person", &who],
        vec!["knew", &who],
        vec!["household", &who],
        vec!["building", &b],
        vec!["group", &group],
        vec!["undead", &z],
        vec!["area", town],
        vec!["area", "5000,5000", "800"],
        vec![],
    ] {
        let (ok, whole) = zsim(&[&["history", d], &q[..]].concat());
        assert!(ok && whole.lines().count() > 1, "{q:?}: {whole}");
        assert!(!whole.contains("timer_min"), "{q:?}: {whole}");
        let (ok, then) = zsim(&[&["history", d, "--at", &before], &q[..]].concat());
        assert!(ok && then.starts_with("As of ") && then != whole, "{q:?}: {then}");
    }
    let dead =
        |at: &str| zsim(&["history", d, "--at", at, "person", &who]).1.lines().nth(1).unwrap().contains(": dead");
    assert!(!dead(&before) && dead(&after));
    assert!(!zsim(&["history", d, "person", "Nobody Atall"]).0);
    assert!(!zsim(&["history", d, "fortune"]).0);
    let (ok, out) = zsim(&["history-bench", d, "--repeat", "3"]);
    assert!(ok && out.contains("person_standing"), "{out}");
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_file(&log).unwrap();
}
