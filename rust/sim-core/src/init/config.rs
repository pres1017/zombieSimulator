//! The run configuration: `zombiesim/config.py::load_config`, in Rust.
//!
//! defaults.yaml, then the config file deep-merged over it, then each `section.key=value`
//! override set in turn (the value read as YAML). The three layers are kept apart from the
//! result ([`Config`]), so what the player chose stays distinguishable from what the engine
//! runs with; the strain then writes its drawn values into the resolved tree (strain.rs), and
//! the reference snapshot stores the tree before and after that.
//!
//! The reference does no schema validation: unknown keys are kept and types are whatever the
//! YAML says. This port refuses exactly what Python refuses (an override through a value that
//! is not a mapping, a config file that is not a mapping) plus YAML it cannot read the way
//! PyYAML does (yaml.rs), and nothing else.

use std::path::{Path, PathBuf};

use super::py::{to_json, Py};
use super::yaml;
use crate::bail;
use crate::error::Result;

/// defaults.yaml as this build was made with: a phone build needs no file next to it.
pub const BUNDLED_DEFAULTS: &str = include_str!("../../../../zombiesim/defaults.yaml");

/// Where this engine's rules are not Python's: laid over defaults.yaml, under the config file and the
/// overrides. How often a bite and a scratch carry it, whether the wound is survived or kills; no
/// strain moves either (strain.rs).
const ENGINE_DEFAULTS: [(&str, f64); 6] = [
    ("infection.bite_infect_prob", 1.0),
    // (nails give nobody anything: only teeth do)
    ("infection.scratch_carries", 0.0),
    // (how often it is teeth. With 0.6, and scratches that carried nothing, half as many rose as before: 8 severe
    // outbreaks of 5 days in docs/phase-5a.md)
    ("encounter.bite_share", 0.8),
    // (how many have been bitten when it begins: the man in the ambulance and others, at home)
    ("infection.first_cases", 1.0),
    // (what `runner` weighs, on average, for those who rise: with it, the share is the share)
    ("specials.runner_usual", 0.53),
    ("specials.runner", 0.0053),
];

#[derive(Debug, Clone)]
pub struct Config {
    /// defaults.yaml as read, with [`ENGINE_DEFAULTS`].
    pub defaults: Py,
    /// The config file and what it read as (None: none given).
    pub file: Option<(PathBuf, Py)>,
    /// Each `--set` override: the dotted key and the value as read.
    pub overrides: Vec<(String, Py)>,
    /// defaults <- file <- overrides: what the run starts from, before the strain.
    pub resolved: Py,
}

impl Config {
    /// `load_config(path, overrides)` with these defaults.
    pub fn load(defaults: &str, path: Option<&Path>, overrides: &[String]) -> Result<Config> {
        let mut d = yaml::load(defaults).map_err(|e| crate::Error::new(format!("defaults.yaml: {e}")))?;
        for (key, v) in ENGINE_DEFAULTS {
            set_dotted(&mut d, key, Py::Float(v))?;
        }
        let mut data = d.clone();
        let mut file = None;
        if let Some(p) = path {
            let text = std::fs::read_to_string(p).map_err(|e| crate::Error::new(format!("{}: {e}", p.display())))?;
            let f = yaml::load(&text).map_err(|e| crate::Error::new(format!("{}: {e}", p.display())))?;
            // `yaml.safe_load(f) or {}`
            let over = if f.truthy() { f.clone() } else { Py::Dict(vec![]) };
            data = deep_merge(&data, &over).map_err(|e| crate::Error::new(format!("{}: {e}", p.display())))?;
            file = Some((p.to_path_buf(), f));
        }
        let mut ovs = vec![];
        for item in overrides {
            let (key, raw) = item.split_once('=').unwrap_or((item.as_str(), ""));
            let key = key.trim().to_string();
            let v = yaml::load(raw).map_err(|e| crate::Error::new(format!("--set {item}: {e}")))?;
            set_dotted(&mut data, &key, v.clone()).map_err(|e| crate::Error::new(format!("--set {item}: {e}")))?;
            ovs.push((key, v));
        }
        Ok(Config { defaults: d, file, overrides: ovs, resolved: data })
    }

    /// The resolved tree as canonical JSON (a snapshot's `config_before`).
    pub fn json(&self) -> String {
        to_json(&self.resolved)
    }
}

/// `deep_merge(base, override)`: base's keys in order, override's values over them (dicts
/// merged recursively), override's new keys appended.
pub fn deep_merge(base: &Py, over: &Py) -> Result<Py> {
    let Some(o) = over.as_dict() else { bail!("{} has no .items(): not a mapping", over.type_name()) };
    let mut out = base.clone();
    for (k, v) in o {
        let merged = match (v, out.as_dict().and_then(|d| d.iter().find(|(k2, _)| k2.py_eq(k)).map(|(_, x)| x))) {
            (Py::Dict(_), Some(cur @ Py::Dict(_))) => deep_merge(cur, v)?,
            _ => v.clone(),
        };
        out.set(k.clone(), merged)?;
    }
    Ok(out)
}

/// `set_dotted(d, "a.b.c", value)`: `setdefault` down the path, then assign.
pub fn set_dotted(d: &mut Py, dotted: &str, value: Py) -> Result<()> {
    let parts: Vec<&str> = dotted.split('.').collect();
    let mut cur = d;
    for p in &parts[..parts.len() - 1] {
        if cur.as_dict().is_none() {
            bail!("{} has no setdefault: {dotted} goes through a non-mapping", cur.type_name());
        }
        if cur.get(p).is_none() {
            cur.set(Py::Str(p.to_string()), Py::Dict(vec![]))?;
        }
        cur = cur.get_mut(p).expect("just set");
    }
    if cur.as_dict().is_none() {
        bail!("cannot assign {dotted}: its parent is a {}", cur.type_name());
    }
    cur.set(Py::Str(parts[parts.len() - 1].to_string()), value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_merge_in_order_and_stay_apart() {
        let c = Config::load(BUNDLED_DEFAULTS, None, &["run.seed=7".into(), "county.extra.k=[1, on]".into()]).unwrap();
        assert_eq!(c.resolved.path("run.seed").and_then(Py::as_i64), Some(7));
        assert_eq!(c.defaults.path("run.seed").and_then(Py::as_i64), Some(1));
        assert_eq!(c.overrides.len(), 2);
        assert!(super::super::py::to_json(c.resolved.path("county.extra").unwrap()) == r#"{"k":[1,true]}"#);
    }

    #[test]
    fn an_override_through_a_value_is_refused() {
        assert!(Config::load(BUNDLED_DEFAULTS, None, &["run.seed.x=1".into()]).is_err());
    }
}
