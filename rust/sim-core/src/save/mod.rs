//! Saves (Phase 3 D1, docs/engine-phase3-d.md): a run in a folder of its own that can be stopped
//! at any moment, by the player, the phone or a flat battery, and carried on as if it had not been.
//!
//! - [`store`]: the run's folder: the start, its checkpoints and its history, and what is done
//!   when one of them is damaged;
//! - [`archive`]: one file: compressed, checksummed columns, written and read one at a time;
//! - [`disk`]: writing a file so that it is there whole or not at all;
//! - [`error`]: what can be wrong with a save.
//!
//! The `.zsfx` snapshots of the stage harness (`state::Snapshot::encode`) stay as they were.

pub mod archive;
pub mod disk;
pub mod error;
pub mod store;

pub use archive::digest;
pub use error::{Kind, SaveError};
pub use store::{Checkpoint, Policy, Restored, Store};
