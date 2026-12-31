//! The zombiesim engine in Rust (Phase 3, Milestone A: the road network and route search).
//!
//! No Python and no platform code: this crate is what the phone apps will link.
//! It grew out of a simulation in Python, which now lives only on the branch `simulation`
//! (`docs/python-simulation.md`). Comments that name `zombiesim/...py`, `Sim.step` and the like
//! say where an idea came from; the files are there, not here.

// `chunks_exact(4)` reads as well as `as_chunks`, and is everywhere in the readers
#![allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]

pub mod csr;
pub mod dijkstra;
pub mod error;
pub mod fixture;
pub mod geo;
pub mod history;
pub mod init;
pub mod npz;
pub mod observe;
pub mod pop;
pub mod replay;
pub mod rng;
pub mod roads;
pub mod router;
pub mod save;
pub mod sha256;
pub mod start;
pub mod state;
pub mod tick;

/// Bump when a change makes the same seed and config play out differently. A save says which
/// engine wrote it, so a run carried on by another one is known not to be the run a fresh start
/// would give (docs/engine-phase3-d.md).
pub const ENGINE_REV: u32 = 19;

pub use error::Error;
