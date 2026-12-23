//! `zsim run --export/--watch`, `zsim export` and `zsim play`: a run comes to the same however it
//! is watched and written down; the folder the desktop tools read is the same whether made beside
//! the run or from its start again; and a pipe is enough to play a run back.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

const TICKS: &str = "150";

fn command(args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_zsim"));
    c.args(args).current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    c
}

fn zsim(args: &[&str]) -> (bool, String) {
    let o = command(args).output().unwrap();
    (o.status.success(), String::from_utf8(o.stdout).unwrap() + &String::from_utf8_lossy(&o.stderr))
}

/// Where a test keeps its runs; gone when it ends.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("zsim-export-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn at(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_string()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Plays the small county into `d/name`: the last line it prints, all the others, and its log.
fn play(d: &Dir, name: &str, more: &[&str]) -> (Value, Vec<String>, String) {
    let (dir, log) = (d.at(name), d.at(&format!("{name}.log")));
    let seed = "run.seed=4"; // (someone leads a band to safety early on)
    let run = [
        "run",
        &dir,
        "--new",
        "--config",
        "configs/small.yaml",
        "--set",
        seed,
        "--ticks",
        TICKS,
        "--digest",
        "--log",
        &log,
    ];
    let (ok, out) = zsim(&[&run, more].concat());
    assert!(ok, "{more:?}: {out}");
    let mut lines: Vec<String> = out.lines().map(String::from).collect();
    let last = serde_json::from_str(&lines.pop().unwrap()).unwrap();
    (last, lines, std::fs::read_to_string(log).unwrap())
}

fn files(dir: &str) -> BTreeSet<String> {
    let names = |d: &Path| -> Vec<String> {
        std::fs::read_dir(d).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect()
    };
    let frames = names(&Path::new(dir).join("frames")).into_iter().map(|f| format!("frames/{f}"));
    names(Path::new(dir)).into_iter().filter(|f| f != "frames").chain(frames).collect()
}

/// (Many gzip members end to end, as `zcat` and Python read them.)
fn gunzip(f: &str) -> String {
    let o = Command::new("gzip").args(["-dc", f]).output().unwrap();
    assert!(o.status.success(), "{f}");
    String::from_utf8(o.stdout).unwrap()
}

#[test]
fn a_run_is_the_same_however_it_is_watched_and_written_down() {
    let d = Dir::new("same");
    let (plain, said, log) = play(&d, "plain", &[]);
    assert!(said.is_empty());
    let (digest, log) = (&plain["digest"], &log);
    let x = [d.at("x1"), d.at("x2"), d.at("x3")];
    let near =
        r#"{"around":[7,300],"every":3,"events":"detail","show":["people","undead","houses","sounds","corners"]}"#;
    let ways: [(&str, Vec<&str>); 5] = [
        ("unrecorded", vec!["--no-record"]),
        ("every_tick", vec!["--export", &x[0]]),
        ("seldom", vec!["--export", &x[1], "--frames", "50", "--every", "20"]),
        ("no_frames", vec!["--export", &x[2], "--frames", "0", "--no-record"]),
        ("watched", vec!["--watch", near, "--watch", "{}"]),
    ];
    std::thread::scope(|s| {
        for (name, more) in &ways {
            let d = &d;
            s.spawn(move || {
                let (end, said, its) = play(d, name, more);
                assert_eq!(&end["digest"], digest, "{name}");
                assert!(its == *log, "{name}: another log");
                assert_eq!(said.is_empty(), *name != "watched", "{name}");
            });
        }
    });
    let frames = |x: &str| files(x).iter().filter(|f| f.starts_with("frames/")).count();
    assert!(frames(&x[0]) > frames(&x[1]) && frames(&x[1]) > 0 && frames(&x[2]) == 0);
}

#[test]
fn an_export_is_the_same_made_beside_the_run_or_afterwards() {
    let d = Dir::new("export");
    let (live, again, record, part) = (d.at("live"), d.at("again"), d.at("record"), d.at("part"));
    let late = d.at("late");
    let (_, _, log) = play(&d, "run", &["--export", &live]);
    let dir = d.at("run");
    let said: Vec<(bool, String)> = std::thread::scope(|s| {
        [
            vec!["export", &dir, &again, "--again"],
            vec!["export", &dir, &record],
            vec!["export", &dir, &part, "--from", "100"],
            vec!["export", &dir, &late, "--from", "100", "--again"],
        ]
        .map(|a| s.spawn(move || zsim(&a)))
        .into_iter()
        .map(|t| t.join().unwrap())
        .collect()
    });
    assert!(said.iter().all(|s| s.0), "{said:?}");
    assert_eq!(files(&live), files(&again));
    let mut from_record = files(&record);
    from_record.insert("progress.json".into()); // (that one is of a run in play)
    assert_eq!(files(&live), from_record);
    assert!(files(&part).len() < files(&record).len());
    for f in files(&live).iter().filter(|f| !["progress.json", "summary.json"].contains(&f.as_str())) {
        // (these two say how long it took)
        assert!(
            std::fs::read(d.0.join("live").join(f)).unwrap() == std::fs::read(d.0.join("again").join(f)).unwrap(),
            "{f}"
        );
    }
    // from a later tick on, the frames are the same ones (but the first, which has everything in it)
    assert_eq!(files(&part), files(&late).into_iter().filter(|f| f != "progress.json").collect());
    let hours: Vec<String> = files(&late).into_iter().filter(|f| f.starts_with("frames/")).skip(1).collect();
    assert!(hours.len() > 2);
    for f in hours {
        assert!(
            std::fs::read(d.0.join("late").join(&f)).unwrap() == std::fs::read(d.0.join("live").join(&f)).unwrap(),
            "{f}"
        );
    }
    // the log is the run's own, but for the names two kinds go by there
    let theirs = |log: &str| {
        log.replace(r#""k":"led_out""#, r#""k":"led_by""#).replace(r#""k":"band_safe""#, r#""k":"led_out""#)
    };
    for x in [&live, &record, &part] {
        assert!(gunzip(&format!("{x}/events.jsonl.gz")) == theirs(&log), "{x}");
    }
    assert!(log.contains("band_safe"), "nobody was led out: the names went untried");
    // what is there already is not written over
    let (ok, said) = zsim(&["export", &dir, &record]);
    assert!(!ok && said.contains("a run in it already"), "{said}");
}

#[test]
fn a_pipe_is_enough_to_play_a_run_back() {
    let d = Dir::new("play");
    play(&d, "run", &[]);
    let mut c = command(&["play", &d.at("run")]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let asked = [
        json!({"do": "info"}),
        json!({"do": "lens", "every": 12}),
        json!({"do": "seek", "tick": 60}),
        json!({"do": "step", "ticks": 12}),
        json!({"do": "fly"}),
        json!({"do": "person", "id": 7}),
        json!({"do": "population", "every": 24}),
    ];
    let mut pipe = c.stdin.take().unwrap();
    asked.iter().for_each(|q| writeln!(pipe, "{q}").unwrap());
    drop(pipe);
    let out = String::from_utf8(c.wait_with_output().unwrap().stdout).unwrap();
    let said: Vec<Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(said.len(), asked.len());
    assert_eq!((&said[2]["tick"], &said[3]["tick"]), (&json!(60), &json!(72)));
    assert!(said[4]["error"].as_str().is_some_and(|e| e.contains("fly")), "{}", said[4]);
    assert!(said.iter().enumerate().all(|(k, a)| k == 4 || a["error"].is_null()), "{said:?}");
}
