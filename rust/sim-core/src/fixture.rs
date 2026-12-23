//! Reference fixtures (`.zsfx`): a JSON header and raw little-endian arrays.
//!
//! The layout (docs/phase3-fixture-format.md), the same as `tools/phase3/zsfx.py`:
//!
//! ```text
//! b"ZSFX" | u32 version (1) | u64 header length | JSON header (space padded) | arrays, 8-byte aligned
//! ```
//!
//! The header's `arrays` object names each array's `dtype` (`|u1`, `<i4`, `<i8`, `<f4`, `<f8`; the
//! tickzero schema adds `|b1`, `|i1`, `<i2`, `<u2`, `<u4`, `<u8`),
//! `shape`, `offset` (from the start of the file) and `nbytes`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;

use serde_json::{json, Map, Value};

use crate::bail;
use crate::error::{Error, Result};

pub const MAGIC: &[u8; 4] = b"ZSFX";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dtype {
    U8,
    I32,
    I64,
    F32,
    F64,
    B1,
    I8,
    I16,
    U16,
    U32,
    U64,
}

impl Dtype {
    pub fn parse(s: &str) -> Result<Dtype> {
        Ok(match s {
            "|u1" => Dtype::U8,
            "<i4" => Dtype::I32,
            "<i8" => Dtype::I64,
            "<f4" => Dtype::F32,
            "<f8" => Dtype::F64,
            "|b1" => Dtype::B1,
            "|i1" => Dtype::I8,
            "<i2" => Dtype::I16,
            "<u2" => Dtype::U16,
            "<u4" => Dtype::U32,
            "<u8" => Dtype::U64,
            _ => bail!("unsupported dtype {s:?}"),
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Dtype::U8 => "|u1",
            Dtype::I32 => "<i4",
            Dtype::I64 => "<i8",
            Dtype::F32 => "<f4",
            Dtype::F64 => "<f8",
            Dtype::B1 => "|b1",
            Dtype::I8 => "|i1",
            Dtype::I16 => "<i2",
            Dtype::U16 => "<u2",
            Dtype::U32 => "<u4",
            Dtype::U64 => "<u8",
        }
    }

    pub fn size(self) -> usize {
        match self {
            Dtype::U8 | Dtype::B1 | Dtype::I8 => 1,
            Dtype::I16 | Dtype::U16 => 2,
            Dtype::I32 | Dtype::F32 | Dtype::U32 => 4,
            Dtype::I64 | Dtype::F64 | Dtype::U64 => 8,
        }
    }
}

#[derive(Debug, Clone)]
struct Entry {
    dtype: Dtype,
    len: usize,
    offset: usize,
}

/// A fixture read into memory. Arrays are decoded on request, into owned vectors.
pub struct Fixture {
    pub header: Value,
    bytes: Vec<u8>,
    entries: BTreeMap<String, Entry>,
}

impl Fixture {
    pub fn open(path: impl AsRef<Path>) -> Result<Fixture> {
        let path = path.as_ref();
        let bytes = fs::read(path).map_err(|e| Error::new(format!("{}: {e}", path.display())))?;
        Fixture::parse(bytes).map_err(|e| Error::new(format!("{}: {e}", path.display())))
    }

    pub fn parse(bytes: Vec<u8>) -> Result<Fixture> {
        if bytes.len() < 16 || &bytes[..4] != MAGIC {
            bail!("not a .zsfx file");
        }
        let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        if version != VERSION {
            bail!("format version {version}, this reader knows {VERSION}");
        }
        let hlen = u64::from_le_bytes(bytes[8..16].try_into().unwrap()) as usize;
        let hend = 16usize.checked_add(hlen).filter(|&e| e <= bytes.len());
        let Some(hend) = hend else { bail!("header runs past the end of the file") };
        let header: Value = serde_json::from_slice(&bytes[16..hend]).map_err(|e| Error::new(format!("header: {e}")))?;
        let mut entries = BTreeMap::new();
        let Some(arrays) = header.get("arrays").and_then(Value::as_object) else { bail!("header has no arrays") };
        for (name, e) in arrays {
            let dtype = Dtype::parse(e.get("dtype").and_then(Value::as_str).unwrap_or(""))?;
            let shape: Option<Vec<usize>> = e
                .get("shape")
                .and_then(Value::as_array)
                .and_then(|s| s.iter().map(|d| d.as_u64().and_then(|d| usize::try_from(d).ok())).collect());
            let Some(shape) = shape else { bail!("array {name}: shape missing or not whole numbers") };
            let len = shape.iter().try_fold(1usize, |a, &d| a.checked_mul(d));
            let nbytes = len.and_then(|l| l.checked_mul(dtype.size()));
            let (Some(len), Some(nbytes)) = (len, nbytes) else { bail!("array {name}: shape {shape:?} too large") };
            let Some(offset) = e.get("offset").and_then(Value::as_u64).and_then(|o| usize::try_from(o).ok()) else {
                bail!("array {name}: no offset")
            };
            if offset.checked_add(nbytes).is_none_or(|end| end > bytes.len()) {
                bail!("array {name}: runs past the end of the file");
            }
            entries.insert(name.clone(), Entry { dtype, len, offset });
        }
        Ok(Fixture { header, bytes, entries })
    }

    pub fn has(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    /// The arrays' names, in name order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    /// An array's dtype and raw little-endian bytes, whatever its dtype.
    pub fn column(&self, name: &str) -> Result<(Dtype, &[u8])> {
        let Some(e) = self.entries.get(name) else { bail!("no array {name:?}") };
        Ok((e.dtype, &self.bytes[e.offset..e.offset + e.len * e.dtype.size()]))
    }

    fn raw(&self, name: &str, want: Dtype) -> Result<&[u8]> {
        let Some(e) = self.entries.get(name) else { bail!("no array {name:?}") };
        if e.dtype != want {
            bail!("array {name:?} is {}, wanted {}", e.dtype.as_str(), want.as_str());
        }
        Ok(&self.bytes[e.offset..e.offset + e.len * want.size()])
    }

    pub fn u8s(&self, name: &str) -> Result<Vec<u8>> {
        Ok(self.raw(name, Dtype::U8)?.to_vec())
    }

    pub fn i32s(&self, name: &str) -> Result<Vec<i32>> {
        Ok(self.raw(name, Dtype::I32)?.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect())
    }

    pub fn i64s(&self, name: &str) -> Result<Vec<i64>> {
        Ok(self.raw(name, Dtype::I64)?.chunks_exact(8).map(|c| i64::from_le_bytes(c.try_into().unwrap())).collect())
    }

    pub fn f32s(&self, name: &str) -> Result<Vec<f32>> {
        Ok(self.raw(name, Dtype::F32)?.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
    }

    pub fn f64s(&self, name: &str) -> Result<Vec<f64>> {
        Ok(self.raw(name, Dtype::F64)?.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect())
    }

    /// A header field as an integer (`None` when missing or null).
    pub fn head_i64(&self, key: &str) -> Option<i64> {
        self.header.get(key).and_then(Value::as_i64)
    }

    pub fn head_str(&self, key: &str) -> Option<&str> {
        self.header.get(key).and_then(Value::as_str)
    }
}

/// An array to write: borrowed, so writing copies nothing it doesn't have to.
pub enum Array<'a> {
    U8(&'a [u8]),
    I32(&'a [i32]),
    I64(&'a [i64]),
    F32(&'a [f32]),
    F64(&'a [f64]),
    B1(&'a [bool]),
    I8(&'a [i8]),
    I16(&'a [i16]),
    U16(&'a [u16]),
    U32(&'a [u32]),
    U64(&'a [u64]),
}

impl Array<'_> {
    pub fn dtype(&self) -> Dtype {
        match self {
            Array::U8(_) => Dtype::U8,
            Array::I32(_) => Dtype::I32,
            Array::I64(_) => Dtype::I64,
            Array::F32(_) => Dtype::F32,
            Array::F64(_) => Dtype::F64,
            Array::B1(_) => Dtype::B1,
            Array::I8(_) => Dtype::I8,
            Array::I16(_) => Dtype::I16,
            Array::U16(_) => Dtype::U16,
            Array::U32(_) => Dtype::U32,
            Array::U64(_) => Dtype::U64,
        }
    }

    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        match self {
            Array::U8(a) => a.len(),
            Array::I32(a) => a.len(),
            Array::I64(a) => a.len(),
            Array::F32(a) => a.len(),
            Array::F64(a) => a.len(),
            Array::B1(a) => a.len(),
            Array::I8(a) => a.len(),
            Array::I16(a) => a.len(),
            Array::U16(a) => a.len(),
            Array::U32(a) => a.len(),
            Array::U64(a) => a.len(),
        }
    }

    /// Append the values `at` (a range of indexes) as little-endian bytes.
    pub fn write_le_range(&self, at: std::ops::Range<usize>, out: &mut Vec<u8>) {
        match self {
            Array::U8(a) => Array::U8(&a[at]).write_le(out),
            Array::I32(a) => Array::I32(&a[at]).write_le(out),
            Array::I64(a) => Array::I64(&a[at]).write_le(out),
            Array::F32(a) => Array::F32(&a[at]).write_le(out),
            Array::F64(a) => Array::F64(&a[at]).write_le(out),
            Array::B1(a) => Array::B1(&a[at]).write_le(out),
            Array::I8(a) => Array::I8(&a[at]).write_le(out),
            Array::I16(a) => Array::I16(&a[at]).write_le(out),
            Array::U16(a) => Array::U16(&a[at]).write_le(out),
            Array::U32(a) => Array::U32(&a[at]).write_le(out),
            Array::U64(a) => Array::U64(&a[at]).write_le(out),
        }
    }

    pub(crate) fn write_le(&self, out: &mut Vec<u8>) {
        // fixed-size copies into room made beforehand compile to a plain memory copy
        macro_rules! copy {
            ($a:expr, $n:literal) => {{
                let at = out.len();
                out.resize(at + $a.len() * $n, 0);
                for (to, v) in out[at..].chunks_exact_mut($n).zip($a.iter()) {
                    to.copy_from_slice(&v.to_le_bytes());
                }
            }};
        }
        match self {
            Array::U8(a) => out.extend_from_slice(a),
            Array::B1(a) => out.extend(a.iter().map(|&v| u8::from(v))),
            Array::I8(a) => out.extend(a.iter().map(|&v| v as u8)),
            Array::I16(a) => copy!(a, 2),
            Array::U16(a) => copy!(a, 2),
            Array::I32(a) => copy!(a, 4),
            Array::U32(a) => copy!(a, 4),
            Array::F32(a) => copy!(a, 4),
            Array::I64(a) => copy!(a, 8),
            Array::U64(a) => copy!(a, 8),
            Array::F64(a) => copy!(a, 8),
        }
    }
}

const fn align8(n: usize) -> usize {
    n.div_ceil(8) * 8
}

/// Encode a fixture. `header` must be a JSON object; its `arrays` key is filled in here.
/// Arrays are laid out in name order (as the header lists them).
pub fn encode(header: &Map<String, Value>, arrays: &BTreeMap<&str, Array<'_>>) -> Vec<u8> {
    let mut head = header.clone();
    let mut room = 0usize;
    let (start, hb) = loop {
        // the offsets depend on the header's length, and the header's length on them
        let guess = align8(16 + serde_json::to_vec(&head).unwrap().len() + room);
        let mut pos = guess;
        let mut listing = Map::new();
        for (name, a) in arrays {
            let nbytes = a.len() * a.dtype().size();
            listing.insert(
                name.to_string(),
                json!({"dtype": a.dtype().as_str(), "shape": [a.len()], "offset": pos, "nbytes": nbytes}),
            );
            pos = align8(pos + nbytes);
        }
        head.insert("arrays".into(), Value::Object(listing));
        let hb = serde_json::to_vec(&head).unwrap();
        if 16 + hb.len() <= guess {
            break (guess, hb);
        }
        room += 64;
    };
    // the whole file at once: growing it by doubling held up to three copies for a moment
    let total = arrays.values().fold(start, |n, a| align8(n + a.len() * a.dtype().size()));
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&((start - 16) as u64).to_le_bytes());
    out.extend_from_slice(&hb);
    out.resize(start, b' '); // JSON whitespace up to the first array
    for a in arrays.values() {
        a.write_le(&mut out);
        out.resize(align8(out.len()), 0);
    }
    out
}

/// Write a fixture atomically: a temporary file in the same folder, synced, then renamed.
pub fn write(path: impl AsRef<Path>, header: &Map<String, Value>, arrays: &BTreeMap<&str, Array<'_>>) -> Result<()> {
    let path = path.as_ref();
    let bytes = encode(header, arrays);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("out.zsfx");
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let mut f = fs::File::create(&tmp)?;
    f.write_all(&bytes)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut head = Map::new();
        head.insert("schema".into(), json!("test"));
        let x = [1.5f32, f32::INFINITY, -0.0];
        let i = [-9999i32, 7];
        let b = [1u8, 0, 1];
        let e: [i64; 0] = [];
        let mut arrays = BTreeMap::new();
        arrays.insert("x", Array::F32(&x));
        arrays.insert("i", Array::I32(&i));
        arrays.insert("b", Array::U8(&b));
        arrays.insert("e", Array::I64(&e));
        let fx = Fixture::parse(encode(&head, &arrays)).unwrap();
        assert_eq!(fx.head_str("schema"), Some("test"));
        assert_eq!(fx.f32s("x").unwrap().iter().map(|v| v.to_bits()).collect::<Vec<_>>(), x.map(f32::to_bits));
        assert_eq!(fx.i32s("i").unwrap(), i);
        assert_eq!(fx.u8s("b").unwrap(), b);
        assert!(fx.i64s("e").unwrap().is_empty());
        assert!(fx.f64s("x").is_err(), "a wrong dtype is an error, not a reinterpretation");
    }

    #[test]
    fn rejects_shapes_that_overflow_or_are_not_whole_numbers() {
        let file = |shape: &str| {
            let head =
                format!(r#"{{"arrays": {{"x": {{"dtype": "<f8", "shape": {shape}, "offset": 128, "nbytes": 8}}}}}}"#);
            let mut b = MAGIC.to_vec();
            b.extend_from_slice(&VERSION.to_le_bytes());
            b.extend_from_slice(&112u64.to_le_bytes());
            b.extend_from_slice(format!("{head:<112}").as_bytes());
            b.resize(128, 0);
            b.extend_from_slice(&1.0f64.to_le_bytes());
            b
        };
        assert_eq!(Fixture::parse(file("[1]")).unwrap().f64s("x").unwrap(), vec![1.0]);
        for bad in ["[2305843009213693953]", "[1.5]", "[-1]", "[4294967296,4294967296]", "[2]"] {
            assert!(Fixture::parse(file(bad)).is_err(), "shape {bad} accepted");
        }
    }

    #[test]
    fn rejects_garbage() {
        assert!(Fixture::parse(b"nope".to_vec()).is_err());
        let mut bad = b"ZSFX".to_vec();
        bad.extend_from_slice(&2u32.to_le_bytes());
        bad.extend_from_slice(&0u64.to_le_bytes());
        assert!(Fixture::parse(bad).is_err());
    }
}
