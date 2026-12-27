//! Integrity of a built start, checked independently of how [`super::build`] made it: the
//! occupancy recount against the people, the outbreak, stocks aggregated once, vehicles, water
//! operators, one-off stays and the generators. Each failure is one line.

use crate::geo::World;
use crate::init::stage::Stages;
use crate::pop::cast::{Cast, Why};
use crate::pop::sched::{btype as bt, Schedule};
use crate::pop::Population;
use crate::rng::Generator;
use crate::state::generated as g;

use super::{Start, M_INSIDE, M_WALK, V_PARKED};

const J_WATER: i8 = 21;
const TANK: [f32; 3] = [45.0, 70.0, 450.0];

/// Every broken invariant (empty when the start is sound). `cast` is the cast the start was
/// built from (a copy kept by the caller for checking).
pub fn violations(s: &Start, st: &Stages, pop: &Population, sched: &Schedule, cast: &Cast) -> Vec<String> {
    let mut bad = vec![];
    let sim = &s.snapshot.sim;
    let h = &sim.H;
    let n = h.n as usize;
    let w = &sim.world;
    let nb = w.n_b as usize;
    if let Err(e) = crate::state::generated::check_rules(sim) {
        bad.push(format!("B1 rules: {e}"));
        return bad;
    }
    if n != pop.n() {
        bad.push(format!("{} people in the state, {} on the roster", n, pop.n()));
        return bad;
    }

    // ---- occupancy, recounted from the people
    let mut occ = vec![0i32; nb];
    let (mut _inside, mut road, mut other) = (0usize, 0usize, 0usize);
    for i in 0..n {
        let b = h.b.data[i];
        match h.mode.data[i] {
            M_INSIDE if b >= 0 && (b as usize) < nb => {
                occ[b as usize] += 1;
                _inside += 1;
            }
            M_INSIDE => bad.push(format!("#{i} is inside but in no building ({b})")),
            M_WALK if b == -1 => road += 1,
            m => {
                other += 1;
                bad.push(format!("#{i} has mode {m} in building {b} at the start"));
            }
        }
        if !h.alive.data[i] {
            bad.push(format!("#{i} is dead at the start"));
        }
    }
    if occ != sim.b_occ.data {
        let k = (0..nb).find(|&k| occ[k] != sim.b_occ.data[k]).unwrap_or(0);
        bad.push(format!("b_occ differs from the recount (building {k}: {} vs {})", sim.b_occ.data[k], occ[k]));
    }
    let total: i64 = sim.b_occ.data.iter().map(|&x| i64::from(x)).sum();
    if total as usize + road + other != n {
        bad.push(format!("{total} inside + {road} on the road + {other} other != {n} people"));
    }
    let want_road = cast.start.iter().filter(|p| p.why == Why::Road).count();
    if road != want_road {
        bad.push(format!("{road} people on the road, the cast put {want_road} there"));
    }
    for i in 0..n {
        let p = &cast.start[i];
        if h.b.data[i] != p.building || h.floor.data[i] != p.floor || h.asleep.data[i] != p.asleep {
            bad.push(format!("#{i} is not where the cast placed them"));
        }
        if p.why == Why::Road && (h.asleep.data[i] || h.floor.data[i] != 0) {
            bad.push(format!("#{i} is on the road asleep or on a floor"));
        }
        if h.b.data[i] >= 0 && h.floor.data[i] >= w.b.floors.data[h.b.data[i] as usize].max(1) {
            bad.push(format!("#{i} is on floor {} of a building with fewer", h.floor.data[i]));
        }
    }

    // ---- patients and the outbreak
    let hosp = crate::pop::sched::sites::poi(w, "hospital");
    for i in 0..n {
        if h.patient.data[i] && (Some(h.b.data[i]) != hosp || h.mode.data[i] != M_INSIDE) {
            bad.push(format!("patient #{i} is not inside the hospital"));
        }
    }
    let infected: Vec<usize> = (0..n).filter(|&i| h.infected.data[i]).collect();
    match s.native.patient_zero {
        Some(p) => {
            let p = p as usize;
            let bitten = s.snapshot.meta.events.iter().filter(|e| e.contains("\"k\":\"bitten\"")).count();
            if !infected.contains(&p) || infected.len() != 1 + bitten {
                bad.push(format!("the outbreak infected {infected:?}: patient zero #{p} and {bitten} more expected"));
            }
            if sim.patient_zero != p as i64 || sim.hosp.patient_zero != p as i64 {
                bad.push("patient_zero fields disagree".into());
            }
            if h.bitten_tick.data[p] != 0 || h.turn_tick.data[p] < 1 || h.aware.data[p] || !h.notable.data[p] {
                bad.push(format!("patient zero #{p}: bitten {}, turns {}", h.bitten_tick.data[p], h.turn_tick.data[p]));
            }
            if Some(h.b.data[p]) != hosp || h.floor.data[p] != 0 || !h.patient.data[p] {
                bad.push(format!("patient zero #{p} is not in the emergency room"));
            }
            let a = &pop.people[p];
            if a.sex != crate::pop::names::Sex::Male || !(25..=60).contains(&a.age) {
                bad.push(format!("patient zero #{p} is not a man aged 25-60"));
            }
        }
        None => {
            if !infected.is_empty() {
                bad.push(format!("{} infected with no outbreak", infected.len()));
            }
            if sim.patient_zero != -1 {
                bad.push("no outbreak, yet a patient zero is named".into());
            }
        }
    }
    let starts = sim.log.counts.0.iter().find(|(k, _)| k == "start").map_or(0, |x| x.1);
    if starts != 1 || s.snapshot.meta.events.iter().filter(|e| e.contains("\"k\":\"start\"")).count() != 1 {
        bad.push(format!("{starts} start events (one expected)"));
    }
    if sim.log.n != s.snapshot.meta.events.len() as i64 {
        bad.push("log.n is not the number of start events".into());
    }

    // ---- one-off stays: exactly the cast's stays in ticks (floor admission, ceil discharge),
    // every one covering the start, none longer than its cast stay plus the endpoint rounding
    let dt = s.native.dt_min;
    let want = super::stays(cast, dt);
    if s.native.stays != want {
        bad.push(format!("the stays ({}) are not the cast's in ticks ({})", s.native.stays.len(), want.len()));
    }
    let mut stayed = vec![false; n];
    for st in &s.native.stays {
        if !(st.admitted <= 0 && st.discharged > 0) {
            bad.push(format!("#{}'s stay {}..{} does not cover the start", st.person, st.admitted, st.discharged));
        }
        // in minutes: the cast caps a stay at a week; floor and ceil add under two ticks
        let span_min = (st.discharged - st.admitted) as f64 * dt;
        if span_min >= f64::from(crate::pop::sched::WEEK) + 2.0 * dt {
            bad.push(format!("#{}'s stay of {span_min} minutes is longer than a week", st.person));
        }
        stayed[st.person as usize] = true;
    }
    for &(p, _, _, len) in &cast.hospital.stays {
        if u32::from(len) > crate::pop::sched::WEEK {
            bad.push(format!("#{p}'s cast stay of {len} minutes is longer than a week"));
        }
    }
    for i in 0..n {
        if h.patient.data[i] && !stayed[i] {
            bad.push(format!("patient #{i} has no stay"));
        }
    }

    // ---- the start week against the ordinary week: exceptions only where a stay touched the
    // week, each ending once its stays are over (within the week), and the ordinary week free of
    // hospital blocks
    let nat = &s.native;
    if nat.ordinary.plans.len() != n || !nat.ordinary.overrides.is_empty() {
        bad.push("the ordinary week is not a stay-free plan for everyone".into());
    } else {
        let last = nat.stays.iter().map(|x| x.discharged).max().unwrap_or(0);
        let max_ticks = (f64::from(crate::pop::sched::WEEK) / dt).floor() as i64;
        if nat.until.windows(2).any(|w| w[0].0 >= w[1].0) {
            bad.push("exception people are not sorted or repeat".into());
        }
        let mut exc = vec![false; n];
        for &(p, t) in &nat.until {
            if p as usize >= n {
                bad.push(format!("exception for unknown person #{p}"));
                continue;
            }
            exc[p as usize] = true;
            if t <= 0 || t > last || t > max_ticks {
                bad.push(format!("#{p}'s start-week exception ends at tick {t} (stays end by {last})"));
            }
        }
        for i in 0..n {
            let differs = nat.ordinary.plans[i] != sched.plans[i];
            if differs && !exc[i] {
                bad.push(format!("#{i}'s start week differs from the ordinary week with no exception end"));
            }
            if nat.ordinary.plans[i].blocks.iter().any(|b| b.doing == crate::pop::sched::Doing::Hospital) {
                bad.push(format!("#{i}'s ordinary week has a hospital block"));
            }
        }
        // a week later everyone follows the ordinary week
        for st in &nat.stays {
            let later = st.discharged.max(0) + max_ticks;
            let now = nat.now(sched, st.person, later);
            if now.source != super::week::Source::Ordinary || now.doing == Some(crate::pop::sched::Doing::Hospital) {
                bad.push(format!("#{} is still in the start week's hospital stay a week after discharge", st.person));
            }
        }
    }

    // ---- household stocks, added once (recomputed from the map's own stocks)
    stocks(&st.world, cast, w, &mut bad);

    // ---- vehicles
    let v = &sim.V;
    let nv = v.n as usize;
    if nv != cast.vehicles.len() {
        bad.push(format!("{nv} vehicles, the cast has {}", cast.vehicles.len()));
    } else {
        for k in 0..nv {
            let c = &cast.vehicles[k];
            if v.b.data[k] != c.at || v.owner.data[k] != c.owner as i32 || v.hh.data[k] != c.household as i32 {
                bad.push(format!("vehicle {k} is not where or whose the cast says"));
            }
            if v.state.data[k] != V_PARKED || v.edge.data[k] != -1 {
                bad.push(format!("vehicle {k} is not parked"));
            }
            let tank = TANK[v.kind.data[k] as usize];
            let f = v.fuel.data[k];
            if !(f >= tank * 0.25 - 1e-3 * tank && f <= tank) {
                bad.push(format!("vehicle {k} has {f} l in a {tank} l tank"));
            }
            let (bx, by) = if c.at >= 0 { (w.b.x.data[c.at as usize], w.b.y.data[c.at as usize]) } else { (c.x, c.y) };
            if (v.x.data[k] - bx).abs() > 8.01 || (v.y.data[k] - by).abs() > 8.01 {
                bad.push(format!("vehicle {k} is more than 8 m from where it is parked"));
            }
            let o = c.owner as usize;
            if pop.people[o].household != c.household || !cast.residents[o].licensed {
                bad.push(format!("vehicle {k}'s owner #{o} is not a licensed member of its household"));
            }
            if let Some(d) = c.driver {
                if pop.people[d as usize].household != c.household {
                    bad.push(format!("vehicle {k} is driven by #{d} from another household"));
                }
                if cast.start[d as usize].building != c.at {
                    bad.push(format!("vehicle {k} is not where its driver #{d} is"));
                }
            } else if c.at != c.home {
                bad.push(format!("vehicle {k} is away from home with nobody"));
            }
        }
        let mut parked: Vec<(i64, i64)> =
            v.parked_at.0.iter().flat_map(|(b, vs)| vs.iter().map(move |&x| (x, *b))).collect();
        parked.sort_unstable();
        let want: Vec<(i64, i64)> =
            (0..nv).filter(|&k| v.b.data[k] >= 0).map(|k| (k as i64, i64::from(v.b.data[k]))).collect();
        if parked != want {
            bad.push("parked_at disagrees with V.b".into());
        }
    }

    // ---- water operators: B3b.2's hires, never hired again
    let u = &sim.util;
    let ops: Vec<i64> = (0..n).filter(|&i| h.job.data[i] == J_WATER).map(|i| i as i64).collect();
    if ops != u.operators.data {
        bad.push(format!("{} people have the water job, the plant lists {}", ops.len(), u.operators.data.len()));
    }
    for &p in &u.operators.data {
        if h.work.data[p as usize] != sched.water_plant {
            bad.push(format!("operator #{p} works elsewhere"));
        }
    }
    if u.plant != i64::from(sched.water_plant)
        || crate::pop::sched::sites::poi(w, "water_plant").map(i64::from) != Some(u.plant)
    {
        bad.push("the plant, its POI and the schedule's plant disagree".into());
    }

    // ---- known places, supplies' shops, zombies, timers
    for (p, set) in &h.known.0 {
        if *p < 0 || *p as usize >= n || set.0.iter().any(|&b| b < 0 || b as usize >= nb) {
            bad.push(format!("#{p} knows a place that is not on the map"));
        }
    }
    let shops: Vec<i64> = (0..nb)
        .filter(|&k| {
            matches!(w.b.r#type.data[k], bt::GROCERY | bt::STORE | bt::GAS | bt::RESTAURANT | bt::DEPOT)
                && w.b.food.data[k] > 0.0
        })
        .map(|k| k as i64)
        .collect();
    if shops != sim.supplies.shops.data {
        bad.push("the supply shops are not the stocked food shops".into());
    }
    if sim.Z.n != 0 || sim.Z.alive.data.iter().any(|&a| a) || sim.Z.cap != (n + super::systems::STRANGERS) as i64 {
        bad.push("the dead are not empty slots for everyone and those from outside".into());
    }
    if sim.power_fail_tick < 0 || sim.water_fail_tick < sim.power_fail_tick {
        bad.push("the water fails before the power".into());
    }

    // ---- generators: each at its own stream's start (the utilities' after their two draws)
    let seed = sim.seed as u64;
    for (path, key, have) in [
        ("sim.rng", 7u64, sim.rng),
        ("sim.specials.rng", 55, sim.specials.rng),
        ("sim.specials._u", 56, sim.specials._u),
        ("sim.evacuation.rng", 89, sim.evacuation.rng),
        ("sim.supplies.rng", 77, sim.supplies.rng),
        ("sim.recovery.rng", 91, sim.recovery.rng),
        ("sim.restore.rng", 41, sim.restore.rng),
    ] {
        let want: crate::state::codec::Pcg64 = Generator::new(&[seed, key]).state().into();
        if want != have {
            bad.push(format!("{path} is not at the start of [seed, {key}]"));
        }
    }
    let fresh: crate::state::codec::Pcg64 = Generator::new(&[seed, 55]).state().into();
    if sim.util.rng == fresh && sim.util.next_storm > 0 {
        bad.push("sim.util.rng has not drawn the storm".into());
    }
    bad
}

fn stocks(map: &World, cast: &Cast, w: &World, bad: &mut Vec<String>) {
    let nb = w.n_b as usize;
    let mut guns: Vec<i64> = map.b.guns.data.iter().map(|&x| i64::from(x)).collect();
    let mut ammo: Vec<f64> = map.b.ammo.data.iter().map(|&x| f64::from(x)).collect();
    let mut dogs: Vec<i64> = map.b.dogs.data.iter().map(|&x| i64::from(x)).collect();
    let mut radio: Vec<i64> = map.b.radio.data.iter().map(|&x| i64::from(x)).collect();
    let mut seen = std::collections::BTreeSet::new();
    for s in &cast.supplies {
        if !seen.insert(s.household) {
            bad.push(format!("household {} has two stock records", s.household));
        }
        let k = s.home as usize;
        guns[k] += i64::from(s.guns);
        ammo[k] += f64::from(s.ammo);
        if s.dogs > 0 {
            dogs[k] = (dogs[k] + i64::from(s.dogs)).min(3);
        }
        if s.radio {
            radio[k] = radio[k].max(1);
        }
    }
    let mut food: Vec<Vec<f32>> = vec![vec![]; nb];
    for s in &cast.supplies {
        food[s.home as usize].push(s.food);
    }
    for k in 0..nb {
        if i64::from(w.b.guns.data[k]) != guns[k]
            || f64::from(w.b.ammo.data[k]) != ammo[k]
            || i64::from(w.b.dogs.data[k]) != dogs[k]
            || i64::from(w.b.radio.data[k]) != radio[k]
        {
            bad.push(format!("building {k}'s guns, ammunition, dogs or radio are not the map's plus its households'"));
            return;
        }
        // food: the map's stock plus the households' (person-days), each added once in order
        let mut f = map.b.food.data[k];
        for &x in &food[k] {
            f += x;
        }
        if f != w.b.food.data[k] {
            bad.push(format!("building {k}'s food is not the map's plus its households' once"));
            return;
        }
    }
    let _ = g::WorldB::clone;
}
