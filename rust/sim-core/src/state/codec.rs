//! The tickzero column codec: how a typed value becomes flat arrays and back.
//!
//! The layout is in docs/phase3-fixture-format.md ("Schema `tickzero`"), the
//! grammar of the types in `tools/phase3/tickzero.py`. Every value type implements [`Codec`]: decode `n` items stored under a
//! column path, or encode items under it. Containers encode all their items' children together, so a
//! column holds the values of every item at that position.

use std::borrow::Cow;
use std::collections::{BTreeSet, VecDeque};

use crate::bail;
use crate::error::Result;
use crate::fixture::{Array, Dtype, Fixture};

/// Where columns come from: a fixture held in memory, or a save read from disk a column at a time.
pub trait Source {
    fn has(&self, name: &str) -> bool;
    /// A column's dtype and raw little-endian bytes.
    fn column(&self, name: &str) -> Result<(Dtype, Cow<'_, [u8]>)>;
    fn names(&self) -> Vec<String>;
}

impl Source for Fixture {
    fn has(&self, name: &str) -> bool {
        Fixture::has(self, name)
    }
    fn column(&self, name: &str) -> Result<(Dtype, Cow<'_, [u8]>)> {
        Fixture::column(self, name).map(|(d, b)| (d, Cow::Borrowed(b)))
    }
    fn names(&self) -> Vec<String> {
        Fixture::names(self).map(str::to_string).collect()
    }
}

/// The columns of a snapshot, handed out by name; each must be read exactly once.
pub struct Cols<'a> {
    fx: &'a dyn Source,
    used: BTreeSet<String>,
    /// (logical prefix, stored prefix): a column asked for under the first is read from the
    /// second (a second copy of a structure stored under its own prefix)
    alias: Vec<(String, String)>,
}

impl<'a> Cols<'a> {
    pub fn new(fx: &'a dyn Source) -> Self {
        Cols { fx, used: BTreeSet::new(), alias: vec![] }
    }

    /// Read columns asked for under each logical prefix from its stored prefix instead.
    pub fn with_alias(fx: &'a dyn Source, alias: &[(&str, &str)]) -> Self {
        Cols { fx, used: BTreeSet::new(), alias: alias.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
    }

    /// The values of one column, checked for dtype and (when given) length.
    pub fn take<T: Prim>(&mut self, name: &str, n: Option<usize>) -> Result<Vec<T>> {
        let stored = self
            .alias
            .iter()
            .find_map(|(a, b)| name.strip_prefix(a.as_str()).map(|rest| format!("{b}{rest}")))
            .unwrap_or_else(|| name.to_string());
        let name = stored.as_str();
        if !self.fx.has(name) {
            bail!("missing column {name}");
        }
        let (dt, raw) = self.fx.column(name)?;
        if !self.used.insert(name.to_string()) {
            bail!("column {name} read twice");
        }
        if dt != T::DT {
            bail!("column {name}: dtype {}, expected {}", dt.as_str(), T::DT.as_str());
        }
        let len = raw.len() / T::DT.size();
        if let Some(n) = n {
            if len != n {
                bail!("column {name}: {len} values, expected {n}");
            }
        }
        let mut v = Vec::with_capacity(len);
        for b in raw.chunks_exact(T::DT.size()) {
            v.push(T::from_le(b, name)?);
        }
        Ok(v)
    }

    /// Offsets of n variable-length items: n + 1 values from 0, never decreasing.
    pub fn offsets(&mut self, name: &str, n: usize) -> Result<Vec<usize>> {
        let o: Vec<i64> = self.take(name, Some(n + 1))?;
        if o[0] != 0 || o.windows(2).any(|w| w[1] < w[0]) {
            bail!("column {name}: offsets must start at 0 and never decrease");
        }
        Ok(o.into_iter().map(|x| x as usize).collect())
    }

    /// Columns present in the file that no field read.
    pub fn unused(&self) -> Vec<String> {
        self.fx.names().into_iter().filter(|n| !self.used.contains(n)).collect()
    }
}

/// An owned column to write.
pub enum Column {
    B1(Vec<bool>),
    I8(Vec<i8>),
    I16(Vec<i16>),
    I32(Vec<i32>),
    I64(Vec<i64>),
    U8(Vec<u8>),
    U16(Vec<u16>),
    U32(Vec<u32>),
    U64(Vec<u64>),
    F32(Vec<f32>),
    F64(Vec<f64>),
}

impl Column {
    pub fn as_array(&self) -> Array<'_> {
        match self {
            Column::B1(v) => Array::B1(v),
            Column::I8(v) => Array::I8(v),
            Column::I16(v) => Array::I16(v),
            Column::I32(v) => Array::I32(v),
            Column::I64(v) => Array::I64(v),
            Column::U8(v) => Array::U8(v),
            Column::U16(v) => Array::U16(v),
            Column::U32(v) => Array::U32(v),
            Column::U64(v) => Array::U64(v),
            Column::F32(v) => Array::F32(v),
            Column::F64(v) => Array::F64(v),
        }
    }
}

/// The columns being written, in the order they were made: kept in `cols`, or handed one at a
/// time to a sink, so that a save never holds a second copy of the whole state.
#[derive(Default)]
pub struct Out<'s> {
    pub cols: Vec<(String, Column)>,
    #[allow(clippy::type_complexity)]
    sink: Option<Box<dyn FnMut(String, Column) + 's>>,
}

impl<'s> Out<'s> {
    /// Hand each column to `sink` as soon as it is made, and keep none.
    pub fn to_sink(sink: impl FnMut(String, Column) + 's) -> Out<'s> {
        Out { cols: vec![], sink: Some(Box::new(sink)) }
    }

    pub fn put<T: Prim>(&mut self, name: String, v: Vec<T>) {
        match &mut self.sink {
            Some(f) => f(name, T::column(v)),
            None => self.cols.push((name, T::column(v))),
        }
    }

    fn offsets(&mut self, name: String, lens: impl Iterator<Item = usize>) {
        let mut o = vec![0i64];
        for l in lens {
            o.push(o[o.len() - 1] + l as i64);
        }
        self.put(name, o);
    }
}

/// A fixed-width value a column holds.
pub trait Prim: Copy + Sized {
    const DT: Dtype;
    fn from_le(b: &[u8], col: &str) -> Result<Self>;
    fn column(v: Vec<Self>) -> Column;
    /// As an id, for reference checks (None for floats).
    fn as_id(self) -> Option<i64>;
}

macro_rules! prim {
    ($t:ty, $dt:ident, $col:ident, $id:expr) => {
        impl Prim for $t {
            const DT: Dtype = Dtype::$dt;
            fn from_le(b: &[u8], _col: &str) -> Result<Self> {
                Ok(<$t>::from_le_bytes(b.try_into().unwrap()))
            }
            fn column(v: Vec<Self>) -> Column {
                Column::$col(v)
            }
            #[allow(clippy::redundant_closure_call)]
            fn as_id(self) -> Option<i64> {
                ($id)(self)
            }
        }
    };
}
prim!(i8, I8, I8, |x: i8| Some(i64::from(x)));
prim!(i16, I16, I16, |x: i16| Some(i64::from(x)));
prim!(i32, I32, I32, |x: i32| Some(i64::from(x)));
prim!(i64, I64, I64, Some);
prim!(u8, U8, U8, |x: u8| Some(i64::from(x)));
prim!(u16, U16, U16, |x: u16| Some(i64::from(x)));
prim!(u32, U32, U32, |x: u32| Some(i64::from(x)));
prim!(u64, U64, U64, |x: u64| i64::try_from(x).ok());
prim!(f32, F32, F32, |_| None);
prim!(f64, F64, F64, |_| None);

impl Prim for bool {
    const DT: Dtype = Dtype::B1;
    fn from_le(b: &[u8], col: &str) -> Result<Self> {
        match b[0] {
            0 => Ok(false),
            1 => Ok(true),
            x => bail!("column {col}: a boolean that is {x}, not 0 or 1"),
        }
    }
    fn column(v: Vec<Self>) -> Column {
        Column::B1(v)
    }
    fn as_id(self) -> Option<i64> {
        None
    }
}

/// A value kept in a snapshot.
pub trait Codec: Sized {
    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>>;
    fn encode(items: &[&Self], o: &mut Out, p: &str);
}

macro_rules! scalar_codec {
    ($($t:ty),*) => {$(
        impl Codec for $t {
            fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {
                c.take(&format!("{p}#v"), Some(n))
            }
            fn encode(items: &[&Self], o: &mut Out, p: &str) {
                o.put(format!("{p}#v"), items.iter().map(|&&x| x).collect::<Vec<$t>>());
            }
        }
    )*};
}
scalar_codec!(bool, i8, i16, i32, i64, u8, u16, u32, u64, f32, f64);

impl Codec for String {
    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {
        let o = c.offsets(&format!("{p}#o"), n)?;
        let b: Vec<u8> = c.take(&format!("{p}#b"), Some(o[n]))?;
        o.windows(2)
            .map(|w| {
                String::from_utf8(b[w[0]..w[1]].to_vec())
                    .map_err(|e| crate::Error::new(format!("{p}: invalid UTF-8 ({e})")))
            })
            .collect()
    }
    fn encode(items: &[&Self], o: &mut Out, p: &str) {
        o.offsets(format!("{p}#o"), items.iter().map(|s| s.len()));
        o.put(format!("{p}#b"), items.iter().flat_map(|s| s.bytes()).collect::<Vec<u8>>());
    }
}

/// The run's config, as the canonical JSON text Python wrote (kept verbatim; parsed to check it).
#[derive(Debug, Clone, PartialEq)]
pub struct Cfg(pub String);

impl Codec for Cfg {
    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {
        String::decode(c, p, n)?
            .into_iter()
            .map(|s| match serde_json::from_str::<serde_json::Value>(&s) {
                Ok(_) => Ok(Cfg(s)),
                Err(e) => bail!("{p}: config is not JSON ({e})"),
            })
            .collect()
    }
    fn encode(items: &[&Self], o: &mut Out, p: &str) {
        String::encode(&items.iter().map(|c| &c.0).collect::<Vec<_>>(), o, p);
    }
}

/// A numpy PCG64 generator's position: where its stream is, exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pcg64 {
    pub state: u128,
    pub inc: u128,
    pub has_uint32: bool,
    pub uinteger: u32,
}

impl Codec for Pcg64 {
    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {
        let v: Vec<u64> = c.take(&format!("{p}#v"), Some(n * 6))?;
        v.chunks_exact(6)
            .map(|r| {
                if r[4] > 1 || r[5] > u64::from(u32::MAX) || r[3] & 1 == 0 {
                    bail!("{p}: not a PCG64 state (has_uint32 {}, uinteger {}, inc odd {})", r[4], r[5], r[3] & 1);
                }
                Ok(Pcg64 {
                    state: (u128::from(r[0]) << 64) | u128::from(r[1]),
                    inc: (u128::from(r[2]) << 64) | u128::from(r[3]),
                    has_uint32: r[4] == 1,
                    uinteger: r[5] as u32,
                })
            })
            .collect()
    }
    fn encode(items: &[&Self], o: &mut Out, p: &str) {
        let mut v = Vec::with_capacity(items.len() * 6);
        for g in items {
            v.extend([
                (g.state >> 64) as u64,
                g.state as u64,
                (g.inc >> 64) as u64,
                g.inc as u64,
                u64::from(g.has_uint32),
                u64::from(g.uinteger),
            ]);
        }
        o.put(format!("{p}#v"), v);
    }
}

/// A numpy array of rank R: its extents and its values in C order.
#[derive(Debug, Clone, PartialEq)]
pub struct Nd<T, const R: usize> {
    pub shape: [usize; R],
    pub data: Vec<T>,
}

impl<T: Prim, const R: usize> Codec for Nd<T, R> {
    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {
        let s: Vec<i64> = c.take(&format!("{p}#s"), Some(n * R))?;
        if s.iter().any(|&d| d < 0) {
            bail!("{p}: negative array extent");
        }
        let mut shapes = Vec::with_capacity(n);
        let mut total = 0usize;
        for i in 0..n {
            let mut sh = [0usize; R];
            for (k, d) in sh.iter_mut().enumerate() {
                *d = s[i * R + k] as usize;
            }
            let size = sh.iter().try_fold(1usize, |a, &d| a.checked_mul(d));
            let Some(size) = size.and_then(|z| total.checked_add(z).map(|t| (z, t))) else {
                bail!("{p}: array extents overflow")
            };
            total = size.1;
            shapes.push((sh, size.0));
        }
        let v: Vec<T> = c.take(&format!("{p}#v"), Some(total))?;
        let mut pos = 0;
        Ok(shapes
            .into_iter()
            .map(|(shape, k)| {
                let data = v[pos..pos + k].to_vec();
                pos += k;
                Nd { shape, data }
            })
            .collect())
    }
    fn encode(items: &[&Self], o: &mut Out, p: &str) {
        o.put(format!("{p}#s"), items.iter().flat_map(|a| a.shape.iter().map(|&d| d as i64)).collect::<Vec<i64>>());
        o.put(format!("{p}#v"), items.iter().flat_map(|a| a.data.iter().copied()).collect::<Vec<T>>());
    }
}

/// A Python `array.array` (`arr<i>` as i32, `arr<d>` as f64).
#[derive(Debug, Clone, PartialEq)]
pub struct PyArr<T>(pub Vec<T>);

impl<T: Prim> Codec for PyArr<T> {
    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {
        let o = c.offsets(&format!("{p}#o"), n)?;
        let v: Vec<T> = c.take(&format!("{p}#v"), Some(o[n]))?;
        Ok(o.windows(2).map(|w| PyArr(v[w[0]..w[1]].to_vec())).collect())
    }
    fn encode(items: &[&Self], o: &mut Out, p: &str) {
        o.offsets(format!("{p}#o"), items.iter().map(|a| a.0.len()));
        o.put(format!("{p}#v"), items.iter().flat_map(|a| a.0.iter().copied()).collect::<Vec<T>>());
    }
}

impl<T: Codec> Codec for Option<T> {
    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {
        let m: Vec<bool> = c.take(&format!("{p}#m"), Some(n))?;
        let k = m.iter().filter(|&&x| x).count();
        let mut inner = T::decode(c, &format!("{p}?"), k)?.into_iter();
        Ok(m.into_iter().map(|x| if x { inner.next() } else { None }).collect())
    }
    fn encode(items: &[&Self], o: &mut Out, p: &str) {
        o.put(format!("{p}#m"), items.iter().map(|x| x.is_some()).collect::<Vec<bool>>());
        let present: Vec<&T> = items.iter().filter_map(|x| x.as_ref()).collect();
        T::encode(&present, o, &format!("{p}?"));
    }
}

fn decode_seqs<T: Codec>(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Vec<T>>> {
    let o = c.offsets(&format!("{p}#o"), n)?;
    let mut flat = T::decode(c, &format!("{p}[]"), o[n])?.into_iter();
    Ok(o.windows(2).map(|w| flat.by_ref().take(w[1] - w[0]).collect()).collect())
}

fn encode_seqs<'a, T: Codec + 'a>(seqs: impl Iterator<Item = &'a [T]> + Clone, o: &mut Out, p: &str) {
    o.offsets(format!("{p}#o"), seqs.clone().map(<[T]>::len));
    let flat: Vec<&T> = seqs.flat_map(|s| s.iter()).collect();
    T::encode(&flat, o, &format!("{p}[]"));
}

/// `list<T>` and `vtuple<T>`.
impl<T: Codec> Codec for Vec<T> {
    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {
        decode_seqs(c, p, n)
    }
    fn encode(items: &[&Self], o: &mut Out, p: &str) {
        encode_seqs(items.iter().map(|v| v.as_slice()), o, p);
    }
}

/// `deque<T>`.
impl<T: Codec> Codec for VecDeque<T> {
    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {
        Ok(decode_seqs(c, p, n)?.into_iter().map(VecDeque::from).collect())
    }
    fn encode(items: &[&Self], o: &mut Out, p: &str) {
        let v: Vec<Vec<&T>> = items.iter().map(|d| d.iter().collect()).collect();
        o.offsets(format!("{p}#o"), v.iter().map(Vec::len));
        let flat: Vec<&T> = v.into_iter().flatten().collect();
        T::encode(&flat, o, &format!("{p}[]"));
    }
}

/// `set<T>`: the members in the canonical order Python stored them in (a set's order is not state).
#[derive(Debug, Clone, PartialEq)]
pub struct Set<T>(pub Vec<T>);

impl<T: Codec> Codec for Set<T> {
    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {
        Ok(decode_seqs(c, p, n)?.into_iter().map(Set).collect())
    }
    fn encode(items: &[&Self], o: &mut Out, p: &str) {
        encode_seqs(items.iter().map(|v| v.0.as_slice()), o, p);
    }
}

/// `dict<K,V>` and `odict<K,V>`: entries in insertion order (the engine's order matters).
#[derive(Debug, Clone, PartialEq)]
pub struct Dict<K, V>(pub Vec<(K, V)>);

impl<K: Codec, V: Codec> Codec for Dict<K, V> {
    fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {
        let o = c.offsets(&format!("{p}#o"), n)?;
        let mut ks = K::decode(c, &format!("{p}<k>"), o[n])?.into_iter();
        let mut vs = V::decode(c, &format!("{p}<v>"), o[n])?.into_iter();
        Ok(o.windows(2).map(|w| Dict(ks.by_ref().zip(vs.by_ref()).take(w[1] - w[0]).collect())).collect())
    }
    fn encode(items: &[&Self], o: &mut Out, p: &str) {
        o.offsets(format!("{p}#o"), items.iter().map(|d| d.0.len()));
        let ks: Vec<&K> = items.iter().flat_map(|d| d.0.iter().map(|(k, _)| k)).collect();
        let vs: Vec<&V> = items.iter().flat_map(|d| d.0.iter().map(|(_, v)| v)).collect();
        K::encode(&ks, o, &format!("{p}<k>"));
        V::encode(&vs, o, &format!("{p}<v>"));
    }
}

macro_rules! tuple_codec {
    ($($i:tt $t:ident),+) => {
        impl<$($t: Codec),+> Codec for ($($t,)+) {
            fn decode(c: &mut Cols, p: &str, n: usize) -> Result<Vec<Self>> {
                $(let mut $t = $t::decode(c, &format!("{p}[{}]", $i), n)?.into_iter();)+
                Ok((0..n).map(|_| ($($t.next().unwrap(),)+)).collect())
            }
            fn encode(items: &[&Self], o: &mut Out, p: &str) {
                $($t::encode(&items.iter().map(|x| &x.$i).collect::<Vec<_>>(), o, &format!("{p}[{}]", $i));)+
            }
        }
    };
}
#[allow(non_snake_case)]
mod tuples {
    use super::*;
    tuple_codec!(0 A);
    tuple_codec!(0 A, 1 B);
    tuple_codec!(0 A, 1 B, 2 C);
    tuple_codec!(0 A, 1 B, 2 C, 3 D);
    tuple_codec!(0 A, 1 B, 2 C, 3 D, 4 E);
    tuple_codec!(0 A, 1 B, 2 C, 3 D, 4 E, 5 F);
    tuple_codec!(0 A, 1 B, 2 C, 3 D, 4 E, 5 F, 6 G);
}

/// Decode a struct key's values: all n, or (optional key) the present ones with their presence.
pub fn decode_key<T: Codec>(c: &mut Cols, p: &str, key: &str, n: usize, optional: bool) -> Result<Vec<Option<T>>> {
    let at = format!("{p}{{{key}}}");
    if !optional {
        return Ok(T::decode(c, &at, n)?.into_iter().map(Some).collect());
    }
    let has: Vec<bool> = c.take(&format!("{at}#p"), Some(n))?;
    let mut v = T::decode(c, &at, has.iter().filter(|&&x| x).count())?.into_iter();
    Ok(has.into_iter().map(|h| if h { v.next() } else { None }).collect())
}

/// Encode a struct key: every item's value, or (optional key) presence plus the present values.
pub fn encode_key<T: Codec>(vals: Vec<Option<&T>>, o: &mut Out, p: &str, key: &str, optional: bool) {
    let at = format!("{p}{{{key}}}");
    if optional {
        o.put(format!("{at}#p"), vals.iter().map(Option::is_some).collect::<Vec<bool>>());
    }
    let present: Vec<&T> = vals.into_iter().flatten().collect();
    T::encode(&present, o, &at);
}

/// Union tags: which variant each item is.
pub fn decode_tags(c: &mut Cols, p: &str, n: usize, variants: u8) -> Result<Vec<u8>> {
    let t: Vec<u8> = c.take(&format!("{p}#t"), Some(n))?;
    if t.iter().any(|&x| x >= variants) {
        bail!("{p}: union tag out of range");
    }
    Ok(t)
}

// ============================================================================ rule checks

/// Something with extents to check against the inventory's shape column.
pub trait Extents {
    fn extents(&self) -> Vec<usize>;
}

impl<T, const R: usize> Extents for Nd<T, R> {
    fn extents(&self) -> Vec<usize> {
        self.shape.to_vec()
    }
}

impl<T> Extents for Vec<T> {
    fn extents(&self) -> Vec<usize> {
        vec![self.len()]
    }
}

impl<T: Extents> Extents for Option<T> {
    fn extents(&self) -> Vec<usize> {
        self.as_ref().map(Extents::extents).unwrap_or_default()
    }
}

/// Every id a value holds, for the inventory's ref column.
pub trait Ids {
    fn ids(&self, out: &mut Vec<i64>);
}

impl Ids for i64 {
    fn ids(&self, out: &mut Vec<i64>) {
        out.push(*self);
    }
}

impl<T: Prim, const R: usize> Ids for Nd<T, R> {
    fn ids(&self, out: &mut Vec<i64>) {
        out.extend(self.data.iter().filter_map(|x| x.as_id()));
    }
}

impl<T: Ids> Ids for Vec<T> {
    fn ids(&self, out: &mut Vec<i64>) {
        self.iter().for_each(|x| x.ids(out));
    }
}

impl<T: Ids> Ids for Set<T> {
    fn ids(&self, out: &mut Vec<i64>) {
        self.0.iter().for_each(|x| x.ids(out));
    }
}

impl<T: Ids> Ids for Option<T> {
    fn ids(&self, out: &mut Vec<i64>) {
        if let Some(x) = self {
            x.ids(out);
        }
    }
}

/// Values in 0..n, or one of the sentinels.
pub fn check_ref(path: &str, v: &impl Ids, what: &str, n: i64, sentinels: &[i64]) -> Result<()> {
    let mut ids = Vec::new();
    v.ids(&mut ids);
    if let Some((i, x)) = ids.iter().enumerate().find(|(_, &x)| !(0..n).contains(&x) && !sentinels.contains(&x)) {
        let or = if sentinels.is_empty() { String::new() } else { format!(" or one of {sentinels:?}") };
        bail!("{path}[{i}] = {x}: not a {what} (0..{}){or}", n - 1);
    }
    Ok(())
}

/// Extents as the inventory says.
pub fn check_shape(path: &str, got: Vec<usize>, want: &[i64]) -> Result<()> {
    if got.is_empty() {
        return Ok(()); // an absent optional value
    }
    if got.len() != want.len() || got.iter().zip(want).any(|(&g, &w)| g as i64 != w) {
        bail!("{path}: shape {got:?}, the inventory says {want:?}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;

    fn fixture(out: &Out) -> Fixture {
        let arrays = out.cols.iter().map(|(n, c)| (n.as_str(), c.as_array())).collect();
        Fixture::parse(crate::fixture::encode(&Map::new(), &arrays)).unwrap()
    }

    fn round_trip<T: Codec + PartialEq + std::fmt::Debug>(items: Vec<T>) {
        let mut o = Out::default();
        T::encode(&items.iter().collect::<Vec<_>>(), &mut o, "x");
        let fx = fixture(&o);
        let mut c = Cols::new(&fx);
        let back = T::decode(&mut c, "x", items.len()).unwrap();
        assert_eq!(back, items);
        assert!(c.unused().is_empty(), "every column is read: {:?}", c.unused());
    }

    #[test]
    fn values_come_back_as_they_went() {
        round_trip(vec![Dict(vec![(5i64, Set(vec![1i64, 7])), (-2, Set(vec![]))]), Dict(vec![])]);
        round_trip(vec![Some("née".to_string()), None, Some(String::new())]);
        round_trip(vec![(3i64, 0.1f64, true), (-1, -0.0, false)]);
        round_trip(vec![Nd { shape: [2, 3], data: vec![1i8, 2, 3, 4, 5, 6] }, Nd { shape: [0, 3], data: vec![] }]);
        round_trip(vec![VecDeque::from(vec![(1.5f64, 2.5f64)]), VecDeque::new()]);
        round_trip(vec![PyArr(vec![3i32, 9]), PyArr(vec![])]);
        round_trip(vec![Pcg64 {
            state: u128::MAX - 3,
            inc: 0x1234_5678_9abc_def1,
            has_uint32: true,
            uinteger: u32::MAX,
        }]);
        round_trip(vec![vec![vec![1u64], vec![]], vec![]]);
    }

    #[test]
    fn floats_keep_their_bits() {
        let odd_nan = f32::from_bits(0x7fc0_1234);
        let mut o = Out::default();
        let a = Nd { shape: [3], data: vec![odd_nan, -0.0f32, f32::INFINITY] };
        Nd::encode(&[&a], &mut o, "x");
        let fx = fixture(&o);
        let back = Nd::<f32, 1>::decode(&mut Cols::new(&fx), "x", 1).unwrap().pop().unwrap();
        let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(&back.data), bits(&a.data));
    }

    #[test]
    fn malformed_columns_are_refused() {
        let check = |o: Out, expect: &str, decode: &dyn Fn(&mut Cols) -> Result<()>| {
            let fx = fixture(&o);
            let err = decode(&mut Cols::new(&fx)).unwrap_err().to_string();
            assert!(err.contains(expect), "{err:?} should mention {expect:?}");
        };
        let mut o = Out::default();
        o.put("x#v".into(), vec![2u8]);
        check(o, "dtype |u1, expected |b1", &|c| bool::decode(c, "x", 1).map(|_| ()));
        let mut o = Out::default();
        o.put("x#o".into(), vec![0i64, 3, 2]);
        o.put("x[]#v".into(), vec![1i64, 2]);
        check(o, "never decrease", &|c| Vec::<i64>::decode(c, "x", 2).map(|_| ()));
        let mut o = Out::default();
        o.put("x#v".into(), vec![1i64, 2]);
        check(o, "2 values, expected 3", &|c| i64::decode(c, "x", 3).map(|_| ()));
        let mut o = Out::default();
        o.put("x#t".into(), vec![0u8, 4]);
        check(o, "union tag out of range", &|c| decode_tags(c, "x", 2, 2).map(|_| ()));
        let mut o = Out::default();
        o.put("x#v".into(), vec![1u64, 2, 3, 4, 2, 0]);
        check(o, "not a PCG64 state", &|c| Pcg64::decode(c, "x", 1).map(|_| ()));
    }

    #[test]
    fn a_boolean_must_be_0_or_1() {
        let bytes = {
            let mut o = Out::default();
            o.put("x#v".into(), vec![true, false]);
            let arrays = o.cols.iter().map(|(n, c)| (n.as_str(), c.as_array())).collect();
            let mut b = crate::fixture::encode(&Map::new(), &arrays);
            let at = b.len() - 8; // the one array starts at the last aligned block
            b[at] = 2;
            b
        };
        let fx = Fixture::parse(bytes).unwrap();
        let err = bool::decode(&mut Cols::new(&fx), "x", 2).unwrap_err().to_string();
        assert!(err.contains("neither") || err.contains("not 0 or 1"), "{err}");
    }

    #[test]
    fn rules_name_the_bad_value() {
        let home = Nd { shape: [3], data: vec![0i32, 7, -1] };
        assert!(check_ref("sim.H.home", &home, "building", 8, &[-1]).is_ok());
        let err = check_ref("sim.H.home", &home, "building", 5, &[-1]).unwrap_err().to_string();
        assert!(err.contains("sim.H.home[1] = 7"), "{err}");
        assert!(check_shape("sim.H.home", home.extents(), &[3]).is_ok());
        assert!(check_shape("sim.H.home", home.extents(), &[4]).is_err());
    }
}
