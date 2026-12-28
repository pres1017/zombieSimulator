//! Milestone B3: building a run from configuration, map data and a seed, without Python.
//!
//! B3a covers the configuration ([`config`], read with the PyYAML-compatible [`yaml`] reader
//! into [`py::Py`] values), the strain ([`strain`]) and the geography (map loading, derived
//! indexes, the synthetic county). Each stage is compared with the reference engine by
//! `tools/phase3/export_stage.py`; see `docs/engine-phase3-b3a.md`.

pub mod config;
pub mod py;
pub mod rules;
pub mod severity;
pub mod stage;
pub mod strain;
pub mod yaml;
