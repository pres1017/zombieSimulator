//! The fights of a run of East Navarro, for the choice of what to film (Phase 3F.5):
//!
//!   cargo run --release -p sim-host --example fights -- SEVERITY SEED TICKS [TICK ...]
//!
//! One line for each: when and where, who took part, what they did and what came of it. Those of TICK
//! blow by blow.

use std::collections::BTreeMap;
use std::time::Duration;

use sim_core::tick::blows::{Came, Deed};
use sim_host::{Host, Phase, Setup};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (how, seed, ticks) = (a[0].as_str(), a[1].as_str(), a[2].parse::<i64>().unwrap());
    let closely: Vec<i64> = a[3..].iter().map(|t| t.parse().unwrap()).collect();
    let root = std::env::temp_dir().join(format!("zsim-fights-{}", std::process::id()));
    sim_host::runs::lay_out(&root).unwrap();
    // (as the app begins one)
    let sets = vec![format!("run.seed={seed}"), "run.routing_cache_trees=150".into()];
    let h = Host::start(Setup::New {
        dir: root.join("run"),
        root: root.clone(),
        config: Some("configs/navarro_east.yaml".into()),
        sets: sim_host::severity::with(how, "navarro_east", sets).unwrap(),
    });
    while h.status().phase == Phase::Starting {
        std::thread::sleep(Duration::from_millis(5));
    }
    for t in 1..ticks {
        h.until(t);
        let s = loop {
            assert!(h.status().phase != Phase::Failed, "{:?}", h.status());
            match h.snap().filter(|s| s.tick == t) {
                Some(s) => break s,
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        };
        for c in s.clashes.iter() {
            let mut did = BTreeMap::<String, usize>::new();
            for b in &c.blows {
                let of =
                    if b.deed == Deed::Shot || b.deed == Deed::Swing { format!("{:?} ", b.arm) } else { String::new() };
                let what = if b.came == Came::Nothing { String::new() } else { format!(" {:?}", b.came) };
                *did.entry(format!("{of}{:?}{what}", b.deed)).or_default() += 1;
            }
            let did: Vec<String> = did.into_iter().map(|(k, n)| format!("{n} {k}")).collect();
            let (m, p) = (t * 5 + 20 * 60, c.people.first().map_or((0, 0.0, 0.0), |p| (p.id, p.x, p.y)));
            println!(
                "{t}\tday {} {:02}:{:02}\t{:?}\tb {} floor {}\t{} people {} undead\tperson {} at {:.0},{:.0}\t{}",
                m / 1440,
                m / 60 % 24,
                m % 60,
                c.how,
                c.b,
                c.floor,
                c.people.len(),
                c.undead.len(),
                p.0,
                p.1,
                p.2,
                did.join(", ")
            );
            for b in c.blows.iter().filter(|_| closely.contains(&t)) {
                println!("\t\tround {}: {} {:?} {:?} at {}: {:?}", b.round, b.by, b.deed, b.arm, b.at, b.came);
            }
        }
    }
    drop(h);
    let _ = std::fs::remove_dir_all(&root);
}
