//! Python values as the configuration holds them, and their canonical JSON text.
//!
//! The reference engine's config is what PyYAML's `safe_load` builds: dicts (keys keep their
//! order, and need not be strings: `on:` reads as `True`), lists, str, int, float, bool and
//! None. [`Py`] keeps exactly those distinctions, so `100` stays an int and `100.0` a float,
//! because the engine's arithmetic and the snapshot types follow them (B1). [`to_json`] writes
//! the canonical text `tools/phase3/tickzero.py::cfg_to_json` writes, byte for byte.

use std::fmt::Write as _;

use crate::bail;
use crate::error::Result;

#[derive(Debug, Clone)]
pub enum Py {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Py>),
    /// Insertion order, as a Python dict.
    Dict(Vec<(Py, Py)>),
}

impl Py {
    pub fn type_name(&self) -> &'static str {
        match self {
            Py::None => "NoneType",
            Py::Bool(_) => "bool",
            Py::Int(_) => "int",
            Py::Float(_) => "float",
            Py::Str(_) => "str",
            Py::List(_) => "list",
            Py::Dict(_) => "dict",
        }
    }

    /// Python's `==` for the values a config holds (True == 1 == 1.0, as dict keys do).
    pub fn py_eq(&self, o: &Py) -> bool {
        fn num(p: &Py) -> Option<f64> {
            match p {
                Py::Bool(b) => Some(f64::from(u8::from(*b))),
                Py::Int(i) => Some(*i as f64),
                Py::Float(f) => Some(*f),
                _ => None,
            }
        }
        match (self, o) {
            (Py::None, Py::None) => true,
            (Py::Str(a), Py::Str(b)) => a == b,
            (Py::Int(a), Py::Int(b)) => a == b,
            (Py::Bool(a), Py::Bool(b)) => a == b,
            (Py::Int(a), Py::Bool(b)) | (Py::Bool(b), Py::Int(a)) => *a == i64::from(*b),
            (Py::List(a), Py::List(b)) => a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.py_eq(y)),
            (Py::Dict(a), Py::Dict(b)) => {
                a.len() == b.len() && a.iter().all(|(k, v)| b.iter().any(|(k2, v2)| k.py_eq(k2) && v.py_eq(v2)))
            }
            _ => match (num(self), num(o)) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            },
        }
    }

    pub fn as_dict(&self) -> Option<&Vec<(Py, Py)>> {
        match self {
            Py::Dict(d) => Some(d),
            _ => None,
        }
    }

    pub fn as_dict_mut(&mut self) -> Option<&mut Vec<(Py, Py)>> {
        match self {
            Py::Dict(d) => Some(d),
            _ => None,
        }
    }

    /// `d[key]` for a str key.
    pub fn get(&self, key: &str) -> Option<&Py> {
        self.as_dict()?.iter().find(|(k, _)| matches!(k, Py::Str(s) if s == key)).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Py> {
        self.as_dict_mut()?.iter_mut().find(|(k, _)| matches!(k, Py::Str(s) if s == key)).map(|(_, v)| v)
    }

    /// A dotted path of str keys (`county.map`).
    pub fn path(&self, dotted: &str) -> Option<&Py> {
        dotted.split('.').try_fold(self, |cur, k| cur.get(k))
    }

    /// `d[key] = value`: replaces an equal key in place (keeping its position and the old key,
    /// as Python does), or appends.
    pub fn set(&mut self, key: Py, value: Py) -> Result<()> {
        let Some(d) = self.as_dict_mut() else { bail!("not a dict") };
        match d.iter_mut().find(|(k, _)| k.py_eq(&key)) {
            Some(slot) => slot.1 = value,
            None => d.push((key, value)),
        }
        Ok(())
    }

    /// Python's `float(x)` for an int or float (bool too: `float(True)`).
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Py::Float(f) => Some(*f),
            Py::Int(i) => Some(*i as f64),
            Py::Bool(b) => Some(f64::from(u8::from(*b))),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Py::Int(i) => Some(*i),
            Py::Bool(b) => Some(i64::from(*b)),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Py::Str(s) => Some(s),
            _ => None,
        }
    }

    /// Python truthiness.
    pub fn truthy(&self) -> bool {
        match self {
            Py::None => false,
            Py::Bool(b) => *b,
            Py::Int(i) => *i != 0,
            Py::Float(f) => *f != 0.0,
            Py::Str(s) => !s.is_empty(),
            Py::List(v) => !v.is_empty(),
            Py::Dict(d) => !d.is_empty(),
        }
    }
}

/// `repr(x)` of a Python float: the shortest digits that read back to `x`, in fixed notation
/// for exponents -4..16 and as `d.ddde+XX` otherwise; `inf`, `-inf`, `nan`.
pub fn float_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0.0".into() } else { "0.0".into() };
    }
    // Rust's `{:e}` prints the shortest round-trip digits: "1.2345e-5", "1e16"
    let e = format!("{x:e}");
    let (mant, exp) = e.split_once('e').expect("{:e} has an exponent");
    let exp: i32 = exp.parse().expect("exponent");
    let neg = mant.starts_with('-');
    let digits: String = mant.chars().filter(char::is_ascii_digit).collect();
    let sign = if neg { "-" } else { "" };
    if (-4..16).contains(&exp) {
        let n = digits.len() as i32;
        let point = exp + 1; // digits before the decimal point
        let body = if point <= 0 {
            format!("0.{}{}", "0".repeat((-point) as usize), digits)
        } else if point >= n {
            format!("{}{}.0", digits, "0".repeat((point - n) as usize))
        } else {
            format!("{}.{}", &digits[..point as usize], &digits[point as usize..])
        };
        format!("{sign}{body}")
    } else {
        let m = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits.clone() };
        let es = if exp < 0 { "-" } else { "+" };
        format!("{sign}{m}e{es}{:02}", exp.abs())
    }
}

/// Python's `round(x, ndigits)` for a float: the decimal value nearest to `x`'s exact binary
/// value at `ndigits` places (ties to even), read back as a float.
pub fn py_round(x: f64, ndigits: usize) -> f64 {
    if !x.is_finite() {
        return x;
    }
    // Rust formats with exact decimal expansion and ties-to-even, as CPython's dtoa mode 3
    let s = format!("{x:.ndigits$}");
    let r: f64 = s.parse().expect("formatted float parses");
    if r == 0.0 && x.is_sign_negative() {
        -0.0
    } else {
        r
    }
}

fn json_str(s: &str, out: &mut String) {
    // json.dumps(..., ensure_ascii=False): escape `"`, `\` and control characters only
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn enc(p: &Py, out: &mut String) {
    match p {
        Py::None => out.push_str("null"),
        Py::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Py::Int(i) => {
            let _ = write!(out, "{i}");
        }
        Py::Float(f) if !f.is_finite() => {
            out.push_str("{\"$float\":");
            json_str(&float_repr(*f), out);
            out.push('}');
        }
        Py::Float(f) => out.push_str(&float_repr(*f)),
        Py::Str(s) => json_str(s, out),
        Py::List(v) => {
            out.push('[');
            for (i, x) in v.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                enc(x, out);
            }
            out.push(']');
        }
        Py::Dict(d) if d.iter().all(|(k, _)| matches!(k, Py::Str(_))) => {
            out.push('{');
            for (i, (k, v)) in d.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                enc(k, out);
                out.push(':');
                enc(v, out);
            }
            out.push('}');
        }
        Py::Dict(d) => {
            out.push_str("{\"$pairs\":[");
            for (i, (k, v)) in d.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('[');
                enc(k, out);
                out.push(',');
                enc(v, out);
                out.push(']');
            }
            out.push_str("]}");
        }
    }
}

/// `tickzero.cfg_to_json`: canonical JSON (no spaces, keys in order, non-str keys as
/// `{"$pairs": [...]}`, non-finite floats as `{"$float": "inf"}`).
pub fn to_json(p: &Py) -> String {
    let mut s = String::new();
    enc(p, &mut s);
    s
}

/// `json.dumps(x, separators=(",", ":"))` (ensure_ascii on: non-ASCII as \uXXXX), for the
/// strain record, which the snapshot header stores that way.
pub fn to_json_ascii(p: &Py) -> String {
    let s = to_json(p);
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if (c as u32) < 0x80 {
            out.push(c);
        } else {
            let mut buf = [0u16; 2];
            for u in c.encode_utf16(&mut buf) {
                let _ = write!(out, "\\u{u:04x}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_repr_is_pythons() {
        for (x, s) in [
            (1.0, "1.0"),
            (0.1, "0.1"),
            (1e-5, "1e-05"),
            (0.0001, "0.0001"),
            (1e16, "1e+16"),
            (1234567890123456.0, "1234567890123456.0"),
            (-2.5e-7, "-2.5e-07"),
            (1.5e300, "1.5e+300"),
            (0.30000000000000004, "0.30000000000000004"),
            (123.456, "123.456"),
            (-0.0, "-0.0"),
        ] {
            assert_eq!(float_repr(x), s, "{x:e}");
        }
    }

    #[test]
    fn round_is_pythons() {
        assert_eq!(py_round(0.125, 2), 0.12); // exact tie: to even
        assert_eq!(py_round(0.375, 2), 0.38);
        assert_eq!(py_round(2.675, 2), 2.67); // 2.67499999... in binary
        assert_eq!(py_round(-0.0004, 3).to_bits(), (-0.0f64).to_bits());
    }
}
