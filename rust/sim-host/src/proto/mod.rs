//! The county as a place: streets, houses, trees and people one can recognize, for the Phase 3F
//! prototype (docs/phase-3f-prototype.md). An experiment: it may be thrown away or rewritten.
//!
//! - [`land`]: what the ground is like, and how each building sits on its lot;
//! - [`mesh`], [`build`], [`models`]: triangles, buildings, vehicles;
//! - [`chunk`]: a square of the county with all that stands in it; [`loader`]: made on a thread;
//! - [`folk`]: how each person looks, for good;
//! - [`gait`]: how someone gets from one tick's place to the next, at a pace that legs have;
//! - [`live`]: who and what moves in view, as buffers for the graphics card, and the lights.
//!
//! All of it follows from the map and from snapshots. Nothing here is told to the engine.

pub mod build;
pub mod chunk;
pub mod folk;
pub mod gait;
pub mod land;
pub mod live;
pub mod loader;
pub mod mesh;
pub mod models;
pub mod parking;
