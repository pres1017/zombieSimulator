//! Tick-zero state (Phase 3, Milestone B1): the whole simulation as Python's `Sim.__init__` leaves
//! it, read into typed Rust structs and written back from them.
//!
//! The file is a `.zsfx` of schema `tickzero` (docs/phase3-fixture-format.md). Its fields and their
//! types come from the inventory (`tools/phase3/state_inventory.tsv`); `generated.rs` is made from it
//! by `tools/phase3/gen_rust_state.py`. Reading refuses another schema, version or inventory (schema
//! hash), missing or extra columns, malformed columns (dtype, length, offsets, booleans, union tags),
//! and values that break the inventory's shape and reference rules. Writing serializes the typed
//! state, so a value changed in Rust is what the file then says.

pub mod codec;
#[rustfmt::skip] // written by tools/phase3/gen_rust_state.py; CI checks it is current instead
pub mod generated;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Map, Value};

use crate::bail;
use crate::error::{Error, Result};
use crate::fixture::{self, Fixture};
use codec::{Cols, Out, Source};
pub use generated::Sim;

pub const SCHEMA: &str = "tickzero";

/// The paths a file says are present (stored fields, objects, aliases, rebuilt and transient fields).
pub type Have = BTreeSet<String>;

/// The one item a field decodes to.
pub fn one<T>(mut v: Vec<T>) -> T {
    v.pop().expect("a field decodes to one item")
}

/// What a snapshot says besides the state itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Meta {
    pub seed: i64,
    pub tick: i64,
    /// The config as canonical JSON, before and after the strain draw (which writes into it).
    pub config_before: String,
    pub config_after: String,
    /// What strain was drawn (JSON), if strains are on.
    pub strain: Option<String>,
    /// The lines the constructor logged, as the event log writes them.
    pub events: Vec<String>,
    /// SHA-256 of each map file the world was loaded from (empty for a generated world).
    pub map_sha256: BTreeMap<String, String>,
    /// The alias, object, rebuilt and transient fields present.
    pub others: Vec<String>,
    /// Who wrote it, where and with what: not state, never compared.
    pub provenance: Value,
}

/// The stored `rng` rows of tools/phase3/state_inventory.tsv, in order: every generator a
/// running Sim owns. Each owner keeps its own stream so that a change to one system's draws
/// cannot move another's (docs/engine-phase3-b2.md). A test holds this list to the inventory.
pub const HELD_GENERATORS: [&str; 8] = [
    "sim.rng",
    "sim.specials.rng",
    "sim.specials._u",
    "sim.evacuation.rng",
    "sim.util.rng",
    "sim.supplies.rng",
    "sim.recovery.rng",
    "sim.restore.rng",
];

/// A tick-zero snapshot: the typed state and what came with it.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub meta: Meta,
    pub sim: Sim,
}

fn string(h: &Value, k: &str) -> Result<String> {
    match h.get(k).and_then(Value::as_str) {
        Some(s) => Ok(s.to_string()),
        None => bail!("header: {k} missing or not a string"),
    }
}

fn strings(h: &Value, k: &str) -> Result<Vec<String>> {
    let Some(a) = h.get(k).and_then(Value::as_array) else { bail!("header: {k} missing or not a list") };
    a.iter()
        .map(|x| x.as_str().map(str::to_string).ok_or_else(|| Error::new(format!("header: {k} holds a non-string"))))
        .collect()
}

fn string_map(h: &Value, k: &str) -> Result<BTreeMap<String, String>> {
    let Some(m) = h.get(k).and_then(Value::as_object) else { bail!("header: {k} missing or not an object") };
    m.iter()
        .map(|(a, b)| {
            Ok((a.clone(), b.as_str().ok_or_else(|| Error::new(format!("header: {k}.{a} not a string")))?.to_string()))
        })
        .collect()
}

impl Snapshot {
    /// Every random generator a running Sim holds, by inventory path ([`HELD_GENERATORS`]),
    /// each at its exact position, buffered 32-bit half included, ready to continue with
    /// [`crate::rng::Generator::from_state`].
    pub fn generators(&self) -> Vec<(&'static str, crate::rng::Pcg64)> {
        let s = &self.sim;
        let states = [
            s.rng,
            s.specials.rng,
            s.specials._u,
            s.evacuation.rng,
            s.util.rng,
            s.supplies.rng,
            s.recovery.rng,
            s.restore.rng,
        ];
        HELD_GENERATORS.iter().zip(states).map(|(&p, st)| (p, st.into())).collect()
    }

    pub fn read(path: impl AsRef<Path>) -> Result<Snapshot> {
        let path = path.as_ref();
        let fx = Fixture::open(path)?;
        Snapshot::from_fixture(&fx).map_err(|e| Error::new(format!("{}: {e}", path.display())))
    }

    pub fn from_fixture(fx: &Fixture) -> Result<Snapshot> {
        Snapshot::from_source(&fx.header, fx)
    }

    /// The state from its header and wherever its columns are (a fixture, or a save on disk).
    pub fn from_source(h: &Value, src: &dyn Source) -> Result<Snapshot> {
        let schema = h.get("schema").and_then(Value::as_str).unwrap_or("");
        let version = h.get("schema_version").and_then(Value::as_u64);
        if schema != SCHEMA || version != Some(u64::from(generated::SCHEMA_VERSION)) {
            bail!(
                "schema {schema:?} version {version:?}; this reader knows {SCHEMA:?} version {}",
                generated::SCHEMA_VERSION
            );
        }
        // which fields the file holds, against the inventory
        let fields = strings(h, "fields")?;
        let mut others = strings(h, "others")?;
        let hash = string(h, "schema_hash")?;
        if hash != generated::SCHEMA_HASH {
            // a known earlier inventory: its file holds none of the (conditional) fields that
            // inventory did not store; those it listed as aliases (z_near, z_far) are absent here,
            // which means the same thing (still the alias)
            match generated::PREVIOUS_HASHES.iter().find(|(p, _)| *p == hash) {
                Some((_, absent)) if !fields.iter().any(|f| absent.contains(&f.as_str())) => {
                    others.retain(|o| !absent.contains(&o.as_str()));
                }
                Some(_) => bail!("schema_hash is an earlier inventory's, but the file holds fields it did not store"),
                None => bail!(
                    "written from another inventory (schema_hash differs): regenerate with tools/phase3/gen_rust_state.py"
                ),
            }
        }
        let stored: BTreeMap<&str, bool> = generated::STORED.iter().copied().collect();
        let other: BTreeMap<&str, bool> = generated::OTHERS.iter().map(|&(p, _, a)| (p, a)).collect();
        for f in &fields {
            if !stored.contains_key(f.as_str()) {
                bail!("field {f} is not a stored field of this schema");
            }
        }
        for f in &others {
            if !other.contains_key(f.as_str()) {
                bail!("{f} is not an alias, object, rebuilt or transient field of this schema");
            }
        }
        let have: Have = fields.iter().chain(&others).cloned().collect();
        let in_order: Vec<&str> = generated::STORED.iter().map(|s| s.0).filter(|p| have.contains(*p)).collect();
        if in_order != fields.iter().map(String::as_str).collect::<Vec<_>>() {
            bail!("header fields are not in inventory order (or repeat)");
        }
        for (p, always) in generated::STORED.iter().copied().chain(generated::OTHERS.iter().map(|&(p, _, a)| (p, a))) {
            let parent = p.rsplit_once('.').map_or("", |x| x.0);
            if always && !have.contains(p) && (parent == "sim" || have.contains(parent)) {
                bail!("missing field {p}");
            }
        }
        let classes = string_map(h, "classes")?;
        for (p, c) in generated::OBJECTS {
            if (*p == "sim" || have.contains(*p)) && classes.get(*p).map(String::as_str) != Some(*c) {
                bail!("object {p}: class {:?}, the inventory says {c}", classes.get(*p));
            }
        }
        if classes.len() != generated::OBJECTS.iter().filter(|(p, _)| *p == "sim" || have.contains(*p)).count() {
            bail!("header classes name objects this schema does not have");
        }
        // the state, typed
        let mut cols = Cols::new(src);
        let sim = Sim::decode(&mut cols, &have, "sim")?;
        let unused = cols.unused();
        if !unused.is_empty() {
            bail!("{} columns no field reads, e.g. {:?}", unused.len(), &unused[..unused.len().min(3)]);
        }
        generated::check_rules(&sim)?;
        let meta = Meta {
            seed: h.get("seed").and_then(Value::as_i64).ok_or_else(|| Error::new("header: seed"))?,
            tick: h.get("tick").and_then(Value::as_i64).ok_or_else(|| Error::new("header: tick"))?,
            config_before: string(h, "config_before")?,
            config_after: string(h, "config_after")?,
            strain: match h.get("strain") {
                Some(Value::Null) => None,
                Some(Value::String(s)) => Some(s.clone()),
                _ => bail!("header: strain is neither null nor a string"),
            },
            events: strings(h, "events")?,
            map_sha256: string_map(h, "map_sha256")?,
            others,
            provenance: h.get("provenance").cloned().unwrap_or(Value::Null),
        };
        for (k, s) in [("config_before", &meta.config_before), ("config_after", &meta.config_after)] {
            if let Err(e) = serde_json::from_str::<Value>(s) {
                bail!("header: {k} is not JSON ({e})");
            }
        }
        if meta.seed != sim.seed || meta.tick != sim.tick {
            bail!("header seed/tick {}/{} differ from the state's {}/{}", meta.seed, meta.tick, sim.seed, sim.tick);
        }
        if meta.config_after != sim.cfg.0 {
            bail!("header config_after differs from sim.cfg");
        }
        Ok(Snapshot { meta, sim })
    }

    /// Serialize from the typed state (checked against the inventory's rules first).
    pub fn encode(&self, writer: &str) -> Result<Vec<u8>> {
        let mut out = Out::default();
        let h = self.encode_into(&mut out, writer)?;
        let mut arrays = BTreeMap::new();
        for (name, col) in &out.cols {
            if arrays.insert(name.as_str(), col.as_array()).is_some() {
                bail!("column {name} written twice");
            }
        }
        Ok(fixture::encode(&h, &arrays))
    }

    /// Hand the state's columns to `out` one by one (checked against the inventory's rules
    /// first), and give back the header that goes with them.
    pub fn encode_into(&self, out: &mut Out, writer: &str) -> Result<Map<String, Value>> {
        generated::check_rules(&self.sim)?;
        let mut fields = Vec::new();
        self.sim.encode(out, "sim", &mut fields);
        let have: BTreeSet<&str> =
            fields.iter().map(String::as_str).chain(self.meta.others.iter().map(String::as_str)).collect();
        let classes: Map<String, Value> = generated::OBJECTS
            .iter()
            .filter(|(p, _)| *p == "sim" || have.contains(*p))
            .map(|(p, c)| (p.to_string(), Value::String(c.to_string())))
            .collect();
        let m = &self.meta;
        let mut prov = match &m.provenance {
            Value::Object(o) => o.clone(),
            _ => Map::new(),
        };
        prov.insert("rewritten_by".into(), Value::String(writer.to_string()));
        let mut h = Map::new();
        h.insert("schema".into(), SCHEMA.into());
        h.insert("schema_version".into(), generated::SCHEMA_VERSION.into());
        h.insert("schema_hash".into(), generated::SCHEMA_HASH.into());
        h.insert("seed".into(), m.seed.into());
        h.insert("tick".into(), m.tick.into());
        h.insert("config_before".into(), m.config_before.clone().into());
        h.insert("config_after".into(), m.config_after.clone().into());
        h.insert("strain".into(), m.strain.clone().map_or(Value::Null, Value::String));
        h.insert("events".into(), m.events.clone().into());
        h.insert(
            "map_sha256".into(),
            Value::Object(m.map_sha256.iter().map(|(k, v)| (k.clone(), v.clone().into())).collect()),
        );
        h.insert("fields".into(), fields.into());
        h.insert("others".into(), m.others.clone().into());
        h.insert("classes".into(), Value::Object(classes));
        h.insert("provenance".into(), Value::Object(prov));
        Ok(h)
    }

    pub fn write(&self, path: impl AsRef<Path>, writer: &str) -> Result<()> {
        let path = path.as_ref();
        let bytes = self.encode(writer)?;
        let tmp = path.with_extension(format!("zsfx.{}.tmp", std::process::id()));
        std::fs::write(&tmp, &bytes)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::HELD_GENERATORS;

    #[test]
    fn held_generators_are_the_inventorys_rng_rows() {
        let tsv =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/phase3/state_inventory.tsv"))
                .expect("state_inventory.tsv");
        let rows: Vec<&str> = tsv
            .lines()
            .filter_map(|l| {
                let c: Vec<&str> = l.split('\t').collect();
                (c.len() > 3 && c[1] == "stored" && c[3] == "rng").then_some(c[0])
            })
            .collect();
        assert_eq!(rows, HELD_GENERATORS);
    }
}
