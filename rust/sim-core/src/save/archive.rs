//! A save file (`.zsav`): named columns, compressed in blocks, each with its checksum.
//!
//! ```text
//! magic (8) | format version u32 | 0 u32 | blocks ... | index | trailer (56)
//! trailer: index offset u64, stored length u64, length u64, checksum u128, version u32, 0 u32, end magic (8)
//! ```
//!
//! It is written front to back without knowing what is to come, so a save holds one column at a
//! time in memory; the index (compressed JSON: the caller's `meta` and where each column's blocks
//! are) comes last, and a file without its end is known to be unfinished. A column that is the
//! same in the run's `base` file (the map, who people are) is not written again: the index names
//! it by its checksum, and the reader takes it from there.
//!
//! Checksums are XXH3-128 of the uncompressed bytes. They catch damage, not forgery.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use miniz_oxide::deflate::core::{self as deflate, CompressorOxide, TDEFLFlush, TDEFLStatus};
use miniz_oxide::inflate;
use serde_json::{json, Map, Value};
use xxhash_rust::xxh3::{xxh3_128, xxh3_64, Xxh3Default};

use super::error::{Kind, Result, SaveError};
use crate::fixture::{Array, Dtype};
use crate::state::codec::{Column, Source};

const MAGIC: &[u8; 8] = b"ZSAV\r\n\x1a\n";
const END: &[u8; 8] = b"ZSAVEND\n";
/// 2: columns in small blocks, each with a checksum of its own (the history's), so that a part of one
/// can be read alone.
pub const VERSION: u32 = 2;
const HEAD: u64 = 16;
const TAIL: u64 = 56;
/// Uncompressed bytes a block; what a reader or writer holds beside the column itself.
const BLOCK: usize = 1 << 20;
/// The same for a column that is read in parts: small enough to unpack for a few rows.
const FINE: usize = 1 << 16;
/// Blocks of such columns kept unpacked: the next question is mostly about what is beside the last.
/// (With 24, telling one life in a county of 57,000 unpacked the same ones over and over, for 2 s.)
const KEPT: usize = 128;
/// Deflate's fastest level: most of a county is zeros, and more effort buys 15% for 4x the time.
const LEVEL: u8 = 1;

const RAW: u8 = 0;
const DEFLATE: u8 = 1;

/// What a state is, in 32 digits: the same for two runs exactly when every column of theirs is.
/// How they were saved, when and by whom plays no part.
pub fn digest(snap: &crate::state::Snapshot) -> crate::error::Result<String> {
    let mut all = Xxh3Default::new();
    let mut out = crate::state::codec::Out::to_sink(|name, col| {
        let a = col.as_array();
        all.update(name.as_bytes());
        all.update(a.dtype().as_str().as_bytes());
        all.update(&(a.len() as u64).to_le_bytes());
        let _ = le_blocks(&Data::Values(&a), BLOCK, |b| {
            all.update(b);
            Ok(())
        });
    });
    snap.sim.encode(&mut out, "sim", &mut vec![]);
    drop(out);
    Ok(format!("{:032x}", all.digest128()))
}

fn damaged(what: impl Into<String>) -> SaveError {
    SaveError::new(Kind::Damaged, what)
}

#[derive(Debug, Clone, PartialEq)]
struct Col {
    dtype: Dtype,
    len: usize,
    sum: u128,
    /// (codec, offset, stored bytes) of each block, or None: the base has it
    blocks: Option<Vec<(u8, u64, u64)>>,
    /// of a column in small blocks, the checksum of each: it can be read in parts
    fine: Option<Vec<u64>>,
}

impl Col {
    fn nbytes(&self) -> usize {
        self.len * self.dtype.size()
    }
    fn block(&self) -> usize {
        if self.fine.is_some() {
            FINE
        } else {
            BLOCK
        }
    }
}

/// The columns a base file holds, by name: what a file written against it can leave out.
#[derive(Clone)]
pub struct Base {
    pub id: String,
    cols: Arc<BTreeMap<String, Col>>,
}

pub struct Writer<'w> {
    w: &'w mut dyn Write,
    pos: u64,
    cols: BTreeMap<String, Col>,
    base: Option<Base>,
    err: Option<SaveError>,
    pack: Packer,
}

/// What a column is made of: values, or the bytes another file kept them as.
enum Data<'a> {
    Values(&'a Array<'a>),
    Bytes(&'a [u8]),
}

/// One compressor and one block of room, used again for every block.
struct Packer {
    z: Box<CompressorOxide>,
    room: Vec<u8>,
    /// leave everything as it is: for a file that stays in memory
    plain: bool,
}

impl Packer {
    fn new() -> Packer {
        let flags = deflate::create_comp_flags_from_zip_params(LEVEL.into(), 0, 0);
        Packer { z: Box::new(CompressorOxide::new(flags)), room: vec![], plain: false }
    }

    /// The block compressed, or as it is when that makes it no smaller.
    fn pack<'a>(&'a mut self, b: &'a [u8]) -> (u8, &'a [u8]) {
        if b.len() < 64 || self.plain {
            return (RAW, b);
        }
        self.room.resize(b.len().max(self.room.len()), 0);
        self.z.reset();
        match deflate::compress(&mut self.z, b, &mut self.room[..b.len() - 1], TDEFLFlush::Finish) {
            (TDEFLStatus::Done, _, n) => (DEFLATE, &self.room[..n]),
            _ => (RAW, b),
        }
    }
}

/// Write one block; gives its entry in the index.
fn block(w: &mut dyn Write, pos: &mut u64, pack: &mut Packer, b: &[u8]) -> Result<(u8, u64, u64)> {
    let (codec, z) = pack.pack(b);
    w.write_all(z)?;
    let at = *pos;
    *pos += z.len() as u64;
    Ok((codec, at, z.len() as u64))
}

fn le_blocks(d: &Data, block: usize, mut f: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let a = match d {
        Data::Bytes(b) => return b.chunks(block).try_for_each(f),
        Data::Values(a) => a,
    };
    let step = block / a.dtype().size();
    let mut buf = Vec::with_capacity((a.len() * a.dtype().size()).min(block));
    let mut at = 0;
    while at < a.len() {
        let end = (at + step).min(a.len());
        buf.clear();
        a.write_le_range(at..end, &mut buf);
        f(&buf)?;
        at = end;
    }
    Ok(())
}

impl<'w> Writer<'w> {
    pub fn new(w: &'w mut dyn Write, base: Option<Base>) -> Result<Writer<'w>> {
        w.write_all(MAGIC)?;
        w.write_all(&VERSION.to_le_bytes())?;
        w.write_all(&[0; 4])?;
        Ok(Writer { w, pos: HEAD, cols: BTreeMap::new(), base, err: None, pack: Packer::new() })
    }

    /// Compress nothing from here on: for a file that is made to be read at once and let go.
    pub fn plain(&mut self) {
        self.pack.plain = true;
    }

    /// Write a column. An error is kept, and given by [`Writer::finish`]: the state hands its
    /// columns over through a callback that has nowhere to return one.
    pub fn put(&mut self, name: String, col: &Column) {
        self.put_array(name, &col.as_array());
    }

    pub fn put_array(&mut self, name: String, a: &Array) {
        self.put_data(name, a.dtype(), a.len(), Data::Values(a), false);
    }

    /// A column already in little-endian bytes.
    pub fn put_bytes(&mut self, name: String, dtype: Dtype, b: &[u8]) {
        self.put_data(name, dtype, b.len() / dtype.size(), Data::Bytes(b), false);
    }

    /// A column that can be read in parts ([`Reader::range`]).
    pub fn put_fine(&mut self, name: String, a: &Array) {
        self.put_data(name, a.dtype(), a.len(), Data::Values(a), true);
    }

    fn put_data(&mut self, name: String, dtype: Dtype, len: usize, d: Data, fine: bool) {
        if self.err.is_none() {
            self.err = self.try_put(name, dtype, len, &d, fine).err();
        }
    }

    fn try_put(&mut self, name: String, dtype: Dtype, len: usize, a: &Data, fine: bool) -> Result<()> {
        if self.cols.contains_key(&name) {
            return Err(SaveError::new(Kind::Refused, format!("column {name} written twice")));
        }
        let old = self.base.as_ref().and_then(|b| b.cols.get(&name));
        if let Some(old) = old.filter(|c| c.dtype == dtype && c.len == len) {
            let mut sum = Xxh3Default::new();
            le_blocks(a, BLOCK, |b| {
                sum.update(b);
                Ok(())
            })?;
            if sum.digest128() == old.sum {
                self.cols.insert(name, Col { blocks: None, ..old.clone() });
                return Ok(());
            }
        }
        let mut sum = Xxh3Default::new();
        let (mut blocks, mut sums) = (vec![], vec![]);
        le_blocks(a, if fine { FINE } else { BLOCK }, |b| {
            sum.update(b);
            if fine {
                sums.push(xxh3_64(b));
            }
            blocks.push(block(self.w, &mut self.pos, &mut self.pack, b)?);
            Ok(())
        })?;
        let col = Col { dtype, len, sum: sum.digest128(), blocks: Some(blocks), fine: fine.then_some(sums) };
        self.cols.insert(name, col);
        Ok(())
    }

    /// A column of bytes handed over piece by piece, of any size, and never held whole. It can be
    /// read in parts.
    pub fn put_pieces(
        &mut self,
        name: &str,
        fill: impl FnOnce(&mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()>,
    ) -> Result<()> {
        if self.cols.contains_key(name) {
            return Err(SaveError::new(Kind::Refused, format!("column {name} written twice")));
        }
        let (mut sum, mut len, mut blocks) = (Xxh3Default::new(), 0, vec![]);
        let mut sums = vec![];
        let mut held = Vec::with_capacity(FINE);
        fill(&mut |mut piece| {
            sum.update(piece);
            len += piece.len();
            while !piece.is_empty() {
                let (now, rest) = piece.split_at(piece.len().min(FINE - held.len()));
                held.extend_from_slice(now);
                piece = rest;
                if held.len() == FINE {
                    sums.push(xxh3_64(&held));
                    blocks.push(block(self.w, &mut self.pos, &mut self.pack, &held)?);
                    held.clear();
                }
            }
            Ok(())
        })?;
        if !held.is_empty() {
            sums.push(xxh3_64(&held));
            blocks.push(block(self.w, &mut self.pos, &mut self.pack, &held)?);
        }
        let col = Col { dtype: Dtype::U8, len, sum: sum.digest128(), blocks: Some(blocks), fine: Some(sums) };
        self.cols.insert(name.to_string(), col);
        Ok(())
    }

    /// Write the index with the caller's `meta`; gives the file's id (its index's checksum) and size.
    pub fn finish(self, meta: Value) -> Result<(String, u64)> {
        if let Some(e) = self.err {
            return Err(e);
        }
        let cols: Map<String, Value> = self
            .cols
            .iter()
            .map(|(k, c)| {
                let mut v = vec![json!(c.dtype.as_str()), json!(c.len), json!(format!("{:032x}", c.sum))];
                v.extend(c.blocks.as_ref().map(|b| json!(b)));
                v.extend(c.fine.as_ref().map(|s| json!(s)));
                (k.clone(), Value::Array(v))
            })
            .collect();
        let index = serde_json::to_vec(&json!({
            "meta": meta,
            "base": self.base.map(|b| b.id),
            "columns": cols,
        }))
        .expect("JSON");
        let sum = xxh3_128(&index);
        let z = miniz_oxide::deflate::compress_to_vec(&index, LEVEL);
        self.w.write_all(&z)?;
        for n in [self.pos, z.len() as u64, index.len() as u64] {
            self.w.write_all(&n.to_le_bytes())?;
        }
        self.w.write_all(&sum.to_le_bytes())?;
        self.w.write_all(&VERSION.to_le_bytes())?;
        self.w.write_all(&[0; 4])?;
        self.w.write_all(END)?;
        Ok((format!("{sum:032x}"), self.pos + z.len() as u64 + TAIL))
    }
}

/// Where a file's bytes are: on disk, or in memory.
trait Bytes: Read + Seek + Send {}
impl<T: Read + Seek + Send> Bytes for T {}

/// A block kept unpacked: which column's, which of its blocks.
type Kept = (String, usize, Arc<Vec<u8>>);

/// A save file, open: the index in memory, the columns read (and checked) when asked for.
pub struct Reader {
    pub path: PathBuf,
    /// The index's checksum, which covers every column's: what this file is.
    pub id: String,
    pub meta: Value,
    pub size: u64,
    /// The id of the base file some columns are in.
    pub base_id: Option<String>,
    file: Mutex<Box<dyn Bytes>>,
    kept: Mutex<Vec<Kept>>,
    cols: Arc<BTreeMap<String, Col>>,
    base: Option<Arc<Reader>>,
}

impl Reader {
    pub fn open(path: &Path) -> Result<Reader> {
        let file = File::open(path).map_err(|e| SaveError::from(e).at(path))?;
        let size = file.metadata()?.len();
        Reader::open_(path, Box::new(file), size).map_err(|e| e.at(path))
    }

    /// A file that is only in memory; `name` is what errors call it.
    pub fn of(name: &str, bytes: Vec<u8>) -> Result<Reader> {
        let size = bytes.len() as u64;
        Reader::open_(Path::new(name), Box::new(std::io::Cursor::new(bytes)), size).map_err(|e| e.at(Path::new(name)))
    }

    fn open_(path: &Path, mut file: Box<dyn Bytes>, size: u64) -> Result<Reader> {
        let mut head = [0u8; HEAD as usize];
        let n = read_up_to(&mut *file, &mut head)?;
        if n < 8 && MAGIC.starts_with(&head[..n]) {
            return Err(SaveError::new(Kind::Incomplete, "the file stops at its start"));
        }
        if &head[..8] != MAGIC {
            return Err(SaveError::new(Kind::NotASave, "not a .zsav file"));
        }
        if size < HEAD + TAIL {
            return Err(SaveError::new(Kind::Incomplete, "the file stops at its start"));
        }
        let v = u32::from_le_bytes(head[8..12].try_into().unwrap());
        let mut t = [0u8; TAIL as usize];
        file.seek(SeekFrom::Start(size - TAIL))?;
        file.read_exact(&mut t)?;
        if &t[48..] != END {
            return Err(SaveError::new(Kind::Incomplete, "the end of the file is missing"));
        }
        // said twice, so that one wrong bit does not make a damaged save look like a newer one
        if v != u32::from_le_bytes(t[40..44].try_into().unwrap()) {
            return Err(damaged("its start and its end name different formats"));
        }
        if v > VERSION {
            return Err(SaveError::new(Kind::Newer, format!("save format {v}; this engine reads up to {VERSION}")));
        }
        let u = |a: usize| u64::from_le_bytes(t[a..a + 8].try_into().unwrap());
        let (at, zlen, len) = (u(0), u(8), u(16));
        let sum = u128::from_le_bytes(t[24..40].try_into().unwrap());
        if at.checked_add(zlen).and_then(|x| x.checked_add(TAIL)) != Some(size) || len / 1100 > zlen {
            return Err(damaged("its index is not where its end says"));
        }
        let mut z = vec![0u8; zlen as usize];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut z)?;
        let raw = inflate::decompress_to_vec_with_limit(&z, len as usize)
            .map_err(|_| damaged("its index does not decompress"))?;
        if raw.len() as u64 != len || xxh3_128(&raw) != sum {
            return Err(damaged("its index does not match its checksum"));
        }
        let mut v: Value = serde_json::from_slice(&raw).map_err(|e| damaged(format!("index: {e}")))?;
        let cols = columns(&v, at)?;
        let base_id = v["base"].as_str().map(str::to_string);
        if base_id.is_none() && cols.values().any(|c| c.blocks.is_none()) {
            return Err(damaged("columns left to a base file it does not name"));
        }
        Ok(Reader {
            path: path.to_path_buf(),
            id: format!("{sum:032x}"),
            meta: v["meta"].take(),
            size,
            base_id,
            file: Mutex::new(file),
            kept: Mutex::new(vec![]),
            cols: Arc::new(cols),
            base: None,
        })
    }

    /// Take the columns this file leaves out from `base`, which must be the file it was written
    /// against.
    pub fn with_base(mut self, base: &Arc<Reader>) -> Result<Reader> {
        if self.base_id.as_deref().is_some_and(|b| b != base.id) {
            return Err(SaveError::new(Kind::Damaged, "belongs to another run").at(&self.path));
        }
        self.base = Some(base.clone());
        Ok(self)
    }

    /// What a file written against this one can leave out.
    pub fn as_base(&self) -> Base {
        Base { id: self.id.clone(), cols: self.cols.clone() }
    }

    fn read(&self, name: &str) -> Result<(Dtype, Vec<u8>)> {
        let c = self.cols.get(name).ok_or_else(|| damaged(format!("no column {name}")).at(&self.path))?;
        let mut out = Vec::with_capacity(c.nbytes());
        self.pieces(name, |b| {
            out.extend_from_slice(b);
            Ok(())
        })?;
        Ok((c.dtype, out))
    }

    /// Hand over a column's bytes a block at a time. Its checksum is known to be right only when
    /// this comes back without an error: until then nothing may be done that cannot be undone.
    pub fn pieces(&self, name: &str, mut f: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
        let bad = |what: &str| damaged(format!("column {name} {what}")).at(&self.path);
        let c = self.cols.get(name).ok_or_else(|| bad("is missing"))?;
        let Some(blocks) = &c.blocks else {
            let base = self.base.as_ref().ok_or_else(|| bad("is in the run's base file, which is not open"))?;
            match base.cols.get(name) {
                Some(b) if b.sum == c.sum && b.dtype == c.dtype && b.len == c.len => {}
                _ => return Err(bad("is not in the base file as it was")),
            }
            return base.pieces(name, f);
        };
        let total = c.nbytes();
        let mut sum = Xxh3Default::new();
        let mut room = vec![0u8; total.min(c.block())];
        let mut z = vec![];
        let mut file = self.file.lock().expect("no reader panics while reading");
        for (k, &b) in blocks.iter().enumerate() {
            let room = &mut room[..(total - k * c.block()).min(c.block())];
            if !unpack(&mut **file, b, &mut z, room)? {
                return Err(bad("has a block that does not decompress"));
            }
            sum.update(room);
            f(room)?;
        }
        if sum.digest128() != c.sum {
            return Err(bad("does not match its checksum"));
        }
        Ok(())
    }

    /// Bytes `at` of a column in small blocks, unpacking and checking only the blocks they are in.
    pub fn range(&self, name: &str, at: std::ops::Range<usize>) -> Result<Vec<u8>> {
        let bad = |what: &str| damaged(format!("column {name} {what}")).at(&self.path);
        let c = self.cols.get(name).ok_or_else(|| bad("is missing"))?;
        let (Some(blocks), Some(sums)) = (&c.blocks, &c.fine) else { return Err(bad("cannot be read in parts")) };
        if at.start > at.end || at.end > c.nbytes() {
            return Err(bad("is shorter than what is asked of it"));
        }
        let mut out = Vec::with_capacity(at.len());
        let mut kept = self.kept.lock().expect("no reader panics while reading");
        for k in at.start / FINE..at.end.div_ceil(FINE) {
            let b = match kept.iter().position(|x| x.1 == k && x.0 == name) {
                Some(i) => {
                    let x = kept.remove(i);
                    kept.push(x);
                    kept[kept.len() - 1].2.clone()
                }
                None => {
                    let mut room = vec![0u8; (c.nbytes() - k * FINE).min(FINE)];
                    let mut file = self.file.lock().expect("no reader panics while reading");
                    if !unpack(&mut **file, blocks[k], &mut vec![], &mut room)? {
                        return Err(bad("has a block that does not decompress"));
                    }
                    if xxh3_64(&room) != sums[k] {
                        return Err(bad("does not match its checksum"));
                    }
                    if kept.len() == KEPT {
                        kept.remove(0);
                    }
                    let b = Arc::new(room);
                    kept.push((name.to_string(), k, b.clone()));
                    b
                }
            };
            let from = at.start.saturating_sub(k * FINE);
            out.extend_from_slice(&b[from..(at.end - k * FINE).min(b.len())]);
        }
        Ok(out)
    }

    /// A column's length, if the file has it.
    pub fn len_of(&self, name: &str) -> Option<usize> {
        self.cols.get(name).map(|c| c.len)
    }

    /// A column of bytes.
    pub fn bytes(&self, name: &str) -> Result<Vec<u8>> {
        match self.read(name)? {
            (Dtype::U8, b) => Ok(b),
            (d, _) => Err(damaged(format!("column {name} is {}, not bytes", d.as_str())).at(&self.path)),
        }
    }

    /// Read everything once and check it.
    pub fn verify(&self) -> Result<()> {
        self.cols.keys().try_for_each(|n| self.pieces(n, |_| Ok(())))
    }

    /// [`Reader::verify`], but only what is in this file and not in the base.
    pub fn verify_own(&self) -> Result<()> {
        let own = self.cols.iter().filter(|c| c.1.blocks.is_some());
        own.map(|c| c.0).try_for_each(|n| self.pieces(n, |_| Ok(())))
    }

    /// (columns, of them left to the base, bytes uncompressed, of them left to the base)
    pub fn tally(&self) -> (usize, usize, usize, usize) {
        let base = self.cols.values().filter(|c| c.blocks.is_none());
        let all = self.cols.values().map(Col::nbytes).sum();
        (self.cols.len(), base.clone().count(), all, base.map(Col::nbytes).sum())
    }
}

/// Read one block into `room` (as long as it is unpacked); false if it cannot be.
fn unpack(f: &mut dyn Bytes, (codec, at, n): (u8, u64, u64), z: &mut Vec<u8>, room: &mut [u8]) -> Result<bool> {
    z.resize(n as usize, 0);
    f.seek(SeekFrom::Start(at))?;
    f.read_exact(z)?;
    Ok(match codec {
        RAW if z.len() == room.len() => {
            room.copy_from_slice(z);
            true
        }
        DEFLATE => {
            let n = inflate::decompress_slice_iter_to_slice(room, std::iter::once(z.as_slice()), false, true);
            n == Ok(room.len())
        }
        _ => false,
    })
}

fn read_up_to(f: &mut dyn Bytes, b: &mut [u8]) -> Result<usize> {
    let mut n = 0;
    while n < b.len() {
        match f.read(&mut b[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// The index's columns, each block inside the file and every size as it must be.
fn columns(v: &Value, end: u64) -> Result<BTreeMap<String, Col>> {
    let list = v["columns"].as_object().ok_or_else(|| damaged("index without columns"))?;
    let mut cols = BTreeMap::new();
    for (name, e) in list {
        let bad = || damaged(format!("index: column {name} is malformed"));
        let dtype = Dtype::parse(e[0].as_str().ok_or_else(bad)?).map_err(|_| bad())?;
        let len = e[1].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(bad)?;
        let nbytes = len.checked_mul(dtype.size()).ok_or_else(bad)?;
        let sum = e[2].as_str().and_then(|s| u128::from_str_radix(s, 16).ok()).ok_or_else(bad)?;
        let fine: Option<Vec<u64>> = match e.get(4) {
            None => None,
            Some(s) => Some(serde_json::from_value(s.clone()).map_err(|_| bad())?),
        };
        let block = if fine.is_some() { FINE } else { BLOCK };
        let blocks = match e.get(3) {
            None => None,
            Some(b) => {
                let b: Vec<(u8, u64, u64)> = serde_json::from_value(b.clone()).map_err(|_| bad())?;
                let inside = |&(_, at, n): &(u8, u64, u64)| at >= HEAD && at.checked_add(n).is_some_and(|x| x <= end);
                if b.len() != nbytes.div_ceil(block) || !b.iter().all(inside) {
                    return Err(bad());
                }
                Some(b)
            }
        };
        if fine.as_ref().is_some_and(|s| blocks.as_ref().map(Vec::len) != Some(s.len())) {
            return Err(bad());
        }
        cols.insert(name.clone(), Col { dtype, len, sum, blocks, fine });
    }
    Ok(cols)
}

impl Source for Reader {
    fn has(&self, name: &str) -> bool {
        self.cols.contains_key(name)
    }
    fn column(&self, name: &str) -> crate::error::Result<(Dtype, Cow<'_, [u8]>)> {
        let (d, b) = self.read(name)?;
        Ok((d, Cow::Owned(b)))
    }
    fn names(&self) -> Vec<String> {
        self.cols.keys().cloned().collect()
    }
}
