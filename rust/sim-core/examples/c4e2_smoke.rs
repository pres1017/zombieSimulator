//! C4e.2 smoke run on a real start (e.g. Navarro): optionally places N of the dead in the
//! streets of the biggest town, runs every ported stage through `traffic` for T ticks, checks
//! after each tick that every car's riders are in it and stand where it is, cars on the road are
//! in their edge's queue once, parked cars are listed where they are parked, no trip still waits
//! for its car, and occupancy is a recount (BAD:* counters); then times the stage, reports peak
//! memory and checks a resume from the midpoint.
//!
//! `cargo run --release -p sim-core --example c4e2_smoke -- START.zsfx START.native.zsfx T N`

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
    let mut peak_active = 0usize;
    let half = ticks / 2;
    let mut mid = None;
    for k in 0..ticks {
        if k == half {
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
        ];
        let ts = std::time::Instant::now();
        reps.push(r.traffic_stage().unwrap());
        stage_ms.push(ts.elapsed().as_secs_f64() * 1e3);
        let s = r.sim();
        let (h, v) = (&s.H, &s.V);
        let (n, nv) = (h.n as usize, v.n as usize);
        let mut bad = |k: &str| *tot.entry(format!("BAD:{k}")).or_insert(0) += 1;
        let mut seat = vec![-1i64; n];
        for (c, riders) in &v.occ.0 {
            for &p in riders {
                let p = p as usize;
                if seat[p] >= 0 {
                    bad("two_cars");
                }
                seat[p] = *c;
                if h.alive.data[p]
                    && (i64::from(h.veh.data[p]) != *c
                        || h.mode.data[p] != 2
                        || (h.x.data[p], h.y.data[p]) != (v.x.data[*c as usize], v.y.data[*c as usize]))
                {
                    bad("rider");
                }
            }
        }
        let mut occ = vec![0i32; s.world.n_b as usize];
        for p in 0..n {
            if !h.alive.data[p] {
                continue;
            }
            if h.mode.data[p] == 0 && h.b.data[p] >= 0 {
                occ[h.b.data[p] as usize] += 1;
            }
            if (h.veh.data[p] >= 0 || h.mode.data[p] == 2) && i64::from(h.veh.data[p]) != seat[p] {
                bad("not_a_rider");
            }
            if h.mode.data[p] == 1 && h.b.data[p] < 0 && h.moving.data[p] && h.rode.data[p] >= 0 {
                bad("still_waiting_for_car");
            }
        }
        if occ != s.b_occ.data {
            bad("occupancy");
        }
        let mut queued = vec![0u32; nv];
        for (e, q) in &s.traffic.q.0 {
            if q.len() as i64 > i64::from(s.traffic.cap.data[*e as usize]) + 1 {
                bad("over_capacity");
            }
            for &c in q {
                queued[c as usize] += 1;
                if i64::from(v.edge.data[c as usize]) != *e {
                    bad("queue_edge");
                }
            }
        }
        let mut parked = vec![0u32; nv];
        for cars in v.parked_at.0.iter().map(|x| &x.1) {
            for &c in cars {
                parked[c as usize] += 1;
            }
        }
        for c in 0..nv {
            let st = v.state.data[c];
            let on_road = v.edge.data[c] >= 0 && [1, 2, 4, 5].contains(&st);
            if queued[c] != u32::from(on_road) {
                bad("queued");
            }
            if parked[c] != u32::from(st == 0 && v.b.data[c] >= 0) {
                bad("parked");
            }
        }
        peak_active = peak_active.max(s.traffic.active.0.len());
        r.close_partial_tick();
        for rep in &reps {
            for e in &rep.events {
                let ev: serde_json::Value = serde_json::from_str(e).unwrap();
                if rep.stage == "traffic" {
                    *tot.entry(format!("ev:{}", ev["k"].as_str().unwrap())).or_insert(0) += 1;
                }
            }
            if rep.stage == "traffic" {
                for c in &rep.changes {
                    let Some((k2, rest)) = c.split_once(": ") else { continue };
                    let Some(n) = rest.split_whitespace().next().and_then(|v| v.parse::<i64>().ok()) else {
                        continue;
                    };
                    *tot.entry(k2.to_string()).or_insert(0) += n;
                }
            }
        }
    }
    let st = std::fs::read_to_string("/proc/self/status").unwrap();
    println!("one run {}", st.lines().find(|l| l.starts_with("VmHWM")).unwrap());
    let end = r.snapshot().encode("t").unwrap();
    let fx = sim_core::fixture::Fixture::parse(mid.unwrap()).unwrap();
    let mut r2 = Run::new(Snapshot::from_fixture(&fx).unwrap()).unwrap();
    r2.attach_plans(Plans::read(native, "n").unwrap()).unwrap();
    r2.run_ticks(ticks - half, "traffic").unwrap();
    let end2 = r2.snapshot().encode("t").unwrap();
    println!("{tot:#?}");
    let mut sorted = stage_ms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "traffic stage: {:.2} ms/tick avg, median {:.2}, max {:.1} ms; peak cars on the road {peak_active}",
        stage_ms.iter().sum::<f64>() / stage_ms.len() as f64,
        sorted[sorted.len() / 2],
        sorted[sorted.len() - 1]
    );
    let st = std::fs::read_to_string("/proc/self/status").unwrap();
    println!("{}", st.lines().find(|l| l.starts_with("VmHWM")).unwrap());
    println!("aware {}", r.sim().H.aware.data.iter().filter(|&&x| x).count());
    println!("resume identical: {}", end == end2);
}
