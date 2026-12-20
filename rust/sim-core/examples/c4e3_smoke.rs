//! C4e.3 smoke run on a real start (e.g. Navarro): optionally places N of the dead in the
//! streets of the biggest town, runs every ported stage through `ongoing` for T ticks, checks
//! after each tick that nobody carries negative rounds, that the dead put down match the
//! `zombies_destroyed` counter, that a car leaning on the horn is moving with fuel, and that the
//! roadblocks are closed exactly at staffed posts (BAD:* counters); then times the stage,
//! reports peak memory and checks a resume from the midpoint.
//!
//! `cargo run --release -p sim-core --example c4e3_smoke -- START.zsfx START.native.zsfx T N`

use sim_core::state::Snapshot;
use sim_core::tick::routine::Plans;
use sim_core::tick::Run;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut snap =
        Snapshot::from_fixture(&sim_core::fixture::Fixture::parse(std::fs::read(&a[1]).unwrap()).unwrap()).unwrap();
    let native = std::fs::read(&a[2]).unwrap();
    let ticks: i64 = a[3].parse().unwrap();
    let nz: usize = a[4].parse().unwrap();
    let t = snap.sim.world.towns.iter().max_by(|x, y| x.r.partial_cmp(&y.r).unwrap()).unwrap().clone();
    for k in 0..nz {
        let ang = k as f64 * 2.399;
        let rr = t.r * 0.6 * ((k % 10) as f64 + 1.0) / 10.0;
        let z = &mut snap.sim.Z;
        let i = z.n as usize;
        z.n += 1;
        z.x.data[i] = (t.x + rr * ang.cos()) as f32;
        z.y.data[i] = (t.y + rr * ang.sin()) as f32;
        z.alive.data[i] = true;
        z.b.data[i] = -1;
        z.floor.data[i] = 0;
        z.state.data[i] = 0;
        z.person.data[i] = -1;
        z.tb.data[i] = -1;
        z.th.data[i] = -1;
        z.cond.data[i] = 1.0;
        z.hp.data[i] = 1.0;
        z.body.data[i] = 1.0;
        z.stride.data[i] = 1.0;
    }
    let mut r = Run::new(snap).unwrap();
    r.attach_plans(Plans::read(native.clone(), "n").unwrap()).unwrap();
    let mut stage_ms: Vec<f64> = vec![];
    let mut tot = std::collections::BTreeMap::new();
    let half = ticks / 2;
    let mut mid = None;
    let alive = |r: &Run| r.sim().Z.alive.data[..r.sim().Z.n as usize].iter().filter(|&&x| x).count() as i64;
    let destroyed = |r: &Run| r.sim().counters.0.iter().find(|x| x.0 == "zombies_destroyed").map_or(0, |x| x.1);
    for k in 0..ticks {
        if k == half {
            mid = Some(r.snapshot().encode("t").unwrap());
        }
        let (z0, d0) = (alive(&r), destroyed(&r));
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
        ];
        let ts = std::time::Instant::now();
        reps.push(r.ongoing_stage().unwrap());
        stage_ms.push(ts.elapsed().as_secs_f64() * 1e3);
        let mut bad = |k: &str| *tot.entry(format!("BAD:{k}")).or_insert(0) += 1;
        // (the undead stage does not destroy any of the dead: only the ongoing stage does, so far)
        if z0 - alive(&r) != destroyed(&r) - d0 {
            bad("put_down_count");
        }
        let s = r.sim();
        if s.H.ammo.data.iter().any(|&x| x < 0) {
            bad("negative_rounds");
        }
        for v in 0..s.V.n as usize {
            if s.V.horn.data[v] && (s.V.state.data[v] != 1 || s.V.fuel.data[v] <= 0.0) {
                bad("horn_off_road");
            }
        }
        for p in &s.posts {
            let on = p.staff > 0 && !s.posts_overrun;
            for e in &p.edges {
                use sim_core::state::generated::SimPostsItemEdgesItemUnion as U;
                let (U::V0(e) | U::V1(e)) = *e;
                if s.traffic.roadblock.data[e as usize] != on {
                    bad("roadblock");
                }
            }
        }
        r.close_partial_tick();
        for rep in reps.iter().filter(|x| x.stage == "ongoing") {
            for e in &rep.events {
                let ev: serde_json::Value = serde_json::from_str(e).unwrap();
                *tot.entry(format!("ev:{}", ev["k"].as_str().unwrap())).or_insert(0) += 1;
            }
            for c in &rep.changes {
                let Some((k2, rest)) = c.split_once(": ") else { continue };
                let Some(n) = rest.split_whitespace().next().and_then(|v| v.parse::<i64>().ok()) else { continue };
                *tot.entry(k2.to_string()).or_insert(0) += n;
            }
        }
    }
    let st = std::fs::read_to_string("/proc/self/status").unwrap();
    println!("one run {}", st.lines().find(|l| l.starts_with("VmHWM")).unwrap());
    let end = r.snapshot().encode("t").unwrap();
    let fx = sim_core::fixture::Fixture::parse(mid.unwrap()).unwrap();
    let mut r2 = Run::new(Snapshot::from_fixture(&fx).unwrap()).unwrap();
    r2.attach_plans(Plans::read(native, "n").unwrap()).unwrap();
    r2.run_ticks(ticks - half, "ongoing").unwrap();
    let end2 = r2.snapshot().encode("t").unwrap();
    println!("{tot:#?}");
    let mut sorted = stage_ms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "ongoing stage: {:.3} ms/tick avg, median {:.3}, max {:.2} ms",
        stage_ms.iter().sum::<f64>() / stage_ms.len() as f64,
        sorted[sorted.len() / 2],
        sorted[sorted.len() - 1]
    );
    println!("zombies destroyed {}", destroyed(&r));
    println!("resume identical: {}", end == end2);
}
