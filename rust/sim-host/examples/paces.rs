//! How fast those near somebody are seen to go, and how far the engine has them go (Phase 3G):
//!
//!   cargo run --release -p sim-host --example paces -- SEVERITY SEED FROM TO PERSON SECONDS [REACH]
//!
//!   ... --example paces -- --run=DIR - FROM TO PERSON SECONDS [REACH]
//!
//! East Navarro (or the run kept in DIR, which goes on: give it a copy), played as the app does at SECONDS a tick, looking at PERSON. For each tick: the fastest half
//! second of everybody out of doors within REACH m of them (60), in m a second on the screen, those of the undead
//! and of the living in order, and the fastest one by one: how far they went in the tick as the engine has it,
//! and whether a fight is waiting for them.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use sim_host::proto::gait::dist;
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::{Host, Kind, Phase, Setup, Snap};

/// The picture in which somebody was seen, and where.
type Seen = (usize, (f32, f32));

const FPS: f32 = 30.0;
/// Frames in half a second.
const HALF: usize = 15;

fn until(h: &mut Host, t: i64) -> Arc<Snap> {
    h.until(t);
    loop {
        assert!(h.status().phase != Phase::Failed, "{:?}", h.status());
        if let Some(s) = h.snap().filter(|s| s.tick == t) {
            return s;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let n = |i: usize| a[i].parse::<f32>().unwrap();
    let (from, to, who, lasts) = (n(2) as i64, n(3) as i64, n(4) as usize, n(5));
    let reach = if a.len() > 6 { n(6) } else { 60.0 };
    let d = std::env::temp_dir().join(format!("zsim-paces-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    sim_host::runs::lay_out(&d).unwrap();
    let mut h = Host::start(if let Some(run) = a[0].strip_prefix("--run=") {
        Setup::Open { dir: run.into(), save: None }
    } else {
        // (as the app begins one)
        let sets = vec![format!("run.seed={}", a[1]), "run.routing_cache_trees=150".into()];
        Setup::New {
            dir: d.join("run"),
            root: d.clone(),
            config: Some("configs/navarro_east.yaml".into()),
            sets: sim_host::severity::with(&a[0], "navarro_east", sets).unwrap(),
        }
    });
    let map = loop {
        if let Some(m) = h.map() {
            break m;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let land = Arc::new(Land::of(&map, true));
    let mut live = Live::new(map.clone(), land);
    let mut time = 0.0;
    let mut last = until(&mut h, from - 1);
    live.take(last.clone());
    for t in from..=to {
        let s = until(&mut h, t);
        let at = |s: &Snap| (s.people.x[who], s.people.y[who]);
        let c = at(&last);
        live.take(s.clone());
        let mut paths: HashMap<(bool, u32), Vec<Seen>> = HashMap::new();
        for n in 0..(lasts * FPS) as usize {
            time += 1.0 / FPS;
            let (x0, y0, x1, y1) = (c.0 - 80.0, c.1 - 80.0, c.0 + 80.0, c.1 + 80.0);
            live.frame(Eye { x0, y0, x1, y1, ppm: 16.0, yaw: -0.6, time, lasts, night: 0.5, hour: 20.0 });
            for (k, id, p) in live.seen() {
                paths.entry((k == Kind::Undead, id)).or_default().push((n, p));
            }
        }
        let mut all: Vec<(f32, (bool, u32))> = vec![];
        for (w, p) in &paths {
            let v = (HALF..p.len())
                // (in view all the while)
                .filter(|&i| dist(p[i].1, c) < reach && p[i].0 - p[i - HALF].0 == HALF)
                .map(|i| 2.0 * dist(p[i].1, p[i - HALF].1))
                .fold(0.0, f32::max);
            if v > 0.1 {
                all.push((v, *w));
            }
        }
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        for undead in [true, false] {
            let v: Vec<String> = all.iter().filter(|x| x.1 .0 == undead).map(|x| format!("{:.1}", x.0)).collect();
            println!("tick {t} {}: {}", if undead { "undead" } else { "living" }, v.join(" "));
        }
        for (v, w) in all.iter().take(14) {
            let f = |s: &Snap| {
                let f = if w.0 { &s.undead } else { &s.people };
                f.x.get(w.1 as usize).map(|x| (*x, f.y[w.1 as usize], f.act[w.1 as usize], f.at[w.1 as usize]))
            };
            let (p, q) = (f(&last), f(&s));
            let far = p.zip(q).map_or(-1.0, |(p, q)| dist((p.0, p.1), (q.0, q.1)));
            let due = live.fights().due(*w, live.beat()).is_some();
            println!(
                "   {v:6.1} m/s  {} {:5}  {far:5.0} m in the tick  act {:?} in {:?}{}",
                if w.0 { "undead" } else { "person" },
                w.1,
                q.map(|q| q.2),
                q.map(|q| q.3),
                if due { "  fights" } else { "" }
            );
        }
        last = s;
    }
    let _ = std::fs::remove_dir_all(&d);
}
