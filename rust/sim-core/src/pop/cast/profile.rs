//! Tunable weights for the starting cast (config section `cast:`).
//!
//! Defaults keep the Python generator's numbers where it had them (hospital census, vehicle
//! ownership, the 8 km marina rule); the rest are proposed game weights. Any field can be
//! overridden, e.g. `--set cast.marina_m=6000`.

use crate::error::Result;
use crate::init::py::Py;
use crate::{bail, Error};

#[derive(Debug, Clone, PartialEq)]
pub struct CastProfile {
    pub name: String,
    /// inpatients per 57,200 residents at the start (Python: 95)
    pub inpatients_per_57200: f64,
    /// emergency-room patients per 57,200 residents (Python: 16 whatever the population)
    pub emergency_per_57200: f64,
    /// inpatients are 40 or older (Python)
    pub patient_min_age: u16,
    /// visits are permitted between these minutes of the day
    pub visiting_from: u16,
    pub visiting_to: u16,
    /// a visitor stays at least this long, and must be free of work and care for it
    pub visit_min: u16,
    /// visitors come for the first `visited_patients` inpatients, at most `max_visitors` in all,
    /// and at most `visitors_per_patient` each
    pub visited_patients: u32,
    pub max_visitors: u32,
    pub visitors_per_patient: u32,
    /// residents whose home is strictly closer than this to the marina know the marina and the
    /// island cabin (Python: 8000 m, `<`)
    pub marina_m: f64,
    /// a household has a vehicle with this chance; a second one with the next when 2+ can drive
    pub vehicle_share: f64,
    pub second_vehicle_share: f64,
    /// a household's vehicle is a pickup with this chance (rural, town)
    pub pickup_rural: f64,
    pub pickup_town: f64,
    /// a driver farther than this from home at the start went by car
    pub drive_m: f64,
    /// jitter around a building's center (m): everyone, and patients around the hospital
    pub jitter_m: f64,
    pub patient_jitter_m: f64,
    /// inpatients asleep at night and by day
    pub patient_asleep_night: f64,
    pub patient_asleep_day: f64,
    /// share of inpatients able to walk
    pub patient_mobile: f64,
}

impl Default for CastProfile {
    fn default() -> Self {
        CastProfile {
            name: "navarro".into(),
            inpatients_per_57200: 95.0,
            emergency_per_57200: 16.0,
            patient_min_age: 40,
            visiting_from: 9 * 60,
            visiting_to: 21 * 60,
            visit_min: 90,
            visited_patients: 25,
            max_visitors: 30,
            visitors_per_patient: 2,
            marina_m: 8000.0,
            vehicle_share: 0.93,
            second_vehicle_share: 0.6,
            pickup_rural: 0.65,
            pickup_town: 0.30,
            drive_m: 1200.0,
            jitter_m: 6.0,
            patient_jitter_m: 20.0,
            patient_asleep_night: 0.7,
            patient_asleep_day: 0.2,
            patient_mobile: 0.55,
        }
    }
}

fn f(v: &Py, what: &str) -> Result<f64> {
    match v.as_f64() {
        Some(x) if x.is_finite() => Ok(x),
        _ => bail!("cast.{what}: not a finite number"),
    }
}

fn uint(v: &Py, what: &str) -> Result<u32> {
    match v {
        Py::Int(i) if *i >= 0 && *i <= i64::from(u32::MAX) => Ok(*i as u32),
        _ => bail!("cast.{what}: expected a non-negative integer"),
    }
}

fn minute(v: &Py, what: &str) -> Result<u16> {
    let m = uint(v, what)?;
    if m > 1440 {
        bail!("cast.{what}: {m} is not a minute of the day");
    }
    Ok(m as u16)
}

impl CastProfile {
    pub fn from_config(cfg: &Py) -> Result<CastProfile> {
        let mut p = CastProfile::default();
        let Some(sec) = cfg.get("cast") else { return Ok(p) };
        let Some(items) = sec.as_dict() else { bail!("cast: expected a mapping") };
        for (k, v) in items {
            let k = k.as_str().ok_or_else(|| Error::new("cast: keys must be strings"))?;
            match k {
                "inpatients_per_57200" => p.inpatients_per_57200 = f(v, k)?,
                "emergency_per_57200" => p.emergency_per_57200 = f(v, k)?,
                "patient_min_age" => p.patient_min_age = uint(v, k)? as u16,
                "visiting_from" => p.visiting_from = minute(v, k)?,
                "visiting_to" => p.visiting_to = minute(v, k)?,
                "visit_min" => p.visit_min = minute(v, k)?,
                "visited_patients" => p.visited_patients = uint(v, k)?,
                "max_visitors" => p.max_visitors = uint(v, k)?,
                "visitors_per_patient" => p.visitors_per_patient = uint(v, k)?,
                "marina_m" => p.marina_m = f(v, k)?,
                "vehicle_share" => p.vehicle_share = f(v, k)?,
                "second_vehicle_share" => p.second_vehicle_share = f(v, k)?,
                "pickup_rural" => p.pickup_rural = f(v, k)?,
                "pickup_town" => p.pickup_town = f(v, k)?,
                "drive_m" => p.drive_m = f(v, k)?,
                "jitter_m" => p.jitter_m = f(v, k)?,
                "patient_jitter_m" => p.patient_jitter_m = f(v, k)?,
                "patient_asleep_night" => p.patient_asleep_night = f(v, k)?,
                "patient_asleep_day" => p.patient_asleep_day = f(v, k)?,
                "patient_mobile" => p.patient_mobile = f(v, k)?,
                _ => bail!("cast.{k}: unknown setting"),
            }
            p.name = "navarro+overrides".into();
        }
        p.validate()?;
        Ok(p)
    }

    pub fn validate(&self) -> Result<()> {
        for (x, what) in [
            (self.vehicle_share, "vehicle_share"),
            (self.second_vehicle_share, "second_vehicle_share"),
            (self.pickup_rural, "pickup_rural"),
            (self.pickup_town, "pickup_town"),
            (self.patient_asleep_night, "patient_asleep_night"),
            (self.patient_asleep_day, "patient_asleep_day"),
            (self.patient_mobile, "patient_mobile"),
        ] {
            if !(0.0..=1.0).contains(&x) {
                bail!("cast.{what}: {x} is not a share between 0 and 1");
            }
        }
        for (x, what) in [
            (self.inpatients_per_57200, "inpatients_per_57200"),
            (self.emergency_per_57200, "emergency_per_57200"),
            (self.marina_m, "marina_m"),
            (self.drive_m, "drive_m"),
            (self.jitter_m, "jitter_m"),
            (self.patient_jitter_m, "patient_jitter_m"),
        ] {
            if x.is_nan() || x < 0.0 {
                bail!("cast.{what}: must not be negative");
            }
        }
        if self.visiting_from > self.visiting_to {
            bail!("cast: visiting_from must not be after visiting_to");
        }
        Ok(())
    }

    pub fn hash(&self) -> String {
        crate::sha256::hex(format!("{self:?}").as_bytes())[..16].to_string()
    }
}
