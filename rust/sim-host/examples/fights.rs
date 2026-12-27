//! The fights of a run of East Navarro, for the choice of what to film (Phase 3F.5):
//!
//!   cargo run --release -p sim-host --example fights -- SEVERITY SEED TICKS [TICK ...]
//!
//! One line for each: when, which of the tick's fights in the order the engine settled them, where, who took
//! part, what they did and what came of it. With TICKs, only those, blow by blow.
//!
//!   ... --example fights -- SEVERITY SEED TICKS --house=B:SECONDS TICK ...
//!
//! Only the fights in and from building B, played as the app does at SECONDS a tick with that building open:
//! after each blow, whether it was on screen.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use sim_core::tick::blows::{Blow, Came, Clash, Deed};
use sim_host::proto::clash::{Cue, Who};
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::{Host, Phase, Setup};

const FPS: f32 = 30.0;

/// Who did what to whom, and what came of it.
type Told = (Who, Who, Deed, Came);

fn told(b: &Blow) -> Told {
    let undead = b.deed.of_the_undead();
    ((undead, b.by), (!undead, b.at), b.deed, b.came)
}

/// A building with its roof off, played as the app does.
struct House {
    b: i32,
    lasts: f32,
    live: Live,
    time: f32,
    eye: Eye,
}

impl House {
    fn new(h: &Host, b: i32, lasts: f32) -> House {
        let map = h.map().unwrap();
        let land = Arc::new(Land::of(&map, true));
        let (mut live, at) = (Live::new(map.clone(), land.clone()), land.lots[b as usize]);
        live.inside.open(&map, &land, Some((b as u32, 0)));
        let (x0, y0, x1, y1) = (at.x - 40.0, at.y - 60.0, at.x + 40.0, at.y + 60.0);
        let eye = Eye { x0, y0, x1, y1, ppm: 18.0, yaw: -0.6, time: 0.0, lasts, night: 0.0, hour: 6.0 };
        House { b, lasts, live, time: 0.0, eye }
    }

    /// Plays a tick: the blows on screen.
    fn play(&mut self, s: &Arc<sim_host::Snap>) -> Vec<Told> {
        self.live.take(s.clone());
        let mut seen = vec![];
        for _ in 0..(self.lasts * FPS).round() as usize {
            self.time += 1.0 / FPS;
            self.live.frame(Eye { time: self.time, ..self.eye });
            for (m, _) in self.live.fights().moments(self.live.beat(), 1.0 / FPS) {
                if let Cue::Blow(deed, came) = m.cue {
                    seen.push((m.by, m.of, deed, came));
                }
            }
        }
        seen
    }
}

/// What came of a blow on screen: takes it out of `seen`.
fn shown(b: &Blow, seen: &mut Vec<Told>) -> &'static str {
    let k = seen.iter().position(|t| *t == told(b));
    k.map_or("left out", |k| {
        seen.swap_remove(k);
        "on screen"
    })
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (how, seed, ticks) = (a[0].as_str(), a[1].as_str(), a[2].parse::<i64>().unwrap());
    let closely: Vec<i64> = a[3..].iter().filter_map(|t| t.parse().ok()).collect();
    let house = a[3..].iter().find_map(|t| t.strip_prefix("--house=")).map(|t| t.split_once(':').unwrap());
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
    let mut house = house.map(|(b, s)| House::new(&h, b.parse().unwrap(), s.parse().unwrap()));
    let first = closely.first().copied().unwrap_or(0);
    for t in 1..ticks {
        h.until(t);
        let s = loop {
            assert!(h.status().phase != Phase::Failed, "{:?}", h.status());
            match h.snap().filter(|s| s.tick == t) {
                Some(s) => break s,
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        };
        let mut seen = house.as_mut().filter(|_| t + 1 >= first).map_or(vec![], |o| o.play(&s));
        let wanted =
            |c: &Clash| (closely.is_empty() || closely.contains(&t)) && house.as_ref().is_none_or(|o| o.b == c.b);
        for (k, c) in s.clashes.iter().enumerate().filter(|(_, c)| wanted(c)) {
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
                "tick {t}\tfight {} of {}\tday {} {:02}:{:02}\t{:?}\tb {} floor {}\t{} people {} undead\tperson {} at {:.0},{:.0}\t{}",
                k + 1,
                s.clashes.len(),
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
                let on = if house.is_some() { format!("\t{}", shown(b, &mut seen)) } else { String::new() };
                println!("\t\tround {}: {} {:?} {:?} at {}: {:?}{on}", b.round, b.by, b.deed, b.arm, b.at, b.came);
            }
        }
    }
    drop(h);
    let _ = std::fs::remove_dir_all(&root);
}
