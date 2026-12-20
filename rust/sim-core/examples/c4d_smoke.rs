//! C4d smoke run on a real start (e.g. Navarro): places N of the dead in the streets of the
//! biggest town, runs every ported stage through `decide` for T ticks, checks after each
//! decision stage that nobody left past the dead, every tow link holds, no young child was
//! left alone at home by a decision and occupancy is a recount (BAD:* counters), then times
//! the stage, reports peak memory and checks a resume from the midpoint.
//!
//! `cargo run --release -p sim-core --example c4d_smoke -- START.zsfx START.native.zsfx T N`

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
    // the dead in the streets of the biggest town, on a ring around its centre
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
    let mut dec_ms = 0.0;
    let mut stage_ms: Vec<f64> = vec![];
    let mut tot = std::collections::BTreeMap::new();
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
        ];
        let (pb, pc) = (r.sim().H.b.data.clone(), r.sim().actions.commute.data.clone());
        let (zb, pr) = (r.sim().z_in_b.data.clone(), r.sim().b_pressure.data.clone());
        let ts = std::time::Instant::now();
        reps.push(r.decide_stage().unwrap());
        let ms = ts.elapsed().as_secs_f64() * 1e3;
        stage_ms.push(ms);
        let s = r.sim();
        let h = &s.H;
        let n = h.n as usize;
        let mut occ = vec![0i32; s.world.n_b as usize];
        for p in 0..n {
            if h.alive.data[p] && h.b.data[p] >= 0 {
                occ[h.b.data[p] as usize] += 1;
            }
            let left = pb[p] >= 0 && h.b.data[p] < 0 && !pc[p];
            if left && (zb[pb[p] as usize] > 0 || pr[pb[p] as usize] > 0) {
                *tot.entry("BAD:left_past_dead".into()).or_insert(0) += 1;
            }
            let tow = s.actions.tow.data[p];
            if tow >= 0 && h.moving.data[p] {
                let l = tow as usize;
                if !(h.alive.data[l] && h.mode.data[l] == 1 && h.b.data[l] < 0 && s.actions.tow.data[l] < 0) {
                    *tot.entry("BAD:tow_link".into()).or_insert(0) += 1;
                }
            }
            if tow >= 0 && h.alive.data[p] && h.rode.data[p] != h.rode.data[tow as usize] {
                *tot.entry("BAD:tow_rode".into()).or_insert(0) += 1;
                if h.age.data[p] < 12 {
                    *tot.entry("BAD:tow_rode_under_12".into()).or_insert(0) += 1;
                }
            }
            let home = h.home.data[p];
            if h.alive.data[p]
                && h.age.data[p] < 12
                && h.dependent.data[p]
                && home >= 0
                && h.b.data[p] == home
                && pb[p] == home
            {
                let hh = &h.hh_members[h.hh.data[p] as usize];
                let gone = hh.iter().any(|&m| {
                    let m = m as usize;
                    h.age.data[m] >= 18 && pb[m] == home && h.b.data[m] < 0 && !pc[m]
                });
                if gone && !(0..n).any(|m| h.alive.data[m] && h.age.data[m] >= 18 && h.b.data[m] == home) {
                    *tot.entry("BAD:child_left_alone".into()).or_insert(0) += 1;
                }
            }
        }
        if occ != s.b_occ.data {
            *tot.entry("BAD:occupancy".into()).or_insert(0) += 1;
        }
        r.close_partial_tick();
        for rep in &reps {
            for e in &rep.events {
                let v: serde_json::Value = serde_json::from_str(e).unwrap();
                let key = if v["k"] == "decide" {
                    format!("pick:{}", v["pick"].as_str().unwrap())
                } else {
                    v["k"].as_str().unwrap().to_string()
                };
                *tot.entry(key).or_insert(0) += 1;
            }
            if rep.stage == "decide" {
                for c in &rep.changes {
                    // "name: N" or "name: N (why)"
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
    println!("first run {}", st.lines().find(|l| l.starts_with("VmHWM")).unwrap());
    let end = r.snapshot().encode("t").unwrap();
    // resume from the middle
    let fx = sim_core::fixture::Fixture::parse(mid.unwrap()).unwrap();
    let mut r2 = Run::new(Snapshot::from_fixture(&fx).unwrap()).unwrap();
    r2.attach_plans(Plans::read(native, "n").unwrap()).unwrap();
    for _ in half..ticks {
        let ts = std::time::Instant::now();
        r2.run_ticks(1, "decide").unwrap();
        dec_ms += ts.elapsed().as_secs_f64() * 1e3;
    }
    let end2 = r2.snapshot().encode("t").unwrap();
    println!("{tot:#?}");
    let mx = stage_ms.iter().copied().fold(0.0, f64::max);
    println!("decide stage: {:.2} ms/tick avg, {:.1} ms max", stage_ms.iter().sum::<f64>() / stage_ms.len() as f64, mx);
    let st = std::fs::read_to_string("/proc/self/status").unwrap();
    println!("{}", st.lines().find(|l| l.starts_with("VmHWM")).unwrap());
    println!("aware {}", r.sim().H.aware.data.iter().filter(|&&x| x).count());
    println!(
        "resume identical: {}; second half {:.1} ms/tick (all stages)",
        end == end2,
        dec_ms / (ticks - half) as f64
    );
}
