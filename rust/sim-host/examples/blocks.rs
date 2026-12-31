//! Which blocks lived through all of it: people left in a hurry, some were lost there, and others came back (Phase 5B):
//!
//!   cargo run --release -p sim-host --example blocks -- CONFIG SEVERITY SEED TICK
//!
//! For the ten fullest squares of 120 m: how many homes, and by day how often each thing happened in it.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use sim_host::marks::What;
use sim_host::{Host, Phase, Setup};

const ASKED: [What; 8] =
    [What::Fled, What::Breached, What::Died, What::LeftCar, What::Crashed, What::Storm, What::Cleared, What::CameBack];

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let d = std::env::temp_dir().join(format!("zsim-blocks-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    sim_host::runs::lay_out(&d).unwrap();
    let sets = vec![format!("run.seed={}", a[2]), "run.routing_cache_trees=150".into()];
    let h = Host::start(Setup::New {
        dir: d.join("run"),
        root: d.clone(),
        config: Some(format!("configs/{}.yaml", a[0]).into()),
        sets: sim_host::severity::with(&a[1], &a[0], sets).unwrap(),
    });
    let end: i64 = a[3].parse().unwrap();
    h.until(end);
    let s = loop {
        assert!(h.status().phase != Phase::Failed, "{:?}", h.status());
        if let Some(s) = h.snap().filter(|s| s.tick == end) {
            break s;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let map = h.map().unwrap();
    let mut homes: HashMap<(i32, i32), usize> = HashMap::new();
    let at = |x: f32, y: f32| ((x / 120.0) as i32, (y / 120.0) as i32);
    for b in map.houses.iter().filter(|b| b.kind == 0) {
        *homes.entry(at(b.x, b.y)).or_default() += 1;
    }
    let mut all: HashMap<(i32, i32), BTreeMap<(usize, i32), u32>> = HashMap::new();
    for m in s.marks.since(0) {
        let Some(k) = ASKED.iter().position(|w| *w == m.what) else {
            if m.what == What::AllClear {
                println!("all clear at tick {}", m.t);
            }
            continue;
        };
        if m.what == What::Storm {
            println!("storm at tick {}", m.t);
            continue;
        }
        *all.entry(at(m.x, m.y)).or_default().entry((k, m.t / 288)).or_default() += 1;
    }
    let sum = |c: &BTreeMap<(usize, i32), u32>, k: usize| c.iter().filter(|x| x.0 .0 == k).map(|x| *x.1).sum::<u32>();
    let mut best: Vec<_> = all
        .iter()
        .map(|(c, v)| (sum(v, 0).min(12) + (sum(v, 1) * 2 + sum(v, 2)).min(12) + (sum(v, 7) * 2).min(12), *c, v))
        .collect();
    best.sort_by_key(|b| (std::cmp::Reverse(b.0), b.1));
    for (n, c, v) in best.iter().take(10) {
        println!("x{}/{} score {n}, {} homes", c.0 * 120 + 60, c.1 * 120 + 60, homes.get(c).copied().unwrap_or(0));
        for (k, w) in ASKED.iter().enumerate() {
            let days: Vec<String> =
                v.iter().filter(|x| x.0 .0 == k).map(|x| format!("day {}: {}", x.0 .1, x.1)).collect();
            if !days.is_empty() {
                println!("   {w:?} {}", days.join(", "));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}
