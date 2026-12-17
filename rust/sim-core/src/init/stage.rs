//! A B3 stage file from the Rust engine: the start of a run, stage by stage, written so that
//! `tools/phase3/export_stage.py compare` can check it against the reference column by column.
//!
//! The stages run in Sim.__init__'s order: the configuration (`config_before`), the strain
//! (`strain`, `config_after`), then the world, from a map (World.load, add_lake_refuge) or
//! generated (worldgen with [world_seed, 11]), with its `derived.*` columns.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{Map, Value};

use super::config::{Config, BUNDLED_DEFAULTS};
use super::py::{to_json, to_json_ascii, Py};
use crate::error::Result;
use crate::geo::{self, World};
use crate::rng::Generator;
use crate::state::codec::Out;
use crate::state::generated;
use crate::{bail, fixture};

pub const SCHEMA: &str = "b3-stage";
pub const VERSION: i64 = 1;

/// Everything a run's start is made from, and what it made.
pub struct Stages {
    pub config: Config,
    pub seed: i64,
    pub config_after: Py,
    pub strain: Option<Py>,
    pub world: World,
    /// "map" or "synthetic"
    pub world_source: &'static str,
    pub lake_refuge: Option<i64>,
    /// the [world_seed, 11] generator after worldgen (synthetic only)
    pub worldgen_rng: Option<crate::rng::Pcg64>,
    /// file name -> sha256 of every file in the map folder (map only)
    pub map_sha256: BTreeMap<String, String>,
    /// seconds per stage
    pub times: Vec<(&'static str, f64)>,
}

/// Python's `int(x)` of a config value.
pub fn int_of(p: Option<&Py>, what: &str) -> Result<i64> {
    match p {
        Some(Py::Bool(b)) => Ok(i64::from(*b)),
        Some(Py::Int(i)) => Ok(*i),
        Some(Py::Float(f)) if f.is_finite() => Ok(f.trunc() as i64),
        Some(Py::Str(s)) => s.trim().parse().map_err(|_| crate::Error::new(format!("int({s:?}) for {what}"))),
        Some(x) => bail!("int() of a {} for {what}", x.type_name()),
        None => bail!("config has no {what}"),
    }
}

/// Run the stages as Sim.__init__ does. `root` is the folder relative paths are read from
/// (the reference runs from the repository root).
pub fn run(root: &Path, config: Option<&Path>, overrides: &[String]) -> Result<Stages> {
    let mut times = vec![];
    let t = Instant::now();
    let path = config.map(|p| if p.is_absolute() { p.to_path_buf() } else { root.join(p) });
    let cfg = Config::load(BUNDLED_DEFAULTS, path.as_deref(), overrides)?;
    times.push(("config_s", t.elapsed().as_secs_f64()));
    let seed = int_of(cfg.resolved.path("run.seed"), "run.seed")?;
    let t = Instant::now();
    let mut after = cfg.resolved.clone();
    let strain = super::strain::draw(&mut after, seed)?;
    times.push(("strain_s", t.elapsed().as_secs_f64()));
    let t = Instant::now();
    let county = after.get("county").ok_or_else(|| crate::Error::new("config has no county"))?;
    let (world, world_source, lake_refuge, worldgen_rng, map_sha256);
    if county.get("source").is_some_and(|s| s.py_eq(&Py::Str("map".into()))) {
        let rel = county.get("map").and_then(Py::as_str).ok_or_else(|| crate::Error::new("county.map is not a str"))?;
        let dir: PathBuf = root.join(rel);
        let mut w = geo::map::load(&dir)?;
        lake_refuge =
            if county.get("lake_refuge").is_none_or(Py::truthy) { geo::map::add_lake_refuge(&mut w)? } else { None };
        let mut shas = BTreeMap::new();
        for e in std::fs::read_dir(&dir)? {
            let p = e?.path();
            if p.is_file() {
                shas.insert(
                    p.file_name().unwrap().to_string_lossy().into_owned(),
                    crate::sha256::hex(&std::fs::read(&p)?),
                );
            }
        }
        (world, world_source, worldgen_rng, map_sha256) = (w, "map", None, shas);
    } else {
        let ws = match county.get("world_seed") {
            None => 1,
            p => int_of(p, "county.world_seed")?,
        };
        if ws < 0 {
            bail!("county.world_seed {ws} is negative (SeedSequence refuses it)");
        }
        let mut g = Generator::new(&[ws as u64, 11]);
        let w = geo::worldgen::generate(&after, &mut g)?;
        (world, world_source, lake_refuge, worldgen_rng, map_sha256) =
            (w, "synthetic", None, Some(g.state()), BTreeMap::new());
    }
    times.push(("world_s", t.elapsed().as_secs_f64()));
    Ok(Stages {
        config: cfg,
        seed,
        config_after: after,
        strain,
        world,
        world_source,
        lake_refuge,
        worldgen_rng,
        map_sha256,
        times,
    })
}

impl Stages {
    /// The stage file, as export_stage.py writes it (provenance aside); without the
    /// `derived.*` columns when `with_derived` is false (export_stage.py --no-derived).
    pub fn encode(&mut self, with_derived: bool) -> Result<Vec<u8>> {
        let mut out = Out::default();
        let mut fields = Vec::new();
        self.world.encode(&mut out, "sim.world", &mut fields);
        let t = Instant::now();
        if with_derived {
            geo::derived::columns(&self.world, &mut out)?;
        }
        self.times.push(("derived_s", t.elapsed().as_secs_f64()));
        let mut h = Map::new();
        h.insert("schema".into(), SCHEMA.into());
        h.insert("version".into(), VERSION.into());
        h.insert("seed".into(), self.seed.into());
        h.insert("config_before".into(), to_json(&self.config.resolved).into());
        h.insert("config_after".into(), to_json(&self.config_after).into());
        h.insert("strain".into(), self.strain.as_ref().map_or(Value::Null, |s| to_json_ascii(s).into()));
        h.insert("world_source".into(), self.world_source.into());
        h.insert("lake_refuge".into(), self.lake_refuge.map_or(Value::Null, Value::from));
        h.insert(
            "worldgen_rng".into(),
            self.worldgen_rng.as_ref().map_or(Value::Null, |p| {
                let m = u128::from(u64::MAX);
                Value::from(vec![
                    Value::from((p.state >> 64) as u64),
                    Value::from((p.state & m) as u64),
                    Value::from((p.inc >> 64) as u64),
                    Value::from((p.inc & m) as u64),
                    Value::from(i64::from(p.has_uint32)),
                    Value::from(p.uinteger),
                ])
            }),
        );
        h.insert(
            "map_sha256".into(),
            Value::Object(self.map_sha256.iter().map(|(k, v)| (k.clone(), v.clone().into())).collect()),
        );
        h.insert("fields".into(), fields.into());
        h.insert("schema_hash".into(), generated::SCHEMA_HASH.into());
        let mut prov = Map::new();
        prov.insert("writer".into(), "rust".into());
        prov.insert("engine_version".into(), env!("CARGO_PKG_VERSION").into());
        prov.insert(
            "overrides".into(),
            self.config
                .overrides
                .iter()
                .map(|(k, v)| Value::from(format!("{k}={}", to_json(v))))
                .collect::<Vec<_>>()
                .into(),
        );
        prov.insert(
            "times_s".into(),
            Value::Object(
                self.times.iter().map(|(k, v)| (k.to_string(), Value::from((v * 1e4).round() / 1e4))).collect(),
            ),
        );
        h.insert("provenance".into(), Value::Object(prov));
        let mut arrays = BTreeMap::new();
        for (name, col) in &out.cols {
            if arrays.insert(name.as_str(), col.as_array()).is_some() {
                bail!("column {name} written twice");
            }
        }
        Ok(fixture::encode(&h, &arrays))
    }
}
