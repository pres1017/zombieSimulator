//! B3b.1-B3b.3: two fresh `zsim population` processes on the same inputs agree on every
//! logical output (timings excluded), residents, weekly schedules and the starting cast alike,
//! and write identical population files apart from the run block.

use std::path::Path;
use std::process::Command;

use serde_json::Value;

fn run(seed: &str, out: &Path) -> Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let o = Command::new(env!("CARGO_BIN_EXE_zsim"))
        .args([
            "population",
            "--config",
            "configs/small.yaml",
            "--set",
            &format!("run.seed={seed}"),
            "--describe",
            "3",
            "-o",
        ])
        .arg(out)
        .arg("--root")
        .arg(&root)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let mut v: Value = serde_json::from_slice(&o.stdout).unwrap();
    v.as_object_mut().unwrap().remove("run");
    v.as_object_mut().unwrap().remove("out");
    v
}

#[test]
fn two_processes_build_the_same_people_weeks_and_start() {
    let dir = std::env::temp_dir().join(format!("zsim-pop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (fa, fb, fc) = (dir.join("a.zsfx"), dir.join("b.zsfx"), dir.join("c.zsfx"));
    let a = run("11", &fa);
    let b = run("11", &fb);
    assert_eq!(a, b);
    assert_eq!(a["violations"], 0);
    assert_eq!(a["schedule_violations"], 0);
    assert_eq!(a["schedule"]["care"]["unresolved_steps"], 0);
    assert_eq!(a["cast_violations"], 0);
    let strip = |p: &Path| {
        let (x, s, c) = sim_core::pop::file::decode_full(std::fs::read(p).unwrap()).unwrap();
        assert!(s.is_some() && c.is_some());
        sim_core::pop::file::encode_full(&x, s.as_ref(), c.as_ref(), None)
    };
    assert_eq!(strip(&fa), strip(&fb));
    let c = run("12", &fc);
    assert_ne!(a["structure_sha256"], c["structure_sha256"]);
    assert_ne!(a["schedule_sha256"], c["schedule_sha256"]);
    assert_ne!(a["cast_sha256"], c["cast_sha256"]);
    std::fs::remove_dir_all(&dir).ok();
}
