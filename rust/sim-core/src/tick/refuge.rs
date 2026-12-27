//! C4b: the refuge update (`Refuge.tick`), after perception and knowledge; stops before routines,
//! decisions and movement. Python's `zombiesim/refuge.py` is the design reference, not the
//! specification (docs/rust-migration-priorities.md).
//!
//! Two things are kept apart:
//!
//! - **What is so** (`sim.refuge.places`): which buildings the broadcast named, who was there
//!   before and who arrived, the peak crowd, and whether each is open, closed in order (the
//!   broadcast stopped naming it after `close_hours`) or fell (the dead inside, counted as they
//!   are now, after this tick's entries). A fall's cause is named only from evidence: someone
//!   who turned inside (`turned_inside`), the dead coming in from outside (`overrun`: the doors
//!   broken, or the dead inside are not people who were sheltering there), else `unknown`.
//! - **What each resident has heard** (`sim.refuge.news`): one report per (person, refuge): the
//!   status as told, as of when, when they heard it, how (the broadcast, being there, told on
//!   their floor, a relative's call) and from whom. A report is about one place: hearing of one
//!   shelter from a neighbour says nothing about any other, nor about how it is now. Reports go
//!   stale and stay so until something newer reaches the person. `sim.refuge.heard` (Python's
//!   flag) stays true for anyone with a report.
//!
//! Who passes news on: the broadcast (a set that works; it names the places still on the air,
//! as open), someone awake on the same floor who has news, and a relative (typed ties) on the
//! phone while the network holds. People at a refuge see for themselves how it is. Draws come
//! from `sim.rng` in this stage's own order.

use crate::tick::hash::HashMap;
use std::collections::BTreeMap;

use super::emit::{self, Ev};
use super::perceive::{self, HOW_ALERT, HOW_PHONE, HOW_SAW, HOW_TOLD};
use super::Run;
use crate::error::Result;
use crate::rng::Generator;
use crate::state::codec::{Nd, Set};
use crate::state::generated::RefugePlacesVal;

const M_INSIDE: i8 = 0;
const M_ESCAPED: i8 = 3;
const B_HOSPITAL: i8 = 8;
const B_CLINIC: i8 = 9;
const B_SCHOOL: i8 = 10;
const B_CHURCH: i8 = 11;
const Z_INSIDE: i8 = 5;

/// What a report says of a refuge.
pub(crate) const OPEN: i8 = 1;
pub(crate) const CLOSED: i8 = 2;
pub(crate) const FELL: i8 = 3;

pub(crate) fn status_name(s: i8) -> &'static str {
    match s {
        OPEN => "open",
        CLOSED => "closed",
        FELL => "fell",
        _ => "unknown",
    }
}

/// One report: what `p` heard of refuge `b`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Report {
    pub status: i8,
    /// the tick the report is about (when the broadcast said it, or when someone saw it)
    pub as_of: i32,
    /// when this person heard it
    pub tick: i32,
    pub how: i8,
    pub from: i32,
}

/// The reports, by person then refuge: the saved table (sorted) as it stood when the stage began,
/// plus what was heard during it. Tellers pass on what they knew when the stage began (no news
/// travels two hops in one tick); the changes are merged in at the end. Nothing is rebuilt per
/// report: lookups are a binary search or a hash probe.
struct News {
    base: Vec<((i32, i32), Report)>,
    changes: HashMap<(i32, i32), Report>,
}

impl News {
    fn get(&self, key: (i32, i32)) -> Option<Report> {
        if let Some(r) = self.changes.get(&key) {
            return Some(*r);
        }
        self.base.binary_search_by(|e| e.0.cmp(&key)).ok().map(|k| self.base[k].1)
    }
    /// What `p` knew when the stage began.
    fn known(&self, p: i32) -> &[((i32, i32), Report)] {
        let lo = self.base.partition_point(|e| e.0 .0 < p);
        let hi = self.base.partition_point(|e| e.0 .0 <= p);
        &self.base[lo..hi]
    }
    fn finish(mut self) -> Vec<((i32, i32), Report)> {
        let mut added = vec![];
        let mut ch: Vec<_> = self.changes.into_iter().collect();
        ch.sort_unstable_by_key(|e| e.0);
        for (k, v) in ch {
            match self.base.binary_search_by(|e| e.0.cmp(&k)) {
                Ok(at) => self.base[at].1 = v,
                Err(_) => added.push((k, v)),
            }
        }
        if !added.is_empty() {
            self.base.extend(added);
            self.base.sort_unstable_by_key(|e| e.0);
        }
        self.base
    }
}

fn unpack(r: &Run) -> News {
    let mut base = vec![];
    if let Some((p, b, st, asof, t, how, from)) = &r.snap.sim.refuge.news {
        base.reserve(p.data.len());
        for k in 0..p.data.len() {
            base.push((
                (p.data[k], b.data[k]),
                Report {
                    status: st.data[k],
                    as_of: asof.data[k],
                    tick: t.data[k],
                    how: how.data[k],
                    from: from.data[k],
                },
            ));
        }
    }
    News { base, changes: HashMap::default() }
}

fn pack(r: &mut Run, news: News) {
    if news.base.is_empty() && news.changes.is_empty() && r.snap.sim.refuge.news.is_none() {
        return;
    }
    let rows = news.finish();
    let k = rows.len();
    let p: Vec<i32> = rows.iter().map(|e| e.0 .0).collect();
    let b: Vec<i32> = rows.iter().map(|e| e.0 .1).collect();
    let asof: Vec<i32> = rows.iter().map(|e| e.1.as_of).collect();
    let t: Vec<i32> = rows.iter().map(|e| e.1.tick).collect();
    let from: Vec<i32> = rows.iter().map(|e| e.1.from).collect();
    let st: Vec<i8> = rows.iter().map(|e| e.1.status).collect();
    let how: Vec<i8> = rows.iter().map(|e| e.1.how).collect();
    r.snap.sim.refuge.news = Some((
        Nd { shape: [k], data: p },
        Nd { shape: [k], data: b },
        Nd { shape: [k], data: st },
        Nd { shape: [k], data: asof },
        Nd { shape: [k], data: t },
        Nd { shape: [k], data: how },
        Nd { shape: [k], data: from },
    ));
}

/// `q` hears `rep` of refuge `b`: kept if they had nothing on it or it is newer than theirs; of
/// two reports about the same moment, what they saw for themselves stands.
fn hear(news: &mut News, heard: &mut [bool], q: usize, b: i32, rep: Report) -> bool {
    let key = (q as i32, b);
    let newer = news.get(key).is_none_or(|old| {
        rep.as_of > old.as_of || (rep.as_of == old.as_of && rep.how == HOW_SAW && old.how != HOW_SAW)
    });
    if newer {
        news.changes.insert(key, rep);
        heard[q] = true;
    }
    newer
}

/// The dead inside each building as they are now (after this tick's entries).
fn dead_inside(r: &Run) -> HashMap<i32, i32> {
    let z = &r.snap.sim.Z;
    let mut out = HashMap::default();
    for k in 0..z.n as usize {
        if z.alive.data[k] && z.b.data[k] >= 0 && z.state.data[k] == Z_INSIDE {
            *out.entry(z.b.data[k]).or_insert(0) += 1;
        }
    }
    out
}

fn specialist(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "dental",
        "dentist",
        "orthodont",
        "vision",
        "eye ",
        "optom",
        "veterinar",
        "animal",
        "chiropract",
        "dermatolog",
        "hearing",
        "pediatric dent",
    ]
    .iter()
    .any(|w| n.contains(w))
}

/// Cost of the last designation (for the perf report): candidates looked at, people counted.
#[derive(Debug, Default, Clone, Copy)]
pub struct NameCost {
    pub candidates: usize,
    pub people_checked: u64,
}

/// `Refuge._name`: the hospital (or failing that a clinic) with the most room that is whole and
/// has none of the dead inside, and up to `shelters` schools or churches, each where the most
/// people within `cover_m` are not yet that close to one named. People are binned on a grid of
/// `cover_m` cells, so each candidate looks only at its neighbourhood.
fn name_places(r: &mut Run) -> Result<NameCost> {
    let mut cost = NameCost::default();
    let (shelters, cover, min_people) =
        (r.cfg.i("refuge.shelters")?, r.cfg.f("refuge.cover_m")?, r.cfg.f("refuge.min_people")?);
    r.snap.sim.refuge.named = true;
    let zin = dead_inside(r);
    let mut picks: Vec<(usize, &'static str)> = vec![];
    {
        let s = &r.snap.sim;
        let wb = &s.world.b;
        let nb = wb.x.data.len();
        let whole = |b: usize| !s.b_breached.data[b] && zin.get(&(b as i32)).copied().unwrap_or(0) == 0;
        let names: HashMap<i64, &str> = s.world.b_names.0.iter().map(|(k, v)| (*k, v.as_str())).collect();
        for kind in [B_HOSPITAL, B_CLINIC] {
            let cand: Vec<usize> = (0..nb)
                .filter(|&b| wb.r#type.data[b] == kind && whole(b))
                .filter(|&b| !specialist(names.get(&(b as i64)).copied().unwrap_or("")))
                .collect();
            // np.argmax: the first of the largest
            if let Some(&b) = cand.iter().reduce(|a, c| if wb.cap.data[*c] > wb.cap.data[*a] { c } else { a }) {
                picks.push((b, "hospital"));
                break;
            }
        }
        // the living, binned by cover_m
        let h = &s.H;
        let pts: Vec<(f64, f64)> = (0..h.n as usize)
            .filter(|&i| h.alive.data[i] && h.mode.data[i] != M_ESCAPED)
            .map(|i| (f64::from(h.x.data[i]), f64::from(h.y.data[i])))
            .collect();
        let cell = |x: f64, y: f64| ((x / cover).floor() as i64, (y / cover).floor() as i64);
        let mut grid: HashMap<(i64, i64), Vec<u32>> = HashMap::default();
        for (k, &(x, y)) in pts.iter().enumerate() {
            grid.entry(cell(x, y)).or_default().push(k as u32);
        }
        let mut covered = vec![false; pts.len()];
        let mut cand: Vec<usize> =
            (0..nb).filter(|&b| matches!(wb.r#type.data[b], B_SCHOOL | B_CHURCH) && whole(b)).collect();
        cost.candidates = cand.len();
        let near = |b: usize, f: &mut dyn FnMut(u32)| {
            let (bx, by) = (f64::from(wb.x.data[b]), f64::from(wb.y.data[b]));
            let (cx, cy) = cell(bx, by);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(v) = grid.get(&(cx + dx, cy + dy)) {
                        for &k in v {
                            let (x, y) = pts[k as usize];
                            if (x - bx).hypot(y - by) < cover {
                                f(k);
                            }
                        }
                    }
                }
            }
        };
        for _ in 0..shelters {
            if cand.is_empty() {
                break;
            }
            let mut best: Option<(usize, f64)> = None;
            for (j, &b) in cand.iter().enumerate() {
                let mut n = 0u64;
                near(b, &mut |k| {
                    cost.people_checked += 1;
                    if !covered[k as usize] {
                        n += 1;
                    }
                });
                // a tie goes to the bigger building
                let gain = n as f64 + f64::from(wb.cap.data[b]) / 1000.0;
                if best.is_none_or(|(_, g)| gain > g) {
                    best = Some((j, gain));
                }
            }
            let (j, gain) = best.unwrap();
            if gain < min_people {
                break;
            }
            let b = cand.remove(j);
            picks.push((b, "shelter"));
            near(b, &mut |k| covered[k as usize] = true);
        }
    }
    let tick = r.snap.sim.tick;
    for (b, kind) in picks {
        let name = emit::building_label(r, b as i64);
        let before: Vec<i64> = emit::people_in(r, b as i64);
        let mut before = before;
        before.sort_unstable();
        let n_before = before.len() as i64;
        r.snap.sim.refuge.places.0.push((
            b as i64,
            RefugePlacesVal {
                kind: kind.into(),
                name: name.clone(),
                t: tick,
                open: true,
                fell: -1,
                before: Set(before),
                arrived: Set(vec![]),
                turned: vec![],
                // the crowd the broadcast found there
                peak: n_before,
                toll: false,
                at_fall: None,
            },
        ));
        r.log(Ev::new("refuge_named").i("bld", b as i64).s("kind", kind).s("name", &name));
    }
    Ok(cost)
}

fn ids(v: &[i64]) -> String {
    format!("[{}]", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))
}

/// The stage: every other tick. Before the places are named, wait for `announce_hours` after
/// the alert; then the news, then each place (arrivals, the crowd, closure or fall, the toll).
pub(crate) fn refuge_stage(r: &mut Run, g: &mut Generator) -> Result<Option<NameCost>> {
    if !r.cfg.b("refuge.enabled")? {
        return Ok(None);
    }
    let tick = r.snap.sim.tick;
    if tick % 2 != 0 {
        return Ok(None);
    }
    if !r.snap.sim.refuge.named {
        let s = &r.snap.sim;
        let due =
            s.alert_tick >= 0 && (tick - s.alert_tick) as f64 >= r.cfg.f("refuge.announce_hours")? * 60.0 / s.dt_min;
        if due {
            return Ok(Some(name_places(r)?));
        }
        return Ok(None);
    }
    if r.snap.sim.refuge.places.0.is_empty() {
        return Ok(None);
    }
    // what is so first (a site that closes or falls this tick is not broadcast as open), then
    // the word, then what those there see
    places(r)?;
    let mut news = unpack(r);
    spread(r, g, &mut news)?;
    witness(r, &mut news);
    pack(r, news);
    Ok(None)
}

/// Word of the refuges: the broadcast, someone on the same floor, a relative on the phone.
fn spread(r: &mut Run, g: &mut Generator, news: &mut News) -> Result<()> {
    let (bp, tp, pp) = (r.cfg.f("refuge.broadcast_p")?, r.cfg.f("refuge.talk_p")?, r.cfg.f("refuge.phone_p")?);
    let tick = r.snap.sim.tick as i32;
    let n = r.snap.sim.H.n as usize;
    let mut heard = std::mem::take(&mut r.snap.sim.refuge.heard.data);
    let on_air: Vec<i32> = r.snap.sim.refuge.places.0.iter().filter(|(_, p)| p.open).map(|(b, _)| *b as i32).collect();
    let awake: Vec<bool> = {
        let h = &r.snap.sim.H;
        (0..n).map(|i| h.alive.data[i] && h.aware.data[i] && !h.asleep.data[i] && h.mode.data[i] != M_ESCAPED).collect()
    };
    // the broadcast names the places still on the air, as open
    if !on_air.is_empty() {
        for (i, &up) in awake.iter().enumerate() {
            if up && perceive::has_set(r, i) && g.random() < bp {
                for &b in &on_air {
                    let rep = Report { status: OPEN, as_of: tick, tick, how: HOW_ALERT, from: -1 };
                    hear(news, &mut heard, i, b, rep);
                }
            }
        }
    }
    // someone awake on the same floor: for each refuge, the freshest report anyone there had when
    // the stage began (ties: the lowest id), passed on by whoever had it
    let inside = {
        let h = &r.snap.sim.H;
        (0..n).map(|i| awake[i] && h.b.data[i] >= 0 && h.mode.data[i] == M_INSIDE).collect::<Vec<bool>>()
    };
    {
        let h = &r.snap.sim.H;
        let mut best: HashMap<(i32, i8), BTreeMap<i32, (Report, usize)>> = HashMap::default();
        for i in 0..n {
            if !inside[i] {
                continue;
            }
            for &((_, b), rep) in news.known(i as i32) {
                let e = best.entry((h.b.data[i], h.floor.data[i])).or_default();
                match e.get(&b) {
                    Some((old, _)) if old.as_of >= rep.as_of => {}
                    _ => {
                        e.insert(b, (rep, i));
                    }
                }
            }
        }
        let mut told = vec![];
        for i in 0..n {
            if !inside[i] {
                continue;
            }
            let Some(here) = best.get(&(h.b.data[i], h.floor.data[i])) else { continue };
            // anything here from someone else that is newer than what they have
            let news_for: Vec<(i32, Report, usize)> = here
                .iter()
                .filter(|(&b, (rep, t))| *t != i && news.get((i as i32, b)).is_none_or(|o| rep.as_of > o.as_of))
                .map(|(&b, &(rep, t))| (b, rep, t))
                .collect();
            if !news_for.is_empty() && g.random() < tp {
                told.push((i, news_for));
            }
        }
        for (i, what) in told {
            for (b, rep, t) in what {
                let rep = Report { status: rep.status, as_of: rep.as_of, tick, how: HOW_TOLD, from: t as i32 };
                hear(news, &mut heard, i, b, rep);
            }
        }
    }
    // a relative on the phone (typed ties): for each refuge, the freshest report among the awake
    // relatives (ties: the lowest id)
    if perceive::phones_ok(r) {
        let mut called = vec![];
        for i in 0..n {
            if !awake[i] {
                continue;
            }
            let mut fresh: BTreeMap<i32, (Report, usize)> = BTreeMap::new();
            for m in perceive::family_of(r, i) {
                if !awake[m] {
                    continue;
                }
                for &((_, b), rep) in news.known(m as i32) {
                    match fresh.get(&b) {
                        Some((old, _)) if old.as_of >= rep.as_of => {}
                        _ => {
                            fresh.insert(b, (rep, m));
                        }
                    }
                }
            }
            let what: Vec<(i32, Report, usize)> = fresh
                .into_iter()
                .filter(|(b, (rep, _))| news.get((i as i32, *b)).is_none_or(|o| rep.as_of > o.as_of))
                .map(|(b, (rep, m))| (b, rep, m))
                .collect();
            if !what.is_empty() && g.random() < pp {
                called.push((i, what));
            }
        }
        for (i, what) in called {
            for (b, rep, m) in what {
                let rep = Report { status: rep.status, as_of: rep.as_of, tick, how: HOW_PHONE, from: m as i32 };
                hear(news, &mut heard, i, b, rep);
            }
        }
    }
    r.snap.sim.refuge.heard.data = heard;
    Ok(())
}

/// Each place this tick: who has come, the crowd, closure or fall, the toll. Those there see
/// how it is.
fn places(r: &mut Run) -> Result<()> {
    let tick = r.snap.sim.tick;
    let (fall_z, close_h, toll_h) =
        (r.cfg.i("refuge.fall_z")?, r.cfg.f("refuge.close_hours")?, r.cfg.f("refuge.toll_hours")?);
    let dt = r.snap.sim.dt_min;
    let zin = dead_inside(r);
    for k in 0..r.snap.sim.refuge.places.0.len() {
        let b = r.snap.sim.refuge.places.0[k].0;
        let ppl = emit::people_in(r, b);
        let mut evs = vec![];
        {
            let s = &mut r.snap.sim;
            let h = &s.H;
            let breached = s.b_breached.data[b as usize];
            let z_here = zin.get(&(b as i32)).copied().unwrap_or(0);
            // the people sheltering here (by person id), to tell the dead who were theirs
            let p = &mut s.refuge.places.0[k].1;
            if p.open {
                // `before` and `arrived` are kept sorted: a binary search each, one sort per tick
                let new: Vec<i64> = ppl
                    .iter()
                    .copied()
                    .filter(|&q| {
                        let qu = q as usize;
                        p.arrived.0.binary_search(&q).is_err()
                            && p.before.0.binary_search(&q).is_err()
                            && i64::from(h.home.data[qu]) != b
                            && i64::from(h.work.data[qu]) != b
                            && h.mode.data[qu] == M_INSIDE
                    })
                    .collect();
                for &q in &new {
                    evs.push(Ev::new("reached_refuge").i("a", q).i("bld", b));
                }
                if !new.is_empty() {
                    p.arrived.0.extend(new);
                    p.arrived.0.sort_unstable();
                }
                p.peak = p.peak.max(ppl.len() as i64);
                if i64::from(z_here) >= fall_z || (breached && z_here > 0) {
                    p.open = false;
                    p.fell = tick;
                    p.at_fall = Some(Set(ppl.clone()));
                    // the cause, from evidence only
                    let z = &s.Z;
                    let inside_dead: Vec<i64> = (0..z.n as usize)
                        .filter(|&j| z.alive.data[j] && z.state.data[j] == Z_INSIDE && i64::from(z.b.data[j]) == b)
                        .map(|j| i64::from(z.person.data[j]))
                        .collect();
                    let source = p.turned.iter().rev().find(|q| inside_dead.contains(q)).copied();
                    let ours = |q: &i64| p.before.0.binary_search(q).is_ok() || p.arrived.0.binary_search(q).is_ok();
                    let how = if source.is_some() {
                        "turned_inside"
                    } else if breached || inside_dead.iter().any(|q| *q < 0 || !ours(q)) {
                        "overrun"
                    } else {
                        "unknown"
                    };
                    let mut ev = Ev::new("refuge_fell")
                        .i("bld", b)
                        .s("name", &p.name)
                        .s("kind", &p.kind)
                        .s("how", how)
                        .i("n_inside", ppl.len() as i64)
                        .i("peak", p.peak);
                    if let Some(q) = source {
                        ev = ev.i("a", q);
                    }
                    evs.push(ev.raw("occupants", ids(&ppl[..ppl.len().min(30)])));
                } else if (tick - p.t) as f64 >= close_h * 60.0 / dt {
                    p.open = false;
                    evs.push(
                        Ev::new("refuge_closed")
                            .i("bld", b)
                            .s("name", &p.name)
                            .s("kind", &p.kind)
                            .i("n_inside", ppl.len() as i64)
                            .i("peak", p.peak),
                    );
                }
            }
            // a day after it fell: who came, who is left
            let due = p.fell >= 0 && !p.toll && (tick - p.fell) as f64 >= toll_h * 60.0 / dt;
            let came: Vec<i64> = if due {
                let mut c: Vec<i64> = p.arrived.0.clone();
                if let Some(af) = &p.at_fall {
                    c.extend(af.0.iter().copied());
                }
                c.sort_unstable();
                c.dedup();
                c
            } else {
                vec![]
            };
            if !came.is_empty() {
                p.toll = true;
                let dead: Vec<i64> = came.iter().copied().filter(|&q| !h.alive.data[q as usize]).collect();
                evs.push(
                    Ev::new("refuge_toll")
                        .i("bld", b)
                        .s("name", &p.name)
                        .i("came", came.len() as i64)
                        .i("dead", dead.len() as i64)
                        .i("alive", (came.len() - dead.len()) as i64)
                        .raw("lost", ids(&dead[..dead.len().min(30)])),
                );
            }
        }
        for ev in evs {
            r.log(ev);
        }
    }
    Ok(())
}

/// Those at a refuge and awake see how it is now (a sleeper keeps what they knew).
fn witness(r: &mut Run, news: &mut News) {
    let tick = r.snap.sim.tick as i32;
    let mut heard = std::mem::take(&mut r.snap.sim.refuge.heard.data);
    for k in 0..r.snap.sim.refuge.places.0.len() {
        let b = r.snap.sim.refuge.places.0[k].0;
        let ppl = emit::people_in(r, b);
        let p = &r.snap.sim.refuge.places.0[k].1;
        let status = if p.fell >= 0 {
            FELL
        } else if p.open {
            OPEN
        } else {
            CLOSED
        };
        for &q in &ppl {
            if r.snap.sim.H.asleep.data[q as usize] {
                continue;
            }
            let rep = Report { status, as_of: tick, tick, how: HOW_SAW, from: -1 };
            hear(news, &mut heard, q as usize, b as i32, rep);
        }
    }
    r.snap.sim.refuge.heard.data = heard;
}

/// What `p` has heard of each refuge, for the resident trace.
pub(crate) fn reports_of(r: &Run, p: usize) -> Vec<serde_json::Value> {
    let mut out = vec![];
    if let Some((pp, b, st, asof, t, how, from)) = &r.snap.sim.refuge.news {
        let lo = pp.data.partition_point(|&x| x < p as i32);
        for k in lo..pp.data.len() {
            if pp.data[k] != p as i32 {
                break;
            }
            out.push(serde_json::json!({
                "bld": b.data[k], "status": status_name(st.data[k]), "as_of": asof.data[k],
                "heard": t.data[k], "how": perceive::how_name(how.data[k]), "from": from.data[k],
            }));
        }
    }
    out
}

/// Of the refuges `people` have heard of, those the latest word any of them has says are open:
/// (building, the tick that word is about).
pub(crate) fn thought_open(r: &Run, people: &[usize]) -> Vec<(i64, i64)> {
    let Some((pp, b, st, asof, ..)) = &r.snap.sim.refuge.news else { return vec![] };
    let mut last: BTreeMap<i32, (i32, i8)> = BTreeMap::new();
    for &p in people {
        let lo = pp.data.partition_point(|&x| x < p as i32);
        for k in (lo..pp.data.len()).take_while(|&k| pp.data[k] == p as i32) {
            let e = last.entry(b.data[k]).or_insert((i32::MIN, 0));
            if asof.data[k] > e.0 {
                *e = (asof.data[k], st.data[k]);
            }
        }
    }
    last.into_iter().filter(|x| x.1 .1 == OPEN).map(|(b, (t, _))| (i64::from(b), i64::from(t))).collect()
}

/// `p`, at the door of refuge `b`, sees how it is. Returns "held", "closed" or "fallen", and how
/// many of the living are inside.
pub(crate) fn looks_at(r: &mut Run, p: usize, b: i64) -> (&'static str, i64) {
    let n = emit::people_in(r, b).len() as i64;
    let Some(pl) = r.snap.sim.refuge.places.0.iter().find(|x| x.0 == b).map(|x| &x.1) else { return ("fallen", n) };
    let (status, found) = if pl.fell >= 0 || (pl.open && n == 0) {
        (FELL, "fallen")
    } else if pl.open {
        (OPEN, "held")
    } else {
        (CLOSED, "closed")
    };
    let tick = r.snap.sim.tick as i32;
    learn(r, &[p], b, Report { status, as_of: tick, tick, how: HOW_SAW, from: -1 });
    (found, n)
}

/// `p` tells `people` what they know of refuge `b`.
pub(crate) fn tell(r: &mut Run, p: usize, people: &[usize], b: i64) {
    let Some(rep) = unpack(r).get((p as i32, b as i32)) else { return };
    let tick = r.snap.sim.tick as i32;
    learn(r, people, b, Report { tick, how: HOW_TOLD, from: p as i32, ..rep });
}

fn learn(r: &mut Run, people: &[usize], b: i64, rep: Report) {
    let mut news = unpack(r);
    let mut heard = std::mem::take(&mut r.snap.sim.refuge.heard.data);
    for &q in people {
        hear(&mut news, &mut heard, q, b as i32, rep);
    }
    r.snap.sim.refuge.heard.data = heard;
    pack(r, news);
}
