//! The few things a save does to the disk, all through here: writing a file so that it is
//! either all there under its name or not there at all, and removing one. Tests stop it at any
//! chosen operation, as a killed process or a full disk would.

use std::cell::Cell;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use super::error::Result;

/// What an unfinished file is called; whatever ends so is swept away when a run is opened.
pub const TMP: &str = ".tmp";

#[derive(Default)]
pub struct Disk {
    ops: Cell<u64>,
    stop_at: Cell<Option<u64>>,
}

impl Disk {
    /// For tests: the `n`-th operation from now fails, and every one after it, as if the process
    /// had died there. A write that fails leaves the first half of what it was given.
    pub fn stop_after(&self, n: u64) {
        self.stop_at.set(Some(self.ops.get() + n));
    }

    /// Operations done so far (writes, syncs, renames, removals).
    pub fn ops(&self) -> u64 {
        self.ops.get()
    }

    fn step(&self) -> io::Result<()> {
        let n = self.ops.get();
        self.ops.set(n + 1);
        match self.stop_at.get() {
            Some(s) if n >= s => Err(io::Error::other("stopped here (a test)")),
            _ => Ok(()),
        }
    }

    /// Write `path` through a temporary file next to it: filled by `fill`, synced to the disk,
    /// and only then given its name. On an error the name is untouched.
    pub fn write<T>(&self, path: &Path, fill: impl FnOnce(&mut dyn Write) -> Result<T>) -> Result<T> {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(TMP);
        let tmp = path.with_file_name(name);
        let done = self.write_tmp(&tmp, fill).and_then(|v| {
            self.step()?;
            fs::rename(&tmp, path)?;
            self.sync_dir(path)?;
            Ok(v)
        });
        if done.is_err() {
            let _ = self.remove(&tmp); // a full disk gets its space back
        }
        done
    }

    fn write_tmp<T>(&self, tmp: &Path, fill: impl FnOnce(&mut dyn Write) -> Result<T>) -> Result<T> {
        self.step()?;
        let mut w = BufWriter::with_capacity(1 << 18, Counted { file: File::create(tmp)?, disk: self });
        let v = fill(&mut w)?;
        w.flush()?;
        self.step()?;
        w.get_ref().file.sync_all()?;
        Ok(v)
    }

    /// The new name itself must reach the disk. Not every system lets a folder be synced.
    fn sync_dir(&self, path: &Path) -> io::Result<()> {
        self.step()?;
        if let Some(dir) = path.parent().filter(|_| cfg!(unix)) {
            File::open(dir)?.sync_all()?;
        }
        Ok(())
    }

    pub fn remove(&self, path: &Path) -> io::Result<()> {
        self.step()?;
        fs::remove_file(path)
    }
}

struct Counted<'a> {
    file: File,
    disk: &'a Disk,
}

impl Write for Counted<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if let Err(e) = self.disk.step() {
            let _ = self.file.write_all(&b[..b.len() / 2]);
            return Err(e);
        }
        self.file.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
