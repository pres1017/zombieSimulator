//! A run in its folder.
//!
//! ```text
//! base.zsav           the start, whole; written last when a run is made, never again
//! plans.zsav          the residents' weekly plans; never written again
//! ck/00000012.zsav    a checkpoint: the state at the end of a tick, less what is as in the base,
//!                     and which parts of the history lead up to it
//! hist/*.zsav         the past, in parts of at most a day: the log, and where everyone was
//!                     (`history`); a part is never changed
//! lock                held while a process has the run open
//! ```
//!
//! **What makes it safe.** Every file is written beside its name, synced, and only then named
//! ([`super::disk`]); nothing is ever changed in place. A checkpoint is written after the parts
//! of the history it names, and only when it is there are older files removed. So whenever the
//! process dies, the checkpoint before is whole and so is everything it names; what an unfinished
//! save left behind is swept up later.
//!
//! **History is not state.** The engine never reads its own log. The log between checkpoints is
//! held in memory, goes to disk with the next one, and is let go. If the process dies in between,
//! the ticks after the last checkpoint run again and, the engine being deterministic, log the same.
//!
//! **Going back.** Restoring an older checkpoint and playing on starts another branch from it.
//! Both branches keep their own parts, so a later save made before going back still has its past.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use serde_json::{json, Map, Value};
use xxhash_rust::xxh3::Xxh3Default;

use super::archive::{Base, Reader, Writer};
use super::disk::{Disk, TMP};
use super::error::{Kind, Result, SaveError};
use crate::fixture::{Array, Fixture};
use crate::history::record::Day;
use crate::history::{pack, Facts, History};
use crate::state::codec::Out;
use crate::state::{generated, Snapshot};
use crate::tick::routine::Plans;
use crate::tick::Run;
use crate::ENGINE_REV;

const WRITER: &str = "zombiesim";
pub(crate) const LOG: &str = "log";
/// Where every [`pack::LINES`]th line of the log begins, and where it ends.
pub(crate) const MARKS: &str = "log.at";

/// When to save by itself, and what to keep. A named save is kept until it is deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// Ticks between automatic checkpoints, counted on the clock (0: none).
    pub every: i64,
    /// The newest automatic checkpoints to keep, damaged ones not counted. At least two are,
    /// however low this is: one to go back to if the other is damaged.
    pub keep: usize,
    /// And the last one of each of this many days.
    pub keep_days: usize,
}

impl Default for Policy {
    fn default() -> Policy {
        Policy { every: 72, keep: 3, keep_days: 0 }
    }
}

/// A part of the history: the log lines `first..first + n` of the run, all of one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub file: String,
    pub id: String,
    pub day: i64,
    pub first: u64,
    pub n: u64,
    /// The ticks of its first and last line.
    pub t0: i64,
    pub t1: i64,
    /// The ticks `from..to` it says everything of (`history::Recorder`); None for the log alone.
    pub whole: Option<(i64, i64)>,
}

/// A checkpoint, as the list of saves shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Checkpoint {
    /// Saves are numbered as they are made.
    pub seq: u64,
    /// The checkpoint this one was played on from.
    pub parent: Option<u64>,
    /// The player's name for it; None for an automatic one.
    pub name: Option<String>,
    pub tick: i64,
    /// Seconds since 1970, by the clock of the device that saved it.
    pub saved_at: u64,
    pub day: i64,
    /// Minutes since midnight.
    pub minute: f64,
    pub living: i64,
    pub infected: i64,
    pub dead: i64,
    pub escaped: i64,
    pub undead: i64,
    /// The engines this run was played on, and from which tick each.
    pub engines: Vec<(u32, i64)>,
    pub history: Vec<Part>,
    /// Bytes on disk, without the base and the history.
    pub size: u64,
}

impl Checkpoint {
    /// Log lines up to here.
    pub fn events(&self) -> u64 {
        self.history.last().map_or(0, |p| p.first + p.n)
    }
}

/// A run read back, and what there was to say about it.
pub struct Restored {
    pub run: Run,
    /// None: the start, before any checkpoint.
    pub from: Option<Checkpoint>,
    /// Newer checkpoints that could not be read, and why.
    pub skipped: Vec<(PathBuf, SaveError)>,
    /// Parts of the past that are missing or not what was saved (not every damage: see
    /// [`Store::check_history`]). The run itself is whole and can be played on.
    pub lost_history: Vec<(Part, SaveError)>,
    /// The save was made by an engine that plays differently: from here on this is not what a
    /// fresh run of the same seed would give.
    pub other_engine: Option<u32>,
}

pub struct Store {
    dir: PathBuf,
    base: Arc<Reader>,
    lock: Option<File>,
    pub disk: Disk,
    pub policy: Policy,
    /// The checkpoint the run in play stands on.
    head: Option<Checkpoint>,
    next: u64,
    /// Checkpoints written or read through since the folder was opened: can they be played?
    sound: HashMap<u64, bool>,
    facts: OnceLock<Arc<Facts>>,
}

fn refused(what: impl Into<String>) -> SaveError {
    SaveError::new(Kind::Refused, what)
}

fn damaged(e: impl std::fmt::Display) -> SaveError {
    SaveError::new(Kind::Damaged, e.to_string())
}

/// Write a snapshot's columns, and give back its header.
fn put_state(w: &mut Writer, snap: &Snapshot) -> Result<Value> {
    let mut out = Out::to_sink(|name, col| w.put(name, &col));
    let h = snap.encode_into(&mut out, WRITER);
    h.map(Value::Object).map_err(|e| refused(format!("the state breaks its own rules: {e}")))
}

/// Is a save for this engine to play? Not one of a newer engine, even if its state is laid out the
/// same: people in it have done what this engine's never would, and playing on here would take
/// that back. And not one laid out as this engine cannot read.
fn for_us(r: &Reader) -> Result<()> {
    let Some(rev) = r.meta["engine"].as_u64() else {
        return Err(damaged("it does not say which engine wrote it").at(&r.path));
    };
    if rev > u64::from(ENGINE_REV) {
        let what = format!("written by engine {rev}; this is engine {ENGINE_REV}");
        return Err(SaveError::new(Kind::Newer, what).at(&r.path));
    }
    let hash = r.meta["state"]["schema_hash"].as_str().unwrap_or_default();
    if hash != generated::SCHEMA_HASH && !generated::PREVIOUS_HASHES.iter().any(|(p, _)| *p == hash) {
        let what = format!("its state is laid out as engine {rev} had it; this is engine {ENGINE_REV}");
        return Err(SaveError::new(Kind::Unsupported, what).at(&r.path));
    }
    Ok(())
}

/// Read a snapshot back from a save's columns and the header kept in its `meta`.
fn get_state(r: &Reader) -> Result<Snapshot> {
    for_us(r)?;
    Snapshot::from_source(&r.meta["state"], r).map_err(|e| damaged(e).at(&r.path))
}

impl Store {
    /// Make a run's folder from a native start and its companion (the weekly plans), and open it.
    pub fn create(dir: &Path, snap: Snapshot, native: Vec<u8>) -> Result<(Store, Run)> {
        Store::create_on(Disk::default(), dir, snap, native)
    }

    /// [`Store::create`] on a disk of the caller's (tests: one that fails).
    pub fn create_on(disk: Disk, dir: &Path, snap: Snapshot, native: Vec<u8>) -> Result<(Store, Run)> {
        fs::create_dir_all(dir.join("ck"))?;
        fs::create_dir_all(dir.join("hist"))?;
        let lock = lock(dir)?;
        let base = dir.join("base.zsav");
        if base.exists() {
            return Err(refused("there is already a run here").at(dir));
        }
        let mut run = Run::new(snap).map_err(damaged)?;
        if !run.between_ticks() || run.sim().tick != 0 {
            return Err(refused("a run is made from its start, at tick 0"));
        }
        let sha = crate::sha256::hex(&native);
        let fx = Fixture::parse(native).map_err(damaged)?;
        run.attach_plans(Plans::from_source(&fx.header, &fx, sha.clone(), "plans.zsav").map_err(damaged)?)
            .map_err(|e| refused(e.to_string()))?;
        let plans_id = write_file(&disk, &dir.join("plans.zsav"), None, |w| {
            for name in fx.names() {
                let (d, b) = fx.column(name).map_err(damaged)?;
                w.put_bytes(name.to_string(), d, b);
            }
            Ok(json!({"kind": "plans", "sha256": sha, "header": fx.header}))
        })?
        .0;
        drop(fx);
        run.record();
        write_file(&disk, &base, None, |w| {
            let state = put_state(w, run.snapshot())?;
            Ok(json!({"kind": "base", "engine": ENGINE_REV, "plans": plans_id, "state": state}))
        })?;
        // everything later leans on these two: read them back before saying the run is there
        for f in ["plans.zsav", "base.zsav"] {
            let whole = Reader::open(&dir.join(f)).and_then(|r| r.verify());
            if let Err(e) = whole {
                let _ = disk.remove(&base);
                return Err(e);
            }
        }
        Ok((Store::open_with(disk, dir, Some(lock))?, run))
    }

    /// Open a run's folder to play it. Reads no state yet; sweeps up what an interrupted save
    /// left. Refused while another process has it open.
    pub fn open(dir: &Path) -> Result<Store> {
        if !dir.join("base.zsav").exists() {
            return Err(SaveError::new(Kind::Missing, "no run here").at(dir));
        }
        let lock = lock(dir)?;
        Store::open_with(Disk::default(), dir, Some(lock))
    }

    /// Open a run's folder only to look: works while it is being played, and saves nothing.
    pub fn open_read_only(dir: &Path) -> Result<Store> {
        Store::open_with(Disk::default(), dir, None)
    }

    fn open_with(disk: Disk, dir: &Path, lock: Option<Option<File>>) -> Result<Store> {
        let base = Arc::new(Reader::open(&dir.join("base.zsav"))?);
        let mut s = Store {
            dir: dir.to_path_buf(),
            base,
            // a system without file locks still gets to play: Some(None)
            lock: None,
            disk,
            policy: Policy::default(),
            head: None,
            next: 0,
            sound: HashMap::new(),
            facts: OnceLock::new(),
        };
        let writable = lock.is_some();
        s.lock = lock.flatten();
        if writable {
            for d in [dir.to_path_buf(), dir.join("ck"), dir.join("hist")] {
                for f in fs::read_dir(d)? {
                    let f = f?.path();
                    if f.to_string_lossy().ends_with(TMP) {
                        s.disk.remove(&f)?;
                    }
                }
            }
        }
        s.next = if writable { s.numbered()?.last().map_or(1, |x| x.0 + 1) } else { 0 };
        Ok(s)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The checkpoint the run in play stands on.
    pub fn head(&self) -> Option<&Checkpoint> {
        self.head.as_ref()
    }

    /// The checkpoint files there are, by number.
    fn numbered(&self) -> Result<Vec<(u64, PathBuf)>> {
        let mut v = vec![];
        for f in fs::read_dir(self.dir.join("ck"))? {
            let f = f?.path();
            let stem = f.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".zsav"));
            if let Some(seq) = stem.and_then(|s| s.parse().ok()) {
                v.push((seq, f));
            }
        }
        v.sort();
        Ok(v)
    }

    fn file_of(&self, seq: u64) -> PathBuf {
        self.dir.join("ck").join(format!("{seq:08}.zsav"))
    }

    /// Every save, oldest first, with those that cannot be played and why. Reads only what the
    /// list shows; [`Store::restore`] checks the state, [`Store::check_history`] the past.
    pub fn list(&self) -> Result<Vec<(PathBuf, Result<Checkpoint>)>> {
        Ok(self.numbered()?.into_iter().map(|(_, f)| (f.clone(), self.look(&f).map(|x| x.1))).collect())
    }

    /// A checkpoint's index. One that is not for this engine is an error that is not hopeless,
    /// here as everywhere: it is shown as such, never played, and never tidied away.
    fn look(&self, f: &Path) -> Result<(Reader, Checkpoint)> {
        let r = Reader::open(f)?.with_base(&self.base)?;
        for_us(&r)?;
        let c = checkpoint_of(&r).ok_or_else(|| damaged("it does not say what it is").at(f))?;
        Ok((r, c))
    }

    /// The run as it was when it was last saved. A damaged or unfinished checkpoint is passed
    /// over for the one before; one that is whole but not for this engine is not, since playing
    /// on from an older one behind the player's back would lose what they did since.
    pub fn restore_latest(&mut self) -> Result<Restored> {
        let mut skipped: Vec<(PathBuf, SaveError)> = vec![];
        for (seq, f) in self.numbered()?.into_iter().rev() {
            match self.restore(seq) {
                Ok(mut r) => {
                    r.skipped = skipped;
                    return Ok(r);
                }
                Err(e) if e.hopeless() => skipped.push((f, e)),
                Err(e) => return Err(e),
            }
        }
        match skipped.first() {
            None => self.restore_start(),
            Some((_, e)) => Err(SaveError::new(
                e.kind,
                format!("none of the {} saves can be read; the newest: {}", skipped.len(), e.what),
            )),
        }
    }

    /// The run at one of its saves. The next save goes on from there. All of the state is checked.
    /// Of the history only that every part is there and is the one that was saved: reading a
    /// hundred days of log would keep the player waiting. [`Store::check_history`] reads it all.
    pub fn restore(&mut self, seq: u64) -> Result<Restored> {
        let back = self.read_back(seq);
        match &back {
            Ok(_) => drop(self.sound.insert(seq, true)),
            Err(e) if e.hopeless() => drop(self.sound.insert(seq, false)),
            Err(_) => {}
        }
        back
    }

    fn read_back(&mut self, seq: u64) -> Result<Restored> {
        let (r, ck) = self.look(&self.file_of(seq))?;
        let run = self.run_from(&r)?;
        if run.sim().log.n != ck.events() as i64 || run.sim().tick != ck.tick {
            return Err(damaged("its history is not the one of its state").at(&r.path));
        }
        let lost = ck.history.iter().filter_map(|p| Some((p.clone(), self.part(p).err()?))).collect();
        let last = ck.engines.last().map(|e| e.0);
        self.head = Some(ck.clone());
        Ok(Restored {
            run,
            from: Some(ck),
            skipped: vec![],
            lost_history: lost,
            other_engine: last.filter(|&e| e != ENGINE_REV),
        })
    }

    /// The run at its start.
    pub fn restore_start(&mut self) -> Result<Restored> {
        let run = self.run_from(&self.base)?;
        self.head = None;
        let made = self.base.meta["engine"].as_u64().unwrap_or(0) as u32;
        let other_engine = Some(made).filter(|&e| e != ENGINE_REV);
        Ok(Restored { run, from: None, skipped: vec![], lost_history: vec![], other_engine })
    }

    fn run_from(&self, r: &Reader) -> Result<Run> {
        let mut run = Run::new(get_state(r)?).map_err(|e| damaged(e).at(&r.path))?;
        let p = Reader::open(&self.dir.join("plans.zsav"))?;
        if self.base.meta["plans"].as_str() != Some(&p.id) {
            return Err(damaged("not the plans this run was made with").at(&p.path));
        }
        let sha = p.meta["sha256"].as_str().unwrap_or_default().to_string();
        let plans = Plans::from_source(&p.meta["header"], &p, sha, "plans.zsav");
        let attached = plans.and_then(|mut x| {
            x.vouched = true;
            run.attach_plans(x)
        });
        attached.map_err(|e| damaged(e).at(&p.path))?;
        run.record();
        Ok(run)
    }

    /// To be called after each tick: saves when the policy says one is due. An error is for the
    /// player to hear of; the run is as it was, and can go on.
    pub fn after_tick(&mut self, run: &mut Run) -> Result<Option<&Checkpoint>> {
        if self.policy.every > 0 && run.sim().tick % self.policy.every == 0 {
            return self.checkpoint(run, None).map(Some);
        }
        Ok(None)
    }

    /// Save the run now, between two ticks: under a name, to be kept, or as an automatic
    /// checkpoint. On an error nothing is lost: the run goes on, the older saves are as they
    /// were, and the history not yet written goes with the next save.
    pub fn checkpoint(&mut self, run: &mut Run, name: Option<&str>) -> Result<&Checkpoint> {
        if self.next == 0 {
            return Err(refused("the run was opened only to look"));
        }
        if !run.between_ticks() {
            return Err(refused("a run can be saved only between ticks"));
        }
        let had = self.head.as_ref().map_or(0, Checkpoint::events);
        let key = |v: &Value| v.get("start_key").cloned();
        if run.sim().log.n != had as i64 + run.snap.meta.events.len() as i64
            || key(&run.snap.meta.provenance) != key(&self.base.meta["state"]["provenance"])
        {
            return Err(refused("this is not the run that was made here or restored from here"));
        }
        // the log goes to the history, not into the state
        let log = std::mem::take(&mut run.snap.meta.events);
        match self.save(run, name, &log) {
            Ok(ck) => {
                self.next = ck.seq + 1;
                self.sound.insert(ck.seq, true);
                self.head = Some(ck);
                if let Some(rec) = &mut run.recorder {
                    rec.written();
                }
                // the save is made: failing to tidy up only leaves something for the next time
                let _ = self.tidy();
                Ok(self.head.as_ref().unwrap())
            }
            Err(e) => {
                run.snap.meta.events = log;
                Err(e)
            }
        }
    }

    fn save(&self, run: &mut Run, name: Option<&str>, log: &[String]) -> Result<Checkpoint> {
        let (tick, per_day) = (run.sim().tick, run.sim().ticks_per_day.max(1));
        let mut parts = self.head.as_ref().map_or(vec![], |h| h.history.clone());
        let mut at = parts.last().map_or(0, |p| p.first + p.n);
        for (day, lines, whole) in pending(run, log)? {
            parts.push(self.write_part(day, at, lines, whole.as_ref())?);
            at += lines.len() as u64;
        }
        let parts = self.join_days(parts, tick / per_day);
        let c = crate::tick::census(run);
        let mut engines = self.head.as_ref().map_or(vec![], |h| h.engines.clone());
        if engines.is_empty() {
            engines.push((self.base.meta["engine"].as_u64().unwrap_or(0) as u32, 0));
        }
        if engines.last().is_none_or(|e| e.0 != ENGINE_REV) {
            engines.push((ENGINE_REV, self.head.as_ref().map_or(0, |h| h.tick)));
        }
        let mut ck = Checkpoint {
            seq: self.next,
            parent: self.head.as_ref().map(|h| h.seq),
            name: name.map(str::to_string),
            tick,
            saved_at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            day: run.day(),
            minute: run.minute().rem_euclid(1440.0),
            living: c.living,
            infected: c.infected,
            dead: c.dead,
            escaped: c.escaped,
            undead: c.zombies,
            engines,
            history: parts,
            size: 0,
        };
        let base = Some(self.base.as_base());
        ck.size = write_file(&self.disk, &self.file_of(ck.seq), base, |w| {
            let mut m = meta_of(&ck);
            m.insert("state".into(), put_state(w, run.snapshot())?);
            Ok(Value::Object(m))
        })?
        .1;
        Ok(ck)
    }

    fn write_part(&self, day: i64, first: u64, lines: &[String], whole: Option<&Day>) -> Result<Part> {
        let mut sum = Xxh3Default::new();
        text_of(lines).for_each(|t| sum.update(t.as_bytes()));
        whole.iter().for_each(|d| d.sum(&mut sum));
        let part = part_of(day, first, lines, whole)?;
        self.put_part(part, sum.digest(), whole, |put| text_of(lines).try_for_each(|t| put(t.as_bytes())))
    }

    /// One part of several that follow each other, copied a block at a time: a day of Navarro is
    /// 16 MB of lines, and midnight should cost no more memory than any other save.
    fn join(&self, parts: &[Part]) -> Result<Part> {
        let mut sum = Xxh3Default::new();
        parts.iter().for_each(|p| sum.update(p.id.as_bytes()));
        let n = parts.iter().map(|p| p.n).sum();
        let noted: Vec<&Part> = parts.iter().filter(|p| p.whole.is_some()).collect();
        let day = match &noted[..] {
            [] => None,
            v => {
                let open = |p: &&Part| Ok((self.part(p)?, p.whole.unwrap(), p.n));
                let mut d = pack::join(&v.iter().map(open).collect::<Result<Vec<_>>>()?)?;
                // (lines logged as the day began, before anything was noted of it)
                let before: u64 = parts.iter().take_while(|p| p.whole.is_none()).map(|p| p.n).sum();
                d.refs.iter_mut().for_each(|r| r.line += before as u32);
                d.seen.iter_mut().for_each(|r| r.line += before as u32);
                Some(d)
            }
        };
        let whole = day.as_ref().map(|d| (d.from, d.to));
        let joined = Part { n, t1: parts[parts.len() - 1].t1, whole, ..parts[0].clone() };
        self.put_part(joined, sum.digest(), day.as_ref(), |put| {
            for (k, p) in parts.iter().filter(|p| p.n > 0).enumerate() {
                if k > 0 {
                    put(b"\n")?;
                }
                self.part(p)?.pieces(LOG, &mut *put)?;
            }
            Ok(())
        })
    }

    /// Write a part under a name that says what is in it (`key`): the same ticks played again
    /// give the same file.
    fn put_part(
        &self,
        mut p: Part,
        key: u64,
        whole: Option<&Day>,
        fill: impl FnOnce(&mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()>,
    ) -> Result<Part> {
        p.file = format!("{:05}-{:010}-{key:016x}.zsav", p.day, p.first);
        let path = self.dir.join("hist").join(&p.file);
        p.id = write_file(&self.disk, &path, None, |w| {
            fill_part(w, whole, fill)?;
            Ok(json!({"kind": "history", "day": p.day, "first": p.first, "n": p.n}))
        })?
        .0;
        Ok(p)
    }

    /// Make one part of each day that is over. A day that cannot be joined (a damaged part, no
    /// room) stays in the parts it is in: that is no reason not to save.
    fn join_days(&self, parts: Vec<Part>, today: i64) -> Vec<Part> {
        let mut out: Vec<Part> = vec![];
        for day in parts.chunk_by(|a, b| a.day == b.day) {
            match (day[0].day < today && day.len() > 1 && one_after_another(day)).then(|| self.join(day)) {
                Some(Ok(p)) => out.push(p),
                _ => out.extend_from_slice(day),
            }
        }
        out
    }

    /// Read these parts of the history through and give back those that are damaged.
    pub fn check_history<'p>(&self, parts: impl IntoIterator<Item = &'p Part>) -> Vec<(Part, SaveError)> {
        let look = |p: &Part| self.lines(p).and_then(|_| self.part(p)?.verify());
        parts.into_iter().filter_map(|p| Some((p.clone(), look(p).err()?))).collect()
    }

    pub(crate) fn part(&self, p: &Part) -> Result<Reader> {
        let f = self.dir.join("hist").join(&p.file);
        let r = Reader::open(&f)?;
        if r.id != p.id {
            return Err(damaged("not the part that was saved").at(&f));
        }
        Ok(r)
    }

    fn lines(&self, p: &Part) -> Result<Vec<String>> {
        lines_in(&self.part(p)?, p)
    }

    /// The log up to a checkpoint, of the ticks `from..to`. Reads only the days it needs.
    pub fn log(&self, ck: &Checkpoint, from: i64, to: i64) -> Result<Vec<String>> {
        let mut out = vec![];
        for p in ck.history.iter().filter(|p| p.t1 >= from && p.t0 < to) {
            out.extend(self.lines(p)?.into_iter().filter(|l| tick_of(l).is_some_and(|t| (from..to).contains(&t))));
        }
        Ok(out)
    }

    /// The past up to a checkpoint, to ask about ([`History::at`]).
    pub fn history(&self, ck: &Checkpoint) -> Result<History> {
        Ok(History::new(self.facts()?, self.dir.join("hist"), ck.history.clone(), vec![], ck.tick))
    }

    /// The past of the run in play up to now, what is not saved yet included.
    pub fn history_of(&self, run: &Run) -> Result<History> {
        let log = &run.snap.meta.events;
        let saved = self.head.as_ref().map_or(vec![], |h| h.history.clone());
        let mut first = saved.last().map_or(0, |p| p.first + p.n);
        let mut held = vec![];
        for (day, lines, whole) in pending(run, log)? {
            let part = part_of(day, first, lines, whole.as_ref())?;
            first += part.n;
            let mut file = vec![];
            let mut w = Writer::new(&mut file, None)?;
            w.plain();
            fill_part(&mut w, whole.as_ref(), |put| text_of(lines).try_for_each(|t| put(t.as_bytes())))?;
            w.finish(Value::Null)?;
            held.push((part, Reader::of("the ticks since the last save", file)?));
        }
        Ok(History::new(self.facts()?, self.dir.join("hist"), saved, held, run.sim().tick))
    }

    /// What the run began with: everyone's name, family and home then.
    pub fn facts(&self) -> Result<Arc<Facts>> {
        if let Some(f) = self.facts.get() {
            return Ok(f.clone());
        }
        let f = Arc::new(Facts::read(&*self.base).map_err(|e| damaged(e).at(&self.base.path))?);
        Ok(self.facts.get_or_init(|| f).clone())
    }

    /// Delete a save. What only it needed of the history goes with it.
    pub fn delete(&mut self, seq: u64) -> Result<()> {
        if self.next == 0 {
            return Err(refused("the run was opened only to look"));
        }
        self.disk.remove(&self.file_of(seq))?;
        self.sweep_history()
    }

    /// Automatic checkpoints the policy does not keep go (but none that is for another version of
    /// the engine), and so do damaged ones once there are enough good ones after them; then the
    /// history nothing needs any more.
    ///
    /// An older save goes only because newer ones can stand in for it, so those must be good: each
    /// that counts has been written, restored or read through since the folder was opened. That
    /// is one reading of a few files, at the first save after opening that has any to remove.
    fn tidy(&mut self) -> Result<()> {
        let keep = self.policy.keep.max(2);
        let mut recent = 0;
        let mut days: Vec<i64> = vec![];
        let all = self.numbered()?;
        let excess = all.len() > keep;
        for (seq, f) in all.into_iter().rev().filter(|_| excess) {
            let day = match self.look(&f) {
                Err(e) if e.hopeless() => None,
                Err(_) => continue,
                Ok((_, c)) if c.name.is_some() => continue,
                Ok((r, c)) => {
                    if recent < keep && !self.sound.contains_key(&seq) {
                        match r.verify_own() {
                            // unreadable just now, which says nothing about the file
                            Err(e) if !e.hopeless() => continue,
                            v => drop(self.sound.insert(seq, v.is_ok())),
                        }
                    }
                    (self.sound.get(&seq) != Some(&false)).then_some(c.day)
                }
            };
            let gone = match day {
                None => recent >= keep,
                Some(day) => {
                    let last_of_day = days.last() != Some(&day);
                    if last_of_day {
                        days.push(day);
                    }
                    recent += 1;
                    recent > keep && !(last_of_day && days.len() <= self.policy.keep_days)
                }
            };
            if gone && self.head.as_ref().is_none_or(|h| h.seq != seq) {
                self.disk.remove(&f)?;
            }
        }
        self.sweep_history()
    }

    fn sweep_history(&self) -> Result<()> {
        // what the run in play stands on counts too, saved or not
        let mut needed: HashSet<String> = HashSet::new();
        needed.extend(self.head.iter().flat_map(|h| h.history.iter().map(|p| p.file.clone())));
        for (_, f) in self.numbered()? {
            match self.look(&f) {
                Ok((_, c)) => needed.extend(c.history.into_iter().map(|p| p.file)),
                Err(e) if e.hopeless() => {}
                // a save for another version of the engine still needs its past, and cannot say which
                Err(_) => return Ok(()),
            }
        }
        for f in fs::read_dir(self.dir.join("hist"))? {
            let f = f?.path();
            if f.file_name().and_then(|n| n.to_str()).is_some_and(|n| !needed.contains(n)) {
                self.disk.remove(&f)?;
            }
        }
        Ok(())
    }
}

/// The tick a log line starts with (`{"t":123,...`).
pub fn tick_of(line: &str) -> Option<i64> {
    let s = line.strip_prefix("{\"t\":")?;
    s[..s.find([',', '}'])?].parse().ok()
}

/// The lines of a part.
pub(crate) fn lines_in(r: &Reader, p: &Part) -> Result<Vec<String>> {
    let text = String::from_utf8(r.bytes(LOG)?).map_err(|e| damaged(e).at(&r.path))?;
    let v: Vec<String> = text.split('\n').filter(|_| p.n > 0).map(str::to_string).collect();
    if v.len() as u64 != p.n {
        return Err(damaged("lines are missing").at(&r.path));
    }
    Ok(v)
}

/// A day (or what there is of it): which, its lines and what was noted of it.
type Pending<'l> = (i64, &'l [String], Option<Day>);

/// What a run holds of its history that no save has yet, a day at a time.
pub(crate) fn pending<'l>(run: &Run, log: &'l [String]) -> Result<Vec<Pending<'l>>> {
    let per_day = run.sim().ticks_per_day.max(1);
    let mut at = 0;
    let mut lines = vec![];
    let mut out: BTreeMap<i64, (&[String], Option<Day>)> = BTreeMap::new();
    for (day, l) in by_day(log, per_day)? {
        lines.push((day, at..at + l.len() as u32));
        at += l.len() as u32;
        out.insert(day, (l, None));
    }
    for (day, d) in run.recorder.iter().flat_map(|r| r.days(per_day, &lines)) {
        out.entry(day).or_default().1 = Some(d);
    }
    Ok(out.into_iter().map(|(day, (l, d))| (day, l, d)).collect())
}

pub(crate) fn part_of(day: i64, first: u64, lines: &[String], whole: Option<&Day>) -> Result<Part> {
    let tick = |l: &String| tick_of(l).ok_or_else(|| refused(format!("a log line without its tick: {l}")));
    let whole = whole.map(|d| (d.from, d.to));
    let (t0, t1) = match (lines, whole) {
        ([a, .., z], _) => (tick(a)?, tick(z)?),
        ([a], _) => (tick(a)?, tick(a)?),
        ([], w) => w.map_or((0, 0), |w| (w.0, w.1 - 1)),
    };
    Ok(Part { file: String::new(), id: String::new(), day, first, n: lines.len() as u64, t0, t1, whole })
}

pub(crate) fn text_of(lines: &[String]) -> impl Iterator<Item = &str> {
    lines.iter().enumerate().flat_map(|(k, l)| [if k > 0 { "\n" } else { "" }, l])
}

/// A part's columns: the log, a mark at every few lines of it, and the day.
pub(crate) fn fill_part(
    w: &mut Writer,
    whole: Option<&Day>,
    fill: impl FnOnce(&mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()>,
) -> Result<()> {
    let (mut marks, mut n, mut at) = (vec![0u32], 0, 0u32);
    w.put_pieces(LOG, |put| {
        fill(&mut |b| {
            for (k, _) in b.iter().enumerate().filter(|x| *x.1 == b'\n') {
                n += 1;
                if n % pack::LINES == 0 {
                    marks.push(at + k as u32 + 1);
                }
            }
            at += b.len() as u32;
            put(b)
        })
    })?;
    marks.push(at);
    w.put_fine(MARKS.into(), &Array::U32(&marks));
    whole.map_or(Ok(()), |d| pack::put_day(w, d))
}

/// Do these parts of a day follow on each other, so that they can be one? Where the recording was
/// off for a while they do not. (The lines of midnight itself come before the day's first tick.)
fn one_after_another(day: &[Part]) -> bool {
    let noted: Vec<&Part> = day.iter().skip_while(|p| p.whole.is_none() && p.t0 == p.t1).collect();
    noted.iter().all(|p| p.whole.is_none())
        || noted.iter().all(|p| p.whole.is_some())
            && noted.windows(2).all(|w| w[0].whole.unwrap().1 == w[1].whole.unwrap().0)
}

fn by_day(log: &[String], per_day: i64) -> Result<Vec<(i64, &[String])>> {
    let day = |l: &String| tick_of(l).map(|t| t.div_euclid(per_day));
    let v: Vec<(Option<i64>, &[String])> = log.chunk_by(|a, b| day(a) == day(b)).map(|c| (day(&c[0]), c)).collect();
    if v.windows(2).any(|w| w[0].0 >= w[1].0) || v.iter().any(|x| x.0.is_none()) {
        return Err(refused("the log is not in the order things happened"));
    }
    Ok(v.into_iter().map(|(d, c)| (d.unwrap(), c)).collect())
}

fn write_file(
    disk: &Disk,
    path: &Path,
    base: Option<Base>,
    fill: impl FnOnce(&mut Writer) -> Result<Value>,
) -> Result<(String, u64)> {
    disk.write(path, |w: &mut dyn Write| {
        let mut a = Writer::new(w, base)?;
        let meta = fill(&mut a)?;
        a.finish(meta)
    })
    .map_err(|e| e.at(path))
}

fn lock(dir: &Path) -> Result<Option<File>> {
    let f = File::create(dir.join("lock"))?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(fs::TryLockError::WouldBlock) => {
            Err(SaveError::new(Kind::Busy, "another process has this run open").at(dir))
        }
        Err(fs::TryLockError::Error(_)) => Ok(None),
    }
}

fn meta_of(c: &Checkpoint) -> Map<String, Value> {
    let parts: Vec<Value> =
        c.history.iter().map(|p| json!([p.file, p.id, p.day, p.first, p.n, p.t0, p.t1, p.whole])).collect();
    let v = json!({
        "kind": "checkpoint", "engine": ENGINE_REV, "engines": c.engines, "seq": c.seq, "parent": c.parent,
        "name": c.name, "tick": c.tick, "saved_at": c.saved_at, "day": c.day, "minute": c.minute,
        "living": c.living, "infected": c.infected, "dead": c.dead, "escaped": c.escaped, "undead": c.undead,
        "history": parts,
    });
    match v {
        Value::Object(m) => m,
        _ => unreachable!(),
    }
}

fn checkpoint_of(r: &Reader) -> Option<Checkpoint> {
    let m = &r.meta;
    if m["kind"] != "checkpoint" {
        return None;
    }
    let history = m["history"].as_array()?.iter().map(|p| {
        Some(Part {
            file: p[0].as_str()?.to_string(),
            id: p[1].as_str()?.to_string(),
            day: p[2].as_i64()?,
            first: p[3].as_u64()?,
            n: p[4].as_u64()?,
            t0: p[5].as_i64()?,
            t1: p[6].as_i64()?,
            whole: serde_json::from_value(p[7].clone()).ok()?,
        })
    });
    Some(Checkpoint {
        seq: m["seq"].as_u64()?,
        parent: m["parent"].as_u64(),
        name: m["name"].as_str().map(str::to_string),
        tick: m["tick"].as_i64()?,
        saved_at: m["saved_at"].as_u64()?,
        day: m["day"].as_i64()?,
        minute: m["minute"].as_f64()?,
        living: m["living"].as_i64()?,
        infected: m["infected"].as_i64()?,
        dead: m["dead"].as_i64()?,
        escaped: m["escaped"].as_i64()?,
        undead: m["undead"].as_i64()?,
        engines: serde_json::from_value(m["engines"].clone()).ok()?,
        history: history.collect::<Option<_>>()?,
        size: r.size,
    })
}
