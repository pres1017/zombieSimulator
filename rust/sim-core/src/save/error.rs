//! What can be wrong with a save, by kind: a caller (the phone's list of saves) shows a newer
//! app's save, a damaged one and a full disk differently, and only some are worth trying again.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// There is nothing by that name.
    Missing,
    /// Not one of our files at all.
    NotASave,
    /// The end of the file is missing: writing it was cut short.
    Incomplete,
    /// The contents do not match their checksums, or do not hold together.
    Damaged,
    /// Written by a newer version of the engine than this one.
    Newer,
    /// Written with a layout of the state this engine no longer reads.
    Unsupported,
    /// Another process has the run open.
    Busy,
    /// The disk refused (full, read only, gone).
    Io,
    /// Not allowed now, or not with this run.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveError {
    pub kind: Kind,
    pub what: String,
}

impl SaveError {
    pub fn new(kind: Kind, what: impl Into<String>) -> SaveError {
        SaveError { kind, what: what.into() }
    }

    /// The same, saying which file.
    pub fn at(mut self, file: &std::path::Path) -> SaveError {
        self.what = format!("{}: {}", file.display(), self.what);
        self
    }

    /// Will this file never be readable, by any version of the engine?
    pub fn hopeless(&self) -> bool {
        matches!(self.kind, Kind::Missing | Kind::NotASave | Kind::Incomplete | Kind::Damaged)
    }
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let k = match self.kind {
            Kind::Missing => "missing",
            Kind::NotASave => "not a save",
            Kind::Incomplete => "incomplete",
            Kind::Damaged => "damaged",
            Kind::Newer => "from a newer version",
            Kind::Unsupported => "from an unsupported version",
            Kind::Busy => "in use",
            Kind::Io => "disk error",
            Kind::Refused => "refused",
        };
        write!(f, "{k}: {}", self.what)
    }
}

impl std::error::Error for SaveError {}

impl From<std::io::Error> for SaveError {
    fn from(e: std::io::Error) -> SaveError {
        let kind = if e.kind() == std::io::ErrorKind::NotFound { Kind::Missing } else { Kind::Io };
        SaveError::new(kind, e.to_string())
    }
}

impl From<SaveError> for crate::Error {
    fn from(e: SaveError) -> crate::Error {
        crate::Error::new(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, SaveError>;
