//! Integrity checks for the starting cast. `violations` must return nothing for a cast to be
//! written. Every check reads the stored facts, so a corrupted cast is caught (the tests flip one
//! fact at a time).

use std::collections::{BTreeMap, BTreeSet};

use super::super::sched::{self, legacy::*, needs_supervision, Doing, SchedProfile, Schedule};
use super::super::{Population, RelIndex, Sex, ADULT_AGE};
use super::{building_stocks, stat, Cast, CastProfile, Why};
use crate::state::generated::World;

fn in_range(x: f32, lo: f32, hi: f32) -> bool {
    x.is_finite() && x >= lo && x <= hi
}

pub fn violations(
    world: &World,
    pop: &Population,
    s: &Schedule,
    sp: &SchedProfile,
    prof: &CastProfile,
    c: &Cast,
) -> Vec<String> {
    let mut v = vec![];
    let n = pop.n();
    let nb = world.n_b as i32;
    if c.residents.len() != n || c.start.len() != n {
        v.push(format!("{} residents and {} start places for {n} people", c.residents.len(), c.start.len()));
        return v;
    }
    if c.minute != c.scenario.minute() {
        v.push(format!("start minute {} is not the scenario's {}", c.minute, c.scenario.minute()));
    }
    let (jobs, _, _) = s.b1_columns(pop);
    // residents
    for (i, (p, r)) in pop.people.iter().zip(&c.residents).enumerate() {
        if !r.stats.iter().all(|&x| in_range(x, 0.0, 10.0)) || !r.traits.iter().all(|&x| in_range(x, 0.0, 10.0)) {
            v.push(format!("person {i}: a stat or trait out of range"));
        }
        if r.stats[stat::NERVE] < 1.0 || r.stats[stat::FITNESS] < 1.0 {
            v.push(format!("person {i}: nerve or fitness below 1"));
        }
        if !in_range(r.weight, 2.0, 300.0) || !in_range(r.strength, 0.3, 10.0) {
            v.push(format!("person {i}: body weight {} or strength {} implausible", r.weight, r.strength));
        }
        if r.licensed != (p.age >= 16) || r.dependent != (p.age < 10) {
            v.push(format!("person {i}: capabilities do not follow age {}", p.age));
        }
        if !(0..=5).contains(&r.melee_w) || !(0..=15).contains(&r.gear) || !(0..=4).contains(&r.gun) || r.ammo < 0 {
            v.push(format!("person {i}: kit codes out of range"));
        }
        if r.gun == 0 && r.ammo != 0 {
            v.push(format!("person {i}: ammunition without a gun"));
        }
        if jobs[i] == J_DEPUTY && r.gun == 0 {
            v.push(format!("person {i}: a deputy without a duty weapon"));
        }
        if p.age < 12 && r.melee_w != 0 {
            v.push(format!("person {i}: a child under 12 armed"));
        }
        if r.chronic != (r.chronic_days > 0.0) || (r.chronic && p.age < 60) {
            v.push(format!("person {i}: chronic need inconsistent"));
        }
    }
    // supplies: one per occupied ordinary household, none for communal residents
    let mut seen = BTreeSet::new();
    for x in &c.supplies {
        let Some(h) = pop.households.get(x.household as usize) else {
            v.push(format!("supplies for missing household {}", x.household));
            continue;
        };
        if !seen.insert(x.household) {
            v.push(format!("household {} stocked twice", x.household));
        }
        if h.communal() || x.home != h.home {
            v.push(format!("household {}: supplies at {} but home {}", x.household, x.home, h.home));
        }
        if !(x.food >= 0.0 && x.chronic >= 0.0 && x.meds >= 0.0)
            || x.guns < 0
            || x.ammo < 0
            || !(0..=1).contains(&x.dogs)
        {
            v.push(format!("household {}: negative or impossible supplies", x.household));
        }
        // one household gun at most: kept at home or carried by a member (duty weapons aside)
        let carried =
            h.members.iter().filter(|&&m| c.residents[m as usize].gun > 0 && jobs[m as usize] != J_DEPUTY).count();
        if i64::from(x.guns) + carried as i64 > 1 {
            v.push(format!("household {}: {} guns at home and {carried} carried", x.household, x.guns));
        }
        let chronic = h.members.iter().any(|&m| c.residents[m as usize].chronic);
        if chronic != (x.chronic > 0.0) {
            v.push(format!("household {}: chronic medication does not match its members", x.household));
        }
    }
    let ordinary = pop.households.iter().filter(|h| !h.communal()).count();
    if seen.len() != ordinary {
        v.push(format!("{} households stocked of {ordinary} occupied", seen.len()));
    }
    let sum: f64 = building_stocks(c).values().map(|x| f64::from(x.food)).sum();
    let direct: f64 = c.supplies.iter().map(|x| f64::from(x.food)).sum();
    if (sum - direct).abs() > 1e-3 * direct.max(1.0) {
        v.push(format!("building stocks {sum} differ from household supplies {direct}"));
    }
    // vehicles
    let mut driven = BTreeSet::new();
    for (k, x) in c.vehicles.iter().enumerate() {
        let Some(h) = pop.households.get(x.household as usize) else {
            v.push(format!("vehicle {k}: missing household"));
            continue;
        };
        let o = x.owner as usize;
        if o >= n || pop.people[o].household != x.household || !c.residents[o].licensed || h.communal() {
            v.push(format!("vehicle {k}: owner {} is not a licensed member of household {}", x.owner, x.household));
        }
        if x.home != h.home {
            v.push(format!("vehicle {k}: kept at {} but the household lives at {}", x.home, h.home));
        }
        if x.kind == super::VKind::Semi && jobs[o] != J_TRUCKER {
            v.push(format!("vehicle {k}: a semi without a trucker owner"));
        }
        match x.driver {
            None => {
                if x.at != x.home {
                    v.push(format!("vehicle {k}: parked away from home with nobody"));
                }
            }
            Some(d) => {
                let at = c.start[d as usize];
                if pop.people[d as usize].household != x.household || !c.residents[d as usize].licensed {
                    v.push(format!("vehicle {k}: driver {d} may not drive it"));
                }
                if at.building != x.at || at.why.patient() {
                    v.push(format!("vehicle {k}: not where its driver {d} is"));
                }
                if !driven.insert(d) {
                    v.push(format!("person {d} drove two vehicles"));
                }
            }
        }
        if x.at >= nb || x.at < -1 {
            v.push(format!("vehicle {k}: building {} out of range", x.at));
        }
    }
    // start positions
    let rel = RelIndex::new(pop);
    let hosp = c.hospital.building;
    let patients: BTreeMap<u32, Why> = c
        .hospital
        .inpatients
        .iter()
        .map(|&p| (p, Why::Inpatient))
        .chain(c.hospital.emergency.iter().map(|&p| (p, Why::Emergency)))
        .chain(c.hospital.patient_zero.map(|p| (p, Why::PatientZero)))
        .collect();
    if patients.len() != c.hospital.stays.len() || c.hospital.stays.iter().any(|x| !patients.contains_key(&x.0)) {
        v.push("hospital stays do not match the patients".into());
    }
    // the stays are written into the weekly plans exactly once
    let mut ov: Vec<(u32, i32)> = s.overrides.iter().map(|x| (x.0, x.1)).collect();
    ov.sort();
    let mut st: Vec<(u32, i32)> = c.hospital.stays.iter().map(|x| (x.0, x.1)).collect();
    st.sort();
    if ov != st {
        v.push(format!("{} hospital stays in the schedule for {} patients", s.overrides.len(), st.len()));
    }
    let visitors: BTreeMap<u32, u32> = c.hospital.visitors.iter().copied().collect();
    let carers_now: BTreeSet<u32> = s
        .care
        .iter()
        .filter(|l| {
            sched::Block { start: l.start, len: l.len, place: sched::Place::Home, doing: Doing::Work }.covers(c.minute)
        })
        .map(|l| l.carer)
        .collect();
    for (i, (p, at)) in pop.people.iter().zip(&c.start).enumerate() {
        let id = i as u32;
        if at.building >= nb || at.building < -1 || !at.x.is_finite() || !at.y.is_finite() {
            v.push(format!("person {i}: no valid place"));
            continue;
        }
        if at.building >= 0 {
            let f = i32::from(world.b.floors.data[at.building as usize]).max(1);
            if i32::from(at.floor) >= f || at.floor < 0 {
                v.push(format!("person {i}: floor {} in a building of {f}", at.floor));
            }
        } else if at.why != Why::Road {
            v.push(format!("person {i}: outside a building without mobile work"));
        }
        let plan = &s.plans[i];
        let planned = plan.block_at(c.minute);
        // where the plan says, except visitors (free at home in the plan)
        let expect = match planned {
            None => p.home,
            Some(b) => sched::building_of(b.place, p.home).unwrap_or(-1),
        };
        if at.why == Why::Visitor {
            match visitors.get(&id) {
                Some(&pt) => {
                    let pa = c.start[pt as usize];
                    if planned.is_some() || at.building != hosp || pa.building != hosp || at.floor != pa.floor {
                        v.push(format!("visitor {i}: not on patient {pt}'s floor at the hospital, or not free"));
                    }
                    if !rel.of(id).iter().any(|&(o, r, _)| o == pt && r.kin()) || p.age < ADULT_AGE {
                        v.push(format!("visitor {i}: not adult kin of patient {pt}"));
                    }
                    let busy = carers_now.contains(&id);
                    if busy || at.asleep {
                        v.push(format!("visitor {i}: had a child in their care, or is asleep"));
                    }
                }
                None => v.push(format!("person {i}: a visitor nobody listed")),
            }
        } else if at.building != expect {
            v.push(format!("person {i}: at {} but planned at {expect}", at.building));
        }
        let in_hospital = planned.is_some_and(|b| b.doing == Doing::Hospital);
        if in_hospital != patients.contains_key(&id) || (in_hospital && Some(&at.why) != patients.get(&id)) {
            v.push(format!("person {i}: hospital stay and patient lists disagree"));
        }
        if at.why.patient() {
            if at.building != hosp {
                v.push(format!("patient {i}: not at the hospital"));
            }
            if at.why != Why::Inpatient && at.floor != 0 {
                v.push(format!("patient {i}: emergency patients are on the ground floor"));
            }
            if at.why == Why::Inpatient && c.residents[i].stats[stat::FITNESS] > 2.5 {
                v.push(format!("inpatient {i}: fitness not capped"));
            }
        } else if !c.residents[i].mobile {
            v.push(format!("person {i}: bedridden outside hospital"));
        }
        if at.asleep && !matches!(at.why, Why::Home | Why::Handoff | Why::Inpatient) {
            v.push(format!("person {i}: asleep at {}", at.why.name()));
        }
        // supervision: the adult responsible is in the same building, on the same floor
        if needs_supervision(sp, p.age, c.minute) {
            let link = super::start::link_at(s, id, c.minute);
            match link {
                None => v.push(format!("child {i}: nobody responsible at the start")),
                Some(l) => {
                    let ca = c.start[l.carer as usize];
                    let ok_kind = !ca.why.patient() || l.kind == sched::CareKind::Hospital;
                    if ca.building != at.building || ca.floor != at.floor || ca.why == Why::Visitor || !ok_kind {
                        v.push(format!("child {i}: carer {} is not with them", l.carer));
                    }
                }
            }
        }
    }
    // patient zero
    match (c.scenario.outbreak, c.hospital.patient_zero) {
        (false, Some(p)) => v.push(format!("no outbreak, but patient zero {p} was preselected")),
        (true, None) if hosp >= 0 && !c.hospital.patient_zero_note.starts_with("no man") => {
            v.push("an outbreak without patient zero".into())
        }
        (_, Some(p)) => {
            let q = &pop.people[p as usize];
            if q.sex != Sex::Male || !(25..=60).contains(&q.age) || c.start[p as usize].why != Why::PatientZero {
                v.push(format!("patient zero {p} does not fit the scenario"));
            }
            if c.start[p as usize].asleep {
                v.push("patient zero is asleep".into());
            }
        }
        _ => {}
    }
    // the lake rule
    let want = super::start::marina_knowledge(world, pop, prof);
    if want != c.known {
        v.push(format!("{} lake facts known, {} expected", c.known.len(), want.len()));
    }
    v
}
