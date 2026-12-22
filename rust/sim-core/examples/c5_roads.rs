//! How a day's traffic moves: waits by the length of the road waited on, trips to work and how many
//! have ended by nine, and what is left on the roads the next morning.
//!
//!     c5_roads START.zsfx START.native.zsfx [TICKS]
//!
//! Meant for an ordinary day (`run.outbreak=false`), the same start before and after a change to
//! the roads. A car waits in a tick when it is on its way and covers less than 30 m.

use std::time::Instant;

use sim_core::fixture::Fixture;
use sim_core::state::Snapshot;
use sim_core::tick::routine::Plans;
use sim_core::tick::Run;

const BINS: [(f32, &str); 6] = [
    (25.0, "<25 m"),
    (75.0, "25-75 m"),
    (150.0, "75-150 m"),
    (300.0, "150-300 m"),
    (1000.0, "300-1000 m"),
    (1e9, "1 km +"),
];

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let fx = Fixture::parse(std::fs::read(&a[0]).unwrap()).unwrap();
    let mut r = Run::new(Snapshot::from_fixture(&fx).unwrap()).unwrap();
    r.attach_plans(Plans::read(std::fs::read(&a[1]).unwrap(), &a[1]).unwrap()).unwrap();
    let ticks: i64 = a.get(2).map_or(288, |x| x.parse().unwrap());
    let n = r.sim().V.state.data.len();
    let bin = |len: f32| BINS.iter().position(|b| len < b.0).unwrap();
    let (mut on, mut waits, mut front) = ([0u64; 6], [0u64; 6], [0u64; 6]);
    let mut set_off: Vec<Option<i64>> = vec![None; n];
    let mut trips: Vec<(i64, i64)> = vec![]; // set off, minutes on the way
    let mut ms: Vec<f64> = vec![];
    println!("  time  under way  waiting  over 2 h  trips ended");
    for k in 1..=ticks {
        r.world_stage().unwrap();
        r.fields_stage().unwrap();
        r.undead_stage().unwrap();
        r.perceive_stage().unwrap();
        r.refuge_stage().unwrap();
        r.routine_stage().unwrap();
        r.decide_stage().unwrap();
        r.walk_stage().unwrap();
        let t0 = Instant::now();
        r.traffic_stage().unwrap();
        ms.push(t0.elapsed().as_secs_f64() * 1e3);
        if ms[ms.len() - 1] > 1000.0 {
            println!("  tick {k}: traffic took {:.0} ms", ms[ms.len() - 1]);
        }
        r.ongoing_stage().unwrap();
        r.encounters_stage().unwrap();
        r.turning_stage().unwrap();
        r.evacuation_stage().unwrap();
        r.needs_stage().unwrap();
        r.social_stage().unwrap();
        r.interiors_stage().unwrap();
        r.day_stage().unwrap();
        let s = r.sim();
        let dt = s.dt_s as f32;
        let (mut going, mut still, mut long) = (0, 0, 0);
        for v in 0..n {
            let moving = s.V.state.data[v] == 1;
            match (moving, set_off[v]) {
                (true, None) => set_off[v] = Some(k),
                (false, Some(t0)) => {
                    trips.push((t0, (k - t0) * 5));
                    set_off[v] = None;
                }
                _ => {}
            }
            if !moving {
                continue;
            }
            let waiting = s.V.speed.data[v] * dt < 30.0;
            going += 1;
            still += i32::from(waiting);
            long += i32::from(s.V.stuck.data[v] > 24);
            let e = s.V.edge.data[v];
            if e >= 0 {
                let b = bin(s.world.e_len.data[e as usize]);
                on[b] += 1;
                waits[b] += u64::from(waiting);
            }
        }
        for (e, q) in &s.traffic.q.0 {
            if let Some(&v) = q.front() {
                let held = s.V.state.data[v as usize] == 1 && s.V.speed.data[v as usize] * dt < 30.0;
                front[bin(s.world.e_len.data[*e as usize])] += u64::from(held);
            }
        }
        if k % 12 == 0 || k == ticks {
            let m = s.start_min + s.tick as f64 * s.dt_min;
            let ended = trips.len();
            println!(
                "  {:02}:{:02} {going:>9} {still:>8} {long:>9} {ended:>12}",
                (m / 60.0) as i64 % 24,
                m as i64 % 60
            );
        }
    }
    // whoever is still going nowhere, and why
    let s = r.sim();
    for v in (0..n).filter(|&v| s.V.state.data[v] == 1 && s.V.stuck.data[v] > 24).take(8) {
        let e = s.V.edge.data[v];
        let next = s.V.route.0.iter().find(|x| x.0 == v as i64).and_then(|x| x.1.front().copied());
        let full = next.map(|x| {
            let q = s.traffic.q.0.iter().find(|y| y.0 == x).map_or(0, |y| y.1.len());
            (x, q, s.traffic.cap.data[x as usize], s.traffic.blocked.data[x as usize])
        });
        println!(
            "car {v}: road {e}, {:.0} m on, {} ticks, fuel {:.1}, to building {} exit {}, next {full:?}",
            s.V.off.data[v], s.V.stuck.data[v], s.V.fuel.data[v], s.V.dest_b.data[v], s.V.dest_exit.data[v]
        );
    }
    println!("\nroad length   car-ticks    waiting   share   front car held");
    for (b, x) in BINS.iter().enumerate() {
        let share = 100.0 * waits[b] as f64 / on[b].max(1) as f64;
        println!("{:<11} {:>11} {:>10} {share:>6.1}% {:>11}", x.1, on[b], waits[b], front[b]);
    }
    let start = r.sim().start_min;
    let at = |k: i64| start + k as f64 * 5.0;
    let by = |name: &str, lo: f64, hi: f64| {
        let mut v: Vec<i64> = trips.iter().filter(|x| (lo..hi).contains(&at(x.0))).map(|x| x.1).collect();
        let open = set_off.iter().flatten().filter(|x| (lo..hi).contains(&at(**x))).count();
        v.sort_unstable();
        let q = |f: f64| v.get(((v.len() as f64 * f) as usize).min(v.len().saturating_sub(1))).copied().unwrap_or(0);
        println!(
            "{name}: {} ended, {open} never; median {} min, 90% {} min, longest {} min",
            v.len(),
            q(0.5),
            q(0.9),
            q(1.0)
        );
    };
    println!();
    by("set off 05:00-09:00", 300.0, 540.0);
    by("set off 09:00-15:00", 540.0, 900.0);
    by("set off 15:00-19:00", 900.0, 1140.0);
    by("set off after 19:00", 1140.0, 9e9);
    let nine = trips.iter().filter(|x| at(x.0) < 540.0 && at(x.0) + x.1 as f64 <= 540.0).count();
    println!("there by 09:00: {nine}");
    ms.sort_by(f64::total_cmp);
    let avg = ms.iter().sum::<f64>() / ms.len() as f64;
    println!("traffic stage: {avg:.1} ms/tick avg, median {:.1}, max {:.1}", ms[ms.len() / 2], ms[ms.len() - 1]);
}
