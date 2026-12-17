//! The county's geography (Milestone B3a): the map loader, the derived indexes, the spatial
//! trees and the synthetic county generator, each a port of the reference engine's code.
//!
//! The World type itself is the B1 state struct ([`crate::state::generated::World`]), so a
//! world built here is encoded exactly as a tick-zero snapshot encodes it.

pub mod csgraph;
pub mod derived;
pub mod edt;
pub mod kdtree;
pub mod map;
pub mod names;
pub mod roadindex;
pub mod worldgen;

pub use crate::state::generated::World;
