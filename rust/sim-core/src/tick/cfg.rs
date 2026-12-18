//! Reading the run's config (`sim.cfg`, canonical JSON as `tickzero.cfg_to_json` writes it:
//! tuples as `{"$tuple": [..]}`, non-finite floats as `{"$float": ".."}`) the way the engine reads
//! it: `float(x)`, `int(x)`, truthiness.

use serde_json::Value;

use crate::bail;
use crate::error::Result;

pub struct CfgView(Value);

impl CfgView {
    pub fn parse(json: &str) -> Result<CfgView> {
        match serde_json::from_str(json) {
            Ok(v) => Ok(CfgView(v)),
            Err(e) => bail!("sim.cfg is not JSON: {e}"),
        }
    }

    fn at(&self, path: &str) -> Result<&Value> {
        let mut v = &self.0;
        for k in path.split('.') {
            v = match v.get(k) {
                Some(x) => x,
                None => bail!("config has no {path}"),
            };
        }
        Ok(v)
    }

    fn num(v: &Value, path: &str) -> Result<f64> {
        match v {
            Value::Number(n) => Ok(n.as_f64().unwrap_or(f64::NAN)),
            Value::Bool(b) => Ok(f64::from(u8::from(*b))),
            Value::Object(o) if o.contains_key("$float") => {
                let s = o["$float"].as_str().unwrap_or("nan");
                Ok(match s {
                    "inf" => f64::INFINITY,
                    "-inf" => f64::NEG_INFINITY,
                    _ => f64::NAN,
                })
            }
            _ => bail!("config {path}: expected a number, got {v}"),
        }
    }

    /// The value at a path, if every key on it is there (`(cfg.get(a) or {}).get(b)`).
    pub fn get(&self, path: &str) -> Option<&Value> {
        self.at(path).ok()
    }

    /// `float((cfg.get(a) or {}).get(b, default))`: the default when anything on the path is absent
    pub fn f_opt(&self, path: &str, default: f64) -> Result<f64> {
        match self.get(path) {
            Some(Value::Null) | None => Ok(default),
            Some(v) => Self::num(v, path),
        }
    }

    /// `bool((cfg.get(a) or {}).get(b, default))`: the default when anything on the path is absent
    pub fn b_opt(&self, path: &str, default: bool) -> Result<bool> {
        match self.get(path) {
            None => Ok(default),
            Some(_) => self.b(path),
        }
    }

    /// A number read from a JSON value the way `float(v)` would.
    pub fn num_of(v: &Value, path: &str) -> Result<f64> {
        Self::num(v, path)
    }

    /// `float(cfg.path)`
    pub fn f(&self, path: &str) -> Result<f64> {
        Self::num(self.at(path)?, path)
    }

    /// `float(cfg.parent.get(key, default))`: the default when the last key is absent
    pub fn f_or(&self, path: &str, default: f64) -> Result<f64> {
        match self.at(path) {
            Ok(v) => Self::num(v, path),
            Err(_) if self.has_parent(path) => Ok(default),
            Err(e) => Err(e),
        }
    }

    /// `bool(cfg.parent.get(key, default))`
    pub fn b_or(&self, path: &str, default: bool) -> Result<bool> {
        match self.at(path) {
            Ok(_) => self.b(path),
            Err(_) if self.has_parent(path) => Ok(default),
            Err(e) => Err(e),
        }
    }

    fn has_parent(&self, path: &str) -> bool {
        match path.rsplit_once('.') {
            Some((p, _)) => self.at(p).is_ok_and(Value::is_object),
            None => true,
        }
    }

    /// `int(cfg.path)` (truncating a float)
    pub fn i(&self, path: &str) -> Result<i64> {
        let v = self.at(path)?;
        match v {
            Value::Number(n) if n.is_i64() => Ok(n.as_i64().unwrap()),
            _ => Ok(Self::num(v, path)?.trunc() as i64),
        }
    }

    /// `bool(cfg.path)`
    pub fn b(&self, path: &str) -> Result<bool> {
        Ok(match self.at(path)? {
            Value::Bool(b) => *b,
            Value::Null => false,
            Value::Number(n) => n.as_f64() != Some(0.0),
            Value::String(s) => !s.is_empty(),
            Value::Array(a) => !a.is_empty(),
            Value::Object(o) => !o.is_empty(),
        })
    }

    /// `str(cfg.path)`
    pub fn s(&self, path: &str) -> Result<String> {
        match self.at(path)? {
            Value::String(s) => Ok(s.clone()),
            v => bail!("config {path}: expected a string, got {v}"),
        }
    }

    /// A two-number list or tuple, `lo, hi = cfg.path`.
    pub fn pair(&self, path: &str) -> Result<(f64, f64)> {
        let v = self.at(path)?;
        let items = match v {
            Value::Array(a) => a,
            Value::Object(o) if o.contains_key("$tuple") => match &o["$tuple"] {
                Value::Array(a) => a,
                _ => bail!("config {path}: bad tuple"),
            },
            _ => bail!("config {path}: expected two numbers, got {v}"),
        };
        if items.len() != 2 {
            bail!("config {path}: expected two numbers, got {}", items.len());
        }
        Ok((Self::num(&items[0], path)?, Self::num(&items[1], path)?))
    }
}
