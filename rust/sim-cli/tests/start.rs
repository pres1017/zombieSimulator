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

fn zsim_start(extra: &[&std::ffi::OsStr]) -> std::process::Output {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Command::new(env!("CARGO_BIN_EXE_zsim"))
        .args(["start", "--config", "configs/small.yaml"])
        .args(extra)
        .arg("--root")
        .arg(&root)
        .output()
        .unwrap()
}

/// `-o` and `--native` naming one file (directly, through `./` or `..`, or a hard link) are
/// refused before anything is written: an existing file there stays untouched.
#[test]
fn one_file_for_both_outputs_is_refused_and_left_alone() {
    let dir = std::env::temp_dir().join(format!("zsim-same-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let f = dir.join("run.zsfx");
    std::fs::write(&f, b"sentinel").unwrap();
    let link = dir.join("link.zsfx");
    std::fs::hard_link(&f, &link).unwrap();
    let dotted = dir.join("sub/../run.zsfx");
    for other in [&f, &dotted, &link] {
        let o = zsim_start(&["-o".as_ref(), f.as_os_str(), "--native".as_ref(), other.as_os_str()]);
        assert!(!o.status.success());
        assert!(String::from_utf8_lossy(&o.stderr).contains("same file"), "{}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(std::fs::read(&f).unwrap(), b"sentinel");
    }
    // a new file, named twice
    let new = dir.join("new.zsfx");
    let o = zsim_start(&["-o".as_ref(), new.as_os_str(), "--native".as_ref(), new.as_os_str()]);
    assert!(!o.status.success());
    assert!(!new.exists());
    std::fs::remove_dir_all(&dir).ok();
}

/// With two paths, the companion names the SHA-256 of the tick-zero file as written.
#[test]
fn the_companion_names_the_written_snapshot() {
    let dir = std::env::temp_dir().join(format!("zsim-pair-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (tz, nat) = (dir.join("run.zsfx"), dir.join("run.native.zsfx"));
    let o = zsim_start(&["-o".as_ref(), tz.as_os_str(), "--native".as_ref(), nat.as_os_str()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["roundtrip"], true);
    let snap = std::fs::read(&tz).unwrap();
    let sha = sim_core::sha256::hex(&snap);
    assert_eq!(v["tickzero_sha256"], sha.as_str());
    let fx = sim_core::fixture::Fixture::parse(std::fs::read(&nat).unwrap()).unwrap();
    assert_eq!(fx.header["start"]["tickzero_sha256"], sha.as_str());
    assert_eq!(v["native_sha256"], sim_core::sha256::hex(&std::fs::read(&nat).unwrap()).as_str());
    std::fs::remove_dir_all(&dir).ok();
}

/// A symlink to a file that does not exist yet, named as one output while its target is the
/// other, is refused in either order before anything is written: the target stays absent and
/// the link unchanged.
#[cfg(unix)]
#[test]
fn a_dangling_symlink_output_is_refused() {
    let dir = std::env::temp_dir().join(format!("zsim-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (run, link) = (dir.join("run.zsfx"), dir.join("native.link"));
    std::os::unix::fs::symlink("run.zsfx", &link).unwrap();
    for (o, n) in [(&run, &link), (&link, &run)] {
        let out = zsim_start(&["-o".as_ref(), o.as_os_str(), "--native".as_ref(), n.as_os_str()]);
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("symlink to nothing"),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!run.exists());
        assert_eq!(std::fs::read_link(&link).unwrap(), Path::new("run.zsfx"));
    }
    // a live link to the other output is the same file
    std::fs::write(&run, b"sentinel").unwrap();
    let out = zsim_start(&["-o".as_ref(), run.as_os_str(), "--native".as_ref(), link.as_os_str()]);
    assert!(!out.status.success());
    assert_eq!(std::fs::read(&run).unwrap(), b"sentinel");
    std::fs::remove_dir_all(&dir).ok();
}
