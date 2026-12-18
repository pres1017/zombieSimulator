//! Tunable weights for weekly work, school and care plans (config section `schedule:`).
//!
//! Defaults are the Navarro profile from section 2 of the B3b brief: proposed game weights, not
//! county data. Any field can be overridden, e.g. `--set schedule.employed_share=0.4`.

use crate::error::Result;
use crate::init::py::Py;
use crate::{bail, Error};

#[derive(Debug, Clone, PartialEq)]
pub struct SchedProfile {
    pub name: String,
    /// workers as a share of all residents (a modeled count, not a participation rate)
    pub employed_share: f64,
    /// sector shares in [`super::Sector::ALL`] order
    pub sector_shares: [f64; 8],
    /// share of each sector's jobs that are mobile or remote by design (home care, public works
    /// crews, trucking and trades, remote work); the rest are on site
    pub mobile_shares: [f64; 8],
    /// relative chance of having a job by age: 18-19, 20-24, 25-54, 55-61, 62-64, 65-69, 70-74, 75-79
    pub employment_by_age: [f64; 8],
    /// multiplier on that chance for a guardian of a preschooler whose partner is at home
    pub young_child_parent_factor: f64,
    /// jobseekers as a share of the labor force (workers + seekers)
    pub seeking_share: f64,
    /// share of non-working 18-24 year olds in college
    pub college_share: f64,
    /// share of 18-year-olds living with a guardian or parent who are still in high school
    pub school_at_18_share: f64,
    /// seats per campus = floor(seat_share * capacity) minus staff space
    pub seat_share: f64,
    /// students per teacher and per support staff member
    pub teacher_ratio: f64,
    pub support_ratio: f64,
    /// a campus that cannot seat this many students is not used
    pub min_class: u32,
    /// students per adult in a class (staffing check) and in before/after-school care
    pub class_size: u32,
    pub extended_ratio: u32,
    /// share of a campus's students the before- and after-school staff are sized for
    pub before_care_share: f64,
    pub after_care_share: f64,
    /// each year a student is outside a campus's grades costs this many meters when choosing
    pub band_penalty_m: f64,
    /// no school farther than this (straight line)
    pub school_reach_m: f64,
    /// childcare centers: churches with at least this capacity; seats = share * cap, at most max
    pub center_min_cap: i32,
    pub center_seat_share: f64,
    pub center_max_seats: u32,
    pub center_reach_m: f64,
    /// Texas minimum child:staff ratios for ages 0, 1, 2, 3, 4
    pub care_ratio: [u32; 5],
    /// children younger than this always need an adult present; younger than the second, at night
    pub supervise_always_below: u16,
    pub supervise_nights_below: u16,
    /// a neighbor or relative who takes a child during a gap lives within this distance
    pub backup_reach_m: f64,
    /// gravity: weight of a site = openings / (distance_km + this)^2
    pub gravity_km: f64,
    /// distance assumed for mobile and remote work when choosing among openings
    pub mobile_km: f64,
    /// on-site workers per shift as a share of a building's capacity, by building type (index =
    /// legacy building type 0..=24); 0 means the type employs nobody on site
    pub onsite_share: [f64; 25],
    /// people from the county who run the water plant (config `water.operators` wins)
    pub water_operators: u32,
}

impl Default for SchedProfile {
    fn default() -> Self {
        let mut onsite = [0.0; 25];
        // B_GROCERY, STORE, PHARMACY, GUNSHOP, HOSPITAL, CLINIC, (SCHOOL handled by seats), CHURCH,
        // OFFICE, FACTORY, DEPOT, SHERIFF, FIRE, GAS, RESTAURANT, RADIO, MOTEL, NURSING; FARMHOUSE
        for (t, s) in [
            (2, 0.5),
            (4, 0.25),
            (5, 0.25),
            (6, 0.25),
            (7, 0.25),
            (8, 0.2),
            (9, 0.4),
            (11, 0.05),
            (12, 0.6),
            (13, 0.5),
            (14, 0.1),
            (15, 0.4),
            (16, 0.6),
            (17, 0.3),
            (18, 0.2),
            (19, 0.1),
            (20, 0.15),
            (21, 0.3),
        ] {
            onsite[t] = s;
        }
        SchedProfile {
            name: "navarro".into(),
            employed_share: 0.42,
            sector_shares: [0.15, 0.14, 0.11, 0.12, 0.06, 0.05, 0.10, 0.27],
            mobile_shares: [0.0, 0.0, 0.0, 0.12, 0.0, 0.25, 0.55, 0.15],
            employment_by_age: [0.45, 0.72, 0.82, 0.7, 0.5, 0.22, 0.1, 0.04],
            young_child_parent_factor: 0.7,
            seeking_share: 0.045,
            college_share: 0.45,
            school_at_18_share: 0.35,
            seat_share: 0.9,
            teacher_ratio: 15.0,
            support_ratio: 30.0,
            min_class: 10,
            class_size: 22,
            extended_ratio: 15,
            before_care_share: 0.12,
            after_care_share: 0.25,
            band_penalty_m: 5000.0,
            school_reach_m: 45_000.0,
            center_min_cap: 40,
            center_seat_share: 0.35,
            center_max_seats: 90,
            center_reach_m: 20_000.0,
            care_ratio: [4, 7, 11, 15, 18],
            supervise_always_below: 12,
            supervise_nights_below: 16,
            backup_reach_m: 6000.0,
            gravity_km: 2.0,
            mobile_km: 8.0,
            onsite_share: onsite,
            water_operators: 6,
        }
    }
}

fn f(v: &Py, what: &str) -> Result<f64> {
    match v.as_f64() {
        Some(x) if x.is_finite() => Ok(x),
        _ => bail!("schedule.{what}: not a finite number"),
    }
}

fn arr<const N: usize>(v: &Py, what: &str) -> Result<[f64; N]> {
    let Py::List(items) = v else { bail!("schedule.{what}: expected a list of {N} numbers") };
    if items.len() != N {
        bail!("schedule.{what}: expected {N} numbers, got {}", items.len());
    }
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(items) {
        *o = f(x, what)?;
    }
    Ok(out)
}

fn uint(v: &Py, what: &str) -> Result<u32> {
    match v {
        Py::Int(i) if *i >= 0 && *i <= i64::from(u32::MAX) => Ok(*i as u32),
        _ => bail!("schedule.{what}: expected a non-negative integer"),
    }
}

impl SchedProfile {
    /// The `schedule:` section of a config over the Navarro defaults; `water.operators` sets the
    /// plant crew.
    pub fn from_config(cfg: &Py) -> Result<SchedProfile> {
        let mut p = SchedProfile::default();
        if let Some(v) = cfg.path("water.operators") {
            p.water_operators = uint(v, "water.operators")?;
        }
        let Some(sec) = cfg.get("schedule") else { return Ok(p) };
        let Some(items) = sec.as_dict() else { bail!("schedule: expected a mapping") };
        for (k, v) in items {
            let k = k.as_str().ok_or_else(|| Error::new("schedule: keys must be strings"))?;
            match k {
                "employed_share" => p.employed_share = f(v, k)?,
                "sector_shares" => p.sector_shares = arr(v, k)?,
                "mobile_shares" => p.mobile_shares = arr(v, k)?,
                "employment_by_age" => p.employment_by_age = arr(v, k)?,
                "young_child_parent_factor" => p.young_child_parent_factor = f(v, k)?,
                "seeking_share" => p.seeking_share = f(v, k)?,
                "college_share" => p.college_share = f(v, k)?,
                "school_at_18_share" => p.school_at_18_share = f(v, k)?,
                "seat_share" => p.seat_share = f(v, k)?,
                "teacher_ratio" => p.teacher_ratio = f(v, k)?,
                "support_ratio" => p.support_ratio = f(v, k)?,
                "min_class" => p.min_class = uint(v, k)?,
                "class_size" => p.class_size = uint(v, k)?,
                "extended_ratio" => p.extended_ratio = uint(v, k)?,
                "before_care_share" => p.before_care_share = f(v, k)?,
                "after_care_share" => p.after_care_share = f(v, k)?,
                "band_penalty_m" => p.band_penalty_m = f(v, k)?,
                "school_reach_m" => p.school_reach_m = f(v, k)?,
                "center_min_cap" => p.center_min_cap = uint(v, k)? as i32,
                "center_seat_share" => p.center_seat_share = f(v, k)?,
                "center_max_seats" => p.center_max_seats = uint(v, k)?,
                "center_reach_m" => p.center_reach_m = f(v, k)?,
                "supervise_always_below" => p.supervise_always_below = uint(v, k)? as u16,
                "supervise_nights_below" => p.supervise_nights_below = uint(v, k)? as u16,
                "backup_reach_m" => p.backup_reach_m = f(v, k)?,
                "gravity_km" => p.gravity_km = f(v, k)?,
                "mobile_km" => p.mobile_km = f(v, k)?,
                _ => bail!("schedule.{k}: unknown setting"),
            }
            p.name = "navarro+overrides".into();
        }
        p.validate()?;
        Ok(p)
    }

    pub fn validate(&self) -> Result<()> {
        for (x, what) in [
            (self.employed_share, "employed_share"),
            (self.seeking_share, "seeking_share"),
            (self.college_share, "college_share"),
            (self.school_at_18_share, "school_at_18_share"),
            (self.seat_share, "seat_share"),
            (self.before_care_share, "before_care_share"),
            (self.after_care_share, "after_care_share"),
            (self.center_seat_share, "center_seat_share"),
            (self.young_child_parent_factor, "young_child_parent_factor"),
        ] {
            if !(0.0..=1.0).contains(&x) {
                bail!("schedule.{what}: {x} is not a share between 0 and 1");
            }
        }
        if self.mobile_shares.iter().any(|x| !(0.0..=1.0).contains(x)) {
            bail!("schedule.mobile_shares: shares must be between 0 and 1");
        }
        if self.seeking_share >= 1.0 {
            bail!("schedule.seeking_share: must be below 1");
        }
        let pos = |xs: &[f64], what: &str| -> Result<()> {
            if xs.iter().any(|&x| !(x >= 0.0 && x.is_finite())) || xs.iter().sum::<f64>() <= 0.0 {
                bail!("schedule.{what}: weights must be non-negative with a positive total");
            }
            Ok(())
        };
        pos(&self.sector_shares, "sector_shares")?;
        pos(&self.employment_by_age, "employment_by_age")?;
        if self.employment_by_age.iter().any(|&x| x > 1.0) {
            bail!("schedule.employment_by_age: chances must be at most 1");
        }
        for (x, what) in [
            (self.teacher_ratio, "teacher_ratio"),
            (self.support_ratio, "support_ratio"),
            (self.gravity_km, "gravity_km"),
            (self.mobile_km, "mobile_km"),
            (self.school_reach_m, "school_reach_m"),
            (self.center_reach_m, "center_reach_m"),
            (self.backup_reach_m, "backup_reach_m"),
        ] {
            if x.is_nan() || x <= 0.0 {
                bail!("schedule.{what}: must be positive");
            }
        }
        if self.class_size == 0 || self.extended_ratio == 0 || self.care_ratio.contains(&0) {
            bail!("schedule: class_size, extended_ratio and care ratios must be positive");
        }
        if self.supervise_nights_below < self.supervise_always_below || self.supervise_nights_below > 18 {
            bail!("schedule: supervise_nights_below must be between supervise_always_below and 18");
        }
        Ok(())
    }

    pub fn hash(&self) -> String {
        crate::sha256::hex(format!("{self:?}").as_bytes())[..16].to_string()
    }
}
