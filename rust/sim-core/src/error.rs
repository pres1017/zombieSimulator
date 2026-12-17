use std::fmt;

/// One error type for the crate: what went wrong, in words. Inputs here are files the
/// engine reads (maps, fixtures), so a message naming the file and the field is what a
/// caller needs; there is nothing to match on yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl Error {
    pub fn new(msg: impl Into<String>) -> Self {
        Error(msg.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// `Err(Error)` from a format string.
#[macro_export]
macro_rules! bail {
    ($($t:tt)*) => { return Err($crate::Error::new(format!($($t)*))) };
}
