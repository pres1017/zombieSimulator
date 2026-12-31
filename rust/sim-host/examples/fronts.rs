//! Which buildings have their front against a neighbor's wall, and which other side looks at a road (Phase 5B):
//!
//!   cargo run --release -p sim-host --example fronts -- CONFIG
//!
//! For each kind: how many there are, how many are blocked in front, and the first few of those by number.

use std::collections::BTreeMap;
use std::time::Duration;

use sim_host::proto::land::Land;
use sim_host::{Host, Setup};

fn main() {
    let name = std::env::args().nth(1).unwrap();
    let d = std::env::temp_dir().join(format!("zsim-fronts-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    sim_host::runs::lay_out(&d).unwrap();
    let h = Host::start(Setup::New {
        dir: d.join("run"),
        root: d.clone(),
        config: Some(format!("configs/{name}.yaml").into()),
        sets: vec!["run.seed=1".into()],
    });
    let map = loop {
        if let Some(m) = h.map() {
            break m;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let land = Land::of(&map, true);
    let mut by: BTreeMap<i8, (usize, usize, Vec<usize>)> = BTreeMap::new();
    for (k, h) in map.houses.iter().enumerate().filter(|(_, h)| !matches!(h.kind, 22..=24)) {
        let e = by.entry(h.kind).or_default();
        e.0 += 1;
        if land.shut(k as u32) {
            e.1 += 1;
            if e.2.len() < 8 {
                e.2.push(k);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&d);
    for (kind, (all, shut, some)) in &by {
        println!("kind {kind:2}: {all:6} buildings, {shut:5} shut in front {some:?}");
    }
}
