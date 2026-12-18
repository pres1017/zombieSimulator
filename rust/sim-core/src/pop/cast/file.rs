//! The cast in the population file: B1-compatible `sim.H.*` columns (stats, traits, body, kit,
//! needs, capabilities, start place) in their frozen types, and the native data under
//! `cast.v1.*` keyed by person, household or vehicle. [`hash`] digests every logical fact.

use serde_json::{json, Value};

use super::{
    Cast, CastStats, HospitalStart, Place0, Resident, Scenario, Supplies, VKind, Vehicle, Why, STAT_NAMES, TRAIT_NAMES,
};
use crate::error::Result;
use crate::state::codec::{Cols, Out};
use crate::Error;

pub fn stats_json(s: &CastStats) -> Value {
    json!({
        "veterans": s.veterans,
        "chronic": s.chronic,
        "households_with_supplies": s.households_with_supplies,
        "households_without_vehicle": s.households_without_vehicle,
        "households_sharing_one_vehicle": s.households_sharing_one_vehicle,
        "rides": s.rides,
        "visitors_refused": s.visitors_refused,
        "marina_known": s.marina_known,
        "patient_carers": s.patient_carers,
    })
}

fn stats_from(v: &Value) -> CastStats {
    let u = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
    CastStats {
        veterans: u("veterans"),
        chronic: u("chronic"),
        households_with_supplies: u("households_with_supplies"),
        households_without_vehicle: u("households_without_vehicle"),
        households_sharing_one_vehicle: u("households_sharing_one_vehicle"),
        rides: u("rides"),
        visitors_refused: u("visitors_refused"),
        marina_known: u("marina_known"),
        patient_carers: u("patient_carers"),
    }
}

/// The header entry (logical: no timings).
pub fn header(c: &Cast) -> Value {
    json!({
        "version": c.version,
        "profile": c.profile,
        "profile_hash": c.profile_hash,
        "start_day_of_week": c.scenario.dow,
        "start_hour": c.scenario.hour,
        "outbreak": c.scenario.outbreak,
        "minute": c.minute,
        "hospital": c.hospital.building,
        "patient_zero": c.hospital.patient_zero,
        "patient_zero_note": c.hospital.patient_zero_note,
        "stats": stats_json(&c.stats),
        "why_codes": Why::ALL.iter().map(|w| w.name()).collect::<Vec<_>>(),
        "vehicle_codes": VKind::ALL.iter().map(|k| k.name()).collect::<Vec<_>>(),
        "sha256": hash(c),
    })
}

pub fn put(out: &mut Out, c: &Cast) {
    let r = &c.residents;
    for (k, name) in STAT_NAMES.iter().enumerate() {
        out.put(format!("sim.H.{name}"), r.iter().map(|x| x.stats[k]).collect::<Vec<f32>>());
    }
    for (k, name) in TRAIT_NAMES.iter().enumerate() {
        out.put(format!("sim.H.{name}"), r.iter().map(|x| x.traits[k]).collect::<Vec<f32>>());
    }
    out.put("sim.H.weight".into(), r.iter().map(|x| x.weight).collect::<Vec<f32>>());
    out.put("sim.H.strength".into(), r.iter().map(|x| x.strength).collect::<Vec<f32>>());
    out.put("sim.H.melee_w".into(), r.iter().map(|x| x.melee_w).collect::<Vec<i8>>());
    out.put("sim.H.gear".into(), r.iter().map(|x| x.gear).collect::<Vec<i8>>());
    out.put("sim.H.gun".into(), r.iter().map(|x| x.gun).collect::<Vec<i8>>());
    out.put("sim.H.ammo".into(), r.iter().map(|x| x.ammo).collect::<Vec<i32>>());
    out.put("sim.H.radio".into(), r.iter().map(|x| x.radio).collect::<Vec<i8>>());
    out.put("sim.H.chronic".into(), r.iter().map(|x| x.chronic).collect::<Vec<bool>>());
    out.put("sim.H.chronic_days".into(), r.iter().map(|x| x.chronic_days).collect::<Vec<f32>>());
    out.put("sim.H.dependent".into(), r.iter().map(|x| x.dependent).collect::<Vec<bool>>());
    out.put("sim.H.mobile".into(), r.iter().map(|x| x.mobile).collect::<Vec<bool>>());
    out.put("cast.v1.person.veteran".into(), r.iter().map(|x| x.veteran).collect::<Vec<bool>>());
    out.put("cast.v1.person.licensed".into(), r.iter().map(|x| x.licensed).collect::<Vec<bool>>());
    let s = &c.start;
    out.put("sim.H.patient".into(), s.iter().map(|x| x.why.patient()).collect::<Vec<bool>>());
    out.put("sim.H.b".into(), s.iter().map(|x| x.building).collect::<Vec<i32>>());
    out.put("sim.H.x".into(), s.iter().map(|x| x.x).collect::<Vec<f32>>());
    out.put("sim.H.y".into(), s.iter().map(|x| x.y).collect::<Vec<f32>>());
    out.put("sim.H.floor".into(), s.iter().map(|x| x.floor).collect::<Vec<i8>>());
    out.put("sim.H.asleep".into(), s.iter().map(|x| x.asleep).collect::<Vec<bool>>());
    out.put("cast.v1.person.why".into(), s.iter().map(|x| x.why.code()).collect::<Vec<i8>>());
    let h = &c.supplies;
    out.put("cast.v1.supplies.household".into(), h.iter().map(|x| x.household).collect::<Vec<u32>>());
    out.put("cast.v1.supplies.home".into(), h.iter().map(|x| x.home).collect::<Vec<i32>>());
    out.put("cast.v1.supplies.food".into(), h.iter().map(|x| x.food).collect::<Vec<f32>>());
    out.put("cast.v1.supplies.dogs".into(), h.iter().map(|x| x.dogs).collect::<Vec<i8>>());
    out.put("cast.v1.supplies.guns".into(), h.iter().map(|x| x.guns).collect::<Vec<i16>>());
    out.put("cast.v1.supplies.ammo".into(), h.iter().map(|x| x.ammo).collect::<Vec<i32>>());
    out.put("cast.v1.supplies.radio".into(), h.iter().map(|x| x.radio).collect::<Vec<bool>>());
    out.put("cast.v1.supplies.chronic".into(), h.iter().map(|x| x.chronic).collect::<Vec<f32>>());
    out.put("cast.v1.supplies.meds".into(), h.iter().map(|x| x.meds).collect::<Vec<f32>>());
    let v = &c.vehicles;
    out.put("cast.v1.vehicle.kind".into(), v.iter().map(|x| x.kind.code()).collect::<Vec<i8>>());
    out.put("cast.v1.vehicle.household".into(), v.iter().map(|x| x.household).collect::<Vec<u32>>());
    out.put("cast.v1.vehicle.owner".into(), v.iter().map(|x| x.owner).collect::<Vec<u32>>());
    out.put("cast.v1.vehicle.home".into(), v.iter().map(|x| x.home).collect::<Vec<i32>>());
    out.put("cast.v1.vehicle.at".into(), v.iter().map(|x| x.at).collect::<Vec<i32>>());
    out.put("cast.v1.vehicle.x".into(), v.iter().map(|x| x.x).collect::<Vec<f32>>());
    out.put("cast.v1.vehicle.y".into(), v.iter().map(|x| x.y).collect::<Vec<f32>>());
    out.put("cast.v1.vehicle.driver".into(), v.iter().map(|x| x.driver.map_or(-1, |d| d as i32)).collect::<Vec<i32>>());
    let hp = &c.hospital;
    out.put("cast.v1.hospital.inpatients".into(), hp.inpatients.clone());
    out.put("cast.v1.hospital.emergency".into(), hp.emergency.clone());
    out.put("cast.v1.hospital.visitor".into(), hp.visitors.iter().map(|x| x.0).collect::<Vec<u32>>());
    out.put("cast.v1.hospital.visited".into(), hp.visitors.iter().map(|x| x.1).collect::<Vec<u32>>());
    out.put("cast.v1.stay.person".into(), hp.stays.iter().map(|x| x.0).collect::<Vec<u32>>());
    out.put("cast.v1.stay.building".into(), hp.stays.iter().map(|x| x.1).collect::<Vec<i32>>());
    out.put("cast.v1.stay.start".into(), hp.stays.iter().map(|x| x.2).collect::<Vec<u16>>());
    out.put("cast.v1.stay.len".into(), hp.stays.iter().map(|x| x.3).collect::<Vec<u16>>());
    out.put("cast.v1.known.person".into(), c.known.iter().map(|x| x.0).collect::<Vec<u32>>());
    out.put("cast.v1.known.building".into(), c.known.iter().map(|x| x.1).collect::<Vec<i32>>());
}

fn code<T>(x: Option<T>, what: &str, c: i8) -> Result<T> {
    x.ok_or_else(|| Error::new(format!("{what} code {c}")))
}

/// Read the cast back (`head`: the header's `cast` entry).
pub fn get(c: &mut Cols, head: &Value, n: usize) -> Result<Cast> {
    let mut stats: Vec<Vec<f32>> = vec![];
    for name in STAT_NAMES {
        stats.push(c.take(&format!("sim.H.{name}"), Some(n))?);
    }
    let mut traits: Vec<Vec<f32>> = vec![];
    for name in TRAIT_NAMES {
        traits.push(c.take(&format!("sim.H.{name}"), Some(n))?);
    }
    let weight: Vec<f32> = c.take("sim.H.weight", Some(n))?;
    let strength: Vec<f32> = c.take("sim.H.strength", Some(n))?;
    let melee_w: Vec<i8> = c.take("sim.H.melee_w", Some(n))?;
    let gear: Vec<i8> = c.take("sim.H.gear", Some(n))?;
    let gun: Vec<i8> = c.take("sim.H.gun", Some(n))?;
    let ammo: Vec<i32> = c.take("sim.H.ammo", Some(n))?;
    let radio: Vec<i8> = c.take("sim.H.radio", Some(n))?;
    let chronic: Vec<bool> = c.take("sim.H.chronic", Some(n))?;
    let chronic_days: Vec<f32> = c.take("sim.H.chronic_days", Some(n))?;
    let dependent: Vec<bool> = c.take("sim.H.dependent", Some(n))?;
    let mobile: Vec<bool> = c.take("sim.H.mobile", Some(n))?;
    let veteran: Vec<bool> = c.take("cast.v1.person.veteran", Some(n))?;
    let licensed: Vec<bool> = c.take("cast.v1.person.licensed", Some(n))?;
    let residents = (0..n)
        .map(|i| Resident {
            stats: std::array::from_fn(|k| stats[k][i]),
            traits: std::array::from_fn(|k| traits[k][i]),
            veteran: veteran[i],
            chronic: chronic[i],
            chronic_days: chronic_days[i],
            weight: weight[i],
            strength: strength[i],
            melee_w: melee_w[i],
            gear: gear[i],
            gun: gun[i],
            ammo: ammo[i],
            radio: radio[i],
            licensed: licensed[i],
            dependent: dependent[i],
            mobile: mobile[i],
        })
        .collect();
    let _patient: Vec<bool> = c.take("sim.H.patient", Some(n))?;
    let b: Vec<i32> = c.take("sim.H.b", Some(n))?;
    let x: Vec<f32> = c.take("sim.H.x", Some(n))?;
    let y: Vec<f32> = c.take("sim.H.y", Some(n))?;
    let floor: Vec<i8> = c.take("sim.H.floor", Some(n))?;
    let asleep: Vec<bool> = c.take("sim.H.asleep", Some(n))?;
    let why: Vec<i8> = c.take("cast.v1.person.why", Some(n))?;
    let start = (0..n)
        .map(|i| {
            Ok(Place0 {
                building: b[i],
                x: x[i],
                y: y[i],
                floor: floor[i],
                asleep: asleep[i],
                why: code(Why::from_code(why[i]), "start", why[i])?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let sh: Vec<u32> = c.take("cast.v1.supplies.household", None)?;
    let m = sh.len();
    let shome: Vec<i32> = c.take("cast.v1.supplies.home", Some(m))?;
    let food: Vec<f32> = c.take("cast.v1.supplies.food", Some(m))?;
    let dogs: Vec<i8> = c.take("cast.v1.supplies.dogs", Some(m))?;
    let guns: Vec<i16> = c.take("cast.v1.supplies.guns", Some(m))?;
    let sammo: Vec<i32> = c.take("cast.v1.supplies.ammo", Some(m))?;
    let sradio: Vec<bool> = c.take("cast.v1.supplies.radio", Some(m))?;
    let schronic: Vec<f32> = c.take("cast.v1.supplies.chronic", Some(m))?;
    let meds: Vec<f32> = c.take("cast.v1.supplies.meds", Some(m))?;
    let supplies = (0..m)
        .map(|i| Supplies {
            household: sh[i],
            home: shome[i],
            food: food[i],
            dogs: dogs[i],
            guns: guns[i],
            ammo: sammo[i],
            radio: sradio[i],
            chronic: schronic[i],
            meds: meds[i],
        })
        .collect();
    let vk: Vec<i8> = c.take("cast.v1.vehicle.kind", None)?;
    let m = vk.len();
    let vh: Vec<u32> = c.take("cast.v1.vehicle.household", Some(m))?;
    let vo: Vec<u32> = c.take("cast.v1.vehicle.owner", Some(m))?;
    let vhome: Vec<i32> = c.take("cast.v1.vehicle.home", Some(m))?;
    let vat: Vec<i32> = c.take("cast.v1.vehicle.at", Some(m))?;
    let vx: Vec<f32> = c.take("cast.v1.vehicle.x", Some(m))?;
    let vy: Vec<f32> = c.take("cast.v1.vehicle.y", Some(m))?;
    let vd: Vec<i32> = c.take("cast.v1.vehicle.driver", Some(m))?;
    let vehicles = (0..m)
        .map(|i| {
            Ok(Vehicle {
                kind: code(VKind::from_code(vk[i]), "vehicle", vk[i])?,
                household: vh[i],
                owner: vo[i],
                home: vhome[i],
                at: vat[i],
                x: vx[i],
                y: vy[i],
                driver: u32::try_from(vd[i]).ok(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let inpatients: Vec<u32> = c.take("cast.v1.hospital.inpatients", None)?;
    let emergency: Vec<u32> = c.take("cast.v1.hospital.emergency", None)?;
    let va: Vec<u32> = c.take("cast.v1.hospital.visitor", None)?;
    let vb: Vec<u32> = c.take("cast.v1.hospital.visited", Some(va.len()))?;
    let sp: Vec<u32> = c.take("cast.v1.stay.person", None)?;
    let m = sp.len();
    let sb: Vec<i32> = c.take("cast.v1.stay.building", Some(m))?;
    let ss: Vec<u16> = c.take("cast.v1.stay.start", Some(m))?;
    let sl: Vec<u16> = c.take("cast.v1.stay.len", Some(m))?;
    let kp: Vec<u32> = c.take("cast.v1.known.person", None)?;
    let kb: Vec<i32> = c.take("cast.v1.known.building", Some(kp.len()))?;
    let s = |k: &str| head.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let scenario = Scenario {
        dow: head.get("start_day_of_week").and_then(Value::as_u64).unwrap_or(4) as u8,
        hour: head.get("start_hour").and_then(Value::as_f64).unwrap_or(20.0),
        outbreak: head.get("outbreak").and_then(Value::as_bool).unwrap_or(true),
    };
    Ok(Cast {
        version: s("version"),
        profile: s("profile"),
        profile_hash: s("profile_hash"),
        scenario,
        minute: head.get("minute").and_then(Value::as_u64).unwrap_or(0) as u32,
        residents,
        supplies,
        vehicles,
        start,
        hospital: HospitalStart {
            building: head.get("hospital").and_then(Value::as_i64).unwrap_or(-1) as i32,
            inpatients,
            emergency,
            visitors: va.into_iter().zip(vb).collect(),
            stays: (0..m).map(|i| (sp[i], sb[i], ss[i], sl[i])).collect(),
            patient_zero: head.get("patient_zero").and_then(Value::as_u64).map(|p| p as u32),
            patient_zero_note: s("patient_zero_note"),
        },
        known: kp.into_iter().zip(kb).collect(),
        stats: stats_from(head.get("stats").unwrap_or(&Value::Null)),
    })
}

/// A digest of every logical fact in the cast (for repeatability checks).
pub fn hash(c: &Cast) -> String {
    let mut h: Vec<u8> = vec![];
    let mut put = |x: &[u8]| h.extend_from_slice(x);
    put(&[c.scenario.dow, u8::from(c.scenario.outbreak)]);
    put(&c.scenario.hour.to_le_bytes());
    put(&c.minute.to_le_bytes());
    for r in &c.residents {
        for x in r.stats.iter().chain(&r.traits).chain([&r.chronic_days, &r.weight, &r.strength]) {
            put(&x.to_le_bytes());
        }
        put(&[r.veteran as u8, r.chronic as u8, r.melee_w as u8, r.gear as u8, r.gun as u8, r.radio as u8]);
        put(&[r.licensed as u8, r.dependent as u8, r.mobile as u8]);
        put(&r.ammo.to_le_bytes());
    }
    for s in &c.supplies {
        put(&s.household.to_le_bytes());
        put(&s.home.to_le_bytes());
        for x in [s.food, s.chronic, s.meds] {
            put(&x.to_le_bytes());
        }
        put(&[s.dogs as u8, s.radio as u8]);
        put(&s.guns.to_le_bytes());
        put(&s.ammo.to_le_bytes());
    }
    for v in &c.vehicles {
        put(&[v.kind.code() as u8]);
        for x in [v.household, v.owner, v.driver.unwrap_or(u32::MAX)] {
            put(&x.to_le_bytes());
        }
        put(&v.home.to_le_bytes());
        put(&v.at.to_le_bytes());
        put(&v.x.to_le_bytes());
        put(&v.y.to_le_bytes());
    }
    for p in &c.start {
        put(&p.building.to_le_bytes());
        put(&p.x.to_le_bytes());
        put(&p.y.to_le_bytes());
        put(&[p.floor as u8, p.asleep as u8, p.why.code() as u8]);
    }
    let hp = &c.hospital;
    put(&hp.building.to_le_bytes());
    for list in [&hp.inpatients, &hp.emergency] {
        put(&(list.len() as u32).to_le_bytes());
        for x in list {
            put(&x.to_le_bytes());
        }
    }
    for (a, b) in &hp.visitors {
        put(&a.to_le_bytes());
        put(&b.to_le_bytes());
    }
    for (p, b, s, l) in &hp.stays {
        put(&p.to_le_bytes());
        put(&b.to_le_bytes());
        put(&s.to_le_bytes());
        put(&l.to_le_bytes());
    }
    put(&hp.patient_zero.map_or(-1i64, i64::from).to_le_bytes());
    for (p, b) in &c.known {
        put(&p.to_le_bytes());
        put(&b.to_le_bytes());
    }
    crate::sha256::hex(&h)
}
