//! The zombiesim engine in Rust (Phase 3, Milestone A: the road network and route search).
//!
//! No Python and no platform code: this crate is what the phone apps will link.
//! The Python engine in `zombiesim/` stays the reference; every port here is checked
//! against fixtures recorded from it (see `docs/engine-phase3.md`).

pub mod csr;
pub mod dijkstra;
pub mod error;
pub mod fixture;
pub mod geo;
pub mod init;
pub mod npz;
pub mod pop;
pub mod replay;
pub mod rng;
pub mod roads;
pub mod router;
pub mod sha256;
pub mod start;
pub mod state;
pub mod tick;

pub use error::Error;
