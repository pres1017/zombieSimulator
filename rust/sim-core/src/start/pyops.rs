//! The few numpy and Python operations whose exact results the tick-zero state depends on:
//! float floor division, `round`, percentiles and the config lookups the constructors make.

use crate::bail;
use crate::error::{Error, Result};
use crate::init::py::Py;

/// numpy's `floor_divide` for float32 (`npy_divmodf`): what `f32_array // python_float` gives.
pub fn floordiv_f32(a: f32, b: f32) -> f32 {
    let m = a % b;
    let mut div = (a - m) / b;
    if m != 0.0 && ((b < 0.0) != (m < 0.0)) {
        div -= 1.0;
    }
    if div != 0.0 {
        let mut f = div.floor();
        if div - f > 0.5 {
            f += 1.0;
        }
        f
    } else {
        (0.0f32).copysign(a / b)
    }
}

/// Python's float `//` (and numpy's float64 `floor_divide`, the same algorithm).
pub fn floordiv_f64(a: f64, b: f64) -> f64 {
    let m = a % b;
    let mut div = (a - m) / b;
    if m != 0.0 && ((b < 0.0) != (m < 0.0)) {
        div -= 1.0;
    }
    if div != 0.0 {
        let mut f = div.floor();
        if div - f > 0.5 {
            f += 1.0;
        }
        f
    } else {
        (0.0f64).copysign(a / b)
    }
}

/// Python's `round(x)` for a float: to the nearest integer, ties to even.
pub fn round_half_even(x: f64) -> f64 {
    x.round_ties_even()
}

/// `np.percentile(a, q)` with the default linear method (numpy's lerp, exact at the ends).
pub fn percentile(a: &[f64], q: f64) -> f64 {
    let mut v: Vec<f64> = a.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n == 0 {
        return f64::NAN;
    }
    let qq = q / 100.0;
    let virt = qq * (n - 1) as f64;
    let lo = virt.floor();
    let gamma = virt - lo;
    let lo = (lo as usize).min(n - 1);
    let hi = (lo + 1).min(n - 1);
    let (x, y) = (v[lo], v[hi]);
    let d = y - x;
    if gamma >= 0.5 {
        y - d * (1.0 - gamma)
    } else {
        x + d * gamma
    }
}

/// A config value by dotted path.
pub fn at<'a>(cfg: &'a Py, path: &str) -> Option<&'a Py> {
    cfg.path(path)
}

/// `float(cfg.a.b)` (the key must be there).
pub fn req_f(cfg: &Py, path: &str) -> Result<f64> {
    at(cfg, path).and_then(Py::as_f64).ok_or_else(|| Error::new(format!("config: {path} is missing or not a number")))
}

/// `int(cfg.a.b)` (the key must be there).
pub fn req_i(cfg: &Py, path: &str) -> Result<i64> {
    crate::init::stage::int_of(at(cfg, path), path)
}

/// `float(section.get(key, default))` where a missing section reads as `{}`.
pub fn get_f(cfg: &Py, path: &str, default: f64) -> Result<f64> {
    match at(cfg, path) {
        None => Ok(default),
        Some(p) => p.as_f64().ok_or_else(|| Error::new(format!("config: {path} is not a number"))),
    }
}

/// `int(section.get(key, default))`.
pub fn get_i(cfg: &Py, path: &str, default: i64) -> Result<i64> {
    match at(cfg, path) {
        None => Ok(default),
        p => crate::init::stage::int_of(p, path),
    }
}

/// `bool(section.get(key, default))`.
pub fn get_b(cfg: &Py, path: &str, default: bool) -> bool {
    at(cfg, path).map_or(default, Py::truthy)
}

/// A `[lo, hi]` pair of numbers.
pub fn pair(cfg: &Py, path: &str) -> Result<(f64, f64)> {
    match at(cfg, path) {
        Some(Py::List(v)) if v.len() == 2 => match (v[0].as_f64(), v[1].as_f64()) {
            (Some(a), Some(b)) => Ok((a, b)),
            _ => bail!("config: {path} holds a non-number"),
        },
        _ => bail!("config: {path} is not a [lo, hi] pair"),
    }
}

/// A tuple of numbers (`tuple(float(x) for x in ...)`), or the default when absent.
pub fn floats(cfg: &Py, path: &str, default: &[f64]) -> Result<Vec<f64>> {
    match at(cfg, path) {
        None | Some(Py::None) => Ok(default.to_vec()),
        Some(Py::List(v)) => v
            .iter()
            .map(|x| x.as_f64().ok_or_else(|| Error::new(format!("config: {path} holds a non-number"))))
            .collect(),
        _ => bail!("config: {path} is not a list"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_rounding_and_floor_division() {
        assert_eq!(round_half_even(2.5), 2.0);
        assert_eq!(round_half_even(3.5), 4.0);
        assert_eq!(round_half_even(-2.5), -2.0);
        assert_eq!(round_half_even(2.4), 2.0);
        assert_eq!(round_half_even(72.0), 72.0);
        assert_eq!(floordiv_f64(7.0, 2.0), 3.0);
        assert_eq!(floordiv_f64(-7.0, 2.0), -4.0);
        assert_eq!(floordiv_f32(1999.9, 1000.0), 1.0);
        assert_eq!(floordiv_f32(0.0, 1000.0), 0.0);
        assert_eq!(percentile(&[1.0, 2.0, 3.0, 4.0], 50.0), 2.5);
        assert_eq!(percentile(&[5.0], 99.9), 5.0);
    }
}
