//! The county as a place: streets, houses, trees and people one can recognize, for the Phase 3F
//! prototype (docs/phase-3f-prototype.md). An experiment: it may be thrown away or rewritten.
//!
//! - [`land`]: what the ground is like, and how each building sits on its lot;
//! - [`mesh`], [`build`], [`models`]: triangles, buildings, vehicles;
//! - [`chunk`]: a square of the county with all that stands in it; [`loader`]: made on a thread;
//! - [`folk`]: how each person looks, for good; [`face`]: their portrait;
//! - [`gait`]: how someone gets from one tick's place to the next, at a pace that legs have;
//! - [`plan`], [`furnish`]: a building's rooms as a place, with doors, windows and furniture, worked out
//!   when it is opened; [`inside`]: that as a mesh, and [`indoors`]: those who are in it;
//! - [`scars`]: what the outbreak has left on the ground, from the run's log;
//! - [`staged`]: scenes made up to show what rooms can show, never part of a run;
//! - [`street`]: one street through an outbreak, lost and held, for comparing;
//! - [`live`]: who and what moves in view, as buffers for the graphics card, and the lights.
//!
//! All of it follows from the map and from snapshots. Nothing here is told to the engine.

pub mod bays;
pub mod build;
pub mod chunk;
pub mod clash;
pub mod face;
pub mod folk;
pub mod furnish;
pub mod gait;
pub mod gallery;
pub mod indoors;
pub mod inside;
pub mod land;
pub mod lanes;
pub mod live;
pub mod loader;
pub mod mesh;
pub mod models;
pub mod parking;
pub mod plan;
pub mod scars;
pub mod staged;
pub mod street;
pub mod walls;
