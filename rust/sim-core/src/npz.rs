//! Read NumPy `.npz` archives (the county maps' `world.npz`) without Python.
//!
//! An `.npz` is a zip of `.npy` files; `np.savez_compressed` deflates each member. This reads
//! the zip's central directory, inflates the members asked for (miniz_oxide), checks their
//! CRC-32, and parses the `.npy` header (dtype, Fortran order, shape). Zip64 archives, which
//! NumPy writes only for members over 4 GiB, are refused.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::bail;
use crate::error::{Error, Result};

/// One array from an archive: its NumPy dtype string (`<f4`, `|b1`, ...), shape and raw bytes.
#[derive(Debug, Clone)]
pub struct NpyArray {
    pub descr: String,
    pub shape: Vec<usize>,
    pub data: Vec<u8>,
}

impl NpyArray {
    pub fn len(&self) -> usize {
        self.shape.iter().product()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn expect(&self, descr: &[&str], name: &str) -> Result<()> {
        if !descr.contains(&self.descr.as_str()) {
            bail!("{name}: dtype {}, expected {}", self.descr, descr.join(" or "));
        }
        Ok(())
    }

    pub fn to_f32(&self, name: &str) -> Result<Vec<f32>> {
        self.expect(&["<f4"], name)?;
        Ok(self.data.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
    }

    pub fn to_f64(&self, name: &str) -> Result<Vec<f64>> {
        self.expect(&["<f8"], name)?;
        Ok(self.data.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect())
    }

    /// Any little-endian signed or unsigned integer up to 64 bits, widened to i64.
    pub fn to_i64(&self, name: &str) -> Result<Vec<i64>> {
        let d = &self.data;
        Ok(match self.descr.as_str() {
            "|i1" => d.iter().map(|&b| b as i8 as i64).collect(),
            "|u1" | "|b1" => d.iter().map(|&b| b as i64).collect(),
            "<i2" => d.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as i64).collect(),
            "<u2" => d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]) as i64).collect(),
            "<i4" => d.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap()) as i64).collect(),
            "<u4" => d.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap()) as i64).collect(),
            "<i8" => d.chunks_exact(8).map(|c| i64::from_le_bytes(c.try_into().unwrap())).collect(),
            _ => bail!("{name}: dtype {} is not an integer type this reader knows", self.descr),
        })
    }
}

/// Read the named members of an `.npz` (without the `.npy` suffix). Missing names are an error.
pub fn read(path: impl AsRef<Path>, names: &[&str]) -> Result<BTreeMap<String, NpyArray>> {
    let path = path.as_ref();
    let bytes = fs::read(path).map_err(|e| Error::new(format!("{}: {e}", path.display())))?;
    read_bytes(&bytes, names).map_err(|e| Error::new(format!("{}: {e}", path.display())))
}

fn u16_at(b: &[u8], at: usize) -> Result<usize> {
    match b.get(at..at + 2) {
        Some(s) => Ok(u16::from_le_bytes([s[0], s[1]]) as usize),
        None => bail!("zip: truncated"),
    }
}

fn u32_at(b: &[u8], at: usize) -> Result<u32> {
    match b.get(at..at + 4) {
        Some(s) => Ok(u32::from_le_bytes(s.try_into().unwrap())),
        None => bail!("zip: truncated"),
    }
}

pub fn read_bytes(bytes: &[u8], names: &[&str]) -> Result<BTreeMap<String, NpyArray>> {
    // End of central directory: 22 bytes plus a comment of up to 64 KiB, at the end.
    if bytes.len() < 22 {
        bail!("zip: too short to be an .npz");
    }
    let lo = bytes.len().saturating_sub(22 + 65_535);
    let Some(eocd) = (lo..=bytes.len().saturating_sub(22)).rev().find(|&i| bytes[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
    else {
        bail!("zip: no end of central directory (not an .npz?)")
    };
    let count = u16_at(bytes, eocd + 10)?;
    let mut at = u32_at(bytes, eocd + 16)? as usize;
    if at == 0xFFFF_FFFF || count == 0xFFFF {
        bail!("zip64 archives are not supported");
    }
    let mut out = BTreeMap::new();
    for _ in 0..count {
        if u32_at(bytes, at)? != 0x0201_4b50 {
            bail!("zip: bad central directory entry");
        }
        let method = u16_at(bytes, at + 10)?;
        let crc = u32_at(bytes, at + 16)?;
        let csize = u32_at(bytes, at + 20)? as usize;
        let usize_ = u32_at(bytes, at + 24)? as usize;
        let (nlen, xlen, clen) = (u16_at(bytes, at + 28)?, u16_at(bytes, at + 30)?, u16_at(bytes, at + 32)?);
        let local = u32_at(bytes, at + 42)? as usize;
        let Some(fname) = bytes.get(at + 46..at + 46 + nlen) else { bail!("zip: truncated") };
        let fname = String::from_utf8_lossy(fname).into_owned();
        at += 46 + nlen + xlen + clen;
        let key = fname.strip_suffix(".npy").unwrap_or(&fname);
        if !names.contains(&key) {
            continue;
        }
        if u32_at(bytes, local)? != 0x0403_4b50 {
            bail!("zip: bad local header for {fname}");
        }
        let start = local + 30 + u16_at(bytes, local + 26)? + u16_at(bytes, local + 28)?;
        let Some(raw) = bytes.get(start..start + csize) else { bail!("zip: {fname} truncated") };
        let data = match method {
            0 => raw.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, usize_)
                .map_err(|e| Error::new(format!("zip: {fname}: inflate failed: {e:?}")))?,
            m => bail!("zip: {fname}: compression method {m} not supported"),
        };
        if data.len() != usize_ || crc32(&data) != crc {
            bail!("zip: {fname}: size or CRC-32 mismatch (damaged archive)");
        }
        out.insert(key.to_string(), parse_npy(&data).map_err(|e| Error::new(format!("{fname}: {e}")))?);
    }
    if let Some(missing) = names.iter().find(|n| !out.contains_key(**n)) {
        bail!("no array {missing:?} in the archive");
    }
    Ok(out)
}

/// Parse one `.npy` file (format versions 1 to 3).
pub fn parse_npy(b: &[u8]) -> Result<NpyArray> {
    if b.len() < 10 || &b[..6] != b"\x93NUMPY" {
        bail!("not an .npy file");
    }
    let (hstart, hlen) = match b[6] {
        1 => (10, u16_at(b, 8)?),
        2 | 3 => (12, u32_at(b, 8)? as usize),
        v => bail!("npy format version {v} not supported"),
    };
    let Some(head) = b.get(hstart..hstart + hlen) else { bail!("npy header truncated") };
    let head = std::str::from_utf8(head).map_err(|_| Error::new("npy header is not text"))?;
    // {'descr': '<f4', 'fortran_order': False, 'shape': (26943,), }
    let field = |key: &str| -> Result<&str> {
        let pat = format!("'{key}':");
        let Some(i) = head.find(&pat) else { bail!("npy header has no {key}") };
        Ok(head[i + pat.len()..].trim_start())
    };
    let descr = field("descr")?;
    let descr = descr.strip_prefix('\'').and_then(|d| d.split('\'').next()).unwrap_or("");
    if field("fortran_order")?.starts_with("True") {
        bail!("Fortran-ordered arrays are not supported");
    }
    let shape_s = field("shape")?;
    let (Some(open_), Some(close)) = (shape_s.find('('), shape_s.find(')')) else { bail!("npy shape unreadable") };
    if close < open_ {
        bail!("npy shape unreadable");
    }
    let shape = shape_s[open_ + 1..close]
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<usize>().map_err(|_| Error::new(format!("npy shape {s:?}"))))
        .collect::<Result<Vec<_>>>()?;
    let item = match descr.get(2..).and_then(|s| s.parse::<usize>().ok()) {
        Some(n) if descr.starts_with(['<', '|']) => n,
        _ => bail!("dtype {descr:?} not supported (only little-endian plain numbers)"),
    };
    let Some(n) = shape.iter().try_fold(1usize, |a, &d| a.checked_mul(d)).and_then(|n| n.checked_mul(item)) else {
        bail!("npy shape {shape:?} too large")
    };
    let data = &b[hstart + hlen..];
    if data.len() != n {
        bail!("npy data is {} bytes, shape {shape:?} of {descr} needs {n}", data.len());
    }
    Ok(NpyArray { descr: descr.to_string(), shape, data: data.to_vec() })
}

/// CRC-32 (IEEE 802.3, the zip checksum).
pub fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    !data.iter().fold(!0u32, |c, &b| TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn npy_header() {
        let head = "{'descr': '<i4', 'fortran_order': False, 'shape': (3,), }";
        let mut b = b"\x93NUMPY\x01\x00".to_vec();
        let pad = (64 - (10 + head.len() + 1) % 64) % 64;
        let h = format!("{head}{}\n", " ".repeat(pad));
        b.extend_from_slice(&(h.len() as u16).to_le_bytes());
        b.extend_from_slice(h.as_bytes());
        for v in [1i32, -2, 3] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        let a = parse_npy(&b).unwrap();
        assert_eq!(a.shape, vec![3]);
        assert_eq!(a.to_i64("x").unwrap(), vec![1, -2, 3]);
        assert!(a.to_f32("x").is_err());
    }

    #[test]
    fn malformed_input_is_an_error_not_a_panic() {
        assert!(read_bytes(b"PK", &["x"]).is_err());
        assert!(read_bytes(&[0u8; 100], &["x"]).is_err());
        for head in [
            "{'descr': '<', 'fortran_order': False, 'shape': (3,), }",
            "{'descr': '<i4', 'fortran_order': False, 'shape': ), }",
        ] {
            let mut b = b"\x93NUMPY\x01\x00".to_vec();
            b.extend_from_slice(&(head.len() as u16).to_le_bytes());
            b.extend_from_slice(head.as_bytes());
            assert!(parse_npy(&b).is_err(), "{head}");
        }
    }
}
