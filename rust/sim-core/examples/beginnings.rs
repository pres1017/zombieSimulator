//! What each way it can begin comes to (Phase 4C): a line of JSON for each run.
//!
//!   cargo run --release -p sim-core --example beginnings -- COUNTY SEVERITY ORIGIN FROM TO [DAYS [SECTION.KEY=VALUE ..]]
//!
//! Ticks are counted from the evening it begins. `second`: the first who had it from one of the undead;
//! `alert`: the county is told; `dead`: after 1, 3 and 7 days; `force`: of the deputies and firefighters,
//! those alive and in the county then, %; `hospital`: whether it is staffed by a third of its people at
//! least and none of the undead is in it; `left`: the undead about and those who carry it at the end.

use std::path::Path;

use serde_json::{json, Value};
use sim_core::init::rules::Rules;
use sim_core::tick::routine::Plans;
use sim_core::tick::Run;

const M_ESCAPED: i8 = 3;
const HOSPITAL: i64 = 8;
const FORCE: [i64; 2] = [15, 16];

/// Of those who work in such buildings, the share that is alive and here, %; and the buildings.
fn at_work(r: &Run, kinds: &[i64]) -> (f64, Vec<i32>) {
    let (h, s) = (&r.sim().H, r.sim());
    let (mut n, mut up, mut all) = (0, 0, vec![]);
    for p in 0..h.n as usize {
        let b = h.work.data[p];
        if b < 0 || !kinds.contains(&i64::from(s.world.b.r#type.data[b as usize])) {
            continue;
        }
        n += 1;
        up += usize::from(h.alive.data[p] && h.mode.data[p] != M_ESCAPED);
        if !all.contains(&b) {
            all.push(b);
        }
    }
    (if n > 0 { (1000.0 * up as f64 / n as f64).round() / 10.0 } else { f64::NAN }, all)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (county, severity, origin) = (&a[0], &a[1], &a[2]);
    let days: i64 = a.get(5).map_or(7, |x| x.parse().expect("days"));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let config = format!("configs/{county}.yaml");
    for seed in a[3].parse::<u32>().expect("a seed")..=a[4].parse().expect("a seed") {
        let rules = Rules::read(&json!({"severity": severity, "origin": origin}), county).unwrap();
        let own = std::iter::once(format!("run.seed={seed}")).chain(a.iter().skip(6).cloned()).collect();
        let sets = rules.sets(county, own).unwrap();
        let (snap, native) = sim_core::start::from_config(&root, Some(Path::new(&config)), &sets).unwrap();
        let mut r = Run::new(snap).unwrap();
        r.attach_plans(Plans::read(native, "beginnings").unwrap()).unwrap();
        let (mut second, mut alert, mut first_up) = (None, None, None);
        let (mut dead, mut force, mut hospital) = (vec![], vec![], vec![]);
        let per_day = r.sim().ticks_per_day;
        for t in 0..days * per_day {
            for rep in r.run_ticks(1, "day").unwrap() {
                for e in &rep.events {
                    if !["\"bitten\"", "\"alert\"", "\"turned\"", "\"rose\""].iter().any(|k| e.contains(k)) {
                        continue;
                    }
                    let e: Value = serde_json::from_str(e).unwrap();
                    match e["k"].as_str() {
                        Some("bitten") if e["z"].as_i64() >= Some(0) => _ = second.get_or_insert(t),
                        Some("alert") => _ = alert.get_or_insert(t),
                        Some("turned" | "rose") => _ = first_up.get_or_insert(t),
                        _ => {}
                    }
                }
            }
            if [1, 3, 7].contains(&((t + 1) / per_day)) && (t + 1) % per_day == 0 {
                let s = r.sim();
                dead.push((0..s.H.n as usize).filter(|&p| !s.H.alive.data[p]).count());
                force.push(at_work(&r, &FORCE).0);
                let (up, all) = at_work(&r, &[HOSPITAL]);
                let inside = (0..s.Z.n as usize).any(|z| s.Z.alive.data[z] && all.contains(&s.Z.b.data[z]));
                hospital.push(up >= 100.0 / 3.0 && !inside);
            }
        }
        let s = r.sim();
        let about = (0..s.Z.n as usize).filter(|&z| s.Z.alive.data[z]).count();
        let carry = (0..s.H.n as usize).filter(|&p| s.H.alive.data[p] && s.H.infected.data[p]).count();
        println!(
            "{}",
            json!({"county": county, "severity": severity, "origin": origin, "seed": seed, "second": second, "up": first_up,
                   "alert": alert, "dead": dead, "force": force, "hospital": hospital, "left": [about, carry],
                   "out": (0..s.H.n as usize).filter(|&p| s.H.mode.data[p] == M_ESCAPED).count()})
        );
    }
}
