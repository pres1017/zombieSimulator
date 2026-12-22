//! A day of the past as columns of a save file, small, and laid out for the questions asked of it:
//! what one person did all day is in one place, found without reading anyone else's.
//!
//! ```text
//! start.*       everyone's place at the start of the day; any one of them can be read alone
//! people.*      their rows, person after person ([`book`])
//! undead.*      the same of the undead
//! of.*          the numbers of the log's lines about each person, building, group, ...
//! there.*       who was in each building at some time of the day
//! group.* risen.* houses.* learned.* seen.*     short lists, by tick
//! log.at        where every 64th line of the log begins
//! ```

use super::kinds::{What, WHATS};
use super::record::{Day, Frame, Learned, Ref, Row, Witness, OUT};
use crate::fixture::Array;
use crate::save::archive::{Reader, Writer};
use crate::save::error::{Kind, Result, SaveError};
use crate::state::codec::Source;

/// A book has a mark at every one of this many entries.
const EVERY: usize = 16;
/// And the log at every one of this many lines.
pub const LINES: usize = 64;

pub(crate) fn damaged(r: &Reader, what: &str) -> SaveError {
    SaveError::new(Kind::Damaged, what).at(&r.path)
}

fn put(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn puti(out: &mut Vec<u8>, v: i64) {
    put(out, (v << 1 ^ v >> 63) as u64);
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn u(&mut self) -> Option<u64> {
        let mut v = 0;
        for k in 0..10 {
            let (b, rest) = self.0.split_first()?;
            self.0 = rest;
            v |= u64::from(b & 0x7f) << (7 * k);
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }
    fn i(&mut self) -> Option<i64> {
        let v = self.u()?;
        Some((v >> 1) as i64 ^ -((v & 1) as i64))
    }
    fn cut(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(a)
    }
}

/// `n` entries of any length, one after another, any of which can be read alone.
fn put_book(w: &mut Writer, name: &str, n: usize, mut entry: impl FnMut(usize, &mut Vec<u8>)) -> Result<()> {
    let mut marks: Vec<u32> = vec![];
    let mut at = 0;
    w.put_pieces(&format!("{name}.data"), |out| {
        let (mut one, mut all) = (vec![], vec![]);
        for k in 0..n {
            if k % EVERY == 0 {
                marks.push((at + all.len()) as u32);
            }
            one.clear();
            entry(k, &mut one);
            put(&mut all, one.len() as u64);
            all.extend_from_slice(&one);
            if all.len() > 1 << 15 {
                out(&all)?;
                at += all.len();
                all.clear();
            }
        }
        out(&all)?;
        at += all.len();
        Ok(())
    })?;
    marks.push(at as u32);
    marks.push(n as u32);
    w.put_fine(format!("{name}.at"), &Array::U32(&marks));
    Ok(())
}

/// How many entries a book has.
fn book_len(r: &Reader, name: &str) -> Result<usize> {
    let c = format!("{name}.at");
    let n = r.len_of(&c).filter(|n| *n >= 2).ok_or_else(|| damaged(r, "a book without marks"))?;
    Ok(u32s(&r.range(&c, (n - 1) * 4..n * 4)?)[0] as usize)
}

/// One entry of a book; empty for one it does not have.
fn book_entry<T>(r: &Reader, name: &str, k: usize, f: impl FnOnce(&[u8]) -> Option<T>) -> Result<Option<T>> {
    if k >= book_len(r, name)? {
        return Ok(None);
    }
    let bad = || damaged(r, "a book that does not hold together");
    let m = k / EVERY;
    let at = u32s(&r.range(&format!("{name}.at"), m * 4..m * 4 + 8)?);
    let b = r.range(&format!("{name}.data"), at[0] as usize..at[1] as usize)?;
    let mut b = Bytes(&b);
    for _ in 0..k % EVERY {
        let n = b.u().ok_or_else(bad)? as usize;
        b.cut(n).ok_or_else(bad)?;
    }
    let n = b.u().ok_or_else(bad)? as usize;
    b.cut(n).and_then(f).ok_or_else(bad).map(Some)
}

/// Every entry of a book, in order.
fn book_all(r: &Reader, name: &str, mut f: impl FnMut(usize, &[u8]) -> Option<()>) -> Result<()> {
    let bad = || damaged(r, "a book that does not hold together");
    let all = r.bytes(&format!("{name}.data"))?;
    let mut b = Bytes(&all);
    for k in 0..book_len(r, name)? {
        let n = b.u().ok_or_else(bad)? as usize;
        b.cut(n).and_then(|e| f(k, e)).ok_or_else(bad)?;
    }
    Ok(())
}

fn u32s(b: &[u8]) -> Vec<u32> {
    b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect()
}

fn i32s(r: &Reader, name: &str) -> Result<Vec<i32>> {
    let (_, b) = r.column(name).map_err(|e| damaged(r, &e.to_string()))?;
    Ok(b.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect())
}

/// Rows of one person, in order; `from`: the day's first tick.
fn put_rows(out: &mut Vec<u8>, from: i64, rows: impl Iterator<Item = Row>) {
    let mut p = Row { t: from as i32, at: OUT, ..Row::default() };
    for r in rows {
        put(out, (r.t - p.t) as u64);
        let same = [r.at == p.at, (r.x, r.y) == (p.x, p.y) || r.at >= 0, r.s == p.s, r.act == p.act];
        out.push(same.iter().enumerate().fold(0, |a, (k, &s)| a | u8::from(!s) << k));
        if !same[0] {
            puti(out, i64::from(r.at) - i64::from(p.at));
        }
        if !same[1] {
            puti(out, i64::from(r.x) - i64::from(p.x));
            puti(out, i64::from(r.y) - i64::from(p.y));
        }
        if !same[2] {
            out.push(r.s);
        }
        if !same[3] {
            out.push(r.act);
        }
        // (the way back out begins near where they went in)
        let (x, y) = if r.at >= 0 { (p.x, p.y) } else { (r.x, r.y) };
        p = Row { x, y, ..r };
    }
}

fn get_rows(b: &[u8], who: usize, from: i64) -> Option<Vec<Row>> {
    let mut b = Bytes(b);
    let mut p = Row { t: from as i32, who: who as i32, at: OUT, ..Row::default() };
    let mut out = vec![];
    while !b.0.is_empty() {
        p.t = p.t.checked_add(i32::try_from(b.u()?).ok()?)?;
        let new = b.cut(1)?[0];
        if new & 1 != 0 {
            p.at = i32::try_from(i64::from(p.at).checked_add(b.i()?)?).ok()?;
        }
        if new & 2 != 0 {
            p.x = i16::try_from(i64::from(p.x).checked_add(b.i()?)?).ok()?;
            p.y = i16::try_from(i64::from(p.y).checked_add(b.i()?)?).ok()?;
        }
        if new & 4 != 0 {
            p.s = b.cut(1)?[0];
        }
        if new & 8 != 0 {
            p.act = b.cut(1)?[0];
        }
        out.push(if p.at >= 0 { Row { x: 0, y: 0, ..p } } else { p });
    }
    Some(out)
}

/// Where each one's rows are, among rows of many: their places in `rows`, one after another, and
/// where each one's begin.
pub(crate) fn by_who<T>(n: usize, rows: &[T], who: impl Fn(&T) -> usize) -> (Vec<u32>, Vec<u32>) {
    let mut at = vec![0u32; n + 1];
    rows.iter().for_each(|r| at[who(r) + 1] += 1);
    (0..n).for_each(|k| at[k + 1] += at[k]);
    let mut next = at.clone();
    let mut order = vec![0u32; rows.len()];
    for (i, r) in rows.iter().enumerate() {
        let k = &mut next[who(r)];
        order[*k as usize] = i as u32;
        *k += 1;
    }
    (order, at)
}

fn put_rows_of(w: &mut Writer, name: &str, n: usize, from: i64, rows: &[Row]) -> Result<()> {
    let (order, at) = by_who(n, rows, |r| r.who as usize);
    put_book(w, name, n, |k, out| {
        put_rows(out, from, order[at[k] as usize..at[k + 1] as usize].iter().map(|&i| rows[i as usize]));
    })
}

fn put_columns<const N: usize>(w: &mut Writer, name: &str, rows: &[[i32; N]]) {
    for k in 0..N {
        let v: Vec<i32> = rows.iter().map(|r| r[k]).collect();
        w.put_array(format!("{name}.{k}"), &Array::I32(&v));
    }
}

fn get_columns<const N: usize>(r: &Reader, name: &str) -> Result<Vec<[i32; N]>> {
    let c = (0..N).map(|k| i32s(r, &format!("{name}.{k}"))).collect::<Result<Vec<_>>>()?;
    if c.iter().any(|v| v.len() != c[0].len()) {
        return Err(damaged(r, "a list with uneven columns"));
    }
    Ok((0..c[0].len()).map(|i| std::array::from_fn(|k| c[k][i])).collect())
}

fn put_frame(w: &mut Writer, f: &Frame) {
    for (name, rows) in [("start.people", &f.people), ("start.undead", &f.undead)] {
        let at: Vec<i32> = rows.iter().map(|r| r.at).collect();
        w.put_fine(format!("{name}.at"), &Array::I32(&at));
        let xy: Vec<u32> = rows.iter().map(|r| u32::from(r.x as u16) << 16 | u32::from(r.y as u16)).collect();
        w.put_fine(format!("{name}.xy"), &Array::U32(&xy));
        let s: Vec<u8> = rows.iter().map(|r| r.s).collect();
        w.put_fine(format!("{name}.s"), &Array::U8(&s));
    }
    w.put_fine("start.group".into(), &Array::I32(&f.group));
    w.put_fine("start.was".into(), &Array::I32(&f.was));
    w.put_fine("start.houses".into(), &Array::U8(&f.houses));
}

pub(crate) fn put_day(w: &mut Writer, d: &Day) -> Result<()> {
    put_frame(w, &d.start);
    let undead = d.start.undead.len() + d.risen.len();
    put_rows_of(w, "people", d.start.people.len(), d.from, &d.people)?;
    put_rows_of(w, "undead", undead, d.from, &d.undead)?;
    put_columns(w, "group", &d.group);
    put_columns(w, "risen", &d.risen);
    put_columns(w, "houses", &d.houses);
    put_columns(w, "learned", &d.learned.iter().map(|x| [x.t, x.who, x.dead, x.by]).collect::<Vec<_>>());
    put_columns(w, "seen", &d.seen.iter().map(|x| [x.line as i32, x.who, i32::from(x.saw)]).collect::<Vec<_>>());
    let mut there: Vec<[i32; 2]> =
        d.start.people.iter().chain(&d.people).filter(|r| r.at >= 0).map(|r| [r.at, r.who]).collect();
    there.sort_unstable();
    there.dedup();
    let n = there.last().map_or(0, |x| x[0] as usize + 1);
    put_book(w, "there", n, |b, out| {
        let mut last = 0;
        let from = there.partition_point(|x| (x[0] as usize) < b);
        for x in there[from..].iter().take_while(|x| x[0] as usize == b) {
            put(out, (x[1] - last) as u64);
            last = x[1];
        }
    })?;
    for what in WHATS {
        let of: Vec<&Ref> = d.refs.iter().filter(|r| r.what == what).collect();
        let n = of.iter().map(|r| r.id as usize + 1).max().unwrap_or(0);
        let (order, at) = by_who(n, &of, |r| r.id as usize);
        put_book(w, what.column(), n, |k, out| {
            let mut last = 0;
            for &i in &order[at[k] as usize..at[k + 1] as usize] {
                put(out, u64::from(of[i as usize].line - last));
                last = of[i as usize].line;
            }
        })?;
    }
    Ok(())
}

fn lines_of(b: &[u8]) -> Option<Vec<u32>> {
    let (mut b, mut last, mut out) = (Bytes(b), 0u32, vec![]);
    while !b.0.is_empty() {
        last = last.checked_add(u32::try_from(b.u()?).ok()?)?;
        out.push(last);
    }
    Some(out)
}

/// The lines about one of `what`, counted from the first line of the part.
pub(crate) fn lines_about(r: &Reader, what: What, id: usize) -> Result<Vec<u32>> {
    Ok(book_entry(r, what.column(), id, lines_of)?.unwrap_or_default())
}

/// Everyone who was in a building at some time of the day.
pub(crate) fn in_building(r: &Reader, b: usize) -> Result<Vec<u32>> {
    Ok(book_entry(r, "there", b, lines_of)?.unwrap_or_default())
}

/// The rows of one person (or one of the undead) that day, with how it began.
pub(crate) fn rows_of(r: &Reader, dead: bool, who: usize, from: i64) -> Result<(Option<Row>, Vec<Row>)> {
    let name = if dead { "undead" } else { "people" };
    let first = first_row(r, dead, who)?;
    Ok((first, book_entry(r, name, who, |b| get_rows(b, who, from))?.unwrap_or_default()))
}

fn first_row(r: &Reader, dead: bool, who: usize) -> Result<Option<Row>> {
    let name = if dead { "start.undead" } else { "start.people" };
    let c = |x: &str| format!("{name}.{x}");
    if r.len_of(&c("s")).is_none_or(|n| who >= n) {
        return Ok(None);
    }
    let at = u32s(&r.range(&c("at"), who * 4..who * 4 + 4)?)[0] as i32;
    let xy = u32s(&r.range(&c("xy"), who * 4..who * 4 + 4)?)[0];
    let s = r.range(&c("s"), who..who + 1)?[0];
    Ok(Some(Row { t: 0, who: who as i32, at, x: (xy >> 16) as i16, y: xy as i16, s, act: 0 }))
}

/// The group someone was in as the day began.
pub(crate) fn first_group(r: &Reader, who: usize) -> Result<i32> {
    Ok(u32s(&r.range("start.group", who * 4..who * 4 + 4)?)[0] as i32)
}

/// Everyone in group `g` as the day began.
pub(crate) fn all_in_group(r: &Reader, g: i64) -> Result<Vec<i64>> {
    let of = i32s(r, "start.group")?;
    Ok((0..of.len()).filter(|&p| i64::from(of[p]) == g).map(|p| p as i64).collect())
}

pub(crate) fn frame(r: &Reader) -> Result<Frame> {
    let rows = |name: &str| -> Result<Vec<Row>> {
        let at = i32s(r, &format!("{name}.at"))?;
        let xy = i32s(r, &format!("{name}.xy"))?;
        let s = r.bytes(&format!("{name}.s"))?;
        if at.len() != s.len() || xy.len() != s.len() {
            return Err(damaged(r, "a start with uneven columns"));
        }
        let row = |k: usize| {
            let xy = xy[k] as u32;
            Row { t: 0, who: k as i32, at: at[k], x: (xy >> 16) as i16, y: xy as i16, s: s[k], act: 0 }
        };
        Ok((0..s.len()).map(row).collect())
    };
    Ok(Frame {
        people: rows("start.people")?,
        group: i32s(r, "start.group")?,
        undead: rows("start.undead")?,
        was: i32s(r, "start.was")?,
        houses: r.bytes("start.houses")?,
    })
}

/// Every row of a day, person after person.
pub(crate) fn all_rows(r: &Reader, dead: bool, from: i64) -> Result<Vec<Row>> {
    let mut out = vec![];
    book_all(r, if dead { "undead" } else { "people" }, |k, b| {
        out.extend(get_rows(b, k, from)?);
        Some(())
    })?;
    Ok(out)
}

pub(crate) fn groups(r: &Reader) -> Result<Vec<[i32; 3]>> {
    get_columns(r, "group")
}
pub(crate) fn risen(r: &Reader) -> Result<Vec<[i32; 3]>> {
    get_columns(r, "risen")
}
pub(crate) fn houses(r: &Reader) -> Result<Vec<[i32; 3]>> {
    get_columns(r, "houses")
}
pub(crate) fn learned(r: &Reader) -> Result<Vec<Learned>> {
    let v: Vec<[i32; 4]> = get_columns(r, "learned")?;
    Ok(v.into_iter().map(|[t, who, dead, by]| Learned { t, who, dead, by }).collect())
}
pub(crate) fn seen(r: &Reader) -> Result<Vec<Witness>> {
    let v: Vec<[i32; 3]> = get_columns(r, "seen")?;
    Ok(v.into_iter().map(|[line, who, saw]| Witness { line: line as u32, who, saw: saw != 0 }).collect())
}

/// Has this part anything besides the log?
pub(crate) fn has_day(r: &Reader) -> bool {
    r.has("people.data")
}

fn day(r: &Reader, from: i64, to: i64) -> Result<Day> {
    let mut refs = vec![];
    for what in WHATS {
        book_all(r, what.column(), |k, b| {
            refs.extend(lines_of(b)?.into_iter().map(|line| Ref { what, id: k as u32, line }));
            Some(())
        })?;
    }
    Ok(Day {
        from,
        to,
        start: frame(r)?,
        people: all_rows(r, false, from)?,
        undead: all_rows(r, true, from)?,
        group: groups(r)?,
        risen: risen(r)?,
        houses: houses(r)?,
        learned: learned(r)?,
        seen: seen(r)?,
        refs,
    })
}

/// One day out of the parts it was written in: (reader, ticks, lines of the log), in order, each
/// beginning where the one before ends.
pub(crate) fn join(parts: &[(Reader, (i64, i64), u64)]) -> Result<Day> {
    let mut out: Option<Day> = None;
    let mut lines = 0u32;
    for (r, (from, to), n) in parts {
        let mut d = day(r, *from, *to)?;
        d.refs.iter_mut().for_each(|x| x.line += lines);
        d.seen.iter_mut().for_each(|x| x.line += lines);
        lines += *n as u32;
        match &mut out {
            None => out = Some(d),
            Some(o) => {
                // the rows of each person stay in order: they are sorted by person alone
                o.people.append(&mut d.people);
                o.undead.append(&mut d.undead);
                o.group.append(&mut d.group);
                o.risen.append(&mut d.risen);
                o.houses.append(&mut d.houses);
                o.learned.append(&mut d.learned);
                o.seen.append(&mut d.seen);
                o.refs.append(&mut d.refs);
                o.to = d.to;
            }
        }
    }
    Ok(out.unwrap_or_default())
}
