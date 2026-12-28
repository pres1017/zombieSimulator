//! The runs kept on this device: a folder each, under one.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sim_core::history::Facts;
use sim_core::init::rules::Rules;
use sim_core::save::{Checkpoint, Store};

/// What the player chose for a run, beside its saves. The run is played without it.
pub const ABOUT: &str = "about.json";

/// The counties there are, by the name of their configuration.
pub const COUNTIES: [(&str, &str, &str); 3] = [
    ("small", "Little Tallis", "A made-up county of 10,000"),
    ("navarro_east", "East Navarro", "The country around Kerens, Texas: 8,900 people"),
    ("navarro", "Navarro County", "All of it: 57,200 people. Slow on a phone"),
];

macro_rules! map_files {
    ($($name:literal),*) => {
        [$(($name, include_bytes!(concat!("../../../maps/", $name)) as &[u8])),*]
    };
}

/// The maps, in the app itself: a phone has no folder of them.
const MAPS: [(&str, &[u8]); 6] = map_files!(
    "navarro/world.json",
    "navarro/world.npz",
    "navarro/build_report.md",
    "navarro_east/world.json",
    "navarro_east/world.npz",
    "navarro_east/build_report.md"
);
const CONFIGS: [(&str, &str); 3] = [
    ("small", include_str!("../../../configs/small.yaml")),
    ("navarro_east", include_str!("../../../configs/navarro_east.yaml")),
    ("navarro", include_str!("../../../configs/navarro.yaml")),
];

/// The rules of a new run in a county, from what a screen asks for (JSON).
pub fn rules(county: &str, asked: &str) -> Result<Rules, String> {
    let v = serde_json::from_str(asked).map_err(|e| format!("the rules are not JSON: {e}"))?;
    Rules::read(&v, county)
}

/// What rules come to: all of them, what they are called and which were changed by hand; or
/// `{"error": why}`.
pub fn told(county: &str, asked: &str) -> Value {
    rules(county, asked).and_then(|r| r.tell(county)).unwrap_or_else(|why| json!({"error": why}))
}

/// Lay out what making a run reads (maps, configurations) under `root`, unless it is there.
pub fn lay_out(root: &Path) -> Result<(), String> {
    let put = |p: PathBuf, b: &[u8]| -> Result<(), String> {
        if std::fs::read(&p).is_ok_and(|old| old == b) {
            return Ok(());
        }
        let bad = |e: std::io::Error| format!("{}: {e}", p.display());
        std::fs::create_dir_all(p.parent().expect("in a folder")).map_err(bad)?;
        // (whole or not at all: the app may be stopped here too)
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, b).and_then(|_| std::fs::rename(&tmp, &p)).map_err(bad)
    };
    MAPS.iter().try_for_each(|(n, b)| put(root.join("maps").join(n), b))?;
    CONFIGS.iter().try_for_each(|(n, t)| put(root.join("configs").join(format!("{n}.yaml")), t.as_bytes()))
}

fn save(c: &Checkpoint) -> Value {
    // (the infected live, and nobody knows of all of them: counted in, as on the map)
    json!({"seq": c.seq, "name": c.name, "tick": c.tick, "day": c.day, "minute": c.minute as i64,
           "living": c.living + c.infected, "dead": c.dead, "undead": c.undead, "saved_at": c.saved_at})
}

/// Every run under `dir`, the last played first, with its saves, newest first. One that cannot be
/// opened is listed with the reason.
pub fn list(dir: &Path) -> Value {
    let mut out = vec![];
    for d in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|d| d.path()).filter(|d| d.is_dir()) {
        let about = std::fs::read_to_string(d.join(ABOUT)).ok().and_then(|t| serde_json::from_str(&t).ok());
        let mut one = json!({"dir": d.to_string_lossy(), "about": about.unwrap_or(Value::Null), "saves": []});
        match Store::open_read_only(&d).and_then(|s| s.list()) {
            Ok(l) => {
                let mut good: Vec<Checkpoint> = l.into_iter().filter_map(|c| c.1.ok()).collect();
                good.sort_by_key(|c| std::cmp::Reverse(c.seq));
                one["saved_at"] = json!(good.first().map(|c| c.saved_at));
                one["saves"] = good.iter().map(save).collect();
            }
            Err(e) => one["error"] = json!(e.to_string()),
        }
        out.push(one);
    }
    out.sort_by_key(|r| std::cmp::Reverse(r["saved_at"].as_u64().unwrap_or(0)));
    out.into()
}

/// The day and time of a tick, as a player reads it: the first evening is day 0, as everywhere
/// in the engine and its tools.
pub fn clock(f: &Facts, tick: i64) -> String {
    let m = (f.start_min + tick as f64 * f.tick_min) as i64;
    format!("Day {}, {:02}:{:02}", m.div_euclid(1440), m.rem_euclid(1440) / 60, m.rem_euclid(60))
}
