//! C5.1 smoke run on a real start (e.g. Navarro): bites N residents across the county (every
//! k-th one aged 16 or over, at home or anywhere), due to turn over the first T ticks, runs
//! every ported stage through `turning` for T ticks, and checks after each tick that the dead
//! are dead everywhere (dead mode, no car, no tow, no group, no seat in any car), that the
//! living inside are a recount, that every turned person is one of the undead made from them,
//! and that the counters agree with the log (BAD:* counters); then times the stage, reports peak
//! memory and checks a resume from the midpoint.
//!
//! `cargo run --release -p sim-core --example c5_smoke -- START.zsfx START.native.zsfx T N`

use sim_core::state::Snapshot;
use sim_core::tick::routine::Plans;
use sim_core::tick::Run;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut snap =
        Snapshot::from_fixture(&sim_core::fixture::Fixture::parse(std::fs::read(&a[1]).unwrap()).unwrap()).unwrap();
    let native = std::fs::read(&a[2]).unwrap();
    let ticks: i64 = a[3].parse().unwrap();
    let nb: usize = a[4].parse().unwrap();
    {
        let h = &mut snap.sim.H;
        let adults: Vec<usize> = (0..h.n as usize).filter(|&p| h.alive.data[p] && h.age.data[p] >= 16).collect();
        let step = (adults.len() / nb.max(1)).max(1);
        for (k, &p) in adults.iter().step_by(step).take(nb).enumerate() {
            h.infected.data[p] = true;
            h.bitten_tick.data[p] = 0;
            h.turn_tick.data[p] = 1 + (k as i64 % ticks.max(1)) as i32;
        }
    }
    let mut r = Run::new(snap).unwrap();
    r.attach_plans(Plans::read(native.clone(), "n").unwrap()).unwrap();
    let mut stage_ms: Vec<f64> = vec![];
    let mut tot = std::collections::BTreeMap::new();
    let half = ticks / 2;
    let mut mid = None;
    let counter = |r: &Run, k: &str| r.sim().counters.0.iter().find(|x| x.0 == k).map_or(0, |x| x.1);
    for k in 0..ticks {
        if k == half {
            let st = std::fs::read_to_string("/proc/self/status").unwrap();
            println!("before the midpoint save {}", st.lines().find(|l| l.starts_with("VmHWM")).unwrap());
            mid = Some(r.snapshot().encode("t").unwrap());
        }
        let mut reps = vec![
            r.world_stage().unwrap(),
            r.fields_stage().unwrap(),
            r.undead_stage().unwrap(),
            r.perceive_stage().unwrap(),
            r.refuge_stage().unwrap(),
            r.routine_stage().unwrap(),
            r.decide_stage().unwrap(),
            r.walk_stage().unwrap(),
            r.traffic_stage().unwrap(),
            r.ongoing_stage().unwrap(),
        ];
        let ts = std::time::Instant::now();
        reps.push(r.turning_stage().unwrap());
        stage_ms.push(ts.elapsed().as_secs_f64() * 1e3);
        let mut bad = |k: &str| *tot.entry(format!("BAD:{k}")).or_insert(0) += 1;
        let s = r.sim();
        let h = &s.H;
        let n = h.n as usize;
        let mut occ = vec![0i32; s.world.n_b as usize];
        for p in 0..n {
            if h.alive.data[p] && h.mode.data[p] == 0 && h.b.data[p] >= 0 {
                occ[h.b.data[p] as usize] += 1;
            }
        }
        if occ != s.b_occ.data {
            bad("occupancy");
        }
        let mut seated = vec![false; n];
        for (_, riders) in &s.V.occ.0 {
            for &p in riders {
                seated[p as usize] = true;
            }
        }
        let mut grouped = vec![false; n];
        for (_, g) in &s.social.groups.0 {
            for &m in &g.members {
                grouped[m as usize] = true;
            }
        }
        let mut risen = vec![0u32; n];
        for z in 0..s.Z.n as usize {
            if s.Z.person.data[z] >= 0 {
                risen[s.Z.person.data[z] as usize] += 1;
            }
        }
        for p in 0..n {
            if h.alive.data[p] || h.mode.data[p] == 3 {
                continue;
            }
            if h.mode.data[p] != 4 || h.veh.data[p] >= 0 || h.moving.data[p] {
                bad("dead_moving");
            }
            if s.actions.tow.data[p] >= 0 {
                bad("dead_towed");
            }
            if h.group.data[p] >= 0 || grouped[p] {
                bad("dead_in_group");
            }
            if seated[p] {
                bad("dead_in_car");
            }
            if h.death.data[p] == 1 && risen[p] != 1 {
                bad("turned_not_risen");
            }
            if risen[p] > 1 {
                bad("rose_twice");
            }
        }
        r.close_partial_tick();
        for rep in &reps {
            for e in &rep.events {
                let ev: serde_json::Value = serde_json::from_str(e).unwrap();
                let kind = ev["k"].as_str().unwrap();
                if matches!(
                    kind,
                    "death" | "turned" | "rose" | "special" | "put_down_turning" | "grief" | "understands"
                ) {
                    *tot.entry(format!("ev:{kind}")).or_insert(0) += 1;
                }
            }
            if rep.stage == "turning" {
                for c in &rep.changes {
                    let Some((k2, rest)) = c.split_once(": ") else { continue };
                    let Some(n) = rest.split_whitespace().next().and_then(|v| v.parse::<i64>().ok()) else { continue };
                    *tot.entry(k2.to_string()).or_insert(0) += n;
                }
            }
        }
        if tot.get("ev:turned").copied().unwrap_or(0) != counter(&r, "turned") {
            *tot.entry("BAD:turned_count".into()).or_insert(0) += 1;
        }
    }
    let st = std::fs::read_to_string("/proc/self/status").unwrap();
    println!("one run {}", st.lines().find(|l| l.starts_with("VmHWM")).unwrap());
    let end = r.snapshot().encode("t").unwrap();
    let fx = sim_core::fixture::Fixture::parse(mid.unwrap()).unwrap();
    let mut r2 = Run::new(Snapshot::from_fixture(&fx).unwrap()).unwrap();
    r2.attach_plans(Plans::read(native, "n").unwrap()).unwrap();
    r2.run_ticks(ticks - half, "turning").unwrap();
    let end2 = r2.snapshot().encode("t").unwrap();
    println!("{tot:#?}");
    let mut sorted = stage_ms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "turning stage: {:.3} ms/tick avg, median {:.3}, max {:.2} ms",
        stage_ms.iter().sum::<f64>() / stage_ms.len() as f64,
        sorted[sorted.len() / 2],
        sorted[sorted.len() - 1]
    );
    println!("resume identical: {}", end == end2);
}
