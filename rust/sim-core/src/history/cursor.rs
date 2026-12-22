//! Going through the past in order: where everyone is, kept up to date from one moment to the
//! next. A question asked of a [`super::View`] reads what it needs and forgets it; a player who
//! watches a day go by stands on one of these, and each step costs only what changed in it.
//!
//! A moment looks the same however one came to it: played through from the start, gone back to,
//! or jumped to.

use std::ops::Range;
use std::sync::Arc;

use super::pack;
use super::record::{Frame, Row, OUT};
use super::view::History;
use crate::save::error::Kind;
use crate::save::error::{Result, SaveError};

/// Things of one part of the past, in the order they happened.
struct ByTick<T> {
    rows: Vec<T>,
    /// The places in `rows` of what happened in a tick begin at `at[tick - from]` of `order`.
    order: Vec<u32>,
    at: Vec<u32>,
}

impl<T> ByTick<T> {
    /// None if one is of a tick outside `ticks`.
    fn new(rows: Vec<T>, ticks: &Range<i64>, tick: impl Fn(&T) -> i32) -> Option<ByTick<T>> {
        let n = (ticks.end - ticks.start) as usize;
        if !rows.iter().all(|r| ticks.contains(&i64::from(tick(r)))) {
            return None;
        }
        let (order, at) = pack::by_who(n, &rows, |r| (i64::from(tick(r)) - ticks.start) as usize);
        Some(ByTick { rows, order, at })
    }

    /// What happened in the `which` ticks of the part.
    fn of(&self, which: &Range<usize>) -> impl Iterator<Item = &T> {
        self.order[self.at[which.start] as usize..self.at[which.end] as usize].iter().map(|&k| &self.rows[k as usize])
    }
}

/// A part of the past laid open.
struct Open {
    ticks: Range<i64>,
    start: Frame,
    people: ByTick<Row>,
    undead: ByTick<Row>,
    group: ByTick<[i32; 3]>,
    risen: ByTick<[i32; 3]>,
    houses: ByTick<[i32; 3]>,
}

impl Open {
    fn apply(&self, f: &mut Frame, ticks: Range<i64>) {
        let k = (ticks.start - self.ticks.start) as usize..(ticks.end - self.ticks.start) as usize;
        for z in self.risen.of(&k) {
            f.was.push(z[2]);
            f.undead.push(Row { who: z[1], at: OUT, ..Row::default() });
        }
        self.people.of(&k).for_each(|r| f.people[r.who as usize] = r.settled());
        self.undead.of(&k).for_each(|r| f.undead[r.who as usize] = r.settled());
        self.group.of(&k).for_each(|g| f.group[g[1] as usize] = g[2]);
        self.houses.of(&k).for_each(|h| f.houses[h[1] as usize] = h[2] as u8);
    }
}

/// A place in the past.
pub struct Cursor {
    h: Arc<History>,
    now: i64,
    open: Option<Open>,
    frame: Frame,
}

impl Cursor {
    /// At the start of tick `t`.
    pub fn new(h: Arc<History>, t: i64) -> Result<Cursor> {
        let mut c = Cursor { h, now: 0, open: None, frame: Frame::default() };
        c.go(t)?;
        Ok(c)
    }

    pub fn history(&self) -> &Arc<History> {
        &self.h
    }

    /// Go on with the history of the same run up to a later moment.
    pub fn renew(&mut self, h: Arc<History>) -> Result<()> {
        (self.h, self.open) = (h, None); // (a day that was not over may be longer now)
        self.go(self.now)
    }

    pub fn tick(&self) -> i64 {
        self.now
    }

    /// Where everyone is, with nothing but how things stand in the rows (no tick, no doing); None
    /// where nothing was noted, or it cannot be read.
    pub fn frame(&self) -> Option<&Frame> {
        self.open.as_ref().map(|_| &self.frame)
    }

    /// Go to the start of tick `t`, forward or back.
    pub fn go(&mut self, t: i64) -> Result<()> {
        let t = t.clamp(0, self.h.end());
        let from = std::mem::replace(&mut self.now, t);
        let Some((k, a, z)) = self.h.at(t).part_at(t) else {
            self.open = None;
            return Ok(());
        };
        let same = self.open.as_ref().is_some_and(|o| o.ticks == (a..z));
        if !same {
            self.open = self.h.ask(k, |r, _| {
                let bad = || SaveError::new(Kind::Damaged, "something noted outside its day").at(&r.path);
                let ticks = a..z;
                Ok(Open {
                    start: pack::frame(r)?,
                    people: ByTick::new(pack::all_rows(r, false, a)?, &ticks, |r| r.t).ok_or_else(bad)?,
                    undead: ByTick::new(pack::all_rows(r, true, a)?, &ticks, |r| r.t).ok_or_else(bad)?,
                    group: ByTick::new(pack::groups(r)?, &ticks, |r| r[0]).ok_or_else(bad)?,
                    risen: ByTick::new(pack::risen(r)?, &ticks, |r| r[0]).ok_or_else(bad)?,
                    houses: ByTick::new(pack::houses(r)?, &ticks, |r| r[0]).ok_or_else(bad)?,
                    ticks,
                })
            })?;
        }
        let Some(o) = &self.open else { return Ok(()) };
        if same && from <= t {
            o.apply(&mut self.frame, from..t);
        } else {
            self.frame.clone_from(&o.start);
            o.apply(&mut self.frame, a..t);
        }
        Ok(())
    }
}
