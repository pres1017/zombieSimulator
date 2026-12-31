//! Who is in which room of the schools, hospitals, churches and farms, and who is drawn inside somebody else (Phase 5B):
//!
//!   cargo run --release -p sim-host --example crowded -- CONFIG SEVERITY SEED TICK...
//!
//! For each floor with five people or more on it: how many the engine has in each room and how large that is; how many
//! of those drawn stand less than 0.4 m from somebody else.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use sim_host::proto::gait::dist;
use sim_host::proto::land::Land;
use sim_host::proto::live::{Eye, Live};
use sim_host::{Host, Kind, Phase, Setup};

const NAMES: [(i64, &str); 5] = [(8, "hospital"), (10, "school"), (11, "church"), (2, "farm"), (21, "care home")];

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let d = std::env::temp_dir().join(format!("zsim-crowded-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    sim_host::runs::lay_out(&d).unwrap();
    let sets = vec![format!("run.seed={}", a[2]), "run.routing_cache_trees=150".into()];
    let h = Host::start(Setup::New {
        dir: d.join("run"),
        root: d.clone(),
        config: Some(format!("configs/{}.yaml", a[0]).into()),
        sets: sim_host::severity::with(&a[1], &a[0], sets).unwrap(),
    });
    let map = loop {
        if let Some(m) = h.map() {
            break m;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let land = Arc::new(Land::of(&map, true));
    for t in a[3..].iter().map(|t| t.parse::<i64>().unwrap()) {
        h.until(t);
        let s = loop {
            assert!(h.status().phase != Phase::Failed, "{:?}", h.status());
            if let Some(s) = h.snap().filter(|s| s.tick == t) {
                break s;
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        let mut on: BTreeMap<(i32, i8), [usize; 2]> = BTreeMap::new();
        for (z, f) in [&s.people, &s.undead].into_iter().enumerate() {
            for k in 0..f.at.len() {
                let gone = f.s[k] & (sim_core::history::record::state::DEAD | sim_core::history::record::state::GONE);
                if f.at[k] >= 0 && gone == 0 {
                    on.entry((f.at[k], f.floor[k])).or_default()[z] += 1;
                }
            }
        }
        let mut sums: BTreeMap<&str, [usize; 3]> = BTreeMap::new();
        for (&(b, floor), n) in on.iter().filter(|x| x.1[0] + x.1[1] >= 5) {
            let house = &map.houses[b as usize];
            let Some(name) = NAMES.iter().find(|x| x.0 == i64::from(house.kind)).map(|x| x.1) else { continue };
            let mut live = Live::new(map.clone(), land.clone());
            live.take(s.clone());
            live.inside.open(&map, &land, Some((b as u32, floor)));
            let l = &land.lots[b as usize];
            for i in 1..4 {
                live.frame(Eye {
                    x0: l.x - 60.0,
                    y0: l.y - 60.0,
                    x1: l.x + 60.0,
                    y1: l.y + 60.0,
                    ppm: 16.0,
                    yaw: -0.6,
                    time: i as f32 / 30.0,
                    lasts: 25.0,
                    night: 0.2,
                    hour: 12.0,
                });
            }
            let p = live.inside.plan.clone().unwrap();
            let st = &p.storeys[p.floor(floor)];
            let mut per = vec![[0; 2]; st.rooms.len()];
            for g in &live.inside.guests {
                per[g.room][usize::from(g.kind == Kind::Undead)] += 1;
            }
            let seen: Vec<_> = live.inside.seen();
            let close = |i: usize| (0..seen.len()).any(|j| j != i && dist(seen[i].at, seen[j].at) < 0.4);
            let within = (0..seen.len()).filter(|&i| close(i)).count();
            let sum = sums.entry(name).or_default();
            *sum = [sum[0] + 1, sum[1] + seen.len(), sum[2] + within];
            let rooms: Vec<String> = st
                .rooms
                .iter()
                .zip(&per)
                .map(|(r, n)| format!("{} {:.0} m2 {}+{} ({} spots)", r.name, r.r.area(), n[0], n[1], r.spots.len()))
                .collect();
            println!(
                "tick {t} {name} {b} floor {floor}: {} living, {} undead, {} drawn, {within} within somebody: {}",
                n[0],
                n[1],
                seen.len(),
                rooms.join(", ")
            );
        }
        for (k, v) in sums {
            println!("SUM tick {t} {k}: {} floors, {} drawn, {} within somebody", v[0], v[1], v[2]);
        }
    }
    drop(h);
    let _ = std::fs::remove_dir_all(&d);
}
