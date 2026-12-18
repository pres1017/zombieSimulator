//! Skills, traits, chronic needs, bodies and personal kit.
//!
//! The formulas are the Python generator's (`population.generate`, `population._bodies`,
//! `body.arm_melee`, `body.dress`) applied to the native roster and jobs. Each part draws from
//! its own stream in person-ID order: traits from child 5, bodies from child 0 and kit from
//! child 1 of the population root (the last two keep their Python identities). The draws differ
//! from Python's because the people differ (behavioral equivalence).

use super::super::sched::{btype, legacy::*, Schedule};
use super::super::Population;
use super::{stat, Resident, G_HARDHAT, G_HELMET, G_JACKET, G_VEST};
use crate::error::Result;
use crate::rng::Generator;
use crate::state::generated::World;

fn clip(v: f64, lo: f64, hi: f64) -> f32 {
    v.clamp(lo, hi) as f32
}

/// Is the household rural (the Python rule: home outside a town, or a farmhouse or cabin)?
pub fn rural_households(world: &World, pop: &Population) -> Vec<bool> {
    pop.households
        .iter()
        .map(|h| {
            if h.communal() || h.home < 0 {
                return false;
            }
            let b = h.home as usize;
            let t = world.b.r#type.data[b];
            world.b.town.data[b] < 0 || t == btype::FARMHOUSE || t == btype::CABIN
        })
        .collect()
}

/// Stats, traits, veterans and chronic needs (stream 5), plus the capabilities that follow from
/// age and job. Deputies carry their duty handgun.
pub fn residents(world: &World, pop: &Population, sched: &Schedule, g: &mut Generator) -> Result<Vec<Resident>> {
    let (jobs, _, _) = sched.b1_columns(pop);
    let rural_hh = rural_households(world, pop);
    let mut out = Vec::with_capacity(pop.n());
    for p in &pop.people {
        let a = i64::from(p.age);
        let job = jobs[p.id as usize];
        let rural = rural_hh[p.household as usize];
        let male = p.sex == super::super::Sex::Male;
        let mut nerve = g.normal(5.0, 1.8)?;
        if a < 18 {
            nerve -= 1.5;
        } else if a > 60 {
            nerve += 0.8;
        }
        let mut fit_mu = if a < 30 {
            7.5
        } else if a < 45 {
            6.0
        } else if a < 60 {
            4.8
        } else if a < 72 {
            3.6
        } else {
            2.4
        };
        if a < 10 {
            fit_mu = 3.0;
        }
        let mut fitness = g.normal(fit_mu, 1.3)?;
        let mut firearm = g.normal(if rural { 4.5 } else { 2.5 }, 1.8)?;
        let mut melee = g.normal(3.0, 1.5)? + (fitness - 5.0) * 0.3;
        let mut medical = g.normal(1.5, 1.0)?;
        let mut driving = if a >= 17 {
            g.normal(5.0, 1.3)?
        } else if a >= 14 {
            g.normal(1.5, 1.0)?
        } else {
            0.0
        };
        let mut farming = g.normal(if rural { 5.5 } else { 1.5 }, 1.6)?;
        let mut mechanic = g.normal(if rural { 3.5 } else { 2.0 }, 1.6)? + if male { 1.0 } else { 0.0 };
        let mut leadership = g.normal(4.0, 1.7)?;
        let mut survival = g.normal(if rural { 4.5 } else { 2.5 }, 1.6)?;
        let mut compassion = g.normal(5.5, 2.0)?;
        let mut sociability = g.normal(5.0, 2.0)?;
        let trust_rate = g.lognormal(0.0, 0.35)?.clamp(0.3, 1.8);
        let mut independence = g.normal(if rural { 5.5 } else { 4.5 }, 2.0)?;
        let violence = g.normal(3.0, 1.8)?;
        let attachment =
            g.normal(3.0 + if a > 65 { 3.0 } else { 0.0 } + if job == J_FARMER { 2.0 } else { 0.0 }, 1.5)?;
        match job {
            J_DEPUTY => {
                nerve += 2.0;
                firearm = g.normal(7.5, 1.0)?;
                leadership += 1.5;
                melee += 2.0;
            }
            J_FIREFIGHTER => {
                nerve += 1.5;
                fitness += 1.0;
                medical += 3.0;
                leadership += 1.0;
            }
            J_NURSE => {
                nerve += 1.0;
                medical = g.normal(7.5, 1.0)?;
                compassion += 1.5;
            }
            J_DOCTOR => {
                nerve += 0.8;
                medical = g.normal(9.0, 0.7)?;
                leadership += 1.0;
            }
            J_HOSPITAL_STAFF => medical = g.normal(4.0, 1.0)?,
            J_TRUCKER => {
                driving = g.normal(8.8, 0.6)?;
                mechanic += 2.0;
                independence += 2.5;
                nerve += 0.5;
            }
            J_FARMER => {
                farming = g.normal(8.2, 0.9)?;
                mechanic += 2.0;
                firearm += 1.5;
                survival += 2.0;
            }
            J_MECHANIC => {
                mechanic = g.normal(8.0, 0.8)?;
                driving += 1.5;
            }
            J_GUNSHOP => {
                firearm = g.normal(9.0, 0.4)?;
                nerve = nerve.max(g.normal(8.5, 0.6)?);
                independence += 2.0;
            }
            J_PHARMACIST => medical = g.normal(7.0, 0.8)?,
            J_RADIO => sociability += 2.0,
            J_TEACHER => {
                leadership += 1.0;
                compassion += 1.0;
            }
            J_CAREGIVER => {
                medical += 2.5;
                compassion += 1.5;
            }
            _ => {}
        }
        let veteran = g.random() < 0.06 && (22..=70).contains(&a);
        if veteran {
            firearm = firearm.max(g.normal(7.0, 1.0)?);
            nerve += 1.5;
            survival += 2.0;
        }
        let mut stats = [0f32; 10];
        stats[stat::NERVE] = clip(nerve, 1.0, 10.0);
        stats[stat::FITNESS] = clip(fitness, 1.0, 10.0);
        stats[stat::FIREARM] = clip(firearm, 0.0, 10.0);
        stats[stat::MELEE] = clip(melee, 0.0, 10.0);
        stats[stat::MEDICAL] = clip(medical, 0.0, 10.0);
        stats[stat::DRIVING] = clip(driving, 0.0, 10.0);
        stats[stat::FARMING] = clip(farming, 0.0, 10.0);
        stats[stat::MECHANIC] = clip(mechanic, 0.0, 10.0);
        stats[stat::LEADERSHIP] = clip(leadership, 0.0, 10.0);
        stats[stat::SURVIVAL] = clip(survival, 0.0, 10.0);
        let traits = [
            clip(compassion, 0.0, 10.0),
            clip(sociability, 0.0, 10.0),
            (if job == J_TRUCKER { trust_rate * 0.6 } else { trust_rate }) as f32,
            clip(independence, 0.0, 10.0),
            clip(violence, 0.0, 10.0),
            clip(attachment, 0.0, 10.0),
        ];
        let (mut chronic, mut chronic_days) = (false, 0.0f32);
        if a >= 60 && g.random() < 0.35 {
            chronic = true;
            chronic_days = g.integers(4, 31)? as f32;
        }
        let (gun, ammo) = if job == J_DEPUTY { (1, 45) } else { (0, 0) };
        out.push(Resident {
            stats,
            traits,
            veteran,
            chronic,
            chronic_days,
            weight: 75.0,
            strength: 5.0,
            melee_w: 0,
            gear: 0,
            gun,
            ammo,
            radio: 0,
            licensed: p.age >= 16,
            dependent: p.age < 10,
            mobile: true,
        });
    }
    Ok(out)
}

fn interp(x: f64, xs: &[f64], ys: &[f64]) -> f64 {
    if x <= xs[0] {
        return ys[0];
    }
    for k in 1..xs.len() {
        if x <= xs[k] {
            let t = (x - xs[k - 1]) / (xs[k] - xs[k - 1]);
            return ys[k - 1] + t * (ys[k] - ys[k - 1]);
        }
    }
    ys[ys.len() - 1]
}

const KID_AGE: [f64; 8] = [0.0, 2.0, 5.0, 8.0, 11.0, 14.0, 17.0, 20.0];
const KID_M: [f64; 8] = [7.0, 12.0, 19.0, 27.0, 38.0, 55.0, 70.0, 87.0];
const KID_F: [f64; 8] = [7.0, 12.0, 18.0, 26.0, 38.0, 51.0, 60.0, 74.0];

/// Body weight and strength (child 0, `population._bodies`): all weights are drawn first, then
/// all strength noise, as numpy's vector draws are. Strength uses the stored fitness (the
/// inpatient cap is applied later, so a hospital stay never changes a body).
pub fn bodies(pop: &Population, sched: &Schedule, rs: &mut [Resident], g: &mut Generator) -> Result<()> {
    let (jobs, _, _) = sched.b1_columns(pop);
    let n = pop.n();
    let mut mean = vec![0f64; n];
    let mut sd = vec![0f64; n];
    for (i, p) in pop.people.iter().enumerate() {
        let age = f64::from(p.age);
        let male = p.sex == super::super::Sex::Male;
        let adult = age >= 20.0;
        let mut m = if adult {
            if male {
                91.0
            } else {
                78.0
            }
        } else if male {
            interp(age, &KID_AGE, &KID_M)
        } else {
            interp(age, &KID_AGE, &KID_F)
        };
        if age > 65.0 {
            m -= 0.3 * (age - 65.0);
        }
        mean[i] = m;
        sd[i] = if adult { 0.17 } else { 0.12 };
    }
    let mut w = vec![0f64; n];
    g.normal_each(&vec![0.0; n], &sd, &mut w)?;
    let mut noise = vec![0f64; n];
    g.normal_fill(0.0, 1.0, &mut noise)?;
    for (i, p) in pop.people.iter().enumerate() {
        let age = f64::from(p.age);
        let male = p.sex == super::super::Sex::Male;
        let wt = (mean[i] * w[i].exp()).clamp(0.6 * mean[i], 2.2 * mean[i]);
        let mut s = if male { 6.2 } else { 4.0 } * (age / 17.0).min(1.0).powf(1.3);
        s += 0.4 * (f64::from(rs[i].stats[stat::FITNESS]) - 5.0);
        s += 0.02 * (wt - mean[i]);
        if age > 40.0 {
            s -= 0.05 * (age - 40.0);
        }
        s += match jobs[i] {
            J_FARMER => 1.2,
            J_FIREFIGHTER => 1.0,
            J_MECHANIC => 0.8,
            J_TRUCKER | J_DEPUTY => 0.5,
            _ => 0.0,
        };
        s += noise[i];
        rs[i].weight = ((wt * 10.0).round() / 10.0) as f32;
        rs[i].strength = s.clamp(0.3, 10.0) as f32;
    }
    Ok(())
}

/// What each person would pick up to fight with, and what they have on (child 1,
/// `body.arm_melee` then `body.dress`, each two vector draws).
pub fn kit(world: &World, pop: &Population, sched: &Schedule, rs: &mut [Resident], g: &mut Generator) -> Result<()> {
    let (jobs, _, _) = sched.b1_columns(pop);
    let n = pop.n();
    let mut u = vec![0f64; n];
    let mut u2 = vec![0f64; n];
    g.random_fill(&mut u);
    g.random_fill(&mut u2);
    for (i, p) in pop.people.iter().enumerate() {
        let job = jobs[i];
        let farm = p.home >= 0 && world.b.r#type.data[p.home as usize] == btype::FARMHOUSE;
        let mut out: i8 = if u[i] < 0.45 {
            1
        } else if u[i] < 0.72 {
            2
        } else if u[i] < 0.82 {
            3
        } else {
            0
        };
        let rural = farm || job == J_FARMER;
        if rural && u2[i] < 0.4 {
            out = 4;
        } else if rural && u2[i] < 0.6 {
            out = 5;
        }
        if (job == J_MECHANIC || job == J_FACTORY) && u2[i] < 0.5 {
            out = 3;
        }
        if (job == J_DEPUTY || job == J_FIREFIGHTER) && u2[i] < 0.6 {
            out = if job == J_FIREFIGHTER { 4 } else { 3 };
        }
        if p.age < 12 || (p.age >= 80 && u2[i] < 0.7) {
            out = 0;
        }
        rs[i].melee_w = out;
    }
    g.random_fill(&mut u);
    g.random_fill(&mut u2);
    for (i, p) in pop.people.iter().enumerate() {
        let job = jobs[i];
        let mut gear = 0i8;
        if job == J_FACTORY && u[i] < 0.5 {
            gear |= G_HARDHAT;
        }
        if (job == J_WATER || job == J_MECHANIC) && u[i] < 0.3 {
            gear |= G_HARDHAT;
        }
        if job == J_DEPUTY && u[i] < 0.8 {
            gear |= G_VEST;
        }
        if job == J_FIREFIGHTER && u[i] < 0.35 {
            gear |= G_HELMET;
        }
        if (18..60).contains(&p.age) && u2[i] < 0.012 {
            gear |= G_HELMET;
        }
        if matches!(job, J_FARMER | J_TRUCKER | J_FACTORY | J_MECHANIC) && u2[i] > 0.85 {
            gear |= G_JACKET;
        }
        rs[i].gear = gear;
    }
    Ok(())
}
