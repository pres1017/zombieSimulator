//! The strain: `zombiesim/strain.py::draw`, in Rust, on the [seed, 99] stream.
//!
//! The draw order and the arithmetic are the reference's: one `normal(0, virulence_sd)` for
//! the virulence unless it is pinned, then one `normal()` per trait in TRAITS order whether
//! or not the trait is pinned (one moves nothing here: `infectious`), each config value scaled with libm `exp`/`log` as `math.exp`
//! and `math.log` do, written back into the config, and rounded for the record with Python's
//! `round`. Finally the infection timer limits are widened around the new median.
//!
//! What a player set by hand (`strain.keep`, a list of config keys) no strain moves.

use super::py::{py_round, Py};
use crate::bail;
use crate::error::Result;
use crate::rng::Generator;

#[derive(Clone, Copy, PartialEq)]
enum How {
    Mul,
    Logit,
}

/// name, config keys, how it scales, weight on v, noise, size of one unit of z (strain.py TRAITS)
type Trait = (&'static str, &'static [&'static str], How, f64, f64, f64);
const TRAITS: &[Trait] = &[
    ("speed", &["zombies.shamble_mps", "zombies.pursue_mps", "zombies.drift_mps"], How::Mul, 0.6, 0.6, 0.30),
    ("hearing", &["zombies.hear_threshold"], How::Mul, -0.5, 0.7, 0.35),
    ("sight", &["zombies.sight_m_day", "zombies.sight_m_night"], How::Mul, 0.4, 0.7, 0.25),
    ("toughness", &["encounter.zombie_toughness"], How::Mul, 0.7, 0.6, 0.55),
    ("scent", &["zombies.scent_prob"], How::Mul, 1.0, 0.5, 0.9),
    ("strength", &["zombies.push_strength"], How::Mul, 0.8, 0.5, 0.45),
    ("aggression", &["encounter.bite_mult"], How::Mul, 0.6, 0.6, 0.30),
    // (drawn, so that the others stay as they were; how often a wound carries it is not the strain's)
    ("infectious", &[], How::Logit, 0.7, 0.6, 1.2),
    ("rising", &["infection.reanimate_prob"], How::Logit, 0.6, 0.7, 1.2),
    ("incubation", &["infection.timer_median_min", "infection.timer_max_min"], How::Mul, 0.0, 1.0, 0.8),
    ("endurance", &["zombies.decay_halflife_days"], How::Mul, 0.9, 0.4, 1.0),
    ("specials", &["specials.howler", "specials.lurker", "specials.runner"], How::Mul, 0.8, 0.7, 0.9),
    ("legs", &["zombies.legs_fail"], How::Logit, -0.6, 0.8, 1.0),
];

fn get<'a>(cfg: &'a Py, dotted: &str) -> Result<&'a Py> {
    cfg.path(dotted).ok_or_else(|| crate::Error::new(format!("strain: config has no {dotted}")))
}

fn finite(value: f64, what: &str) -> Result<f64> {
    if !value.is_finite() {
        bail!("strain: {what} must be finite");
    }
    Ok(value)
}

fn float_of(p: &Py, what: &str) -> Result<f64> {
    let value = match p {
        Py::Str(s) => {
            s.trim().parse::<f64>().map_err(|_| crate::Error::new(format!("strain: float({s:?}) for {what}")))
        }
        _ => p.as_f64().ok_or_else(|| crate::Error::new(format!("strain: float() of a {} for {what}", p.type_name()))),
    }?;
    finite(value, what)
}

fn set(cfg: &mut Py, dotted: &str, v: f64) -> Result<()> {
    finite(v, dotted)?;
    let (parent, last) = dotted.rsplit_once('.').unwrap_or(("", dotted));
    let mut cur = cfg;
    if !parent.is_empty() {
        for p in parent.split('.') {
            cur = cur.get_mut(p).ok_or_else(|| crate::Error::new(format!("strain: config has no {dotted}")))?;
        }
    }
    cur.set(Py::Str(last.into()), Py::Float(v))
}

/// Python's `min(a, b)` / `max(a, b)`: the first argument unless the second is strictly
/// smaller / larger.
fn py_min(a: f64, b: f64) -> f64 {
    if b < a {
        b
    } else {
        a
    }
}
fn py_max(a: f64, b: f64) -> f64 {
    if b > a {
        b
    } else {
        a
    }
}

/// What an ordinary strain of this virulence, straying nowhere, multiplies a setting by. 1 for one
/// that no strain moves.
pub fn usual(key: &str, virulence: f64) -> f64 {
    let t = TRAITS.iter().find(|t| t.2 == How::Mul && t.1.contains(&key));
    t.map_or(1.0, |t| (t.5 * t.3 * virulence).exp())
}

/// `strain.draw(cfg, seed)`: the strain record (None when `strain.enabled` is false), with
/// its values written into `cfg`.
pub fn draw(cfg: &mut Py, seed: i64) -> Result<Option<Py>> {
    // The run generator still consumes this seed when strain generation is off.
    if seed < 0 {
        bail!("run.seed must be non-negative, got {seed}");
    }
    let empty = Py::Dict(vec![]);
    let sc = cfg.get("strain").filter(|s| s.truthy()).cloned().unwrap_or(empty.clone());
    if sc.as_dict().is_none() {
        bail!("strain must be a mapping");
    }
    let sget = |k: &str| sc.get(k);
    for key in ["fix", "units"] {
        if sget(key).is_some_and(|v| v.truthy() && v.as_dict().is_none()) {
            bail!("strain.{key} must be a mapping");
        }
    }
    if !sget("enabled").is_none_or(Py::truthy) {
        return Ok(None);
    }
    let mut rng = Generator::new(&[seed as u64, 99]);
    let v = match sget("virulence") {
        None | Some(Py::None) => {
            let sd = sget("virulence_sd").map_or(Ok(1.0), |x| float_of(x, "strain.virulence_sd"))?;
            rng.normal(0.0, sd)?
        }
        Some(x) => float_of(x, "strain.virulence")?,
    };
    finite(v, "strain.virulence")?;
    let noise_scale = sget("trait_noise").map_or(Ok(1.0), |x| float_of(x, "strain.trait_noise"))?;
    let fix = sget("fix").filter(|f| f.truthy()).cloned().unwrap_or(empty.clone());
    let units = sget("units").filter(|f| f.truthy()).cloned().unwrap_or(empty.clone());
    let keep: Vec<&str> = match sget("keep") {
        None | Some(Py::None) => vec![],
        Some(Py::List(l)) if l.iter().all(|x| matches!(x, Py::Str(_))) => {
            l.iter().filter_map(|x| if let Py::Str(s) = x { Some(s.as_str()) } else { None }).collect()
        }
        Some(_) => bail!("strain.keep must be a list of names"),
    };
    if let Some(k) = keep.iter().find(|k| !TRAITS.iter().any(|t| t.1.contains(k))) {
        bail!("strain.keep: no strain moves {k}");
    }
    let mut zs = vec![];
    let mut values = vec![];
    for &(name, keys, how, w, noise, unit0) in TRAITS {
        let e = rng.normal(0.0, 1.0)?; // drawn every time, so pinning one trait leaves the others
        let z = match fix.get(name) {
            Some(x) => float_of(x, name)?,
            None => w * v + noise * noise_scale * e,
        };
        let unit = match units.get(name) {
            Some(x) => float_of(x, name)?,
            None => unit0,
        };
        finite(z, name)?;
        zs.push((Py::Str(name.into()), Py::Float(py_round(z, 3))));
        for key in keys {
            let base = float_of(get(cfg, key)?, key)?;
            let val = match how {
                _ if keep.contains(key) => base,
                How::Mul => base * (unit * z).exp(),
                How::Logit => {
                    let p = py_min(py_max(base, 1e-4), 1.0 - 1e-4);
                    1.0 / (1.0 + (-((p / (1.0 - p)).ln() + unit * z)).exp())
                }
            };
            set(cfg, key, val)?;
            values.push((Py::Str((*key).into()), Py::Float(py_round(val, 4))));
        }
    }
    // keep the timer limits sensible around the new median
    let tmin = float_of(get(cfg, "infection.timer_min_min")?, "infection.timer_min_min")?;
    let tmed = float_of(get(cfg, "infection.timer_median_min")?, "infection.timer_median_min")?;
    set(cfg, "infection.timer_min_min", py_min(tmin, 0.5 * tmed))?;
    let tmax = float_of(get(cfg, "infection.timer_max_min")?, "infection.timer_max_min")?;
    let tmed = float_of(get(cfg, "infection.timer_median_min")?, "infection.timer_median_min")?;
    set(cfg, "infection.timer_max_min", py_max(tmax, 3.0 * tmed))?;
    Ok(Some(Py::Dict(vec![
        (Py::Str("virulence".into()), Py::Float(py_round(v, 3))),
        (Py::Str("z".into()), Py::Dict(zs)),
        (Py::Str("values".into()), Py::Dict(values)),
    ])))
}
