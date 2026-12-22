//! Phase 3 D1: the process itself is killed, again and again and at no particular moment, while it
//! plays and saves. What is there afterwards plays on to the same end as a run left alone.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

fn zsim(args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_zsim"));
    c.args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    c
}

fn done(args: &[&str]) -> Value {
    let o = zsim(args).output().unwrap();
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

#[test]
fn killed_at_any_moment() {
    let d = std::env::temp_dir().join(format!("zsim-kill-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = |n: &str| d.join(n).to_str().unwrap().to_string();
    let (a, b, la, lb) = (path("a"), path("b"), path("a.log"), path("b.log"));
    let new = ["--new", "--config", "configs/small.yaml", "--every", "0"];
    done(&[&["run", &a][..], &new].concat());
    done(&[&["run", &b][..], &new].concat());
    let alone = done(&["run", &a, "--ticks", "400", "--every", "0", "--digest", "--log", &la]);

    // saving after every tick, so that most kills land in the middle of a save
    let (mut kills, mut tick) = (0, 0);
    while tick < 200 {
        let mut p = zsim(&["run", &b, "--ticks", "400", "--every", "1"]).stdout(Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(900 + 37 * (kills % 11)));
        p.kill().unwrap();
        p.wait().unwrap();
        kills += 1;
        let saves = done(&["saves", &b, "--check"]);
        let last = saves["saves"].as_array().unwrap().last().unwrap()["tick"].as_i64().unwrap();
        assert!(last >= tick, "went back from {tick} to {last}");
        tick = last;
        assert!(kills < 100, "no headway: tick {tick}");
    }
    assert!(kills >= 5, "killed only {kills} times");
    let left = (400 - tick).to_string();
    let after = done(&["run", &b, "--ticks", &left, "--digest", "--log", &lb]);
    assert_eq!(after["opened"]["skipped"], serde_json::json!([]));
    assert_eq!((&alone["tick"], &alone["digest"]), (&after["tick"], &after["digest"]));
    assert!(std::fs::read(la).unwrap() == std::fs::read(lb).unwrap(), "the logs differ");

    // one bit of its past goes bad: it still plays, and a full check fails and names the part
    let part = std::fs::read_dir(Path::new(&b).join("hist")).unwrap().next().unwrap().unwrap().path();
    let mut bytes = std::fs::read(&part).unwrap();
    bytes[40] ^= 1;
    std::fs::write(&part, bytes).unwrap();
    done(&["run", &b, "--ticks", "0"]);
    done(&["saves", &b]);
    let o = zsim(&["saves", &b, "--check"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let said = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(said.contains(part.file_name().unwrap().to_str().unwrap()), "{said}");
    let _ = std::fs::remove_dir_all(&d);
}
