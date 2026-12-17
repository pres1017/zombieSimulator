//! A named population profile: the tunable starting weights the generator allocates from.
//!
//! The defaults are the Navarro profile from the B3b design brief. They are game weights to be
//! validated across runs, not county data; the brief cites the aggregate sources. A config can
//! override any field under `population:` (for example `--set population.minor_household_share=0.4`).

use crate::error::Result;
use crate::init::py::Py;
use crate::{bail, Error};

#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub name: String,
    /// the year ages are counted from (never the device clock)
    pub reference_year: i32,
    /// shares of ages 0-4, 5-17, 18-64, 65+
    pub age_shares: [f64; 4],
    /// oldest age generated
    pub max_age: u16,
    /// 65+ survival shape: weight exp(-(age - 65) / scale)
    pub senior_scale: f64,
    /// relative weight of age 18 vs age 64 among working-age adults (linear between)
    pub adult_tilt: [f64; 2],
    /// female share for ages <18, 18-64, 65-79, 80+
    pub female_share: [f64; 4],
    /// residents of the nursing home, where the map has one
    pub nursing_residents: u32,
    pub nursing_ages: [u16; 2],
    pub mean_household: f64,
    /// weights of ordinary household sizes 1..=7
    pub size_weights: [f64; 7],
    /// the largest household when the map is short of homes
    pub max_household_size: u32,
    /// share of ordinary households with minors
    pub minor_household_share: f64,
    /// among homes with minors: one guardian, blended, multigenerational, grandparents raising
    pub one_guardian_share: f64,
    pub blended_share: f64,
    pub multigen_share: f64,
    pub grandparent_care_share: f64,
    /// relative chance that a home of 2, 3, 4, 5, 6+ people is among the homes with minors
    pub minor_size_weights: [f64; 5],
    /// share of one-guardian homes headed by a woman (most are, but not all)
    pub one_guardian_female_share: f64,
    /// chance a home with minors also has a young adult child (18-24)
    pub young_adult_child_share: f64,
    /// adult-only homes of two: partners, parent and adult child, adult siblings, housemates
    pub pair_weights: [f64; 4],
    /// adult-only homes of three or more: partners with adult children, partners with an older
    /// parent, adult siblings, housemates
    pub group_weights: [f64; 4],
    pub same_sex_partner_share: f64,
    /// naming traditions (Census group order); weights the names a household draws, nothing else
    pub naming_shares: [f64; 6],
    /// chance a partner's naming tradition differs from the household's
    pub mixed_partner_share: f64,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            name: "navarro".into(),
            reference_year: 2026,
            age_shares: [0.065, 0.188, 0.567, 0.18],
            max_age: 100,
            senior_scale: 12.5,
            adult_tilt: [1.15, 0.85],
            female_share: [0.488, 0.505, 0.535, 0.62],
            nursing_residents: 80,
            nursing_ages: [72, 96],
            mean_household: 2.8,
            size_weights: [0.24, 0.25, 0.20, 0.17, 0.08, 0.04, 0.02],
            max_household_size: 12,
            minor_household_share: 0.38,
            one_guardian_share: 0.18,
            blended_share: 0.12,
            multigen_share: 0.08,
            grandparent_care_share: 0.03,
            minor_size_weights: [0.3, 1.0, 1.8, 2.2, 2.4],
            one_guardian_female_share: 0.75,
            young_adult_child_share: 0.10,
            pair_weights: [0.72, 0.10, 0.06, 0.12],
            group_weights: [0.55, 0.15, 0.10, 0.20],
            same_sex_partner_share: 0.02,
            // Navarro County, Census QuickFacts (rounded): white non-Hispanic, Black, American
            // Indian, Asian and Pacific Islander, two or more races, Hispanic or Latino
            naming_shares: [0.545, 0.125, 0.007, 0.01, 0.023, 0.29],
            mixed_partner_share: 0.15,
        }
    }
}

fn f(v: &Py, what: &str) -> Result<f64> {
    match v.as_f64() {
        Some(x) if x.is_finite() => Ok(x),
        _ => bail!("population.{what}: not a finite number"),
    }
}

fn arr<const N: usize>(v: &Py, what: &str) -> Result<[f64; N]> {
    let items = match v {
        Py::List(l) => l,
        _ => bail!("population.{what}: expected a list of {N} numbers"),
    };
    if items.len() != N {
        bail!("population.{what}: expected {N} numbers, got {}", items.len());
    }
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(items) {
        *o = f(x, what)?;
    }
    Ok(out)
}

fn int(v: &Py, what: &str) -> Result<i64> {
    match v {
        Py::Int(i) => Ok(*i),
        _ => bail!("population.{what}: expected an integer"),
    }
}

impl Profile {
    /// The profile named by `population.profile` (default navarro) with the config's overrides.
    pub fn from_config(cfg: &Py) -> Result<Profile> {
        let mut p = Profile::default();
        let Some(sec) = cfg.get("population") else { return Ok(p) };
        let Some(items) = sec.as_dict() else { bail!("population: expected a mapping") };
        for (k, v) in items {
            let k = k.as_str().ok_or_else(|| Error::new("population: keys must be strings"))?;
            match k {
                "profile" => {
                    let name = v.as_str().ok_or_else(|| Error::new("population.profile: expected a name"))?;
                    if name != "navarro" {
                        bail!("population.profile: unknown profile {name:?} (known: navarro)");
                    }
                }
                "reference_year" => p.reference_year = int(v, k)? as i32,
                "age_shares" => p.age_shares = arr(v, k)?,
                "max_age" => p.max_age = int(v, k)? as u16,
                "senior_scale" => p.senior_scale = f(v, k)?,
                "adult_tilt" => p.adult_tilt = arr(v, k)?,
                "female_share" => p.female_share = arr(v, k)?,
                "nursing_residents" => p.nursing_residents = int(v, k)? as u32,
                "mean_household" => p.mean_household = f(v, k)?,
                "size_weights" => p.size_weights = arr(v, k)?,
                "max_household_size" => p.max_household_size = int(v, k)? as u32,
                "minor_household_share" => p.minor_household_share = f(v, k)?,
                "one_guardian_share" => p.one_guardian_share = f(v, k)?,
                "blended_share" => p.blended_share = f(v, k)?,
                "multigen_share" => p.multigen_share = f(v, k)?,
                "grandparent_care_share" => p.grandparent_care_share = f(v, k)?,
                "young_adult_child_share" => p.young_adult_child_share = f(v, k)?,
                "minor_size_weights" => p.minor_size_weights = arr(v, k)?,
                "one_guardian_female_share" => p.one_guardian_female_share = f(v, k)?,
                "pair_weights" => p.pair_weights = arr(v, k)?,
                "group_weights" => p.group_weights = arr(v, k)?,
                "same_sex_partner_share" => p.same_sex_partner_share = f(v, k)?,
                "naming_shares" => p.naming_shares = arr(v, k)?,
                "mixed_partner_share" => p.mixed_partner_share = f(v, k)?,
                _ => bail!("population.{k}: unknown setting"),
            }
            p.name = "navarro+overrides".into();
        }
        p.validate()?;
        Ok(p)
    }

    pub fn validate(&self) -> Result<()> {
        let pos = |xs: &[f64], what: &str| -> Result<()> {
            if xs.iter().any(|&x| x.is_nan() || x < 0.0 || !x.is_finite()) || xs.iter().sum::<f64>() <= 0.0 {
                bail!("population.{what}: weights must be non-negative with a positive total");
            }
            Ok(())
        };
        pos(&self.age_shares, "age_shares")?;
        pos(&self.size_weights, "size_weights")?;
        pos(&self.pair_weights, "pair_weights")?;
        pos(&self.group_weights, "group_weights")?;
        pos(&self.naming_shares, "naming_shares")?;
        pos(&self.minor_size_weights, "minor_size_weights")?;
        for (x, what) in [
            (self.minor_household_share, "minor_household_share"),
            (self.one_guardian_share, "one_guardian_share"),
            (self.blended_share, "blended_share"),
            (self.multigen_share, "multigen_share"),
            (self.grandparent_care_share, "grandparent_care_share"),
            (self.young_adult_child_share, "young_adult_child_share"),
            (self.same_sex_partner_share, "same_sex_partner_share"),
            (self.mixed_partner_share, "mixed_partner_share"),
            (self.one_guardian_female_share, "one_guardian_female_share"),
        ] {
            if !(0.0..=1.0).contains(&x) {
                bail!("population.{what}: {x} is not a share between 0 and 1");
            }
        }
        if self.female_share.iter().any(|x| !(0.0..=1.0).contains(x)) {
            bail!("population.female_share: shares must be between 0 and 1");
        }
        if self.max_age < 70 || self.max_age > 110 {
            bail!("population.max_age: {} is outside 70..=110", self.max_age);
        }
        if self.max_household_size < 7 {
            bail!("population.max_household_size: must be at least 7");
        }
        if self.mean_household.is_nan() || self.mean_household < 1.0 {
            bail!("population.mean_household: must be at least 1");
        }
        if self.senior_scale <= 0.0 || self.adult_tilt.iter().any(|&x| x <= 0.0) {
            bail!("population: senior_scale and adult_tilt must be positive");
        }
        Ok(())
    }

    /// A stable digest of every setting, for provenance.
    pub fn hash(&self) -> String {
        let text = format!("{self:?}");
        crate::sha256::hex(text.as_bytes())[..16].to_string()
    }
}
