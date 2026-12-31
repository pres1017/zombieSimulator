//! `zsim step` and the file with everybody's week that `zsim start --native` writes beside a start: it is found
//! where it should be, it is never written over, and plans that are missing, altered or another start's are refused.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use sim_core::fixture::Fixture;

fn zsim(args: &[&str]) -> (bool, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let o = Command::new(env!("CARGO_BIN_EXE_zsim")).current_dir(root).args(args).output().unwrap();
    let out = if o.status.success() { o.stdout } else { o.stderr };
    (o.status.success(), String::from_utf8(out).unwrap())
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("zsim-plans-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        Dir(d)
    }
    fn at(&self, f: &str) -> String {
        self.0.join(f).to_str().unwrap().to_string()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A Monday at half past six, as mon.zsfx and mon.native.zsfx.
fn monday(d: &Dir, name: &str, seed: &str) {
    let seed = format!("run.seed={seed}");
    let (o, n) = (d.at(&format!("{name}.zsfx")), d.at(&format!("{name}.native.zsfx")));
    let mut args = vec!["start", "--config", "configs/small.yaml", "-o", &o, "--native", &n];
    for s in ["run.start_day_of_week=0", "run.start_hour=6.5", "run.outbreak=false", &seed] {
        args.extend(["--set", s]);
    }
    let (ok, out) = zsim(&args);
    assert!(ok, "{out}");
}

fn step(from: &str, ticks: &str, more: &[&str]) -> (bool, String) {
    zsim(&[&["step", from, "--ticks", ticks, "--through", "routine", "--quiet"], more].concat())
}

fn stepped(from: &str, ticks: &str, more: &[&str]) -> Value {
    let (ok, out) = step(from, ticks, more);
    assert!(ok, "{out}");
    serde_json::from_str(&out).unwrap()
}

fn refused(says: &str, from: &str, more: &[&str]) {
    let (ok, out) = step(from, "1", more);
    assert!(!ok && out.contains(says), "{more:?}: {out}");
}

/// The state in a file, without where it came from.
fn state(f: &str) -> Vec<u8> {
    let mut s = sim_core::state::Snapshot::read(f).unwrap();
    s.meta.provenance = Value::Null;
    s.encode("t").unwrap()
}

/// A start finds its plans beside it, and so does a save, wherever both are put. Without them nobody's day can be
/// played, only what comes before it. A run saved on the way is the same run, and one that is watched too.
#[test]
fn plans_are_found_beside_the_run() {
    let d = Dir::new("found");
    monday(&d, "mon", "1");
    let (mon, one, ten, two) = (d.at("mon.zsfx"), d.at("one.zsfx"), d.at("sub/ten.zsfx"), d.at("two.zsfx"));
    let out = stepped(&mon, "24", &["-o", &one]);
    assert_eq!(out["native_plans"]["resolved"], "found");
    assert!(out["native_plans"]["file"].as_str().unwrap().ends_with("mon.native.zsfx"));
    stepped(&mon, "10", &["-o", &ten]);
    let (ok, says) = step(&ten, "14", &["-o", &two]);
    assert!(!ok && says.contains("weekly plans") && says.contains("mon.native.zsfx"), "{says}");
    let (ok, says) = zsim(&["step", &ten, "--ticks", "2", "--through", "refuge", "--quiet"]);
    assert!(ok && serde_json::from_str::<Value>(&says).unwrap().get("native_plans").is_none(), "{says}");
    std::fs::copy(d.at("mon.native.zsfx"), d.at("sub/mon.native.zsfx")).unwrap();
    stepped(&ten, "14", &["-o", &two]);
    assert!(state(&one) == state(&two));
    let s = sim_core::state::Snapshot::read(&one).unwrap();
    assert!(s.sim.H.moving.data.iter().any(|&m| m), "half past eight, and nobody is on their way");
    let seen = stepped(&mon, "24", &["-o", &two, "--trace-household", "5"]);
    assert_eq!(seen["household_trace"].as_array().unwrap().len(), 24);
    assert!(state(&one) == state(&two));
}

#[test]
fn plans_of_another_start_or_altered_are_refused() {
    let d = Dir::new("refused");
    monday(&d, "mon", "1");
    monday(&d, "other", "2");
    let (mon, native, save, early) = (d.at("mon.zsfx"), d.at("mon.native.zsfx"), d.at("save.zsfx"), d.at("early.zsfx"));
    stepped(&mon, "2", &["-o", &save]);
    let (ok, out) = zsim(&["step", &mon, "--ticks", "2", "--through", "refuge", "--quiet", "-o", &early]);
    assert!(ok, "{out}");
    let other = d.at("other.native.zsfx");
    refused("another start", &mon, &["--native", &other]);
    refused("another start", &save, &["--native", &other]);
    // one block of somebody's week a quarter of an hour later
    let good = std::fs::read(&native).unwrap();
    let fx = Fixture::parse(good.clone()).unwrap();
    let at = fx.header["arrays"]["start.v2.ordinary.schedule.block.start"]["offset"].as_u64().unwrap() as usize;
    let mut bad = good.clone();
    bad[at] = bad[at].wrapping_add(15);
    // and the same week from another hour (the last `minute` of the header is the start's: 390, now 510)
    let head = good[..at].windows(12).rposition(|w| w == b"\"minute\":390").expect("the hour in the header");
    let mut later = good;
    later[head + 9..head + 12].copy_from_slice(b"510");
    for (name, bytes) in [("bad.native.zsfx", bad), ("later.native.zsfx", later)] {
        std::fs::write(d.at(name), bytes).unwrap();
        for from in [&mon, &early] {
            refused("does not hold the plans this start was built with", from, &["--native", &d.at(name)]);
        }
    }
    stepped(&mon, "1", &["--native", &native]);
}

/// Whatever is asked, the plans are not written over: not when they are named, nor found, nor through a link, nor
/// under another name, nor by a stage that does not read them. A save from before still goes on with them.
#[cfg(unix)]
#[test]
fn plans_are_never_written_over() {
    let d = Dir::new("kept");
    monday(&d, "mon", "1");
    let (mon, native, early) = (d.at("mon.zsfx"), d.at("mon.native.zsfx"), d.at("early.zsfx"));
    let before = std::fs::read(&native).unwrap();
    stepped(&mon, "3", &["-o", &early]);
    let (link, hard, renamed) = (d.at("link.zsfx"), d.at("hard.zsfx"), d.at("renamed.zsfx"));
    std::os::unix::fs::symlink(&native, &link).unwrap();
    std::fs::hard_link(&native, &hard).unwrap();
    std::fs::copy(&native, &renamed).unwrap();
    let round = d.at("sub/../mon.native.zsfx");
    let cases: [&[&str]; 8] = [
        &["--native", &native, "-o", &native],
        &["-o", &native],
        &["-o", &link],
        &["-o", &hard],
        &["-o", &round],
        &["-o", &renamed],
        &["--native", &link, "-o", &native],
        &["--native", &renamed, "-o", &renamed],
    ];
    for from in [&mon, &early] {
        for more in cases {
            refused("weekly plans file", from, more);
            assert!(std::fs::read(&native).unwrap() == before && std::fs::read(&renamed).unwrap() == before);
        }
    }
    let (ok, says) = zsim(&["step", &mon, "--ticks", "1", "--through", "refuge", "--quiet", "-o", &native]);
    assert!(!ok && says.contains("weekly plans file"), "{says}");
    assert!(std::fs::read(&native).unwrap() == before);
    let out = stepped(&early, "2", &[]);
    assert_eq!(out["native_plans"]["sha256"], sim_core::sha256::hex(&before).as_str());
}
