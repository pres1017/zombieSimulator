//! Questions about the past, asked at a moment of it.
//!
//! A [`View`] stands at the start of a tick: what the ticks before it brought is there, and
//! nothing after. A player who goes back to the third day sees the third day as it looked then,
//! however the run went on; the same question gives the same answer as it would have in a run
//! that had only got that far.
//!
//! Three kinds of knowing are kept apart. What a view tells is what happened. What one person in it
//! knew is less: [`View::known_to`], [`View::beliefs`]. And what nobody could know yet (when
//! the bitten will turn) is in no answer at all, though the engine wrote it down.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;

use super::facts::Facts;
use super::kinds::{self, What};
use super::pack;
use super::record::{square, state, Frame, Learned, Row, Witness, CELL_M, OUT};
use crate::save::archive::Reader;
use crate::save::error::{Result, SaveError};
use crate::save::store::{lines_in, tick_of, Part, LOG, MARKS};
use crate::tick::decide::action_name;

/// People outdoors this near each other are together, in cells.
const BESIDE: i32 = 10;
/// And the undead outdoors are one crowd where no gap in it is wider than this, in cells.
const SHOULDER: i32 = 3;

/// The past of a run up to one of its saves, or up to now.
pub struct History {
    pub facts: Arc<Facts>,
    dir: PathBuf,
    parts: Vec<(Part, OnceLock<Arc<Reader>>)>,
    /// The tick it reaches.
    end: i64,
    lost: Mutex<Vec<(Part, SaveError)>>,
}

/// A line of the log. What nobody could know at the time is not in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// Which line of the run's log it is: its name for as long as the run is kept.
    pub n: u64,
    pub t: i64,
    pub kind: String,
    pub says: Value,
}

impl Event {
    /// Line `n` of a log, without what nobody could know yet; None if it is no such line.
    pub fn read(n: u64, line: &str) -> Option<Event> {
        let mut says: Value = serde_json::from_str(line).ok()?;
        let m = says.as_object_mut()?;
        let t = m.remove("t")?.as_i64()?;
        let kind = m.remove("k")?.as_str()?.to_string();
        m.retain(|k, _| !kinds::secret(&kind, k));
        Some(Event { n, t, kind, says })
    }

    /// Does it name any of these?
    pub fn names(&self, of: &[(What, i64)]) -> bool {
        self.says.as_object().into_iter().flatten().any(|(k, v)| {
            let Some(Some(what)) = kinds::role(&self.kind, k) else { return false };
            let mut wanted = of.iter().filter(|x| x.0 == what).map(|x| x.1).peekable();
            // (of a list of lists, the first in each: `kinds::numbers`)
            wanted.peek().is_some() && {
                let ids: Vec<i64> = kinds::numbers(&v.to_string()).collect();
                wanted.any(|id| ids.contains(&id))
            }
        })
    }
}

/// Where someone is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    Building(i64),
    /// Outdoors on foot, m.
    Outside(f64, f64),
    /// In a vehicle: which, and where.
    Vehicle(i64, f64, f64),
}

/// How things stand with someone at a moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Standing {
    pub place: Place,
    pub alive: bool,
    /// Out of the county.
    pub gone: bool,
    pub infected: bool,
    /// They know they were bitten.
    pub knows_bitten: bool,
    /// They know something is wrong.
    pub aware: bool,
    /// ...and live ordinary days again.
    pub recovered: bool,
    pub group: Option<i64>,
}

/// A time spent in one place, or on the way between two.
#[derive(Debug, Clone, PartialEq)]
pub struct Stay {
    pub from: i64,
    /// Up to here; None: still there.
    pub to: Option<i64>,
    /// On the way: where they were at the end of it.
    pub place: Place,
    /// What they were doing when they came or set out; None if that was before the time asked for.
    pub doing: Option<&'static str>,
    /// Part of an ordinary day: on the way to work, to school, home.
    pub routine: bool,
}

/// What someone believes has become of someone they care about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Belief {
    /// They are with them.
    With,
    /// They know they are dead, since this tick; told by someone, or `WAS_THERE`, `FOUND_OUT`.
    Dead { since: i64, by: i64 },
    /// They last had them in sight up to this tick, there; and do not know what has become of them.
    LastSeen { t: i64, place: Place },
    /// Not since the run began.
    NotSeen,
}

/// How a time apart came to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Reunited,
    /// Those left are together: the others are dead or out of the county.
    Loss,
    /// It has not.
    StillApart,
}

/// A time a household's living members were not all in one place.
#[derive(Debug, Clone, PartialEq)]
pub struct Apart {
    /// The last tick they were all together; None: not since the run began.
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub ending: Ending,
    /// Who was with whom when it began.
    pub sides: Vec<Vec<i64>>,
    /// Who left, or was left, when it began.
    pub moved: Vec<i64>,
    /// Everyone who left did so as on any ordinary day.
    pub routine: bool,
}

/// Why someone went somewhere: what there is to say it.
#[derive(Debug, Clone, PartialEq)]
pub struct Why {
    pub doing: Option<&'static str>,
    pub routine: bool,
    /// Who set out from the same place in the same tick.
    pub with: Vec<i64>,
    /// What the log says of them, and of whom they followed, as they left.
    pub said: Vec<Event>,
}

/// Someone's time in a building.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Visit {
    pub who: i64,
    pub from: i64,
    pub to: Option<i64>,
    /// Dead when it ended (or still lying there).
    pub died: bool,
}

/// A part of the county: a circle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub r: f64,
}

/// How a part of the county stands at a moment: the people whose homes are there, and who and
/// what is there now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Standings {
    pub t: i64,
    pub residents: usize,
    pub at_home: usize,
    /// Alive elsewhere in the county.
    pub elsewhere: usize,
    /// Alive and out of the county.
    pub gone: usize,
    pub dead: usize,
    /// The living there now, residents or not.
    pub present: usize,
    pub undead: usize,
    pub homes: usize,
    /// Homes with someone living in them there now.
    pub lived_in: usize,
    pub buildings: usize,
    pub powered: usize,
    pub breached: usize,
}

/// A group's life: who came and went.
#[derive(Debug, Clone, PartialEq)]
pub struct Membership {
    pub who: i64,
    pub from: i64,
    pub to: Option<i64>,
}

fn place(r: &Row) -> Place {
    let m = |c: i16| (f64::from(c) + 0.5) * CELL_M;
    match r.at {
        b if b >= 0 => Place::Building(i64::from(b)),
        OUT => Place::Outside(m(r.x), m(r.y)),
        v => Place::Vehicle(i64::from(-2 - v), m(r.x), m(r.y)),
    }
}

/// Alive and in the county.
fn here(r: &Row) -> bool {
    r.s & (state::DEAD | state::GONE) == 0
}

fn beside(a: &Row, b: &Row) -> bool {
    let near = |a: i16, b: i16| (i32::from(a) - i32::from(b)).abs() <= BESIDE;
    (a.s | b.s) & state::DEAD == 0
        && (a.s ^ b.s) & state::GONE == 0
        && match (a.at, b.at) {
            (OUT, OUT) => near(a.x, b.x) && near(a.y, b.y),
            (a, b) => a == b,
        }
}

/// Who is with whom, among those alive and in the county.
fn apart_or_not(now: &[&Row]) -> Vec<Vec<usize>> {
    let mut sides: Vec<Vec<usize>> = vec![];
    for k in (0..now.len()).filter(|&k| here(now[k])) {
        match sides.iter_mut().find(|s| s.iter().any(|&j| beside(now[j], now[k]))) {
            Some(s) => s.push(k),
            None => sides.push(vec![k]),
        }
    }
    sides
}

/// The lines of the end of a day carry the tick that begins the next.
fn before(t: i64, kind: &str, now: i64) -> bool {
    t < now || (t == now && matches!(kind, "day" | "understanding" | "outcome"))
}

impl History {
    pub(crate) fn new(
        facts: Arc<Facts>,
        dir: PathBuf,
        parts: Vec<Part>,
        held: Vec<(Part, Reader)>,
        end: i64,
    ) -> History {
        let on_disk = parts.into_iter().map(|p| (p, OnceLock::new()));
        let in_memory = held.into_iter().map(|(p, r)| (p, OnceLock::from(Arc::new(r))));
        History { facts, dir, parts: on_disk.chain(in_memory).collect(), end, lost: Mutex::default() }
    }

    /// The tick it reaches: the last moment there is a view of.
    pub fn end(&self) -> i64 {
        self.end
    }

    /// The past as it looked at the start of tick `t`.
    pub fn at(&self, t: i64) -> View<'_> {
        View { h: self, now: t.clamp(0, self.end) }
    }

    pub fn now(&self) -> View<'_> {
        self.at(self.end)
    }

    /// The parts that could not be read so far, and why. What they told is missing from every
    /// answer that would have had it.
    pub fn lost(&self) -> Vec<(Part, SaveError)> {
        self.lost.lock().expect("no reader panics while reading").clone()
    }

    /// The ticks everything was noted in, in stretches.
    pub fn recorded(&self) -> Vec<(i64, i64)> {
        let mut out: Vec<(i64, i64)> = vec![];
        for w in self.parts.iter().filter_map(|p| p.0.whole) {
            match out.last_mut() {
                Some(l) if l.1 == w.0 => l.1 = w.1,
                _ => out.push(w),
            }
        }
        out
    }

    fn open(&self, k: usize) -> Result<Arc<Reader>> {
        let (p, slot) = &self.parts[k];
        if let Some(r) = slot.get() {
            return Ok(r.clone());
        }
        let r = Arc::new(Reader::open(&self.dir.join(&p.file))?);
        if r.id != p.id {
            return Err(pack::damaged(&r, "not the part that was saved"));
        }
        Ok(slot.get_or_init(|| r).clone())
    }

    /// Ask one part something. A damaged one has no answer, and is noted as lost.
    pub(super) fn ask<T>(&self, k: usize, f: impl FnOnce(&Reader, &Part) -> Result<T>) -> Result<Option<T>> {
        let lost = |e: SaveError| {
            if !e.hopeless() {
                return Err(e);
            }
            let mut l = self.lost.lock().expect("no reader panics while reading");
            if !l.iter().any(|x| x.0.file == self.parts[k].0.file) {
                l.push((self.parts[k].0.clone(), e));
            }
            Ok(None)
        };
        if self.lost.lock().expect("no reader panics while reading").iter().any(|x| x.0.file == self.parts[k].0.file) {
            return Ok(None);
        }
        match self.open(k).and_then(|r| f(&r, &self.parts[k].0)) {
            Ok(v) => Ok(Some(v)),
            Err(e) => lost(e),
        }
    }
}

/// From a tick on, how one of them was: alive or up again; None while they are neither, or out of the county.
type Turn = (i64, Option<(bool, Row)>);

/// The past as it looked at the start of a tick.
#[derive(Clone, Copy)]
pub struct View<'h> {
    h: &'h History,
    now: i64,
}

impl<'h> View<'h> {
    pub fn tick(&self) -> i64 {
        self.now
    }

    pub fn facts(&self) -> &'h Facts {
        &self.h.facts
    }

    /// The same past, looked at from an earlier moment of it.
    pub fn then(&self, t: i64) -> View<'h> {
        View { now: t.clamp(0, self.now), ..*self }
    }

    /// The parts that say everything of some of the ticks from `from` up to the view; none if
    /// `from` is later than that. The one the view's own moment is in ([`View::part_at`]) is always
    /// among them: asked from this very moment on, there is still how things stand.
    fn whole(&self, from: i64) -> impl Iterator<Item = (usize, i64, i64)> + 'h {
        let now = self.now;
        let last = self.part_at(now).map(|x| x.0);
        let parts = self.h.parts.iter().enumerate();
        parts
            .filter_map(move |(k, p)| p.0.whole.map(|w| (k, w.0, w.1)))
            .filter(move |x| from <= now && (x.2 > from && x.1 < now || Some(x.0) == last))
    }

    /// The part a moment is in: the one whose ticks lead up to it, or the first, at the start.
    pub(super) fn part_at(&self, t: i64) -> Option<(usize, i64, i64)> {
        let mut parts = self.h.parts.iter().enumerate().filter_map(|(k, p)| p.0.whole.map(|w| (k, w.0, w.1)));
        parts.find(|x| x.1 < t && t <= x.2 || t == x.1)
    }

    /// Everything noted of one of them from tick `from`: how they were then (its tick is `from`),
    /// and each change after.
    fn rows(&self, dead: bool, who: i64, from: i64) -> Result<Vec<Row>> {
        let mut out: Vec<Row> = vec![];
        let mut end = None;
        for (k, a, z) in self.whole(from) {
            let Some((first, rows)) = self.h.ask(k, |r, _| pack::rows_of(r, dead, who as usize, a))? else { continue };
            // where nothing was noted for a while, how they were when it was again
            if out.is_empty() || end != Some(a) {
                out.extend(first.map(|r| Row { t: a.max(from) as i32, ..r }));
            }
            end = Some(z);
            for r in rows.into_iter().take_while(|r| i64::from(r.t) < self.now) {
                if i64::from(r.t) < from {
                    out.clear();
                    out.push(Row { t: from as i32, ..r });
                } else {
                    out.push(r);
                }
            }
        }
        Ok(out)
    }

    /// How things stand with `p`; None if nothing was noted then.
    pub fn standing(&self, p: i64) -> Result<Option<Standing>> {
        let Some((k, a, _)) = self.part_at(self.now) else { return Ok(None) };
        let ask = |r: &Reader, _: &Part| {
            let (first, rows) = pack::rows_of(r, false, p as usize, a)?;
            let Some(first) = first else { return Ok(None) };
            let changes = pack::groups(r)?;
            let g = changes.iter().rfind(|g| i64::from(g[1]) == p && i64::from(g[0]) < self.now).map(|g| g[2]);
            let g = g.map_or_else(|| pack::first_group(r, p as usize), Ok)?;
            let row = rows.into_iter().take_while(|r| i64::from(r.t) < self.now).last().unwrap_or(first);
            Ok(Some((row, g)))
        };
        let Some((row, g)) = self.h.ask(k, ask)?.flatten() else { return Ok(None) };
        let is = |bit| row.s & bit != 0;
        Ok(Some(Standing {
            place: place(&row),
            alive: !is(state::DEAD),
            gone: is(state::GONE),
            infected: is(state::INFECTED),
            knows_bitten: is(state::KNOWS_BITTEN),
            aware: is(state::AWARE),
            recovered: is(state::RECOVERED),
            group: (g >= 0).then_some(i64::from(g)),
        }))
    }

    /// Where `p` has been since tick `from`, one stay after another.
    pub fn path(&self, p: i64, from: i64) -> Result<Vec<Stay>> {
        self.stays(false, p, from)
    }

    /// The same of one of the undead.
    pub fn path_of_undead(&self, z: i64, from: i64) -> Result<Vec<Stay>> {
        self.stays(true, z, from)
    }

    fn stays(&self, dead: bool, who: i64, from: i64) -> Result<Vec<Stay>> {
        let mut out: Vec<Stay> = vec![];
        for (k, r) in self.rows(dead, who, from)?.iter().enumerate() {
            let t = i64::from(r.t);
            let now = place(r);
            if let Some(l) = out.last_mut() {
                match (l.place, now) {
                    (Place::Building(a), Place::Building(b)) if a == b => continue,
                    (Place::Outside(..), Place::Outside(..)) | (Place::Vehicle(..), Place::Vehicle(..)) => {
                        l.place = now;
                        continue;
                    }
                    _ => l.to = Some(t),
                }
            }
            let said = k > 0 && !dead;
            let doing = said.then(|| action_name(r.act as i8));
            out.push(Stay { from: t, to: None, place: now, doing, routine: said && r.s & state::ROUND != 0 });
        }
        Ok(out)
    }

    /// The tick `p` came to know that something is wrong, if they have.
    pub fn aware_since(&self, p: i64) -> Result<Option<i64>> {
        Ok(self.rows(false, p, 0)?.iter().find(|r| r.s & state::AWARE != 0).map(|r| i64::from(r.t)))
    }

    /// The tick one of the undead was put down or fell apart in, if it is no more.
    pub fn undead_end(&self, z: i64) -> Result<Option<i64>> {
        Ok(self.rows(true, z, 0)?.iter().find(|r| r.s & state::DEAD != 0).map(|r| i64::from(r.t)))
    }

    /// Every one of the undead that is no more, and the tick it was put down or fell apart in.
    pub fn undead_fell(&self) -> Result<Vec<(i64, i64)>> {
        let mut out = BTreeMap::new();
        for (k, a, _) in self.whole(0) {
            for r in self.h.ask(k, |r, _| pack::all_rows(r, true, a))?.unwrap_or_default() {
                if r.s & state::DEAD != 0 && i64::from(r.t) < self.now {
                    out.entry(i64::from(r.who)).or_insert(i64::from(r.t));
                }
            }
        }
        Ok(out.into_iter().collect())
    }

    /// The undead that `p` became: (its number, the tick it rose), if they have.
    pub fn undead_of(&self, p: i64) -> Result<Option<(i64, i64)>> {
        for (k, ..) in self.whole(0) {
            let r = self.h.ask(k, |r, _| pack::risen(r))?.unwrap_or_default();
            if let Some(r) = r.iter().find(|r| i64::from(r[2]) == p && i64::from(r[0]) < self.now) {
                return Ok(Some((i64::from(r[1]), i64::from(r[0]))));
            }
        }
        Ok(None)
    }

    // ------------------------------------------------------------ the log

    fn event(&self, n: u64, line: &str) -> Option<Event> {
        Event::read(n, line).filter(|e| before(e.t, &e.kind, self.now))
    }

    /// These lines of a part (counted from its first), in order.
    fn lines(&self, r: &Reader, p: &Part, which: &[u32]) -> Result<Vec<Event>> {
        let bad = || pack::damaged(r, "its lines are not where they should be");
        let mut out = vec![];
        if which.is_empty() {
            return Ok(out);
        }
        // most of them, or a part from before there were marks: read it through
        if r.len_of(MARKS).is_none() || which.len() as u64 * 4 > p.n {
            let all = lines_in(r, p)?;
            for &k in which {
                out.extend(self.event(p.first + u64::from(k), all.get(k as usize).ok_or_else(bad)?));
            }
            return Ok(out);
        }
        for few in which.chunk_by(|a, b| *a as usize / pack::LINES == *b as usize / pack::LINES) {
            let m = few[0] as usize / pack::LINES;
            let at = r.range(MARKS, m * 4..m * 4 + 8)?;
            let at = |k: usize| u32::from_le_bytes(at[k..k + 4].try_into().unwrap()) as usize;
            let text = String::from_utf8(r.range(LOG, at(0)..at(4))?).map_err(|_| bad())?;
            let mut lines = text.split('\n').enumerate();
            for &k in few {
                let l = lines.find(|l| l.0 == k as usize % pack::LINES).ok_or_else(bad)?;
                out.extend(self.event(p.first + u64::from(k), l.1));
            }
        }
        Ok(out)
    }

    /// What the log says of one person, building, group, ..., from tick `from`.
    pub fn about(&self, what: What, id: i64, from: i64) -> Result<Vec<Event>> {
        self.about_any(&[(what, id)], from)
    }

    /// The same of several at once: each line once, in order.
    pub fn about_any(&self, of: &[(What, i64)], from: i64) -> Result<Vec<Event>> {
        let mut out = vec![];
        for (k, p) in self.h.parts.iter().enumerate() {
            let p = &p.0;
            if p.n == 0 || p.t1 < from || p.t0 > self.now {
                continue;
            }
            let found = self.h.ask(k, |r, p| {
                let which: BTreeSet<u32> = if pack::has_day(r) {
                    let each = of.iter().map(|&(w, id)| pack::lines_about(r, w, id as usize));
                    each.collect::<Result<Vec<_>>>()?.into_iter().flatten().collect()
                } else {
                    let ids: HashSet<(What, i64)> = of.iter().copied().collect();
                    let all = lines_in(r, p)?;
                    (0..all.len()).filter(|&i| names_any(&all[i], &ids, self.h.facts.width)).map(|i| i as u32).collect()
                };
                self.lines(r, p, &which.into_iter().collect::<Vec<_>>())
            })?;
            out.extend(found.unwrap_or_default());
        }
        out.retain(|e| e.t >= from);
        Ok(out)
    }

    /// What happened between the moment `from` and this one that a line of a kind `keep` accepts
    /// tells of. Reads the few lines around it, not the day.
    pub fn since(&self, from: i64, keep: impl Fn(&str) -> bool) -> Result<Vec<Event>> {
        let mut out = vec![];
        for (k, p) in self.h.parts.iter().enumerate() {
            if p.0.n == 0 || p.0.t1 < from || p.0.t0 > self.now {
                continue;
            }
            let bad = |r: &Reader| pack::damaged(r, "its lines are not where they should be");
            let found = self.h.ask(k, |r, p| {
                let mut out = vec![];
                let mut take = |n: u64, l: &str| {
                    let t = tick_of(l)?;
                    if t < from {
                        return Some(true);
                    }
                    let kind = kind_of(l)?;
                    if keep(kind) && !before(t, kind, from) && before(t, kind, self.now) {
                        out.push(Event::read(n, l)?);
                    }
                    Some(t <= self.now)
                };
                let Some(marks) = r.len_of(MARKS) else {
                    for (i, l) in lines_in(r, p)?.iter().enumerate() {
                        take(p.first + i as u64, l).ok_or_else(|| bad(r))?;
                    }
                    return Ok(out);
                };
                let block = |m: usize| -> Result<String> {
                    let at = r.range(MARKS, m * 4..m * 4 + 8)?;
                    let at = |k: usize| u32::from_le_bytes(at[k..k + 4].try_into().unwrap()) as usize;
                    String::from_utf8(r.range(LOG, at(0)..at(4))?).map_err(|_| bad(r))
                };
                // the last block that begins before `from`: what was then starts in it
                let (mut lo, mut hi) = (0, marks.saturating_sub(1));
                while hi - lo > 1 {
                    let mid = (lo + hi) / 2;
                    if tick_of(&block(mid)?).ok_or_else(|| bad(r))? < from {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                for m in lo..marks.saturating_sub(1) {
                    let first = p.first + (m * pack::LINES) as u64;
                    let lines = block(m)?;
                    for (i, l) in lines.split('\n').filter(|l| !l.is_empty()).enumerate() {
                        if !take(first + i as u64, l).ok_or_else(|| bad(r))? {
                            return Ok(out);
                        }
                    }
                }
                Ok(out)
            })?;
            out.extend(found.unwrap_or_default());
        }
        Ok(out)
    }

    /// Every line from tick `from`.
    pub fn log(&self, from: i64) -> Result<Vec<Event>> {
        let mut out = vec![];
        for (k, p) in self.h.parts.iter().enumerate() {
            if p.0.n > 0 && p.0.t1 >= from && p.0.t0 <= self.now {
                let all = self.h.ask(k, |r, p| {
                    let all = lines_in(r, p)?;
                    Ok(all
                        .iter()
                        .enumerate()
                        .filter_map(|(k, l)| self.event(p.first + k as u64, l))
                        .collect::<Vec<_>>())
                })?;
                out.extend(all.unwrap_or_default());
            }
        }
        out.retain(|e| e.t >= from);
        Ok(out)
    }

    // ------------------------------------------------------------ who knew

    /// Who was there when it happened, besides those it names.
    pub fn witnesses(&self, e: &Event) -> Result<Vec<Witness>> {
        for (k, p) in self.h.parts.iter().enumerate() {
            if (p.0.first..p.0.first + p.0.n).contains(&e.n) && p.0.whole.is_some() && before(e.t, &e.kind, self.now) {
                let line = (e.n - p.0.first) as u32;
                let v = self.h.ask(k, |r, _| pack::seen(r))?.unwrap_or_default();
                return Ok(v.into_iter().filter(|w| w.line == line).collect());
            }
        }
        Ok(vec![])
    }

    fn learned(&self, from: i64, is: impl Fn(&Learned) -> bool) -> Result<Vec<Learned>> {
        let mut out = vec![];
        for (k, ..) in self.whole(from) {
            let v = self.h.ask(k, |r, _| pack::learned(r))?.unwrap_or_default();
            out.extend(v.into_iter().filter(|l| i64::from(l.t) < self.now && is(l)));
        }
        Ok(out)
    }

    /// Who has learned that `p` is dead, when, and from whom.
    pub fn news_of(&self, p: i64) -> Result<Vec<Learned>> {
        self.learned(0, |l| i64::from(l.dead) == p)
    }

    /// Whether `q` has learned from tick `from` on that somebody is dead.
    pub fn news_heard(&self, q: i64, from: i64) -> Result<bool> {
        Ok(!self.learned(from, |l| i64::from(l.who) == q && i64::from(l.t) >= from)?.is_empty())
    }

    /// What the log says that `q` knew of when it happened: what they did, what was done to them,
    /// what they saw. Without what it says that they could not have told you.
    pub fn known_to(&self, q: i64, from: i64) -> Result<Vec<Event>> {
        let bitten: HashSet<i64> = {
            let rows = self.rows(false, q, from)?;
            let knew = |t: i64| rows.iter().any(|r| i64::from(r.t) >= t && r.s & state::KNOWS_BITTEN != 0);
            let all = self.about(What::Person, q, from)?;
            all.iter().filter(|e| e.kind == "bitten" && !knew(e.t)).map(|e| e.t).collect()
        };
        let mut all: BTreeMap<u64, Event> = BTreeMap::new();
        for e in self.about(What::Person, q, from)? {
            let named = |(k, v): (&String, &Value)| {
                kinds::role(&e.kind, k) == Some(Some(What::Person))
                    && kinds::knows(&e.kind, k)
                    && (v.as_i64() == Some(q) || v.as_array().is_some_and(|a| a.iter().any(|x| x.as_i64() == Some(q))))
            };
            // bitten in their sleep: they do not know yet
            let slept = e.kind == "bitten" && e.says["a"].as_i64() == Some(q) && bitten.contains(&e.t);
            if e.says.as_object().is_some_and(|m| m.iter().any(named)) && !slept {
                all.insert(e.n, e);
            }
        }
        for (k, ..) in self.whole(from) {
            let seen = self.h.ask(k, |r, p| {
                let mut which: Vec<u32> =
                    pack::seen(r)?.iter().filter(|w| i64::from(w.who) == q).map(|w| w.line).collect();
                which.dedup();
                self.lines(r, p, &which)
            })?;
            for e in seen.unwrap_or_default().into_iter().filter(|e| e.t >= from) {
                all.entry(e.n).or_insert(e);
            }
        }
        let mut out: Vec<Event> = all.into_values().collect();
        for e in &mut out {
            let kind = e.kind.clone();
            e.kind = kinds::as_told(&kind).into();
            if let Some(m) = e.says.as_object_mut() {
                m.retain(|k, _| !kinds::unknown_to_them(&kind, k));
            }
        }
        Ok(out)
    }

    /// The stretches of time two were together from tick `from`: (first tick, the tick after the
    /// last, or None while they still are).
    pub fn together(&self, a: i64, b: i64, from: i64) -> Result<Vec<(i64, Option<i64>)>> {
        Ok(stretches(&[self.rows(false, a, from)?, self.rows(false, b, from)?]))
    }

    /// What `q` believes has become of each of the people close to them.
    pub fn beliefs(&self, q: i64) -> Result<Vec<(i64, &'static str, Belief)>> {
        let dead = self.learned(0, |l| i64::from(l.who) == q)?;
        let mut out = vec![];
        for (m, tie) in self.h.facts.close_to(q) {
            let with = self.together(q, m, 0)?;
            let known = dead.iter().find(|l| i64::from(l.dead) == m);
            let belief = match (known, with.last()) {
                (Some(l), _) => Belief::Dead { since: i64::from(l.t), by: i64::from(l.by) },
                (_, Some((_, None))) => Belief::With,
                (_, Some((_, Some(t)))) => {
                    // where they were in the last tick they were side by side
                    let then = View { now: *t, ..*self }.standing(m)?;
                    then.map_or(Belief::NotSeen, |s| Belief::LastSeen { t: *t, place: s.place })
                }
                (None, None) => Belief::NotSeen,
            };
            out.push((m, tie, belief));
        }
        Ok(out)
    }

    // ------------------------------------------------------------ households and groups

    /// The times a household's living members were not all in one place.
    pub fn apart(&self, hh: i64, from: i64) -> Result<Vec<Apart>> {
        let Some(who) = self.h.facts.members.get(hh as usize) else { return Ok(vec![]) };
        let tracks = who.iter().map(|&p| self.rows(false, p, from)).collect::<Result<Vec<_>>>()?;
        let mut out: Vec<Apart> = vec![];
        let mut last: Vec<Row> = vec![];
        walk(&tracks, |t, now| {
            let sides = apart_or_not(now);
            let open = out.last().is_some_and(|a| a.ending == Ending::StillApart);
            if sides.len() > 1 && !open {
                let moved: Vec<usize> =
                    (0..now.len()).filter(|&k| last.get(k).is_some_and(|l| l.at != now[k].at)).collect();
                out.push(Apart {
                    from: (!last.is_empty()).then_some(t),
                    to: None,
                    ending: Ending::StillApart,
                    sides: sides.iter().map(|s| s.iter().map(|&k| who[k]).collect()).collect(),
                    moved: moved.iter().map(|&k| who[k]).collect(),
                    routine: !moved.is_empty() && moved.iter().all(|&k| now[k].s & state::ROUND != 0),
                });
            } else if sides.len() <= 1 && open {
                let a = out.last_mut().unwrap();
                a.to = Some(t);
                // is everyone who was still to be found then with them again?
                let lost = (0..now.len()).any(|k| here(&last[k]) && !here(now[k]));
                a.ending = if lost || sides.is_empty() { Ending::Loss } else { Ending::Reunited };
            }
            last = now.iter().map(|r| **r).collect();
        });
        Ok(out)
    }

    /// Who of these people was with whom: every tick in which that changed, and how it was after it.
    /// Those who are out of the county, or dead and not up again, are with nobody; what someone became
    /// goes on for them, and is with others that are up again and never with the living.
    pub fn sides(&self, who: &[i64]) -> Result<Vec<(i64, Vec<Vec<i64>>)>> {
        // (alive or up again, and where)
        let mut tracks: Vec<Vec<Turn>> = vec![];
        for &p in who {
            let of = self.rows(false, p, 0)?;
            let mut t: Vec<_> = of.iter().map(|r| (i64::from(r.t), here(r).then_some((true, *r)))).collect();
            if let Some((z, up)) = self.undead_of(p)? {
                let after = self.rows(true, z, up)?;
                t.retain(|x| x.0 < up);
                let up_now = |r: &Row| (r.s & state::DEAD == 0).then_some((false, *r));
                t.extend(after.iter().map(|r| (i64::from(r.t).max(up), up_now(r))));
            }
            tracks.push(t);
        }
        let mut all: Vec<i64> = tracks.iter().flatten().map(|x| x.0).collect();
        all.sort_unstable();
        all.dedup();
        let mut at = vec![0usize; who.len()];
        let mut out: Vec<(i64, Vec<Vec<i64>>)> = vec![];
        for t in all {
            let mut sides: Vec<Vec<usize>> = vec![];
            for k in 0..who.len() {
                while tracks[k].get(at[k] + 1).is_some_and(|x| x.0 <= t) {
                    at[k] += 1;
                }
            }
            let now = |k: usize| tracks[k].get(at[k]).and_then(|x| x.1);
            let near = |a: usize, b: usize| matches!((now(a), now(b)), (Some((x, a)), Some((y, b))) if x == y && beside(&a, &b));
            for k in (0..who.len()).filter(|&k| now(k).is_some()) {
                match sides.iter_mut().find(|s| s.iter().any(|&j| near(j, k))) {
                    Some(s) => s.push(k),
                    None => sides.push(vec![k]),
                }
            }
            let sides: Vec<Vec<i64>> = sides.iter().map(|s| s.iter().map(|&k| who[k]).collect()).collect();
            if out.last().is_none_or(|l| l.1 != sides) {
                out.push((t, sides));
            }
        }
        Ok(out)
    }

    /// The undead that are with this one now, itself included: in the same building, or near it or near
    /// one that is. The nearest first.
    pub fn pack_of(&self, z: i64) -> Result<Vec<i64>> {
        let close = |a: &Row, b: &Row| {
            let near = |a: i16, b: i16| (i32::from(a) - i32::from(b)).abs() <= SHOULDER;
            if a.at == OUT {
                b.at == OUT && near(a.x, b.x) && near(a.y, b.y)
            } else {
                a.at == b.at
            }
        };
        let Some(f) = self.frame()? else { return Ok(vec![]) };
        let up: Vec<&Row> = f.undead.iter().filter(|r| r.s & state::DEAD == 0).collect();
        let mut out: Vec<&Row> = up.iter().copied().filter(|r| i64::from(r.who) == z).collect();
        let mut left: Vec<&Row> = up.into_iter().filter(|r| i64::from(r.who) != z).collect();
        let mut k = 0;
        while k < out.len() {
            let (near, far): (Vec<&Row>, Vec<&Row>) = left.into_iter().partition(|r| close(out[k], r));
            out.extend(near);
            left = far;
            k += 1;
        }
        Ok(out.iter().map(|r| i64::from(r.who)).collect())
    }

    /// The stretches of time two of the undead were together.
    pub fn undead_together(&self, a: i64, b: i64) -> Result<Vec<(i64, Option<i64>)>> {
        let (a, b) = (self.rows(true, a, 0)?, self.rows(true, b, 0)?);
        Ok(stretches(&[a, b]))
    }

    /// Why `p` left where they were at tick `t`: what they were doing, whom they went with, and
    /// what the log says of it.
    pub fn why(&self, p: i64, t: i64) -> Result<Option<Why>> {
        if t >= self.now {
            return Ok(None);
        }
        let until = View { now: t + 1, ..*self };
        let rows = until.rows(false, p, t)?;
        let Some(row) = rows.iter().skip(1).find(|r| i64::from(r.t) == t) else { return Ok(None) };
        let left = rows[0].at;
        let mut with = vec![];
        if let (Some((k, a, _)), true) = (self.part_at(t + 1), left >= 0) {
            // who was in the same place, and left it in this tick?
            let went = self.h.ask(k, |r, _| {
                let mut went = vec![];
                for who in pack::in_building(r, left as usize)? {
                    let (first, rows) = pack::rows_of(r, false, who as usize, a)?;
                    let i = rows.partition_point(|r| i64::from(r.t) < t);
                    let was = i.checked_sub(1).map(|i| rows[i]).or(first);
                    let next = rows.get(i).filter(|r| i64::from(r.t) == t && r.at != left);
                    if was.is_some_and(|r| r.at == left) && next.is_some() && i64::from(who) != p {
                        went.push(i64::from(who));
                    }
                }
                Ok(went)
            })?;
            with.extend(went.unwrap_or_default());
        }
        // their own reasons, and those of whoever they went with: a child is taken along
        let mut of = vec![(What::Person, p)];
        let group = until.standing(p)?.and_then(|s| s.group);
        for &q in &with {
            let kin = self.h.facts.hh[q as usize] == self.h.facts.hh[p as usize];
            if kin || (group.is_some() && until.standing(q)?.and_then(|s| s.group) == group) {
                of.push((What::Person, q));
            }
        }
        let mut said = until.about_any(&of, t - 1)?;
        said.retain(|e| !matches!(e.kind.as_str(), "learn" | "trust" | "near_miss" | "learn_rule" | "scavenged"));
        Ok(Some(Why { doing: Some(action_name(row.act as i8)), routine: row.s & state::ROUND != 0, with, said }))
    }

    /// Everyone who has been in a group, from when to when.
    pub fn members(&self, g: i64) -> Result<Vec<Membership>> {
        let mut out: Vec<Membership> = vec![];
        let mut end = None;
        for (k, a, z) in self.whole(-1) {
            let Some(rows) = self.h.ask(k, |r, _| pack::groups(r))? else { continue };
            // as it stood when the record began, or began again
            if end != Some(a) {
                let of = self.h.ask(k, |r, _| pack::all_in_group(r, g))?.unwrap_or_default();
                let gone = |m: &&mut Membership| m.to.is_none() && !of.contains(&m.who);
                out.iter_mut().filter(gone).for_each(|m| m.to = Some(a));
                for who in of {
                    if !out.iter().any(|m| m.who == who && m.to.is_none()) {
                        out.push(Membership { who, from: a, to: None });
                    }
                }
            }
            end = Some(z);
            for r in rows.iter().filter(|r| i64::from(r[0]) < self.now) {
                let (t, who) = (i64::from(r[0]), i64::from(r[1]));
                if i64::from(r[2]) == g {
                    out.push(Membership { who, from: t, to: None });
                } else if let Some(m) = out.iter_mut().rfind(|m| m.who == who && m.to.is_none()) {
                    m.to = Some(t);
                }
            }
        }
        Ok(out)
    }

    // ------------------------------------------------------------ places

    /// Who has been in a building since tick `from`.
    pub fn visits(&self, b: i64, from: i64) -> Result<Vec<Visit>> {
        let mut open: BTreeMap<i64, Visit> = BTreeMap::new();
        let mut out = vec![];
        for (k, a, _) in self.whole(from) {
            let ask = |r: &Reader, _: &Part| {
                let who = pack::in_building(r, b.max(0) as usize)?;
                who.into_iter().map(|p| pack::rows_of(r, false, p as usize, a)).collect::<Result<Vec<_>>>()
            };
            let Some(all) = self.h.ask(k, ask)? else { continue };
            // whoever is not even here as the day begins left while nothing was noted
            let still: HashSet<i64> = all.iter().filter_map(|x| x.0).map(|r| i64::from(r.who)).collect();
            out.extend(open.values().filter(|v| !still.contains(&v.who)).map(|v| Visit { to: Some(a), ..*v }));
            open.retain(|who, _| still.contains(who));
            for (first, rows) in all {
                let rows = rows.into_iter().filter(|r| i64::from(r.t) < self.now).map(|r| (i64::from(r.t), r));
                for (t, r) in first.map(|r| (a, r)).into_iter().chain(rows) {
                    let who = i64::from(r.who);
                    let inside = i64::from(r.at) == b;
                    let died = r.s & state::DEAD != 0;
                    match (open.get_mut(&who), inside) {
                        (None, true) => drop(open.insert(who, Visit { who, from: t, to: None, died })),
                        (Some(v), true) => v.died = died,
                        (Some(_), false) => {
                            let v = open.remove(&who).unwrap();
                            out.push(Visit { to: Some(t), ..v });
                        }
                        (None, false) => {}
                    }
                }
            }
        }
        out.extend(open.into_values());
        out.retain(|v| v.to.is_none_or(|t| t > from));
        out.iter_mut().for_each(|v| v.from = v.from.max(from));
        out.sort_by_key(|v| (v.from, v.who));
        Ok(out)
    }

    /// Where everyone was at this moment.
    pub fn frame(&self) -> Result<Option<Frame>> {
        let Some((k, a, _)) = self.part_at(self.now) else { return Ok(None) };
        self.h.ask(k, |r, _| {
            let mut f = pack::frame(r)?;
            let now = self.now as i32;
            for z in pack::risen(r)?.iter().filter(|z| z[0] < now) {
                f.was.push(z[2]);
                f.undead.push(Row { who: z[1], at: OUT, ..Row::default() });
            }
            for r in pack::all_rows(r, false, a)?.into_iter().filter(|r| r.t < now) {
                f.people[r.who as usize] = r;
            }
            for r in pack::all_rows(r, true, a)?.into_iter().filter(|r| r.t < now) {
                f.undead[r.who as usize] = r;
            }
            pack::groups(r)?.iter().filter(|g| g[0] < now).for_each(|g| f.group[g[1] as usize] = g[2]);
            pack::houses(r)?.iter().filter(|h| h[0] < now).for_each(|h| f.houses[h[1] as usize] = h[2] as u8);
            Ok(f)
        })
    }

    /// Every step any of the undead took and every end one came to, tick after tick, up to this moment.
    pub fn undead_steps(&self, mut each: impl FnMut(&Row)) -> Result<()> {
        let mut end = 0;
        for (k, a, z) in self.whole(0) {
            // (where nothing was noted for a while: where they all were when it was again)
            if a != end || a == 0 {
                let there = self.h.ask(k, |r, _| pack::frame(r))?.map_or(vec![], |f| f.undead);
                there.iter().for_each(|r| each(&Row { t: a as i32, ..*r }));
            }
            let mut rows = self.h.ask(k, |r, _| pack::all_rows(r, true, a))?.unwrap_or_default();
            rows.sort_by_key(|r| r.t);
            rows.iter().filter(|r| i64::from(r.t) < self.now).for_each(&mut each);
            end = z;
        }
        Ok(())
    }

    /// How a part of the county stood at the start of each day it was noted, and stands now.
    pub fn standings(&self, a: Area) -> Result<Vec<Standings>> {
        let within: Vec<bool> = self.buildings(a);
        let mut out = vec![];
        let mut day = i64::MIN;
        for (k, from, _) in self.whole(-1) {
            let d = from.div_euclid(self.h.facts.per_day);
            if std::mem::replace(&mut day, d) == d {
                continue; // a day still in several parts
            }
            if let Some(f) = self.h.ask(k, |r, _| pack::frame(r))? {
                out.push(self.count(a, &within, &f, from));
            }
        }
        if out.last().is_none_or(|s| s.t < self.now) {
            out.extend(self.frame()?.map(|f| self.count(a, &within, &f, self.now)));
        }
        Ok(out)
    }

    fn buildings(&self, a: Area) -> Vec<bool> {
        let f = &self.h.facts;
        let near = |k: usize| (f64::from(f.b_x[k]) - a.x).hypot(f64::from(f.b_y[k]) - a.y) <= a.r;
        (0..f.b_x.len()).map(near).collect()
    }

    fn count(&self, a: Area, within: &[bool], f: &Frame, t: i64) -> Standings {
        let facts = &self.h.facts;
        let inside = |r: &Row| match place(r) {
            Place::Building(b) => within[b as usize],
            Place::Outside(x, y) | Place::Vehicle(_, x, y) => (x - a.x).hypot(y - a.y) <= a.r,
        };
        let mut s = Standings { t, ..Standings::default() };
        let (mut homes, mut lived_in) = (HashSet::new(), HashSet::new());
        for (p, r) in f.people.iter().enumerate() {
            let home = facts.home[p];
            if home >= 0 && within[home as usize] {
                s.residents += 1;
                homes.insert(home);
                match () {
                    _ if r.s & state::DEAD != 0 => s.dead += 1,
                    _ if r.s & state::GONE != 0 => s.gone += 1,
                    _ if r.at == home => s.at_home += 1,
                    _ => s.elsewhere += 1,
                }
            }
            if here(r) && inside(r) {
                s.present += 1;
                if r.at >= 0 {
                    lived_in.insert(r.at);
                }
            }
        }
        s.homes = homes.len();
        s.lived_in = homes.intersection(&lived_in).count();
        s.undead = f.undead.iter().filter(|r| r.s & state::DEAD == 0 && inside(r)).count();
        for (_, h) in f.houses.iter().enumerate().filter(|x| within[x.0]) {
            s.buildings += 1;
            s.powered += usize::from(h & super::record::house::POWER != 0);
            s.breached += usize::from(h & super::record::house::BREACHED != 0);
        }
        s
    }

    /// What the log says happened in a part of the county from tick `from`, indoors and out.
    pub fn happened_in(&self, a: Area, from: i64) -> Result<Vec<Event>> {
        let f = &self.h.facts;
        let within = self.buildings(a);
        let mut of: Vec<(What, i64)> = vec![];
        of.extend(within.iter().enumerate().filter(|x| *x.1).map(|x| (What::Building, x.0 as i64)));
        let km = |v: f64| (v.clamp(0.0, f.width.max(1.0) * 2.0) / 1000.0) as i64;
        for y in km(a.y - a.r)..=km(a.y + a.r) {
            for x in km(a.x - a.r)..=km(a.x + a.r) {
                let id = square(x as f64 * 1000.0, y as f64 * 1000.0, f.width);
                of.push((What::Square, i64::from(id)));
            }
        }
        of.sort_unstable();
        of.dedup();
        let mut out = self.about_any(&of, from)?;
        out.retain(|e| {
            let b = e.says.as_object().is_some_and(|m| {
                m.iter().any(|(k, v)| {
                    kinds::happened_there(&e.kind, k)
                        && v.as_u64().is_some_and(|b| within.get(b as usize) == Some(&true))
                })
            });
            let at = |k: &str| e.says[k].as_f64();
            b || matches!((at("x"), at("y")), (Some(x), Some(y)) if (x - a.x).hypot(y - a.y) <= a.r)
        });
        Ok(out)
    }
}

/// The kind of a log line (`{"t":123,"k":"bitten",...`).
pub(crate) fn kind_of(line: &str) -> Option<&str> {
    let s = &line[line.find("\"k\":\"")? + 5..];
    s.split('"').next()
}

fn names_any(line: &str, ids: &HashSet<(What, i64)>, width: f64) -> bool {
    let mut kind = "";
    let mut x = None;
    for (key, v) in kinds::fields(line) {
        if key == "k" {
            kind = v.trim_matches('"');
        }
        match (key, x) {
            ("x", _) => x = v.parse::<f64>().ok(),
            ("y", Some(x)) if v.parse().is_ok_and(|y| ids.contains(&(What::Square, square(x, y, width).into()))) => {
                return true;
            }
            _ => {}
        }
        let Some(Some(what)) = kinds::role(kind, key) else { continue };
        if (what != What::Building || kinds::happened_there(kind, key))
            && kinds::numbers(v).any(|id| ids.contains(&(what, id)))
        {
            return true;
        }
    }
    false
}

/// When two were beside each other.
fn stretches(of: &[Vec<Row>; 2]) -> Vec<(i64, Option<i64>)> {
    let mut out: Vec<(i64, Option<i64>)> = vec![];
    walk(of, |t, now| {
        let open = out.last().is_some_and(|x| x.1.is_none());
        match (beside(now[0], now[1]), open) {
            (true, false) => out.push((t, None)),
            (false, true) => out.last_mut().expect("one is open").1 = Some(t),
            _ => {}
        }
    });
    out
}

/// Go through several people's rows side by side: `f` is told of every tick in which one of them
/// changed, with how all of them are after it.
fn walk(tracks: &[Vec<Row>], mut f: impl FnMut(i64, &[&Row])) {
    if tracks.iter().any(Vec::is_empty) {
        return;
    }
    let mut at = vec![0usize; tracks.len()];
    let mut t = tracks.iter().map(|r| r[0].t).max().unwrap_or(0);
    loop {
        for (k, rows) in tracks.iter().enumerate() {
            while rows.get(at[k] + 1).is_some_and(|r| r.t <= t) {
                at[k] += 1;
            }
        }
        let now: Vec<&Row> = tracks.iter().zip(&at).map(|(r, &k)| &r[k]).collect();
        f(i64::from(t), &now);
        match tracks.iter().zip(&at).filter_map(|(r, &k)| r.get(k + 1)).map(|r| r.t).min() {
            Some(next) => t = next,
            None => return,
        }
    }
}
