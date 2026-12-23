//! What happened (Phase 3 D2, docs/engine-phase3-d.md).
//!
//! - [`record`]: writing it down tick by tick, beside the run;
//! - [`pack`]: a day of it as columns of a save file;
//! - [`kinds`]: who and what each kind of line in the log is about, and who of them knows;
//! - [`facts`]: names, families and the map;
//! - [`view`]: questions about it, asked at a moment of it;
//! - [`cursor`]: going through it in order.

pub mod cursor;
pub mod facts;
pub mod kinds;
pub(crate) mod pack;
pub mod record;
pub mod view;

pub use cursor::Cursor;
pub use facts::Facts;
pub use kinds::What;
pub use record::{Recorder, FOUND_OUT, WAS_THERE};
pub use view::{History, View};
