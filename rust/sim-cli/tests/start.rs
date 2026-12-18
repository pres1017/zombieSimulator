//! B3c: two fresh `zsim start` processes on the same bundled inputs (no Python, snapshots,
//! recorded draws or network) write byte-identical tick-zero and native files and report the
//! same logical summary, timings and memory excluded.

use std::path::Path;
use std::process::Command;

use serde_json::Value;

fn run(sets: &[&str], dir: &Path, tag: &str) -> (Value, Vec<u8>, Vec<u8>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (tz, nat) = (dir.join(format!("{tag}.zsfx")), dir.join(format!("{tag}.native.zsfx")));
    let mut c = Command::new(env!("CARGO_BIN_EXE_zsim"));
    c.args(["start", "--config", "configs/small.yaml", "--households", "0,5"]);
    for s in sets {
        c.args(["--set", s]);
    }
    let o = c.arg("-o").arg(&tz).arg("--native").arg(&nat).arg("--root").arg(&root).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let mut v: Value = serde_json::from_slice(&o.stdout).unwrap();
    for k in ["run", "out", "native"] {
        v.as_object_mut().unwrap().remove(k);
    }
    (v, std::fs::read(tz).unwrap(), std::fs::read(nat).unwrap())
}

#[test]
fn two_processes_write_the_same_start() {
    let dir = std::env::temp_dir().join(format!("zsim-start-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let day = ["run.start_day_of_week=2", "run.start_hour=10.5"];
    let (a, ta, na) = run(&day, &dir, "a");
    let (b, tb, nb) = run(&day, &dir, "b");
    assert_eq!(a, b);
    assert_eq!(ta, tb);
    assert_eq!(na, nb);
    assert_eq!(a["roundtrip"], true);
    for k in ["roster", "schedule", "cast", "start"] {
        assert_eq!(a["violations"][k], 0, "{k}");
    }
    assert!(a["summary"]["on_the_road"].as_u64().unwrap() > 0);
    assert!(a["households"].as_array().unwrap().len() == 2);
    // the native file names the tick-zero file it belongs to
    let (_, _, _, native) = sim_core::start::file::decode(na).unwrap();
    assert_eq!(native.version, sim_core::start::VERSION);
    let (c, tc, _) = run(&["run.seed=2"], &dir, "c");
    assert_ne!(ta, tc);
    assert_ne!(a["tickzero_sha256"], c["tickzero_sha256"]);
    std::fs::remove_dir_all(&dir).ok();
}
