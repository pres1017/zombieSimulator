//! What each household keeps at home, and its vehicles (stream 6, household-ID order).
//!
//! One record per occupied ordinary household, keyed by household: households that share an
//! apartment building keep separate stocks, and no household is stocked twice. Communal
//! (nursing-home) residents get none; the home's own stock comes from the map. The amounts are
//! the Python generator's (`population.generate`, belongings).

use super::super::sched::{legacy::*, Schedule};
use super::super::{Population, ADULT_AGE};
use super::{stat, CastStats, Resident, Supplies, VKind, Vehicle};
use crate::error::Result;
use crate::rng::Generator;
use crate::state::generated::World;

/// Licensed members in the order they would own a vehicle: adults in member order (guardians
/// and older generations first), then 16- and 17-year-olds.
pub fn driver_order(pop: &Population, rs: &[Resident], h: u32) -> Vec<u32> {
    let m = &pop.households[h as usize].members;
    let adult = |x: &u32| pop.people[*x as usize].age >= ADULT_AGE;
    let lic = |x: &u32| rs[*x as usize].licensed;
    m.iter().copied().filter(|x| lic(x) && adult(x)).chain(m.iter().copied().filter(|x| lic(x) && !adult(x))).collect()
}

pub fn households(
    world: &World,
    pop: &Population,
    sched: &Schedule,
    rs: &mut [Resident],
    g: &mut Generator,
    prof: &super::CastProfile,
) -> Result<(Vec<Supplies>, Vec<Vehicle>, CastStats)> {
    let (jobs, _, _) = sched.b1_columns(pop);
    let rural_hh = super::traits::rural_households(world, pop);
    let mut out = vec![];
    let mut vehicles = vec![];
    let mut stats = CastStats::default();
    for h in &pop.households {
        if h.communal() || h.home < 0 {
            continue;
        }
        let rural = rural_hh[h.id as usize];
        let size = h.members.len() as f64;
        let adults: Vec<u32> = h.members.iter().copied().filter(|&m| pop.people[m as usize].age >= ADULT_AGE).collect();
        let drivers = driver_order(pop, rs, h.id);
        let mut s = Supplies {
            household: h.id,
            home: h.home,
            food: 0.0,
            dogs: 0,
            guns: 0,
            ammo: 0,
            radio: false,
            chronic: 0.0,
            meds: 0.0,
        };
        // food at home (person-days), and the odd well-stocked pantry
        let per = if rural { g.uniform(14.0, 70.0)? } else { g.uniform(4.0, 14.0)? };
        let mut food = per * size;
        if g.random() < if rural { 0.12 } else { 0.05 } {
            food += g.uniform(60.0, 250.0)?;
        }
        s.food = food as f32;
        if g.random() < if rural { 0.55 } else { 0.33 } {
            s.dogs = 1;
        }
        // firearms: most stay in the house; a few handgun owners carry theirs
        if !adults.is_empty() && g.random() < if rural { 0.62 } else { 0.33 } {
            let mut owner = adults[0];
            for &a in &adults[1..] {
                if rs[a as usize].stats[stat::FIREARM] > rs[owner as usize].stats[stat::FIREARM] {
                    owner = a;
                }
            }
            let mut gun = [1i8, 2, 3][g.choice_p(&[0.45, 0.3, 0.25])?];
            if gun == 2 && g.random() < 0.4 {
                gun = 4; // the AR in the closet rather than the deer rifle
            }
            let mut ammo = g.integers(20, 300)? as i32;
            if g.random() < 0.2 {
                ammo += g.integers(200, 1500)? as i32;
            }
            let carried = gun == 1 && g.random() < 0.25;
            // a deputy keeps the duty handgun; the household's own gun stays home
            if carried && jobs[owner as usize] != J_DEPUTY {
                rs[owner as usize].gun = gun;
                rs[owner as usize].ammo = ammo;
            } else {
                s.guns += 1;
                s.ammo += ammo;
            }
        }
        if g.random() < if rural { 0.5 } else { 0.25 } {
            s.radio = true;
        }
        if g.random() < 0.06 && !drivers.is_empty() {
            rs[drivers[0] as usize].radio = 2; // CB or two-way
        }
        // vehicles: owned by a licensed member; any licensed member may drive them
        let mut nveh = 0;
        if !drivers.is_empty() {
            nveh = usize::from(g.random() < prof.vehicle_share);
            // a second vehicle only for a household that has a first one
            if nveh == 1 && drivers.len() >= 2 && g.random() < prof.second_vehicle_share {
                nveh += 1;
            }
            for v in 0..nveh {
                let owner = drivers[v.min(drivers.len() - 1)];
                let mut kind = if g.random() < if rural { prof.pickup_rural } else { prof.pickup_town } {
                    VKind::Pickup
                } else {
                    VKind::Car
                };
                if jobs[owner as usize] == J_TRUCKER && v == 0 {
                    kind = VKind::Semi;
                    rs[owner as usize].radio = 2; // CB radio in the cab
                }
                let b = h.home as usize;
                vehicles.push(Vehicle {
                    kind,
                    household: h.id,
                    owner,
                    home: h.home,
                    at: h.home,
                    x: world.b.x.data[b],
                    y: world.b.y.data[b],
                    driver: None,
                });
            }
        }
        if nveh == 0 {
            stats.households_without_vehicle += 1;
        } else if nveh == 1 && drivers.len() >= 2 {
            stats.households_sharing_one_vehicle += 1;
        }
        // chronic medication at home, and the medicine cabinet
        let mut chronic = 0.0;
        for &m in &h.members {
            if rs[m as usize].chronic {
                chronic += g.uniform(5.0, 40.0)?;
            }
        }
        s.chronic = chronic as f32;
        if g.random() < 0.15 {
            s.meds = 1.0;
        }
        out.push(s);
    }
    stats.households_with_supplies = out.len() as u64;
    Ok((out, vehicles, stats))
}
