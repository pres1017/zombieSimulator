//! Phase 3 D1: what `zsim saves --check` says of a run with branches.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};

fn zsim(args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_zsim"));
    c.args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    c.output().unwrap()
}

/// The same day played twice from one save, with checkpoints at other times: the two branches have
/// the same lines in a file each. One of the files goes bad, and only its branch is said to have
/// lost its past, whichever of the two is looked at first.
#[test]
fn each_branch_has_its_own_past() {
    let d = std::env::temp_dir().join(format!("zsim-saves-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let dir = d.to_str().unwrap();
    let run = |args: &[&str]| -> Value {
        let o = zsim(&[&["run", dir][..], args].concat());
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice::<Value>(&o.stdout).unwrap()["head"]["seq"].clone()
    };
    run(&["--new", "--config", "configs/small.yaml", "--ticks", "0", "--save", "start"]);
    let one = run(&["--from", "1", "--ticks", "288", "--every", "0", "--save", "one"]);
    let two = run(&["--from", "1", "--ticks", "288", "--every", "72", "--save", "two"]);

    let check = || {
        let o = zsim(&["saves", dir, "--check"]);
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        (o.status.code(), v["saves"].as_array().unwrap().clone())
    };
    let (code, saves) = check();
    assert_eq!(code, Some(0), "{saves:?}");
    let store = sim_core::save::Store::open_read_only(&d).unwrap();
    let day = |seq: &Value| {
        let all = store.list().unwrap().into_iter().filter_map(|c| c.1.ok());
        let ck = all.into_iter().find(|c| json!(c.seq) == *seq).unwrap();
        ck.history[0].file.clone()
    };
    let (a, b) = (day(&one), day(&two));
    let read = |f: &str| std::fs::read(d.join("hist").join(f)).unwrap();
    assert!(a != b && read(&a) == read(&b), "the case this is about: {a} {b}");

    for (bad, branch) in [(&b, &two), (&a, &one)] {
        let good = read(bad);
        let mut bytes = good.clone();
        bytes[40] ^= 1;
        std::fs::write(d.join("hist").join(bad), bytes).unwrap();
        let (code, saves) = check();
        assert_eq!(code, Some(1));
        let lost = |seq: &Value| saves.iter().find(|s| s["seq"] == *seq).unwrap()["lost_history"].clone();
        let said = lost(branch);
        assert!(said.as_array().unwrap().len() == 1 && said[0].as_str().unwrap().contains(bad.as_str()), "{said}");
        assert_eq!(lost(if branch == &two { &one } else { &two }), json!([]));
        std::fs::write(d.join("hist").join(bad), good).unwrap();
    }
    let _ = std::fs::remove_dir_all(&d);
}
