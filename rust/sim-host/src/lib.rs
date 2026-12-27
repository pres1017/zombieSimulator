//! A run in play, for an app to show (Phase 3 E, docs/engine-phase3-e.md).
//!
//! - [`host`]: the run on a thread of its own: played, paused, saved and asked by messages;
//! - [`snap`]: how everyone stands after a tick, copied out for the screen;
//! - [`map`]: what of the county never changes, and [`way`]: how a car gets from one place to another;
//! - [`scene`]: what of a snapshot is in view, as a buffer the graphics card can take;
//! - [`card`]: what there is to tell of a person, a building, one of the undead; [`tell`]: in words;
//! - [`story`]: what a person and a family have been through, and whom an infection came from;
//! - [`proto`]: the county as streets, houses and people one can recognize (Phase 3 F, a prototype);
//! - [`runs`]: the runs kept on this device.
//!
//! Nothing here knows Godot, and nothing in the engine knows of this. The screen only ever sees
//! copies, so it cannot change a run (`tests/host.rs` holds it to that).

mod beyond;
pub mod card;
pub mod ground;
pub mod heap;
pub mod host;
pub mod map;
pub mod marks;
pub mod proto;
pub mod runs;
pub mod scene;
pub mod snap;
pub mod story;
pub mod tell;
pub mod way;

pub use host::{Host, Phase, Setup, Status};
pub use map::Map;
pub use scene::{Kind, Scene};
pub use sim_core::init::{rules, severity};
pub use sim_core::ENGINE_REV;
pub use snap::Snap;
