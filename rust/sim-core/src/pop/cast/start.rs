//! The start: who is in hospital, where everyone is at the selected minute, who came to visit,
//! where the cars are, and who knows the lake.
//!
//! - [`admit`] chooses inpatients, emergency patients and (with an outbreak) patient zero, and
//!   returns their stays. The caller writes them into the weekly plans once, with
//!   `care::hospitalize_all`, so the care ladder re-plans every child who relied on a patient.
//! - [`place`] reads every plan at the start minute: building (or the road for mobile work),
//!   coordinates, floor and sleep. A household shares a floor at home; a supervised child is on
//!   the floor of the adult responsible for them then; visitors are on their relative's floor.
//! - [`park`] puts each household car at home or with the member who drove it.
//! - [`marina_knowledge`] is the lake rule from `Sim.__init__`.

use std::collections::BTreeMap;

use super::super::sched::{self, legacy::*, needs_supervision, sites, Doing, Place, SchedProfile, Schedule, DAY, WEEK};
use super::super::{Population, Rel, RelIndex, Sex, ADULT_AGE};
use super::{stat, CastProfile, CastStats, HospitalStart, Place0, Resident, Scenario, Vehicle, Why};
use crate::error::Result;
use crate::geo::kdtree::KdTree;
use crate::rng::Generator;
use crate::state::generated::World;

fn floors(world: &World, b: i32) -> i64 {
    i64::from(world.b.floors.data[b as usize]).max(1)
}

/// Inpatients, emergency patients and patient zero, with their stays (stream 7).
#[allow(clippy::too_many_arguments)]
pub fn admit(
    world: &World,
    pop: &Population,
    sched: &Schedule,
    prof: &CastProfile,
    scen: &Scenario,
    minute: u32,
    g: &mut Generator,
) -> Result<HospitalStart> {
    let mut h = HospitalStart { building: -1, ..Default::default() };
    let Some(hosp) = sites::poi(world, "hospital") else {
        h.patient_zero_note = "the map has no hospital: nobody is admitted and no patient zero is preselected".into();
        return Ok(h);
    };
    h.building = hosp;
    let (jobs, _, _) = sched.b1_columns(pop);
    let staff = |j: i8| matches!(j, J_NURSE | J_DOCTOR | J_HOSPITAL_STAFF);
    let n = pop.n() as f64;
    let mut cands: Vec<(f64, u32)> = vec![];
    for p in &pop.people {
        let j = jobs[p.id as usize];
        if p.age >= prof.patient_min_age
            && !staff(j)
            && j != J_DEPUTY
            && !pop.households[p.household as usize].communal()
        {
            cands.push((-f64::from(p.age) + g.uniform(0.0, 40.0)?, p.id));
        }
    }
    cands.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let n_in = ((prof.inpatients_per_57200 * n / 57_200.0).floor() as usize).min(cands.len());
    let n_er = (prof.emergency_per_57200 * n / 57_200.0).round() as usize;
    h.inpatients = cands[..n_in].iter().map(|x| x.1).collect();
    // emergency patients: the next candidates under 75 (scanning the whole list: in a county the
    // next few hundred by age can all be older)
    h.emergency = cands[n_in..].iter().map(|x| x.1).filter(|&p| pop.people[p as usize].age < 75).take(n_er).collect();
    let step = |g: &mut Generator, lo: i64, hi: i64| -> Result<u32> { Ok(15 * g.integers(lo, hi + 1)? as u32) };
    let cap = WEEK - 60;
    for &p in &h.inpatients {
        let ago = step(g, 0, 72 * 4)?; // admitted up to three days ago
        let rest = step(g, 12 * 4, 96 * 4)?; // and staying another half day to four days
        h.stays.push((p, hosp, ((minute + WEEK - ago) % WEEK) as u16, (ago + rest).min(cap) as u16));
    }
    for &p in &h.emergency {
        let ago = step(g, 0, 12)?; // came in within the last three hours
        let rest = step(g, 4, 16)?;
        h.stays.push((p, hosp, ((minute + WEEK - ago) % WEEK) as u16, (ago + rest) as u16));
    }
    if scen.outbreak {
        // an adult man brought in by ambulance with a bite on his forearm, now
        let taken: std::collections::BTreeSet<u32> = h.stays.iter().map(|x| x.0).collect();
        let pz: Vec<u32> = pop
            .people
            .iter()
            .filter(|p| {
                p.sex == Sex::Male
                    && (25..=60).contains(&p.age)
                    && !taken.contains(&p.id)
                    && !staff(jobs[p.id as usize])
                    && !pop.households[p.household as usize].communal()
            })
            .map(|p| p.id)
            .collect();
        if pz.is_empty() {
            h.patient_zero_note = "no man aged 25-60 outside the hospital staff: no patient zero".into();
        } else {
            let p = pz[g.integers(0, pz.len() as i64)? as usize];
            h.patient_zero = Some(p);
            h.patient_zero_note = "brought into the emergency room at the start (not infected until B3c)".into();
            h.stays.push((p, hosp, minute as u16, 6 * 60));
        }
    } else {
        h.patient_zero_note = "no outbreak: patient zero never comes in".into();
    }
    Ok(h)
}

/// Is `a` asleep at home at this minute of the week? Adults between 22:30 and 6:00, children
/// under 8 from 20:00 to 7:00, and night-shift workers home between 8:00 and 15:00 after a shift.
pub fn sleeps_at_home(age: u16, plan: &sched::Plan, minute: u32) -> bool {
    let m = minute % DAY;
    if age < 8 && !(420..1200).contains(&m) {
        return true;
    }
    if !(360..=1350).contains(&m) {
        return true;
    }
    if let Some(j) = &plan.job {
        let p = j.pattern;
        let night = u32::from(p.start) + u32::from(p.len) > DAY && p.start >= 1200;
        let yesterday = ((minute / DAY) + 6) % 7;
        if night && p.days & (1 << yesterday) != 0 && (480..900).contains(&m) {
            return true;
        }
    }
    false
}

fn why_of(doing: Doing) -> Why {
    match doing {
        Doing::Work => Why::Work,
        Doing::School => Why::School,
        Doing::ExtendedCare => Why::ExtendedCare,
        Doing::Childcare => Why::Childcare,
        Doing::Handoff => Why::Handoff,
        Doing::College => Why::College,
        Doing::Hospital => Why::Inpatient,
    }
}

/// The care link covering this child at the minute, if any.
pub fn link_at(s: &Schedule, child: u32, minute: u32) -> Option<&sched::CareLink> {
    let lo = s.care.partition_point(|l| l.child < child);
    s.care[lo..]
        .iter()
        .take_while(|l| l.child == child)
        .find(|l| sched::Block { start: l.start, len: l.len, place: Place::Home, doing: Doing::Work }.covers(minute))
}

/// Where everyone is at the start minute.
#[allow(clippy::too_many_arguments)]
pub fn place(
    world: &World,
    pop: &Population,
    rel: &RelIndex,
    s: &Schedule,
    sp: &SchedProfile,
    prof: &CastProfile,
    minute: u32,
    rs: &mut [Resident],
    hosp: &mut HospitalStart,
    hg: &mut Generator,
    g: &mut Generator,
    stats: &mut CastStats,
) -> Result<Vec<Place0>> {
    let n = pop.n();
    let night = {
        let m = minute % DAY;
        !(420..1260).contains(&m)
    };
    let er: std::collections::BTreeSet<u32> = hosp.emergency.iter().copied().collect();
    // a household shares one floor at home (apartments: each household its own)
    let mut hh_floor = vec![0i8; pop.households.len()];
    for h in &pop.households {
        if h.home >= 0 && floors(world, h.home) > 1 && !h.communal() {
            hh_floor[h.id as usize] = g.integers(0, floors(world, h.home))? as i8;
        }
    }
    let mut road: Option<KdTree> = None;
    let mut out: Vec<Option<Place0>> = vec![None; n];
    // patients are always placed as patients (pass 1), whatever their age
    let supervised = |id: usize| {
        needs_supervision(sp, pop.people[id].age, minute)
            && link_at(s, id as u32, minute).is_some()
            && !s.plans[id].block_at(minute).is_some_and(|b| b.doing == Doing::Hospital)
    };
    let jitter = |g: &mut Generator, b: i32, r: f64| -> Result<(f32, f32)> {
        let (bx, by) = (f64::from(world.b.x.data[b as usize]), f64::from(world.b.y.data[b as usize]));
        Ok(((bx + g.uniform(-r, r)?) as f32, (by + g.uniform(-r, r)?) as f32))
    };
    // pass 1: everyone but supervised children
    for p in &pop.people {
        let id = p.id as usize;
        if supervised(id) {
            continue;
        }
        let plan = &s.plans[id];
        let block = plan.block_at(minute);
        let (mut building, mut why) = match block {
            None => (p.home, Why::Home),
            Some(b) => (sched::building_of(b.place, p.home).unwrap_or(-1), why_of(b.doing)),
        };
        if why == Why::Inpatient {
            why = if hosp.patient_zero == Some(p.id) {
                Why::PatientZero
            } else if er.contains(&p.id) {
                Why::Emergency
            } else {
                Why::Inpatient
            };
        }
        if building < 0 {
            // mobile work: on the road within reach of home
            why = Why::Road;
            building = -1;
            let tree = road.get_or_insert_with(|| {
                KdTree::new(
                    world
                        .node_x
                        .data
                        .iter()
                        .zip(&world.node_y.data)
                        .map(|(&x, &y)| [f64::from(x), f64::from(y)])
                        .collect(),
                )
            });
            let (hx, hy) = (f64::from(world.b.x.data[p.home as usize]), f64::from(world.b.y.data[p.home as usize]));
            let ang = g.uniform(0.0, std::f64::consts::TAU)?;
            let r = g.uniform(0.3, 1.0)? * (sp.mobile_km * 1000.0).min(15_000.0);
            let (px, py) =
                ((hx + r * ang.cos()).clamp(0.0, world.width), (hy + r * ang.sin()).clamp(0.0, world.height));
            let (x, y) = match tree.query([px, py], 1, f64::INFINITY).first() {
                Some(&(d, k)) if d.is_finite() => (world.node_x.data[k], world.node_y.data[k]),
                _ => (hx as f32, hy as f32),
            };
            out[id] = Some(Place0 { building, x, y, floor: 0, asleep: false, why });
            continue;
        }
        let patient = why.patient();
        let floor = if why == Why::Inpatient {
            let f = floors(world, building);
            if f > 1 {
                hg.integers(1, f)? as i8
            } else {
                0
            }
        } else if patient {
            0
        } else if building == p.home && !pop.households[p.household as usize].communal() {
            hh_floor[p.household as usize]
        } else if floors(world, building) > 1 {
            g.integers(0, floors(world, building))? as i8
        } else {
            0
        };
        let (x, y) =
            if patient { jitter(hg, building, prof.patient_jitter_m)? } else { jitter(g, building, prof.jitter_m)? };
        let asleep = match why {
            Why::Inpatient => hg.random() < if night { prof.patient_asleep_night } else { prof.patient_asleep_day },
            Why::Home => sleeps_at_home(p.age, plan, minute),
            _ => false,
        };
        if why == Why::Inpatient {
            let r = &mut rs[id];
            r.mobile = hg.random() < prof.patient_mobile;
            r.stats[stat::FITNESS] = r.stats[stat::FITNESS].min(2.5);
        }
        out[id] = Some(Place0 { building, x, y, floor, asleep, why });
    }
    // pass 2: a supervised child is with the adult responsible for them, on their floor
    for p in &pop.people {
        let id = p.id as usize;
        if out[id].is_some() {
            continue;
        }
        let l = *link_at(s, p.id, minute).expect("supervised child has a link");
        let plan = &s.plans[id];
        let why = match plan.block_at(minute) {
            None => Why::Home,
            Some(b) => why_of(b.doing),
        };
        let carer = out[l.carer as usize].expect("carers are placed first");
        let floor = if carer.building == l.building { carer.floor } else { 0 };
        let (x, y) = jitter(g, l.building, prof.jitter_m)?;
        let asleep = matches!(why, Why::Home | Why::Handoff) && sleeps_at_home(p.age, plan, minute);
        out[id] = Some(Place0 { building: l.building, x, y, floor, asleep, why });
    }
    let mut out: Vec<Place0> = out.into_iter().map(|x| x.expect("everyone placed")).collect();
    visitors(pop, rel, s, prof, minute, &mut out, hosp, hg, stats)?;
    Ok(out)
}

/// How close a relationship is, for choosing visitors (lower first); None for non-kin.
fn closeness(r: Rel) -> Option<u8> {
    match r {
        Rel::Partner => Some(0),
        Rel::Parent => Some(1),
        Rel::Sibling | Rel::HalfSibling => Some(2),
        Rel::Grandparent => Some(3),
        Rel::StepSibling => Some(4),
        Rel::Guardian | Rel::Housemate | Rel::NamedAfter => None,
    }
}

/// Is the adult free of work, school and care for the whole visit?
fn free_for(s: &Schedule, a: u32, from: u32, len: u32) -> bool {
    let visit = sched::Block { start: from as u16, len: len as u16, place: Place::Home, doing: Doing::Work };
    if s.plans[a as usize].blocks.iter().any(|b| b.overlaps(&visit)) {
        return false;
    }
    !s.care.iter().any(|l| {
        l.carer == a
            && sched::Block { start: l.start, len: l.len, place: Place::Home, doing: Doing::Work }.overlaps(&visit)
    })
}

/// Permitted visitors: adult kin of the first inpatients who are at home, awake and free of work
/// and care for the visit. Each goes to the floor of the relative they came to see.
#[allow(clippy::too_many_arguments)]
pub fn visitors(
    pop: &Population,
    rel: &RelIndex,
    s: &Schedule,
    prof: &CastProfile,
    minute: u32,
    out: &mut [Place0],
    hosp: &mut HospitalStart,
    hg: &mut Generator,
    stats: &mut CastStats,
) -> Result<()> {
    let m = (minute % DAY) as u16;
    if hosp.building < 0 || !(prof.visiting_from..prof.visiting_to).contains(&m) {
        return Ok(());
    }
    let mut taken: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let total = prof.max_visitors as usize;
    for &pt in hosp.inpatients.iter().take(prof.visited_patients as usize) {
        if hosp.visitors.len() >= total {
            break;
        }
        let mut kin: Vec<(u8, u32)> = rel
            .of(pt)
            .iter()
            .filter_map(|&(o, r, _)| closeness(r).map(|c| (c, o)))
            .filter(|&(_, o)| pop.people[o as usize].age >= ADULT_AGE)
            .collect();
        kin.sort();
        kin.dedup_by_key(|x| x.1);
        let mut here = 0;
        for (_, v) in kin {
            if here >= prof.visitors_per_patient || hosp.visitors.len() >= total {
                break;
            }
            let at = out[v as usize];
            if taken.contains(&v) || at.why != Why::Home || at.asleep {
                continue;
            }
            if !free_for(s, v, minute, u32::from(prof.visit_min)) {
                stats.visitors_refused += 1;
                continue;
            }
            let p = out[pt as usize];
            let (x, y) = (p.x + hg.uniform(-2.0, 2.0)? as f32, p.y + hg.uniform(-2.0, 2.0)? as f32);
            out[v as usize] =
                Place0 { building: hosp.building, x, y, floor: p.floor, asleep: false, why: Why::Visitor };
            hosp.visitors.push((v, pt));
            taken.insert(v);
            here += 1;
        }
    }
    Ok(())
}

/// Each household car at home, or with the licensed member who drove it to where they are now
/// (owners first). A driver away by car with no car left got a ride (`stats.rides`).
#[allow(clippy::too_many_arguments)]
pub fn park(
    world: &World,
    pop: &Population,
    _s: &Schedule,
    prof: &CastProfile,
    rs: &[Resident],
    start: &[Place0],
    vehicles: &mut [Vehicle],
    stats: &mut CastStats,
) {
    let mut by_hh: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (k, v) in vehicles.iter().enumerate() {
        by_hh.entry(v.household).or_default().push(k);
    }
    for h in &pop.households {
        if h.communal() || h.home < 0 {
            continue;
        }
        let (hx, hy) = (f64::from(world.b.x.data[h.home as usize]), f64::from(world.b.y.data[h.home as usize]));
        let away: Vec<u32> = h
            .members
            .iter()
            .copied()
            .filter(|&m| {
                let at = start[m as usize];
                rs[m as usize].licensed
                    && pop.people[m as usize].age >= 16
                    && matches!(at.why, Why::Work | Why::College | Why::School | Why::Visitor | Why::Road)
                    && at.building != h.home
                    && (at.building < 0 || {
                        let (bx, by) = (
                            f64::from(world.b.x.data[at.building as usize]),
                            f64::from(world.b.y.data[at.building as usize]),
                        );
                        (bx - hx).hypot(by - hy) > prof.drive_m
                    })
            })
            .collect();
        let vs = by_hh.get(&h.id).cloned().unwrap_or_default();
        let mut used: Vec<bool> = vec![false; vs.len()];
        let mut has_car: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
        // owners take their own vehicle first
        for (k, &v) in vs.iter().enumerate() {
            let o = vehicles[v].owner;
            if away.contains(&o) && !has_car.contains(&o) {
                used[k] = true;
                has_car.insert(o);
                assign(&mut vehicles[v], o, start);
            }
        }
        for &d in &away {
            if has_car.contains(&d) {
                continue;
            }
            if let Some(k) = (0..vs.len()).find(|&k| !used[k]) {
                used[k] = true;
                has_car.insert(d);
                assign(&mut vehicles[vs[k]], d, start);
            } else {
                stats.rides += 1;
            }
        }
    }
}

fn assign(v: &mut Vehicle, d: u32, start: &[Place0]) {
    let at = start[d as usize];
    v.at = at.building;
    v.x = at.x;
    v.y = at.y;
    v.driver = Some(d);
}

/// Residents living strictly closer than `marina_m` to the marina know the marina and the island
/// cabin, when the map has both (`Sim.__init__`; distances in f32 like numpy's). Sorted
/// (person, building) pairs.
pub fn marina_knowledge(world: &World, pop: &Population, prof: &CastProfile) -> Vec<(u32, i32)> {
    let (Some(isl), Some(mar)) = (sites::poi(world, "island_cabin"), sites::poi(world, "marina")) else {
        return vec![];
    };
    let (mx, my) = (world.b.x.data[mar as usize], world.b.y.data[mar as usize]);
    let mut out = vec![];
    for p in &pop.people {
        if p.home < 0 {
            continue;
        }
        let d = (world.b.x.data[p.home as usize] - mx).hypot(world.b.y.data[p.home as usize] - my);
        if f64::from(d) < prof.marina_m {
            let (a, b) = if isl < mar { (isl, mar) } else { (mar, isl) };
            out.push((p.id, a));
            if a != b {
                out.push((p.id, b));
            }
        }
    }
    out
}
