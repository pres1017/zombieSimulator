//! How near those who fight stand when a blow lands, as the app shows it (Phase 5A):
//!
//!   cargo run --release -p sim-host --example contact -- SEVERITY SEED FROM TO SECONDS
//!
//! East Navarro. For each kind of blow and what came of it, in a building and in the open: how many, and how far
//! apart, m: the median, nine in ten, the most. Then the farthest of those that landed.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use sim_core::tick::blows::{Came, Deed, How};
use sim_host::proto::clash::Cue;
use sim_host::proto::gait::dist;
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::{Host, Setup, Snap};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (how, seed) = (a[0].as_str(), a[1].as_str());
    let [from, to] = [2, 3].map(|k| a[k].parse::<i64>().unwrap());
    let lasts: f32 = a[4].parse().unwrap();
    let root = std::env::temp_dir().join(format!("zsim-contact-{}", std::process::id()));
    sim_host::runs::lay_out(&root).unwrap();
    let sets = vec![format!("run.seed={seed}"), "run.routing_cache_trees=150".into()];
    let h = Host::start(Setup::New {
        dir: root.join("run"),
        root: root.clone(),
        config: Some("configs/navarro_east.yaml".into()),
        sets: sim_host::severity::with(how, "navarro_east", sets).unwrap(),
    });
    let snap = |t: i64| loop {
        match h.snap().filter(|s| s.tick == t) {
            Some(s) => break s,
            None => std::thread::sleep(Duration::from_millis(1)),
        }
    };
    while h.map().is_none() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let map = h.map().unwrap();
    let land = Arc::new(Land::of(&map, true));
    h.until(from);
    let mut last: Arc<Snap> = snap(from);
    let mut all: BTreeMap<(bool, String), Vec<(f32, String)>> = BTreeMap::new();
    for t in from + 1..=to {
        h.until(t);
        let s = snap(t);
        for c in s.clashes.iter().filter(|c| c.how == How::Close) {
            let mut live = Live::new(map.clone(), land.clone());
            live.inside.open(&map, &land, (c.b >= 0).then_some((c.b as u32, c.floor)));
            live.take(last.clone());
            let (x, y) = (c.people[0].x, c.people[0].y);
            let (x0, y0, x1, y1) = (x - 40.0, y - 60.0, x + 40.0, y + 60.0);
            let eye = Eye { x0, y0, x1, y1, ppm: 18.0, yaw: -0.6, time: 0.0, lasts, night: 0.0, hour: 6.0 };
            let mut time = 0.0;
            let mut go = |live: &mut Live, long: f32, see: &mut dyn FnMut(&Live)| {
                for _ in 0..(long * 30.0) as usize {
                    time += 1.0 / 30.0;
                    live.frame(Eye { time, ..eye });
                    see(live);
                }
            };
            go(&mut live, 1.0, &mut |_| {});
            live.take(s.clone());
            go(&mut live, lasts * 0.94, &mut |l| {
                for (m, _) in l.fights().moments(l.beat(), 1.0 / 30.0) {
                    let Cue::Blow(deed, came) = m.cue else { continue };
                    let own = |w: (bool, u32)| if w.0 { &c.undead } else { &c.people }.iter().any(|p| p.id == w.1);
                    if deed == Deed::Shot || !own(m.by) || !own(m.of) {
                        continue;
                    }
                    if let (Some(p), Some(q)) = (l.fights().seen(m.by), l.fights().seen(m.of)) {
                        let k = (c.b >= 0, format!("{deed:?} {came:?}"));
                        let what = format!("tick {t} b {} {:?} at {:?}", c.b, m.by, m.of);
                        all.entry(k).or_default().push((dist(p, q), what));
                    }
                }
            });
        }
        last = s;
    }
    for ((indoors, what), v) in &mut all {
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        let at = |k: f32| v[((v.len() - 1) as f32 * k) as usize].0;
        println!(
            "{}\t{what:20}\t{}\t{:.2}\t{:.2}\t{:.2}\tover 1 m: {}",
            if *indoors { "indoors" } else { "open" },
            v.len(),
            at(0.5),
            at(0.9),
            at(1.0),
            v.iter().filter(|d| d.0 > 1.0).count()
        );
    }
    for (what, v) in all.iter().filter(|a| !a.0 .1.contains(&format!("{:?}", Came::Nothing))) {
        v.iter().rev().take(2).filter(|d| d.0 > 1.2).for_each(|d| println!("{what:?} {:.1} m: {}", d.0, d.1));
    }
    drop(h);
    let _ = std::fs::remove_dir_all(&root);
}
