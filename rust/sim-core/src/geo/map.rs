//! `World.load(map_dir)` and `World.add_lake_refuge()` (zombiesim/world.py).
//!
//! world.json is read with its key order kept (Python dicts keep insertion order, and
//! b_names, pois, projection and the foot table are stored in that order); world.npz is read
//! with [`crate::npz`], its member order taken from the zip's central directory as
//! `np.load(...).files` lists it.

use std::path::Path;

use super::World;
use crate::bail;
use crate::error::{Error, Result};
use crate::npz::{self, NpyArray};
use crate::state::codec::{Dict, Nd};
use crate::state::generated::{
    WorldB, WorldExitsItem, WorldFootValUnion, WorldLake, WorldTownsItem, WorldWaterCellUnion,
};

// ------------------------------------------------------------------ JSON, in key order

/// A JSON value as Python's `json.loads` gives it (int and float kept apart, keys in order).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    /// `d[key]` (a repeated key: the last value, as a Python dict keeps it).
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(kv) => kv.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The entries as a Python dict holds them: a repeated key keeps its first place and its
    /// last value.
    fn entries(&self, what: &str) -> Result<Vec<(String, Json)>> {
        let Json::Obj(kv) = self else { bail!("world.json: {what} is not an object") };
        let mut out: Vec<(String, Json)> = Vec::with_capacity(kv.len());
        for (k, v) in kv {
            dict_set(&mut out, k.clone(), v.clone());
        }
        Ok(out)
    }

    fn str(&self, what: &str) -> Result<String> {
        match self {
            Json::Str(s) => Ok(s.clone()),
            _ => bail!("world.json: {what} is not a string"),
        }
    }

    /// A Python number as a float (an int converts exactly as `np.array([...], float64)` does).
    fn f64(&self, what: &str) -> Result<f64> {
        match self {
            Json::Int(i) => Ok(*i as f64),
            Json::Float(f) => Ok(*f),
            _ => bail!("world.json: {what} is not a number"),
        }
    }

    /// Python's `int(x)` of a JSON value.
    fn int(&self, what: &str) -> Result<i64> {
        match self {
            Json::Int(i) => Ok(*i),
            Json::Bool(b) => Ok(i64::from(*b)),
            Json::Float(f) if f.is_finite() => Ok(f.trunc() as i64),
            Json::Str(s) => s.trim().parse().map_err(|_| Error::new(format!("world.json: int({s:?}) for {what}"))),
            _ => bail!("world.json: {what} is not an int"),
        }
    }

    fn bool(&self, what: &str) -> Result<bool> {
        match self {
            Json::Bool(b) => Ok(*b),
            _ => bail!("world.json: {what} is not a bool"),
        }
    }
}

/// `d[k] = v` on an insertion-ordered dict.
fn dict_set<K: PartialEq, V>(d: &mut Vec<(K, V)>, k: K, v: V) {
    match d.iter_mut().find(|(x, _)| *x == k) {
        Some(e) => e.1 = v,
        None => d.push((k, v)),
    }
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

pub(crate) fn parse_json(text: &str) -> Result<Json> {
    let mut p = Parser { b: text.as_bytes(), i: 0 };
    let v = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        bail!("json: extra data at byte {}", p.i);
    }
    Ok(v)
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> Result<()> {
        self.ws();
        if self.b.get(self.i) != Some(&c) {
            bail!("json: expected {:?} at byte {}", c as char, self.i);
        }
        self.i += 1;
        Ok(())
    }

    fn lit(&mut self, s: &str, v: Json) -> Result<Json> {
        if self.b[self.i..].starts_with(s.as_bytes()) {
            self.i += s.len();
            Ok(v)
        } else {
            bail!("json: bad literal at byte {}", self.i)
        }
    }

    fn value(&mut self) -> Result<Json> {
        self.ws();
        let Some(&c) = self.b.get(self.i) else { bail!("json: unexpected end") };
        match c {
            b'{' => {
                self.i += 1;
                let mut kv = vec![];
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Json::Obj(kv));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    self.eat(b':')?;
                    let v = self.value()?;
                    kv.push((k, v));
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Json::Obj(kv));
                        }
                        _ => bail!("json: expected , or }} at byte {}", self.i),
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut xs = vec![];
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Json::List(xs));
                }
                loop {
                    xs.push(self.value()?);
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Json::List(xs));
                        }
                        _ => bail!("json: expected , or ] at byte {}", self.i),
                    }
                }
            }
            b'"' => Ok(Json::Str(self.string()?)),
            b't' => self.lit("true", Json::Bool(true)),
            b'f' => self.lit("false", Json::Bool(false)),
            b'n' => self.lit("null", Json::Null),
            b'N' => self.lit("NaN", Json::Float(f64::NAN)),
            b'I' => self.lit("Infinity", Json::Float(f64::INFINITY)),
            _ => self.number(),
        }
    }

    fn number(&mut self) -> Result<Json> {
        let s = self.i;
        if self.b[self.i..].starts_with(b"-Infinity") {
            self.i += 9;
            return Ok(Json::Float(f64::NEG_INFINITY));
        }
        let mut float = false;
        while let Some(&c) = self.b.get(self.i) {
            match c {
                b'0'..=b'9' | b'-' | b'+' => {}
                b'.' | b'e' | b'E' => float = true,
                _ => break,
            }
            self.i += 1;
        }
        let t = std::str::from_utf8(&self.b[s..self.i]).unwrap();
        if t.is_empty() {
            bail!("json: unexpected character at byte {s}");
        }
        if float {
            t.parse().map(Json::Float).map_err(|_| Error::new(format!("json: bad number {t:?}")))
        } else {
            t.parse().map(Json::Int).map_err(|_| Error::new(format!("json: bad or too large int {t:?}")))
        }
    }

    fn hex4(&mut self) -> Result<u32> {
        let Some(h) = self.b.get(self.i..self.i + 4) else { bail!("json: truncated \\u escape") };
        let v = u32::from_str_radix(std::str::from_utf8(h).unwrap_or("x"), 16)
            .map_err(|_| Error::new("json: bad \\u escape"))?;
        self.i += 4;
        Ok(v)
    }

    fn string(&mut self) -> Result<String> {
        if self.b.get(self.i) != Some(&b'"') {
            bail!("json: expected a string at byte {}", self.i);
        }
        self.i += 1;
        let mut out: Vec<u8> = vec![];
        loop {
            let Some(&c) = self.b.get(self.i) else { bail!("json: unterminated string") };
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let Some(&e) = self.b.get(self.i) else { bail!("json: unterminated string") };
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let mut u = self.hex4()?;
                            if (0xD800..0xDC00).contains(&u) && self.b[self.i..].starts_with(b"\\u") {
                                let save = self.i;
                                self.i += 2;
                                let lo = self.hex4()?;
                                if (0xDC00..0xE000).contains(&lo) {
                                    u = 0x10000 + ((u - 0xD800) << 10) + (lo - 0xDC00);
                                } else {
                                    self.i = save;
                                }
                            }
                            // a lone surrogate (Python keeps it; Rust strings cannot)
                            char::from_u32(u).ok_or_else(|| Error::new("json: lone surrogate in a string"))?
                        }
                        _ => bail!("json: bad escape at byte {}", self.i),
                    };
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                _ => out.push(c),
            }
        }
        String::from_utf8(out).map_err(|_| Error::new("json: a string is not UTF-8"))
    }
}

// ------------------------------------------------------------------ npz columns

/// The member names of an .npz in `np.load(...).files` order (the central directory's order,
/// `.npy` removed).
fn npz_names(bytes: &[u8]) -> Result<Vec<String>> {
    let u16_at = |at: usize| -> Result<usize> {
        bytes
            .get(at..at + 2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]) as usize)
            .ok_or_else(|| Error::new("zip: truncated"))
    };
    let u32_at = |at: usize| -> Result<u32> {
        bytes
            .get(at..at + 4)
            .map(|s| u32::from_le_bytes(s.try_into().unwrap()))
            .ok_or_else(|| Error::new("zip: truncated"))
    };
    if bytes.len() < 22 {
        bail!("zip: too short to be an .npz");
    }
    let lo = bytes.len().saturating_sub(22 + 65_535);
    let Some(eocd) = (lo..=bytes.len() - 22).rev().find(|&i| bytes[i..i + 4] == [0x50, 0x4b, 0x05, 0x06]) else {
        bail!("zip: no end of central directory")
    };
    let count = u16_at(eocd + 10)?;
    let mut at = u32_at(eocd + 16)? as usize;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if u32_at(at)? != 0x0201_4b50 {
            bail!("zip: bad central directory entry");
        }
        let (nlen, xlen, clen) = (u16_at(at + 28)?, u16_at(at + 30)?, u16_at(at + 32)?);
        let Some(name) = bytes.get(at + 46..at + 46 + nlen) else { bail!("zip: truncated") };
        let name = String::from_utf8_lossy(name).into_owned();
        out.push(name.strip_suffix(".npy").map(str::to_string).unwrap_or(name));
        at += 46 + nlen + xlen + clen;
    }
    Ok(out)
}

/// An element type an npz column can be read as, exactly (no conversion).
trait NpyElem: Sized + Copy {
    const DESCR: &'static str;
    fn from_le(b: &[u8]) -> Self;
}

macro_rules! npy_elem {
    ($t:ty, $d:expr) => {
        impl NpyElem for $t {
            const DESCR: &'static str = $d;
            fn from_le(b: &[u8]) -> Self {
                <$t>::from_le_bytes(b.try_into().unwrap())
            }
        }
    };
}
npy_elem!(f32, "<f4");
npy_elem!(i8, "|i1");
npy_elem!(i16, "<i2");
npy_elem!(i32, "<i4");

impl NpyElem for bool {
    const DESCR: &'static str = "|b1";
    fn from_le(b: &[u8]) -> Self {
        b[0] != 0
    }
}

fn values<T: NpyElem>(a: &NpyArray, name: &str) -> Result<Vec<T>> {
    if a.descr != T::DESCR {
        bail!("world.npz: {name} has dtype {}, expected {}", a.descr, T::DESCR);
    }
    if T::DESCR == "|b1" && a.data.iter().any(|&b| b > 1) {
        bail!("world.npz: {name}: a boolean that is neither 0 nor 1");
    }
    let w = std::mem::size_of::<T>();
    Ok(a.data.chunks_exact(w).map(T::from_le).collect())
}

fn nd<T: NpyElem, const R: usize>(a: &NpyArray, name: &str) -> Result<Nd<T, R>> {
    if a.shape.len() != R {
        bail!("world.npz: {name} has rank {}, expected {R}", a.shape.len());
    }
    let mut shape = [0usize; R];
    shape.copy_from_slice(&a.shape);
    Ok(Nd { shape, data: values(a, name)? })
}

// ------------------------------------------------------------------ World.load

/// `World.load(map_dir)`: world.json plus world.npz.
pub fn load(map_dir: &Path) -> Result<World> {
    let jp = map_dir.join("world.json");
    let text = std::fs::read_to_string(&jp).map_err(|e| Error::new(format!("{}: {e}", jp.display())))?;
    let meta = parse_json(&text).map_err(|e| Error::new(format!("{}: {e}", jp.display())))?;
    let zp = map_dir.join("world.npz");
    let bytes = std::fs::read(&zp).map_err(|e| Error::new(format!("{}: {e}", zp.display())))?;
    let names = npz_names(&bytes).map_err(|e| Error::new(format!("{}: {e}", zp.display())))?;
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let z = npz::read_bytes(&bytes, &refs).map_err(|e| Error::new(format!("{}: {e}", zp.display())))?;
    from_parts(&meta, &names, &z)
}

fn req<'a>(meta: &'a Json, key: &str) -> Result<&'a Json> {
    meta.get(key).ok_or_else(|| Error::new(format!("world.json has no {key:?}")))
}

fn from_parts(meta: &Json, files: &[String], z: &std::collections::BTreeMap<String, NpyArray>) -> Result<World> {
    let arr = |k: &str| z.get(k).ok_or_else(|| Error::new(format!("world.npz has no {k:?}")));

    // b = {k[2:]: z[k] for k in z.files if k.startswith("b_")}
    let bcols: Vec<&str> = files.iter().filter_map(|k| k.strip_prefix("b_")).collect();
    for k in &bcols {
        if !B_COLUMNS.contains(k) {
            bail!("world.npz: building column b_{k} is not one the World holds");
        }
    }
    let b = WorldB {
        r#type: nd(arr("b_type")?, "b_type")?,
        x: nd(arr("b_x")?, "b_x")?,
        y: nd(arr("b_y")?, "b_y")?,
        cap: nd(arr("b_cap")?, "b_cap")?,
        floors: nd(arr("b_floors")?, "b_floors")?,
        hp: nd(arr("b_hp")?, "b_hp")?,
        hold: nd(arr("b_hold")?, "b_hold")?,
        town: nd(arr("b_town")?, "b_town")?,
        node: nd(arr("b_node")?, "b_node")?,
        food: nd(arr("b_food")?, "b_food")?,
        water: nd(arr("b_water")?, "b_water")?,
        meds: nd(arr("b_meds")?, "b_meds")?,
        chronic: nd(arr("b_chronic")?, "b_chronic")?,
        ammo: nd(arr("b_ammo")?, "b_ammo")?,
        guns: nd(arr("b_guns")?, "b_guns")?,
        fuel: nd(arr("b_fuel")?, "b_fuel")?,
        well: nd(arr("b_well")?, "b_well")?,
        stove: nd(arr("b_stove")?, "b_stove")?,
        hens: nd(arr("b_hens")?, "b_hens")?,
        crop: nd(arr("b_crop")?, "b_crop")?,
        combine: nd(arr("b_combine")?, "b_combine")?,
        generator: nd(arr("b_generator")?, "b_generator")?,
        gen_fuel: nd(arr("b_gen_fuel")?, "b_gen_fuel")?,
        fenced: nd(arr("b_fenced")?, "b_fenced")?,
        floodlight: nd(arr("b_floodlight")?, "b_floodlight")?,
        radio: nd(arr("b_radio")?, "b_radio")?,
        boats: nd(arr("b_boats")?, "b_boats")?,
        parent: nd(arr("b_parent")?, "b_parent")?,
        child: nd(arr("b_child")?, "b_child")?,
        island: nd(arr("b_island")?, "b_island")?,
        dogs: nd(arr("b_dogs")?, "b_dogs")?,
        lakeside: nd(arr("b_lakeside")?, "b_lakeside")?,
        core: nd(arr("b_core")?, "b_core")?,
    };

    let water: Nd<bool, 2> = nd(arr("water")?, "water")?;
    let node_x: Nd<f32, 1> = nd(arr("node_x")?, "node_x")?;
    let e_u: Nd<i32, 1> = nd(arr("e_u")?, "e_u")?;

    let water_cell = match req(meta, "water_cell")? {
        Json::Int(i) => WorldWaterCellUnion::V0(*i),
        Json::Float(f) => WorldWaterCellUnion::V1(*f),
        _ => bail!("world.json: water_cell is not a number"),
    };

    let Json::List(ex) = req(meta, "exits")? else { bail!("world.json: exits is not a list") };
    let exits = ex
        .iter()
        .map(|e| {
            let Json::Obj(kv) = e else { bail!("world.json: an exit is not an object") };
            if let Some((k, _)) = kv.iter().find(|(k, _)| !["node", "name", "minor", "cls"].contains(&k.as_str())) {
                bail!("world.json: exit key {k:?} is not one the World holds");
            }
            Ok(WorldExitsItem {
                node: req(e, "node")?.int("exit node")?,
                name: req(e, "name")?.str("exit name")?,
                minor: e.get("minor").map(|v| v.bool("exit minor")).transpose()?,
                cls: e.get("cls").map(|v| v.int("exit cls")).transpose()?,
            })
        })
        .collect::<Result<Vec<_>>>()?;

    let Json::List(tw) = req(meta, "towns")? else { bail!("world.json: towns is not a list") };
    let towns = tw
        .iter()
        .map(|t| {
            let Json::Obj(kv) = t else { bail!("world.json: a town is not an object") };
            let known = ["name", "x", "y", "pop", "seat", "r", "hamlet"];
            if let Some((k, _)) = kv.iter().find(|(k, _)| !known.contains(&k.as_str())) {
                bail!("world.json: town key {k:?} is not one the World holds");
            }
            Ok(WorldTownsItem {
                name: req(t, "name")?.str("town name")?,
                x: req(t, "x")?.f64("town x")?,
                y: req(t, "y")?.f64("town y")?,
                pop: match req(t, "pop")? {
                    Json::Int(i) => *i,
                    _ => bail!("world.json: town pop is not an int"),
                },
                seat: req(t, "seat")?.bool("town seat")?,
                r: req(t, "r")?.f64("town r")?,
                hamlet: t.get("hamlet").map(|v| v.bool("town hamlet")).transpose()?,
            })
        })
        .collect::<Result<Vec<_>>>()?;

    // b_names={int(k): v.replace(" (inferred)", "")}
    let mut b_names: Vec<(i64, String)> = vec![];
    for (k, v) in req(meta, "b_names")?.entries("b_names")? {
        let id = Json::Str(k).int("b_names key")?;
        dict_set(&mut b_names, id, v.str("a b_names value")?.replace(" (inferred)", ""));
    }
    let mut pois: Vec<(String, i64)> = vec![];
    for (k, v) in req(meta, "pois")?.entries("pois")? {
        pois.push((k, v.int("a pois value")?));
    }
    let lake = match meta.get("lake") {
        None => WorldLake { name: None, x: None, y: None, island_x: None, island_y: None },
        Some(l) => {
            let e = l.entries("lake")?;
            let mut lake = WorldLake { name: None, x: None, y: None, island_x: None, island_y: None };
            for (k, v) in e {
                match k.as_str() {
                    "name" => lake.name = Some(v.str("lake name")?),
                    "x" => lake.x = Some(v.f64("lake x")?),
                    "y" => lake.y = Some(v.f64("lake y")?),
                    "island_x" => lake.island_x = Some(v.f64("lake island_x")?),
                    "island_y" => lake.island_y = Some(v.f64("lake island_y")?),
                    _ => bail!("world.json: lake key {k:?} is not one the World holds"),
                }
            }
            lake
        }
    };
    let river_name = match meta.get("river_name") {
        None => String::new(),
        Some(v) => v.str("river_name")?,
    };
    let evac_exit = match meta.get("evac_exit") {
        None => 1,
        Some(v) => v.int("evac_exit")?,
    };

    // w.foot = {k[5:]: z[k] for k in z.files if k.startswith("foot_")}
    let mut foot = vec![];
    for f in files {
        let Some(k) = f.strip_prefix("foot_") else { continue };
        let a = arr(f)?;
        if a.shape.len() != 1 {
            bail!("world.npz: {f} is not one-dimensional");
        }
        let v = match a.descr.as_str() {
            "<f4" => WorldFootValUnion::V0(nd(a, f)?),
            "|b1" => WorldFootValUnion::V1(nd(a, f)?),
            "<i4" => WorldFootValUnion::V2(nd(a, f)?),
            d => bail!("world.npz: {f} has dtype {d}, which the footprint table does not hold"),
        };
        dict_set(&mut foot, k.to_string(), v);
    }
    // elev = elev_dm.astype(float32) / 10
    let elev = match z.get("elev_dm") {
        None => None,
        Some(a) => {
            let e: Nd<i16, 2> = nd16(a)?;
            Some(Nd { shape: e.shape, data: e.data.iter().map(|&d| d as f32 / 10.0f32).collect() })
        }
    };
    let projection = match meta.get("projection") {
        None | Some(Json::Null) => None,
        Some(p) => Some(Dict(
            p.entries("projection")?
                .into_iter()
                .map(|(k, v)| Ok((k, v.f64("a projection value")?)))
                .collect::<Result<Vec<_>>>()?,
        )),
    };
    let attribution = match meta.get("attribution") {
        None => String::new(),
        Some(v) => v.str("attribution")?,
    };

    let n_b = b.r#type.data.len() as i64;
    let (ny, nx) = (water.shape[0] as i64, water.shape[1] as i64);
    Ok(World {
        name: req(meta, "name")?.str("name")?,
        seat: req(meta, "seat")?.str("seat")?,
        width: req(meta, "width")?.f64("width")?,
        height: req(meta, "height")?.f64("height")?,
        water_cell,
        water,
        n_nodes: node_x.data.len() as i64,
        node_x,
        node_y: nd(arr("node_y")?, "node_y")?,
        n_edges: e_u.data.len() as i64,
        e_u,
        e_v: nd(arr("e_v")?, "e_v")?,
        e_len: nd(arr("e_len")?, "e_len")?,
        e_class: nd(arr("e_class")?, "e_class")?,
        e_lanes: nd(arr("e_lanes")?, "e_lanes")?,
        e_speed: nd(arr("e_speed")?, "e_speed")?,
        e_bridge: nd(arr("e_bridge")?, "e_bridge")?,
        exits,
        b,
        b_names: Dict(b_names),
        towns,
        pois: Dict(pois),
        lake,
        river_name,
        evac_exit,
        n_b,
        ny,
        nx,
        residences: nd(arr("residences")?, "residences")?,
        deep: nd(arr("deep")?, "deep")?,
        foot: Some(Dict(foot)),
        attribution: Some(attribution),
        elev,
        projection,
    })
}

fn nd16(a: &NpyArray) -> Result<Nd<i16, 2>> {
    if a.descr != "<i2" {
        // `astype(float32)` of another integer type: widen through i64 (exact for every
        // value an int16/int32 holds)
        let v = a.to_i64("elev_dm")?;
        if v.iter().any(|&x| x < i16::MIN as i64 || x > i16::MAX as i64) {
            bail!("world.npz: elev_dm values outside int16 are not supported");
        }
        if a.shape.len() != 2 {
            bail!("world.npz: elev_dm is not two-dimensional");
        }
        return Ok(Nd { shape: [a.shape[0], a.shape[1]], data: v.into_iter().map(|x| x as i16).collect() });
    }
    nd(a, "elev_dm")
}

const B_COLUMNS: [&str; 33] = [
    "type",
    "x",
    "y",
    "cap",
    "floors",
    "hp",
    "hold",
    "town",
    "node",
    "food",
    "water",
    "meds",
    "chronic",
    "ammo",
    "guns",
    "fuel",
    "well",
    "stove",
    "hens",
    "crop",
    "combine",
    "generator",
    "gen_fuel",
    "fenced",
    "floodlight",
    "radio",
    "boats",
    "parent",
    "child",
    "island",
    "dogs",
    "lakeside",
    "core",
];

// ------------------------------------------------------------------ add_lake_refuge

/// The water grid's cell side as the Python value holds it (int or float), as f64.
pub(crate) fn water_cell(w: &World) -> f64 {
    match w.water_cell {
        WorldWaterCellUnion::V0(i) => i as f64,
        WorldWaterCellUnion::V1(f) => f,
    }
}

/// Python's `min(a, b)`: b only when b < a.
fn py_min(a: f64, b: f64) -> f64 {
    if b < a {
        b
    } else {
        a
    }
}

/// `World.add_lake_refuge()`: the building id it added, or None (Python's -1).
pub fn add_lake_refuge(w: &mut World) -> Result<Option<i64>> {
    let has = |k: &str| w.pois.0.iter().any(|(p, _)| p == k);
    let lake_empty = w.lake.name.is_none()
        && w.lake.x.is_none()
        && w.lake.y.is_none()
        && w.lake.island_x.is_none()
        && w.lake.island_y.is_none();
    if has("island_cabin") || !has("marina") || lake_empty {
        return Ok(None);
    }
    let m = w.pois.0.iter().rev().find(|(p, _)| p == "marina").unwrap().1;
    let n_b = w.b.r#type.data.len();
    if m < -(n_b as i64) || m >= n_b as i64 {
        bail!("add_lake_refuge: pois['marina'] = {m} is not a building");
    }
    let mi = if m < 0 { (m + n_b as i64) as usize } else { m as usize };
    let (mx, my) = (w.b.x.data[mi] as f64, w.b.y.data[mi] as f64);
    let wc = water_cell(w);
    let (ny, nx) = (w.water.shape[0], w.water.shape[1]);
    let shore = super::edt::edt(&w.water.data, ny, nx)?;
    // ys, xs = nonzero((shore >= 150) & (shore <= 600)); d = hypot(px - mx, py - my)
    let mut best: Option<(f64, f64, f64)> = None; // (d, px, py), first minimum among ok
    let mut any = false;
    for (c, s) in shore.iter().enumerate() {
        let s = s * wc;
        if !(150.0..=600.0).contains(&s) {
            continue;
        }
        any = true;
        let (y, x) = (c / nx, c % nx);
        let px = (x as f64 + 0.5) * wc;
        let py = (y as f64 + 0.5) * wc;
        let d = (px - mx).hypot(py - my);
        if d > 300.0 && d < 2500.0 && best.is_none_or(|b| d < b.0) {
            best = Some((d, px, py));
        }
    }
    if !any {
        return Ok(None);
    }
    let Some((_, x, y)) = best else { return Ok(None) };
    let lname = w.lake.name.clone().unwrap_or_else(|| "the lake".to_string());
    let bid = add_building(w, mi, Some(format!("a houseboat anchored out on {lname}")), x, y);
    dict_set(&mut w.pois.0, "island_cabin".to_string(), bid);
    w.lake.island_x = Some(x);
    w.lake.island_y = Some(y);
    Ok(Some(bid))
}

/// `add_building(template, name, type=3, x=x, y=y, cap=8, floors=1, food=30.0, water=20.0,
/// fuel=0.0, boats=1, island=True, lakeside=True, stove=True, dogs=0, generator=0)`: every
/// column copied from the template, then those values (cast to the column's dtype).
fn add_building(w: &mut World, t: usize, name: Option<String>, x: f64, y: f64) -> i64 {
    let bid = w.n_b;
    let b = &mut w.b;
    fn copy<T: Copy>(c: &mut Nd<T, 1>, t: usize, v: Option<T>) {
        let x = v.unwrap_or(c.data[t]);
        c.data.push(x);
        c.shape[0] = c.data.len();
    }
    copy(&mut b.r#type, t, Some(3));
    copy(&mut b.x, t, Some(x as f32));
    copy(&mut b.y, t, Some(y as f32));
    copy(&mut b.cap, t, Some(8));
    copy(&mut b.floors, t, Some(1));
    copy(&mut b.hp, t, None);
    copy(&mut b.hold, t, None);
    copy(&mut b.town, t, None);
    copy(&mut b.node, t, None);
    copy(&mut b.food, t, Some(30.0));
    copy(&mut b.water, t, Some(20.0));
    copy(&mut b.meds, t, None);
    copy(&mut b.chronic, t, None);
    copy(&mut b.ammo, t, None);
    copy(&mut b.guns, t, None);
    copy(&mut b.fuel, t, Some(0.0));
    copy(&mut b.well, t, None);
    copy(&mut b.stove, t, Some(true));
    copy(&mut b.hens, t, None);
    copy(&mut b.crop, t, None);
    copy(&mut b.combine, t, None);
    copy(&mut b.generator, t, Some(0));
    copy(&mut b.gen_fuel, t, None);
    copy(&mut b.fenced, t, None);
    copy(&mut b.floodlight, t, None);
    copy(&mut b.radio, t, None);
    copy(&mut b.boats, t, Some(1));
    copy(&mut b.parent, t, None);
    copy(&mut b.child, t, None);
    copy(&mut b.island, t, Some(true));
    copy(&mut b.dogs, t, Some(0));
    copy(&mut b.lakeside, t, Some(true));
    copy(&mut b.core, t, None);
    w.n_b = w.b.r#type.data.len() as i64;
    if let Some(n) = name.filter(|n| !n.is_empty()) {
        dict_set(&mut w.b_names.0, bid, n);
    }
    add_footprint(w, t, bid);
    bid
}

/// `_add_footprint(template, bid)` with fw and fd not given.
fn add_footprint(w: &mut World, t: usize, bid: i64) {
    let (bx, by) = (w.b.x.data[bid as usize] as f64, w.b.y.data[bid as usize] as f64);
    let Some(foot) = w.foot.as_mut() else { return };
    let foot = &mut foot.0;
    if foot.is_empty() || !foot.iter().any(|(k, _)| k == "poly_ptr") {
        return;
    }
    // float(foot[k][template]) of any column type
    let at = |foot: &[(String, WorldFootValUnion)], k: &str| -> Option<f64> {
        foot.iter().find(|(n, _)| n == k).map(|(_, v)| match v {
            WorldFootValUnion::V0(a) => a.data[t] as f64,
            WorldFootValUnion::V1(a) => f64::from(u8::from(a.data[t])),
            WorldFootValUnion::V2(a) => a.data[t] as f64,
        })
    };
    // a missing fw/fd raises KeyError in Python; the maps always have them
    let wd = py_min(14.0, at(foot, "fw").unwrap_or(f64::NAN));
    let dd = py_min(6.0, at(foot, "fd").unwrap_or(f64::NAN));
    let a = at(foot, "fang").unwrap_or(0.0);
    let vals: [(&str, f64); 5] = [("fw", wd), ("fd", dd), ("fang", a), ("area", wd * dd), ("src_inferred", 1.0)];
    for (k, v) in vals {
        if let Some((_, col)) = foot.iter_mut().find(|(n, _)| n == k) {
            match col {
                WorldFootValUnion::V0(c) if c.data.len() as i64 == bid => c.data.push(v as f32),
                WorldFootValUnion::V1(c) if c.data.len() as i64 == bid => c.data.push(v != 0.0),
                WorldFootValUnion::V2(c) if c.data.len() as i64 == bid => c.data.push(v as i32),
                _ => continue,
            }
            match col {
                WorldFootValUnion::V0(c) => c.shape[0] = c.data.len(),
                WorldFootValUnion::V1(c) => c.shape[0] = c.data.len(),
                WorldFootValUnion::V2(c) => c.shape[0] = c.data.len(),
            }
        }
    }
    let (c, s) = (a.cos(), a.sin());
    let corners = [
        (-wd / 2.0, -dd / 2.0),
        (wd / 2.0, -dd / 2.0),
        (wd / 2.0, dd / 2.0),
        (-wd / 2.0, dd / 2.0),
        (-wd / 2.0, -dd / 2.0),
    ];
    let mut pts = Vec::with_capacity(10);
    for (u, v) in corners {
        pts.push((bx + u * c - v * s) as f32);
        pts.push((by + u * s + v * c) as f32);
    }
    let mut n_xy = 0usize;
    if let Some((_, WorldFootValUnion::V0(xy))) = foot.iter_mut().find(|(n, _)| n == "poly_xy") {
        xy.data.extend_from_slice(&pts);
        xy.shape[0] = xy.data.len();
        n_xy = xy.data.len();
    }
    if let Some((_, WorldFootValUnion::V2(p))) = foot.iter_mut().find(|(n, _)| n == "poly_ptr") {
        p.data.push((n_xy / 2) as i32);
        p.shape[0] = p.data.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_keeps_order_types_and_last_duplicate() {
        let j =
            parse_json(r#"{"b": 1, "a": [1.0, -2, "x\u00e9\n"], "b": 2.5e1, "c": {"z": null, "y": true}}"#).unwrap();
        let e = j.entries("top").unwrap();
        assert_eq!(e.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["b", "a", "c"]);
        assert_eq!(e[0].1, Json::Float(25.0));
        assert_eq!(j.get("b"), Some(&Json::Float(25.0)));
        assert_eq!(e[1].1, Json::List(vec![Json::Float(1.0), Json::Int(-2), Json::Str("x\u{e9}\n".into())]));
        assert_eq!(Json::Float(-3.9).int("t").unwrap(), -3);
        assert!(parse_json("{\"a\": 1} x").is_err());
    }

    fn map_dir(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../maps").join(name)
    }

    #[test]
    fn east_navarro_loads_and_gets_a_houseboat() {
        let dir = map_dir("navarro_east");
        if !dir.join("world.npz").exists() {
            return;
        }
        let mut w = load(&dir).unwrap();
        assert_eq!((w.n_b, w.n_nodes, w.n_edges, w.ny, w.nx), (6315, 7050, 14916, 560, 560));
        assert!(w.b_names.0.iter().all(|(_, v)| !v.contains(" (inferred)")));
        let keys: Vec<&str> = w.foot.as_ref().unwrap().0.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["fw", "fd", "fang", "area", "src_inferred", "poly_ptr", "poly_xy"]);
        // the reference engine's answer (recorded from the old Python simulation)
        assert_eq!(add_lake_refuge(&mut w).unwrap(), Some(6315));
        assert_eq!(w.n_b, 6316);
        assert_eq!(w.pois.0.last().unwrap(), &("island_cabin".to_string(), 6315));
        let foot = &w.foot.as_ref().unwrap().0;
        for (k, v) in foot {
            let n = match v {
                WorldFootValUnion::V0(a) => a.data.len(),
                WorldFootValUnion::V1(a) => a.data.len(),
                WorldFootValUnion::V2(a) => a.data.len(),
            };
            match k.as_str() {
                "poly_ptr" => assert_eq!(n, 6317),
                "poly_xy" => {}
                _ => assert_eq!(n, 6316, "{k}"),
            }
        }
        // a second call finds the island cabin and adds nothing
        assert_eq!(add_lake_refuge(&mut w).unwrap(), None);
    }
}
