//! C5 smoke run on a real start (e.g. Navarro): bites N residents across the county (every
//! k-th one aged 16 or over, at home or anywhere), due to turn over the first T ticks, looses Z
//! of the dead in the streets (beside every k-th house, the alert raised), runs every ported
//! stage of whole ticks for T ticks, and checks after each tick that the dead
//! are dead everywhere (dead mode, no car, no tow, no group, no seat in any car), that the
//! living inside are a recount, that every turned person is one of the undead made from them,
//! that nobody's ammunition went below zero, that every bite has its clock, that none of the dead
//! is left marked as in a fight, and that the counters agree with the log (BAD:* counters);
//! that nobody eats or drinks below nothing and no pantry is
//! overdrawn; that groups, their members, enclaves and parties out agree with each other; then
//! times the encounters, turning, evacuation, needs, social and interiors stages, reports peak memory and checks a resume from
//! the midpoint.
//!
//! `EVENTS=FILE` writes the log there.
//!
//! `cargo run --release -p sim-core --example c5_smoke -- START.zsfx START.native.zsfx T N [Z]`

use std::io::Write;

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
    let nz: usize = a.get(5).map_or(0, |v| v.parse().unwrap());
    if let Some(per) = {
        let s = &snap.sim;
        (0..s.world.n_b as usize).filter(|&b| s.world.b.r#type.data[b] == 0).count().checked_div(nz)
    } {
        let s = &mut snap.sim;
        s.alert_tick = s.tick;
        let houses: Vec<usize> = (0..s.world.n_b as usize).filter(|&b| s.world.b.r#type.data[b] == 0).collect();
        let step = per.max(1);
        for &b in houses.iter().step_by(step).take(nz) {
            let z = &mut s.Z;
            let i = z.n as usize;
            z.n += 1;
            z.x.data[i] = s.world.b.x.data[b] + 30.0;
            z.y.data[i] = s.world.b.y.data[b];
            z.alive.data[i] = true;
            z.b.data[i] = -1;
            z.floor.data[i] = 0;
            z.state.data[i] = 0;
            z.person.data[i] = -1;
            z.turned_tick.data[i] = 0;
            z.tb.data[i] = -1;
            z.th.data[i] = -1;
            z.interest.data[i] = 0.0;
            z.cond.data[i] = 1.0;
            z.kind.data[i] = 0;
            z.hp.data[i] = 1.0;
            z.crawl.data[i] = false;
            z.fed_t.data[i] = 0;
            z.body.data[i] = 1.0;
            z.stride.data[i] = 1.0;
            for k in 0..6 {
                z.dmg.data[i * 6 + k] = 0.0;
            }
        }
    }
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
    let mut enc_ms: Vec<f64> = vec![];
    let mut evac_ms: Vec<f64> = vec![];
    let mut needs_ms: Vec<f64> = vec![];
    let mut social_ms: Vec<f64> = vec![];
    let mut interiors_ms: Vec<f64> = vec![];
    let mut parties: std::collections::BTreeSet<i64> = Default::default();
    let mut party_ends = 0;
    let mut dump = std::env::var("EVENTS").ok().map(|p| std::io::BufWriter::new(std::fs::File::create(p).unwrap()));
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
        reps.push(r.encounters_stage().unwrap());
        enc_ms.push(ts.elapsed().as_secs_f64() * 1e3);
        let ts = std::time::Instant::now();
        reps.push(r.turning_stage().unwrap());
        stage_ms.push(ts.elapsed().as_secs_f64() * 1e3);
        let ts = std::time::Instant::now();
        reps.push(r.evacuation_stage().unwrap());
        evac_ms.push(ts.elapsed().as_secs_f64() * 1e3);
        let ts = std::time::Instant::now();
        reps.push(r.needs_stage().unwrap());
        needs_ms.push(ts.elapsed().as_secs_f64() * 1e3);
        let ts = std::time::Instant::now();
        reps.push(r.social_stage().unwrap());
        social_ms.push(ts.elapsed().as_secs_f64() * 1e3);
        let ts = std::time::Instant::now();
        reps.push(r.interiors_stage().unwrap());
        interiors_ms.push(ts.elapsed().as_secs_f64() * 1e3);
        if r.sim().tick % 12 == 0 {
            // everyone inside is in a room, nobody outside is
            for p in 0..r.sim().H.alive.data.len() {
                let h = &r.sim().H;
                let inside = h.alive.data[p] && h.mode.data[p] == 0 && h.b.data[p] >= 0;
                if inside != r.room_of(p).unwrap().is_some() || inside != (r.sim().interiors.h.data[p] >= 0) {
                    *tot.entry("BAD:room".into()).or_insert(0) += 1;
                }
            }
        }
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
        let mut out = 0;
        for (gid, g) in &s.social.groups.0 {
            for &m in &g.members {
                if grouped[m as usize] || i64::from(h.group.data[m as usize]) != *gid {
                    bad("member_of_two_groups");
                }
                grouped[m as usize] = true;
            }
            if g.members.is_empty() || !g.members.contains(&g.leader) {
                bad("group_without_leader");
            }
            if g.kind == "raid" {
                parties.insert(*gid);
                out += 1;
                if !["out", "returning"].contains(&g.raid_state.as_str()) {
                    bad("party_done_and_still_out");
                }
            }
            if g.kind == "enclave" && !s.social.safe_places.0.iter().any(|(b, x)| *b == g.base_b && x.gid == *gid) {
                bad("enclave_without_its_place");
            }
        }
        for (b, x) in &s.social.safe_places.0 {
            if !s.social.groups.0.iter().any(|(gid, g)| *gid == x.gid && g.base_b == *b) {
                bad("place_without_its_enclave");
            }
        }
        for (gid, _) in s.social.raid_loads.iter().flat_map(|d| &d.0) {
            if !s.social.groups.0.iter().any(|(g, _)| g == gid) {
                bad("load_without_a_party");
            }
        }
        for p in 0..n {
            if h.group.data[p] >= 0 && !grouped[p] {
                bad("in_a_group_that_lost_them");
            }
        }
        if s.world.b.food.data.iter().chain(&s.world.b.water.data).any(|&f| f < 0.0) {
            bad("pantry_overdrawn");
        }
        let mut risen = vec![0u32; n];
        for z in 0..s.Z.n as usize {
            if s.Z.person.data[z] >= 0 {
                risen[s.Z.person.data[z] as usize] += 1;
            }
        }
        if s.scratch_used.data.iter().any(|&u| u) {
            bad("dead_still_in_a_fight");
        }
        for p in 0..n {
            if h.ammo.data[p] < 0 {
                bad("ammo_below_zero");
            }
            if h.hunger.data[p] < 0.0 || h.thirst.data[p] < 0.0 || h.food.data[p] < 0.0 || h.water.data[p] < 0.0 {
                bad("fed_below_nothing");
            }
            if h.mode.data[p] == 1 && !h.moving.data[p] && h.target_b.data[p] >= 0 && !h.aware.data[p] {
                bad("left_in_the_street");
            }
            if h.alive.data[p] && h.infected.data[p] && h.turn_tick.data[p] <= h.bitten_tick.data[p] {
                bad("bite_without_clock");
            }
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
        let day = r.day_stage().unwrap();
        for rep in reps.iter().chain(&[day]) {
            for e in &rep.events {
                if let Some(f) = &mut dump {
                    writeln!(f, "{e}").unwrap();
                }
                let ev: serde_json::Value = serde_json::from_str(e).unwrap();
                let kind = ev["k"].as_str().unwrap();
                if matches!(
                    kind,
                    "death"
                        | "turned"
                        | "rose"
                        | "special"
                        | "put_down_turning"
                        | "grief"
                        | "understands"
                        | "bitten"
                        | "scratched"
                        | "kill"
                        | "fight"
                        | "slipped_past"
                        | "broke_away"
                        | "sniped"
                        | "mistaken"
                        | "warned_off"
                        | "shot_stranger"
                        | "held_off"
                        | "supply"
                        | "treated"
                        | "stop_in"
                        | "returned"
                        | "enclave"
                        | "rule"
                        | "rations"
                        | "stole_food"
                        | "food_missing"
                        | "cast_out"
                        | "split"
                        | "challenge"
                        | "courting"
                        | "succession"
                        | "new_leader"
                        | "vote"
                        | "raid_planned"
                        | "raid"
                        | "raid_repelled"
                        | "raid_turn_back"
                        | "raid_end"
                        | "clear_planned"
                        | "clear"
                        | "clear_end"
                        | "trade"
                        | "gate"
                        | "stranded"
                        | "found_child"
                        | "took_in"
                        | "car_shelter"
                        | "held_door"
                        | "held_door_end"
                        | "broadcast"
                        | "radio_silent"
                        | "radio_help"
                        | "learn"
                        | "learn_rule"
                ) {
                    *tot.entry(format!("ev:{kind}")).or_insert(0) += 1;
                }
                if (kind == "raid_end" || kind == "clear_end") && ev["outcome"] != "called_off" {
                    party_ends += 1;
                }
            }
            if ["encounters", "turning", "evacuation", "needs", "social", "interiors"].contains(&rep.stage) {
                for c in &rep.changes {
                    let Some((k2, rest)) = c.split_once(": ") else { continue };
                    let Some(n) = rest.split_whitespace().next().and_then(|v| v.parse::<i64>().ok()) else { continue };
                    *tot.entry(k2.to_string()).or_insert(0) += n;
                }
            }
        }
        if parties.len() as i64 != party_ends + out {
            *tot.entry("BAD:party_without_one_end".into()).or_insert(0) += 1;
        }
        if tot.get("ev:turned").copied().unwrap_or(0) != counter(&r, "turned") {
            *tot.entry("BAD:turned_count".into()).or_insert(0) += 1;
        }
        if tot.get("ev:bitten").copied().unwrap_or(0) != counter(&r, "bites") {
            *tot.entry("BAD:bite_count".into()).or_insert(0) += 1;
        }
    }
    let st = std::fs::read_to_string("/proc/self/status").unwrap();
    println!("one run {}", st.lines().find(|l| l.starts_with("VmHWM")).unwrap());
    let end = r.snapshot().encode("t").unwrap();
    let fx = sim_core::fixture::Fixture::parse(mid.unwrap()).unwrap();
    let mut r2 = Run::new(Snapshot::from_fixture(&fx).unwrap()).unwrap();
    r2.attach_plans(Plans::read(native, "n").unwrap()).unwrap();
    r2.run_ticks(ticks - half, "day").unwrap();
    let end2 = r2.snapshot().encode("t").unwrap();
    println!("{tot:#?}");
    for (stage, ms) in [
        ("encounters", enc_ms),
        ("turning", stage_ms),
        ("evacuation", evac_ms),
        ("needs", needs_ms),
        ("social", social_ms),
        ("interiors", interiors_ms),
    ] {
        let mut sorted = ms.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!(
            "{stage} stage: {:.3} ms/tick avg, median {:.3}, max {:.2} ms",
            ms.iter().sum::<f64>() / ms.len() as f64,
            sorted[sorted.len() / 2],
            sorted[sorted.len() - 1]
        );
    }
    println!("resume identical: {}", end == end2);
}
