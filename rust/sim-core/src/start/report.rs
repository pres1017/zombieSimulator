//! What a built start looks like: aggregate counts and per-household traces (logical: no
//! timings, so two runs of the same inputs print the same).

use serde_json::{json, Value};

use super::{Start, M_INSIDE, M_WALK};
use crate::pop::cast::Cast;
use crate::pop::sched::{Place, Schedule, WEEK};
use crate::pop::{Population, Rel};

/// Aggregate counts of the tick-zero state.
pub fn summary(s: &Start, cast: &Cast) -> Value {
    let sim = &s.snapshot.sim;
    let h = &sim.H;
    let n = h.n as usize;
    let inside = (0..n).filter(|&i| h.mode.data[i] == M_INSIDE && h.b.data[i] >= 0).count();
    let road = (0..n).filter(|&i| h.mode.data[i] == M_WALK).count();
    let at_home = (0..n).filter(|&i| h.b.data[i] == h.home.data[i]).count();
    let asleep = (0..n).filter(|&i| h.asleep.data[i]).count();
    let patients = (0..n).filter(|&i| h.patient.data[i]).count();
    let occupied = sim.b_occ.data.iter().filter(|&&x| x > 0).count();
    let max_occ = sim.b_occ.data.iter().copied().max().unwrap_or(0);
    let v = &sim.V;
    let nv = v.n as usize;
    let away = (0..nv).filter(|&k| v.b.data[k] != cast.vehicles[k].home).count();
    let roadside = (0..nv).filter(|&k| v.b.data[k] < 0).count();
    let fuel: f64 = v.fuel.data.iter().map(|&x| f64::from(x)).sum();
    let b = &sim.world.b;
    let sumf = |a: &[f32]| a.iter().map(|&x| f64::from(x)).sum::<f64>();
    json!({
        "people": n,
        "inside": inside,
        "on_the_road": road,
        "at_home": at_home,
        "asleep": asleep,
        "patients": patients,
        "stays": s.native.stays.len(),
        "patient_zero": s.native.patient_zero,
        "outbreak": s.native.outbreak_note,
        "infected": h.infected.data.iter().filter(|&&x| x).count(),
        "turn_tick": s.native.patient_zero.map(|p| h.turn_tick.data[p as usize]),
        "occupied_buildings": occupied,
        "max_occupancy": max_occ,
        "vehicles": nv,
        "vehicles_away_from_home": away,
        "vehicles_at_the_roadside": roadside,
        "fuel_litres": (fuel * 10.0).round() / 10.0,
        "water_operators": sim.util.operators.data.len(),
        "water_plant": sim.util.plant,
        "feeders": sim.util.nf,
        "presence": sim.util.presence,
        "next_storm_tick": sim.util.next_storm,
        "power_fail_tick": sim.power_fail_tick,
        "water_fail_tick": sim.water_fail_tick,
        "radio_off_tick": sim.radio_off_tick,
        "food_person_days": sumf(&b.food.data).round(),
        "guns_at_home": b.guns.data.iter().map(|&x| i64::from(x)).sum::<i64>(),
        "supply_shops": sim.supplies.shops.data.len(),
        "known_marina": h.known.0.len(),
        "walls": sim.walls.on,
        "strain": sim.strain.is_some(),
        "events": s.snapshot.meta.events,
    })
}

/// One household at tick zero: each member's place and state, the vehicles, the home's stocks.
pub fn trace(s: &Start, pop: &Population, hh: u32) -> String {
    let sim = &s.snapshot.sim;
    let h = &sim.H;
    let w = &sim.world;
    let house = &pop.households[hh as usize];
    let mut out = format!("Household {hh} ({}) at tick 0, home #{}\n", house.kind.name(), house.home);
    for &m in &house.members {
        let i = m as usize;
        let p = &pop.people[i];
        let b = h.b.data[i];
        let place = if b < 0 {
            format!("on the road at ({:.0}, {:.0})", h.x.data[i], h.y.data[i])
        } else if b == h.home.data[i] {
            format!("home #{b} floor {}", h.floor.data[i])
        } else {
            format!("building #{b} (type {}) floor {}", w.b.r#type.data[b as usize], h.floor.data[i])
        };
        let mut flags = vec![];
        if h.asleep.data[i] {
            flags.push("asleep".to_string());
        }
        if h.patient.data[i] {
            flags.push("patient".into());
        }
        if h.infected.data[i] {
            flags.push(format!("INFECTED, turns at tick {}", h.turn_tick.data[i]));
        }
        if h.gun.data[i] > 0 {
            flags.push(format!("carries gun {} ({} rounds)", h.gun.data[i], h.ammo.data[i]));
        }
        if !h.mobile.data[i] {
            flags.push("bedridden".into());
        }
        out.push_str(&format!(
            "  #{i} {}, {} {}: job {} work #{} shift {}; {}{}\n",
            p.display(),
            p.age,
            if h.male.data[i] { "M" } else { "F" },
            h.job.data[i],
            h.work.data[i],
            h.shift.data[i],
            place,
            if flags.is_empty() { String::new() } else { format!(" [{}]", flags.join(", ")) }
        ));
    }
    let v = &sim.V;
    for k in 0..v.n as usize {
        if v.hh.data[k] as u32 != hh {
            continue;
        }
        let at = v.b.data[k];
        out.push_str(&format!(
            "  vehicle {k} (kind {}, owner #{}): {} at ({:.0}, {:.0}), {:.1} l\n",
            v.kind.data[k],
            v.owner.data[k],
            if at < 0 {
                "roadside".to_string()
            } else if at == house.home {
                "home".into()
            } else {
                format!("#{at}")
            },
            v.x.data[k],
            v.y.data[k],
            v.fuel.data[k]
        ));
    }
    if house.home >= 0 {
        let b = &w.b;
        let k = house.home as usize;
        out.push_str(&format!(
            "  home #{k} (shared stocks of everyone living there): food {:.1} person-days, {} gun(s), {} rounds, {} dog(s), radio {}, meds {:.0}, chronic {:.1} days; {} inside now\n",
            b.food.data[k], b.guns.data[k], b.ammo.data[k], b.dogs.data[k], b.radio.data[k], b.meds.data[k],
            b.chronic.data[k], sim.b_occ.data[k]
        ));
    }
    out
}

/// One household through its start-week exceptions: for each member, at tick 0, halfway to
/// and at the last discharge that touches the household, and one week after tick 0 and after
/// halfway, where the plans put them
/// (and which week answered), plus each minor's guardians and their carers at that tick.
/// Empty when no stay touched the household.
///
/// [`exception_households`] lists the households worth tracing.
pub fn week_trace(s: &Start, pop: &Population, week: &Schedule, hh: u32) -> String {
    let nat = &s.native;
    let house = &pop.households[hh as usize];
    let ends: Vec<i64> = house.members.iter().filter_map(|&m| nat.exception_until(m)).collect();
    let Some(&end) = ends.iter().max() else { return String::new() };
    let week_ticks = (f64::from(WEEK) / nat.dt_min).round() as i64;
    let mut out = format!("Household {hh}: start-week exceptions end by tick {end}\n");
    for (label, t) in [
        ("tick 0", 0),
        ("halfway through", end / 2),
        ("after the stays", end),
        ("one week later", week_ticks),
        ("a week after halfway", end / 2 + week_ticks),
    ] {
        let m = nat.week_minute_at(t);
        out.push_str(&format!("  {label} (tick {t}, {})\n", minute_str(m)));
        for &p in &house.members {
            let now = nat.now(week, p, t);
            let person = &pop.people[p as usize];
            let plan = &nat.ordinary.plans[p as usize];
            let job = plan.job.as_ref().map_or("-".to_string(), |j| format!("{:?} at #{}", j.role, j.site));
            let school = if plan.school >= 0 { format!(" school #{}", plan.school) } else { String::new() };
            let mut line = format!(
                "    #{p} {}, {}: {} ({:?}) [{:?}]; ordinary job {job}{school}",
                person.display(),
                person.age,
                place_str(now.place),
                now.doing,
                now.source
            );
            if let Some(u) = nat.exception_until(p) {
                line.push_str(&format!("; exception until tick {u}"));
            }
            if person.age < 18 {
                let guardians: Vec<String> = pop
                    .edges
                    .iter()
                    .filter(|e| e.rel == Rel::Guardian && e.b == p)
                    .map(|e| format!("#{}", e.a))
                    .collect();
                let (links, src) = nat.carers_at(week, p, t);
                let carers: Vec<String> =
                    links.iter().map(|l| format!("#{} {:?} at #{}", l.carer, l.kind, l.building)).collect();
                line.push_str(&format!(
                    "; guardians {}; carer now {} [{src:?}]",
                    guardians.join(" "),
                    if carers.is_empty() { "none planned".to_string() } else { carers.join(", ") }
                ));
            }
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

fn place_str(p: Place) -> String {
    match p {
        Place::Home => "home".into(),
        Place::Building(b) => format!("#{b}"),
        Place::Mobile => "on the road".into(),
    }
}

fn minute_str(m: u32) -> String {
    const D: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    format!("{} {:02}:{:02}", D[(m / 1440) as usize % 7], m % 1440 / 60, m % 60)
}

/// Households touched by start-week exceptions, patient zero's first, then those with a minor
/// whose carer changed, then the rest, each in id order.
pub fn exception_households(s: &Start, pop: &Population, week: &Schedule) -> Vec<u32> {
    let nat = &s.native;
    let mut first = vec![];
    let mut kids = vec![];
    let mut rest = vec![];
    let mut seen = std::collections::BTreeSet::new();
    if let Some(p) = nat.patient_zero {
        let h = pop.people[p as usize].household;
        seen.insert(h);
        first.push(h);
    }
    for &(p, _) in &nat.until {
        let h = pop.people[p as usize].household;
        if !seen.insert(h) {
            continue;
        }
        let care_changed = pop.households[h as usize].members.iter().any(|&m| {
            pop.people[m as usize].age < 18
                && nat.ordinary.care.iter().filter(|l| l.child == m).ne(week.care.iter().filter(|l| l.child == m))
        });
        if care_changed {
            kids.push(h)
        } else {
            rest.push(h)
        }
    }
    first.into_iter().chain(kids).chain(rest).collect()
}
