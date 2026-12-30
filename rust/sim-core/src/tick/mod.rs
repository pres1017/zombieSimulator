//! A tick of the simulation on the native state, stage by stage (Phase 3 C1 to C5).
//!
//! `Sim.step` (zombiesim/sim.py) runs, in this order: reset the tick's scratch
//! (`drowned_this_tick`, `_vis`), **`_world_events`** (the clock-driven world: utilities, the radio
//! station, reports and the official alert, roadblocks, the cordon, panic, a roadblock overrun),
//! then `_emit` and the sound, light and moan fields, the dead, the living and everything else,
//! and only at the very end `tick += 1` (and `_record_day` on a day boundary). See
//! docs/engine-phase3-c1.md for the full trace and who owns what.
//!
//! A whole tick is every stage in the order of [`STAGES`], the last of which closes it
//! ([`Run::day_stage`]). A harness that stops earlier closes with [`Run::close_partial_tick`],
//! which advances the clock exactly where `Sim.step` does and records which stages the tick ran:
//! a partial tick is never reported as a complete one ([`Run::partial`]).

mod apart;
mod arms;
pub mod blows;
pub mod cfg;
mod comeback;
mod day;
pub mod decide;
mod emit;
mod enclave;
mod encounter;
mod errands;
mod evacuation;
mod exits;
pub mod field;
mod foster;
mod gunfight;
pub(crate) mod hash;
mod hordes;
mod mind;
mod moans;
mod mood;
mod needs;
mod news;
mod ongoing;
pub mod origin;
mod outcome;
mod parting;
mod perceive;
mod raids;
pub mod recovery;
mod refuge;
pub use mind::Heard;
pub use refuge::NameCost;
pub mod rooms;
pub mod routine;
mod rule;
mod scarcity;
mod scout;
mod sight;
mod social;
mod surplus;
mod traffic;
mod undead;
pub mod utilities;
mod walk;
mod walls;
mod watch;
mod world;

pub use encounter::{lived, practice};

use crate::tick::hash::HashMap;
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::error::Result;
use crate::history::Recorder;
use crate::init::py::{float_repr, py_round};
use crate::rng::Generator;
use crate::start::json_str;
use crate::state::codec::Nd;
use crate::state::generated::Sim;
use crate::state::Snapshot;
use cfg::CfgView;
pub(crate) use day::census;

/// The stages of `Sim.step` ported so far, in order: C1 the world, C2 the fields (sound, light
/// and moans, up to `zombies.step`), C3 the undead (up to `_recount_occupancy`).
pub const STAGES: [&str; 17] = [
    "world",
    "fields",
    "undead",
    "perceive",
    "refuge",
    "routine",
    "decide",
    "walk",
    "traffic",
    "ongoing",
    "encounters",
    "turning",
    "evacuation",
    "needs",
    "social",
    "interiors",
    "day",
];

/// `sim.z_near`: the outdoor dead within 7x7 sound cells. Until the first full recount (the undead
/// stage) it is the very array `z_cnt3` (absent from the state); after it, its own.
pub(crate) fn z_near(sim: &Sim) -> &Nd<f32, 1> {
    sim.z_near.as_ref().unwrap_or(&sim.z_cnt3)
}

/// `sim.z_far`: within 17x17 sound cells; the same alias rule as [`z_near`].
pub(crate) fn z_far(sim: &Sim) -> &Nd<f32, 1> {
    sim.z_far.as_ref().unwrap_or(&sim.z_cnt3)
}

/// What one stage did in one tick: the events it logged and what changed in the world it owns.
#[derive(Debug, Clone, PartialEq)]
pub struct StageReport {
    pub tick: i64,
    pub stage: &'static str,
    pub events: Vec<String>,
    /// `field: before -> after` for every watched value that changed
    pub changes: Vec<String>,
}

/// A run in progress: the state plus what the engine derives from it.
pub struct Run {
    pub snap: Snapshot,
    pub cfg: CfgView,
    /// `world.edge_of`: (u, v) -> edge, as the engine rebuilds it (later edges win)
    edge_of: HashMap<(i32, i32), i64>,
    /// ticks advanced by the harness in this run with only these stages run: (tick, stages)
    pub partial: Vec<(i64, Vec<&'static str>)>,
    /// partial ticks recorded in the snapshot this run started from (`provenance.partial_ticks`),
    /// carried forward so a resumed run counts every partial tick since tick zero
    pub prior_partial: u64,
    prior_stages: Vec<String>,
    /// work a ported stage left for a later milestone, by kind: how many times it would have
    /// acted, since tick zero (`provenance.deferred_work`, carried over on resume)
    pub deferred: BTreeMap<String, u64>,
    /// this stage's deferred work, for its report
    stage_deferred: Vec<String>,
    /// when the refuges were named in this run: the tick, the time it took and what it looked at
    pub refuge_naming: Option<(i64, f64, NameCost)>,
    ran: Vec<&'static str>,
    /// the sound emitters the last fields stage built, kept for `sound_trace` (not state)
    pub last_sound: Vec<field::Emitter>,
    /// residents told by their family that something is wrong, with the tick, who have not had
    /// their own direct warning yet (see `emit::make_aware`); tick-scoped scratch, not state
    pub(crate) told: BTreeMap<usize, i64>,
    /// while a batch of warnings runs: `social.joined`'s keys -> positions (an index, not state)
    pub(crate) joined_ix: Option<HashMap<i64, usize>>,
    /// `world.b_tree` and `walls.tree`: KD-trees over the building centres, rebuilt on first use
    /// (as Python rebuilds them on restore); indexes, not state
    pub(crate) b_tree: Option<crate::geo::kdtree::KdTree>,
    pub(crate) walls_tree: Option<crate::geo::kdtree::KdTree>,
    /// The large buildings, by number (made with it).
    pub(crate) walls_large: Vec<usize>,
    /// family contacts per person from `sim.ties` (an index, rebuilt on first use; not state)
    pub(crate) kin_ix: Option<perceive::KinIndex>,
    /// the start's weekly plans (the companion file), once attached and checked
    plans: Option<Box<routine::Plans>>,
    /// road components and nearest nodes for routine trips (an index; not state)
    pub(crate) road_ix: Option<routine::RoadIx>,
    /// the router and road indexes for walkers (C4e; an index, not state)
    pub(crate) nav: Option<Box<walk::Nav>>,
    /// who set off from which building in this routine stage (stage scratch, not state)
    pub(crate) departed_from: HashMap<usize, i32>,
    /// while a raid is sent out or a leader is brought down: a change of leader isn't news of its
    /// own (`social._quiet_leaders`); scratch, not state
    pub(crate) hush_leaders: bool,
    /// those crossing the county line together right now: none of them takes over from another;
    /// scratch, not state
    pub(crate) leaving: Vec<usize>,
    /// the fights of the tick, blow by blow, for whoever draws them; not state
    pub(crate) book: blows::Book,
    /// the undead that walked in this tick's undead stage, and those that turned to its shots, with
    /// the share of the tick gone by when they set off; not state
    pub(crate) moved: crate::tick::hash::HashSet<usize>,
    pub(crate) startled: Vec<mind::Heard>,
    /// those that turned to them as well, but had done their walking for the tick, likewise
    pub(crate) turned: Vec<mind::Heard>,
    /// the undead that have fought in this tick: with how many, one after the other, and whom they last
    /// got hold of; not state
    pub(crate) fought: HashMap<usize, (u8, Option<usize>)>,
    /// where each person's row is in `social.trust.rows`, and each pair's in `social._drops`
    /// (indexes, not state: both are only ever appended to)
    pub(crate) trust_ix: HashMap<i64, usize>,
    pub(crate) drops_ix: HashMap<(i64, i64), usize>,
    /// the rooms of each kind of building: type, floors, capacity, residents (an index, not state)
    pub(crate) layouts: HashMap<(i64, i64, i64, i64), std::sync::Arc<rooms::Layout>>,
    /// the town each building belongs to (`recovery`; an index, not state)
    pub(crate) town_of: Vec<i32>,
    /// writes down what happens, if the run is recorded; nothing here ever reads it
    pub recorder: Option<Box<Recorder>>,
}

/// An event line as `EventLog.ev` writes it: `{"t": tick, "k": kind, ...}`, None values left out,
/// floats rounded to 2 places.
pub(crate) struct Ev {
    fields: Vec<(String, String)>,
}

impl Ev {
    pub fn new(kind: &str) -> Ev {
        Ev { fields: vec![("k".into(), json_str(kind))] }
    }
    pub fn i(mut self, k: &str, v: i64) -> Ev {
        self.fields.push((k.into(), v.to_string()));
        self
    }
    pub fn f(mut self, k: &str, v: f64) -> Ev {
        self.fields.push((k.into(), float_repr(py_round(v, 2))));
        self
    }
    pub fn s(mut self, k: &str, v: &str) -> Ev {
        self.fields.push((k.into(), json_str(v)));
        self
    }
    /// a value already in the log's JSON form (lists of ints)
    /// The room it happened in, where that is known.
    pub fn room(self, name: Option<String>) -> Ev {
        match name {
            Some(n) => self.s("room", &n),
            None => self,
        }
    }
    pub fn raw(mut self, k: &str, v: String) -> Ev {
        self.fields.push((k.into(), v));
        self
    }
    fn line(&self, t: i64) -> String {
        let mut s = format!("{{\"t\":{t}");
        for (k, v) in &self.fields {
            s.push(',');
            s.push_str(&json_str(k));
            s.push(':');
            s.push_str(v);
        }
        s.push('}');
        s
    }
}

impl Run {
    pub fn new(snap: Snapshot) -> Result<Run> {
        let cfg = CfgView::parse(&snap.sim.cfg.0)?;
        let w = &snap.sim.world;
        let mut edge_of = HashMap::default();
        for e in 0..w.e_u.data.len() {
            edge_of.insert((w.e_u.data[e], w.e_v.data[e]), e as i64);
        }
        let (prior_partial, prior_stages) = match snap.meta.provenance.get("partial_ticks") {
            None => (0, vec![]),
            Some(p) => {
                let bad = || crate::error::Error::new(format!("provenance.partial_ticks is malformed: {p}"));
                let n = p.get("count").and_then(Value::as_u64).ok_or_else(bad)?;
                let st = p
                    .get("stages")
                    .and_then(Value::as_array)
                    .ok_or_else(bad)?
                    .iter()
                    .map(|x| x.as_str().map(str::to_string).ok_or_else(bad))
                    .collect::<Result<Vec<_>>>()?;
                (n, st)
            }
        };
        let mut deferred = BTreeMap::new();
        if let Some(d) = snap.meta.provenance.get("deferred_work") {
            let bad = || crate::error::Error::new(format!("provenance.deferred_work is malformed: {d}"));
            for (k, v) in d.as_object().ok_or_else(bad)? {
                if k != "note" {
                    deferred.insert(k.clone(), v.as_u64().ok_or_else(bad)?);
                }
            }
        }
        Ok(Run {
            snap,
            cfg,
            edge_of,
            partial: vec![],
            prior_partial,
            prior_stages,
            deferred,
            stage_deferred: vec![],
            refuge_naming: None,
            ran: vec![],
            last_sound: vec![],
            told: BTreeMap::new(),
            joined_ix: None,
            b_tree: None,
            walls_tree: None,
            walls_large: vec![],
            kin_ix: None,
            plans: None,
            road_ix: None,
            nav: None,
            departed_from: HashMap::default(),
            hush_leaders: false,
            leaving: vec![],
            book: blows::Book::default(),
            moved: Default::default(),
            startled: vec![],
            turned: vec![],
            fought: Default::default(),
            trust_ix: HashMap::default(),
            drops_ix: HashMap::default(),
            layouts: HashMap::default(),
            town_of: vec![],
            recorder: None,
        })
    }

    /// Write the history down from here on (`history::Recorder`). A run in a folder
    /// (`save::Store`) is recorded from its start.
    pub fn record(&mut self) {
        self.recorder = Some(Box::new(Recorder::new(&self.snap.sim, &self.snap.meta.events)));
    }

    /// For tests of what the record is told as: a tick in which nothing happens but what `act` does to the people, and
    /// `says`, lines of the log without their tick (`"k":"decide","a":1`).
    #[doc(hidden)]
    pub fn tick_by_hand(&mut self, act: impl FnOnce(&mut Sim), says: &[String]) {
        act(&mut self.snap.sim);
        for l in says {
            self.snap.meta.events.push(format!("{{\"t\":{},{l}}}", self.snap.sim.tick));
            self.snap.sim.log.n += 1;
        }
        self.snap.sim.tick += 1;
        self.note();
    }

    fn note(&mut self) {
        if let Some(rec) = &mut self.recorder {
            rec.after_tick(&self.snap.sim, &self.snap.meta.events);
        }
    }

    /// What the line just logged tells of happened to `p`: note who saw it.
    pub(crate) fn seen(&mut self, p: usize, not: &[i64]) {
        if let Some(rec) = &mut self.recorder {
            rec.seen(&self.snap.sim, p, not);
        }
    }

    pub fn sim(&self) -> &Sim {
        &self.snap.sim
    }

    /// The undead that stood still when a noise of the last tick's fights turned them within the tick:
    /// which noise that was, and the share of the tick at which each set off.
    pub fn startled(&self) -> &[mind::Heard] {
        &self.startled
    }

    /// The other undead that such a noise turned: they walked in that tick, and go after it in the next one.
    pub fn turned(&self) -> &[mind::Heard] {
        &self.turned
    }

    /// Between two ticks: the only time a run can be saved.
    pub fn between_ticks(&self) -> bool {
        self.ran.is_empty()
    }

    /// `Sim._make_aware(i, how)` on its own, mid-tick, returning the events it logged. The fields
    /// stage uses it for the dog's warning; perception will when it is ported. Public for tests.
    pub fn make_aware(&mut self, i: usize, how: &str) -> Result<Vec<String>> {
        let n0 = self.snap.meta.events.len();
        emit::make_aware(self, i, how)?;
        Ok(self.snap.meta.events[n0..].to_vec())
    }

    /// `EventLog.ev`: count it, and keep the line with the snapshot's events.
    pub(crate) fn log(&mut self, ev: Ev) -> String {
        let sim = &mut self.snap.sim;
        sim.log.n += 1;
        let kind = ev.fields[0].1.trim_matches('"').to_string();
        match sim.log.counts.0.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, c)) => *c += 1,
            None => sim.log.counts.0.push((kind, 1)),
        }
        let line = ev.line(sim.tick);
        self.snap.meta.events.push(line.clone());
        line
    }

    /// `Sim.minute`: minutes since midnight of day 0.
    pub fn minute(&self) -> f64 {
        self.snap.sim.start_min + self.snap.sim.tick as f64 * self.snap.sim.dt_min
    }
    /// `Sim.hour`
    pub fn hour(&self) -> f64 {
        self.minute().rem_euclid(1440.0) / 60.0
    }
    /// `Sim.day`
    pub fn day(&self) -> i64 {
        (self.minute() / 1440.0).floor() as i64
    }

    /// The utilities' generator, taken out of the state for a stage and put back after.
    pub(crate) fn util_rng(&self) -> Generator {
        Generator::from_state(self.snap.sim.util.rng.into())
    }

    /// Step lines before field emission: the tick's scratch is reset, then `_world_events`.
    pub fn world_stage(&mut self) -> Result<StageReport> {
        let before = watch(self);
        let n0 = self.snap.meta.events.len();
        self.snap.sim.drowned_this_tick.clear();
        self.book.clear();
        world::world_events(self)?;
        self.ran.push("world");
        let after = watch(self);
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "world",
            events: self.snap.meta.events[n0..].to_vec(),
            changes: changes(&before, &after),
        })
    }

    /// The step from `_emit` up to `zombies.step`: the noises and lights are emitted, the sound
    /// field built, the light field built at night (by day its emitters are cleared and the
    /// empty field built), and the moans built every third tick. Runs after the world stage
    /// of the same tick, with the clock unchanged.
    pub fn fields_stage(&mut self) -> Result<StageReport> {
        if self.ran != ["world"] {
            crate::bail!("the fields stage runs after the world stage of the same tick (ran: {:?})", self.ran);
        }
        let before = watch_fields(self);
        let n0 = self.snap.meta.events.len();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = emit::emit(self, &mut g);
        self.snap.sim.rng = g.state().into();
        res?;
        self.last_sound = field::pending(&self.snap.sim.sound);
        field::build(&mut self.snap.sim.sound);
        if !emit::is_night(self) {
            field::clear_emitters(&mut self.snap.sim.light);
        }
        field::build(&mut self.snap.sim.light);
        moans::build_moans(self)?;
        self.ran.push("fields");
        let after = watch_fields(self);
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "fields",
            events: self.snap.meta.events[n0..].to_vec(),
            changes: changes(&before, &after),
        })
    }

    /// `zombies.step`, the hourly wall sweep (tick % 12 == 9), `Specials.step`, the full recount
    /// of the dead, `zombies.buildings_step` and `Hordes.step`, in that order, with the clock
    /// unchanged; stops before `_recount_occupancy`. Runs after the fields stage of the tick.
    pub fn undead_stage(&mut self) -> Result<StageReport> {
        if self.ran != ["world", "fields"] {
            crate::bail!("the undead stage runs after the fields stage of the same tick (ran: {:?})", self.ran);
        }
        let before = watch_undead(self);
        let n0 = self.snap.meta.events.len();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = undead::undead(self, &mut g);
        self.snap.sim.rng = g.state().into();
        res?;
        self.ran.push("undead");
        let after = watch_undead(self);
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "undead",
            events: self.snap.meta.events[n0..].to_vec(),
            changes: changes(&before, &after),
        })
    }

    /// `_recount_occupancy`, `_perceive` and `know.tick`, with the clock unchanged; stops before
    /// refuge updates and routines. Runs after the undead stage of the tick (C4a).
    pub fn perceive_stage(&mut self) -> Result<StageReport> {
        if self.ran != ["world", "fields", "undead"] {
            crate::bail!("the perception stage runs after the undead stage of the same tick (ran: {:?})", self.ran);
        }
        let n0 = self.snap.meta.events.len();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = perceive::perceive_stage(self, &mut g);
        self.snap.sim.rng = g.state().into();
        res?;
        self.ran.push("perceive");
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "perceive",
            events: self.snap.meta.events[n0..].to_vec(),
            changes: std::mem::take(&mut self.stage_deferred),
        })
    }

    /// `Refuge.tick`, with the clock unchanged; after perception and knowledge, before routines
    /// (C4b).
    pub fn refuge_stage(&mut self) -> Result<StageReport> {
        if self.ran != ["world", "fields", "undead", "perceive"] {
            crate::bail!("the refuge stage runs after the perception stage of the same tick (ran: {:?})", self.ran);
        }
        let n0 = self.snap.meta.events.len();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let t0 = std::time::Instant::now();
        let res = refuge::refuge_stage(self, &mut g);
        self.snap.sim.rng = g.state().into();
        if let Some(c) = res? {
            self.refuge_naming = Some((self.snap.sim.tick, t0.elapsed().as_secs_f64(), c));
        }
        self.ran.push("refuge");
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "refuge",
            events: self.snap.meta.events[n0..].to_vec(),
            changes: vec![],
        })
    }

    /// Work this stage would have done that belongs to a later milestone, and why: counted,
    /// reported.
    pub(crate) fn defer_note(&mut self, kind: &str, n: u64, why: &str) {
        *self.deferred.entry(kind.to_string()).or_insert(0) += n;
        self.stage_deferred.push(format!("deferred {kind}: {n} ({why})"));
    }

    /// Was this run started natively (`zsim start`)? Such a run has weekly plans, in its
    /// companion file; a legacy (Python-made) snapshot has none.
    pub fn is_native_start(&self) -> bool {
        self.snap.meta.provenance.get("start_version").is_some()
    }

    /// The tick-zero file this run descends from (`provenance.tickzero_sha256`), if recorded.
    pub fn lineage(&self) -> Option<&str> {
        self.snap.meta.provenance.get("tickzero_sha256").and_then(Value::as_str)
    }

    /// The companion this run already follows (`provenance.native_plans`): its SHA-256 and the
    /// file name it was found under.
    pub fn plans_link(&self) -> Option<(String, String)> {
        let l = self.snap.meta.provenance.get("native_plans")?;
        Some((l.get("sha256")?.as_str()?.to_string(), l.get("file").and_then(Value::as_str).unwrap_or("").to_string()))
    }

    /// Record the SHA-256 of the file this run was read from. An untouched native start (tick
    /// 0, no partial tick) is the tick-zero file itself: its hash becomes the run's lineage,
    /// which every later save carries and an older companion (without a start key) must name.
    pub fn note_source(&mut self, sha256: &str) {
        if self.is_native_start() && self.lineage().is_none() && self.snap.sim.tick == 0 && self.prior_partial == 0 {
            if let Value::Object(m) = &mut self.snap.meta.provenance {
                m.insert("tickzero_sha256".into(), json!(sha256));
            }
        }
    }

    /// Follow these weekly plans. Refused unless they belong to this run: the companion names
    /// the run's tick-zero file, matches the companion an earlier save of the run followed (if
    /// any), and has the run's residents and tick length.
    pub fn attach_plans(&mut self, plans: routine::Plans) -> Result<()> {
        if !self.is_native_start() {
            crate::bail!("this run is not a native start: it has no weekly plans to attach");
        }
        let digest = self.snap.meta.provenance.get("plans_digest").and_then(Value::as_str).map(str::to_string);
        let key = self.snap.meta.provenance.get("start_key").and_then(Value::as_str).unwrap_or("");
        if plans.vouched {
            // checked when the run was made, and the file is the same
        } else if let Some(d) = digest {
            // what the plans say, recomputed from the file given: any change to what routines
            // would follow (the clock, a block, a care link, an exception, a stay, a licence) is
            // refused, whatever the file's header claims
            let got = crate::start::plans_digest(&plans.pop, &plans.week, &plans.native, &plans.licensed);
            if got != d {
                crate::bail!(
                    "the weekly plans file does not hold the plans this start was built with (plans digest {got}, \
                     the start's is {d}): it belongs to another start or was changed"
                );
            }
        } else if !key.is_empty() && !plans.native.start_key.is_empty() {
            if key != plans.native.start_key {
                crate::bail!(
                    "the weekly plans file belongs to another start (start key {}, this run's is {key})",
                    plans.native.start_key
                );
            }
        } else {
            // older starts: the companion names the tick-zero file by its hash
            let Some(tz) = self.lineage() else {
                crate::bail!(
                    "this save records neither a start key nor the tick-zero file it descends from, so no \
                     companion can be checked against it"
                );
            };
            if plans.tickzero_sha256 != tz {
                crate::bail!(
                    "the weekly plans file belongs to another start (it names tick-zero {}, this run descends from {tz})",
                    plans.tickzero_sha256
                );
            }
        }
        if let Some((sha, _)) = self.plans_link() {
            if sha != plans.sha256 {
                crate::bail!("the weekly plans file differs from the one this run follows ({} != {sha})", plans.sha256);
            }
        }
        if plans.pop.n() != self.snap.sim.H.n as usize {
            crate::bail!("the weekly plans are for {} residents, the run has {}", plans.pop.n(), self.snap.sim.H.n);
        }
        if plans.native.dt_min != self.snap.sim.dt_min {
            crate::bail!(
                "the weekly plans assume {}-minute ticks, the run uses {}",
                plans.native.dt_min,
                self.snap.sim.dt_min
            );
        }
        if let Value::Object(m) = &mut self.snap.meta.provenance {
            m.insert(
                "native_plans".into(),
                json!({"schema": crate::start::file::SCHEMA, "version": crate::start::file::VERSION,
                       "sha256": plans.sha256, "file": plans.file,
                       "note": "immutable weekly plans this run follows; later changes live in the save"}),
            );
        }
        let mut plans = plans;
        plans.follow(&self.snap.sim);
        self.plans = Some(Box::new(plans));
        Ok(())
    }

    pub fn plans(&self) -> Option<&routine::Plans> {
        self.plans.as_deref()
    }

    /// Routines (C4c): discharges, sleep and wake, and the start of planned trips, with the
    /// clock unchanged; after the refuge stage, before decisions. A native run without its
    /// weekly plans is refused; a legacy one records that its routines are unknown.
    pub fn routine_stage(&mut self) -> Result<StageReport> {
        if self.ran != ["world", "fields", "undead", "perceive", "refuge"] {
            crate::bail!("the routine stage runs after the refuge stage of the same tick (ran: {:?})", self.ran);
        }
        if self.plans.is_none() && self.is_native_start() {
            crate::bail!("routines need this run's weekly plans (the companion file written by zsim start --native)");
        }
        let n0 = self.snap.meta.events.len();
        self.stage_deferred.clear();
        self.departed_from.clear();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let pl = self.plans.take();
        let res = routine::routine_stage(self, pl.as_deref(), &mut g);
        self.plans = pl;
        self.snap.sim.rng = g.state().into();
        let tally = res?;
        self.ran.push("routine");
        let mut changes = tally.changes();
        changes.append(&mut self.stage_deferred);
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "routine",
            events: self.snap.meta.events[n0..].to_vec(),
            changes,
        })
    }

    /// Decisions (C4d.1): who is due decides, the chosen action starts, and a trip is left
    /// pending for the movement stage; after routines, before anyone moves.
    pub fn decide_stage(&mut self) -> Result<StageReport> {
        if self.ran != ["world", "fields", "undead", "perceive", "refuge", "routine"] {
            crate::bail!("the decision stage runs after the routine stage of the same tick (ran: {:?})", self.ran);
        }
        let n0 = self.snap.meta.events.len();
        self.stage_deferred.clear();
        self.ensure_b_tree();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = decide::decide_stage(self, &mut g);
        self.snap.sim.rng = g.state().into();
        let tally = res?;
        self.ran.push("decide");
        let mut changes = tally.changes();
        changes.append(&mut self.stage_deferred);
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "decide",
            events: self.snap.meta.events[n0..].to_vec(),
            changes,
        })
    }

    /// On foot (C4e.1): routes for pending walks, walkers and their followers, arrivals, the
    /// county line, and the look ahead at a door; after decisions.
    pub fn walk_stage(&mut self) -> Result<StageReport> {
        if self.ran != ["world", "fields", "undead", "perceive", "refuge", "routine", "decide"] {
            crate::bail!("the walk stage runs after the decision stage of the same tick (ran: {:?})", self.ran);
        }
        let n0 = self.snap.meta.events.len();
        self.stage_deferred.clear();
        self.ensure_b_tree();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = walk::walk_stage(self, &mut g);
        self.snap.sim.rng = g.state().into();
        let tally = res?;
        self.ran.push("walk");
        let mut changes = tally.changes();
        changes.append(&mut self.stage_deferred);
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "walk",
            events: self.snap.meta.events[n0..].to_vec(),
            changes,
        })
    }

    /// Cars (C4e.2): pending car trips board and pull out, then the roads (`Traffic.step`):
    /// queues, jams, parking and arrivals, the county line, fuel, crashes; after the walk stage.
    pub fn traffic_stage(&mut self) -> Result<StageReport> {
        if self.ran != ["world", "fields", "undead", "perceive", "refuge", "routine", "decide", "walk"] {
            crate::bail!("the traffic stage runs after the walk stage of the same tick (ran: {:?})", self.ran);
        }
        let n0 = self.snap.meta.events.len();
        self.stage_deferred.clear();
        self.ensure_b_tree();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = traffic::traffic_stage(self, &mut g);
        self.snap.sim.rng = g.state().into();
        let tally = res?;
        self.ran.push("traffic");
        let mut changes = tally.changes();
        changes.append(&mut self.stage_deferred);
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "traffic",
            events: self.snap.meta.events[n0..].to_vec(),
            changes,
        })
    }

    /// The end of stage 4: `Actions.tick_ongoing` (window fire, fortifying, foraging,
    /// harvesting, deputies at the roadblocks) and `Sim._rescuers` (decoys).
    pub fn ongoing_stage(&mut self) -> Result<StageReport> {
        if self.ran != ["world", "fields", "undead", "perceive", "refuge", "routine", "decide", "walk", "traffic"] {
            crate::bail!("the ongoing stage runs after the traffic stage of the same tick (ran: {:?})", self.ran);
        }
        let n0 = self.snap.meta.events.len();
        self.stage_deferred.clear();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = ongoing::ongoing_stage(self, &mut g);
        self.snap.sim.rng = g.state().into();
        let tally = res?;
        self.ran.push("ongoing");
        let mut changes = tally.changes();
        changes.append(&mut self.stage_deferred);
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "ongoing",
            events: self.snap.meta.events[n0..].to_vec(),
            changes,
        })
    }

    /// The start of stage 5: the recount after everyone has moved, then those keeping watch
    /// look out (`Watch.step`) and the living and the dead meet (`combat.encounters`); after
    /// the ongoing stage.
    pub fn encounters_stage(&mut self) -> Result<StageReport> {
        if self.ran
            != ["world", "fields", "undead", "perceive", "refuge", "routine", "decide", "walk", "traffic", "ongoing"]
        {
            crate::bail!("the encounters stage runs after the ongoing stage of the same tick (ran: {:?})", self.ran);
        }
        let rep = self.encounters_alone()?;
        self.ran.push("encounters");
        Ok(rep)
    }

    /// The encounters stage alone, on the state as it stands (no other stage this tick, and
    /// the tick is not closed): for tests that pin what a fight does.
    pub fn encounters_alone(&mut self) -> Result<StageReport> {
        let n0 = self.snap.meta.events.len();
        self.stage_deferred.clear();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = encounter::encounter_stage(self, &mut g);
        self.snap.sim.rng = g.state().into();
        let mut changes = res?.changes();
        changes.append(&mut self.stage_deferred);
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "encounters",
            events: self.snap.meta.events[n0..].to_vec(),
            changes,
        })
    }

    /// The rest of stage 5 so far (C5.1): the bitten whose time has come die and get up
    /// (`Sim._turning`) and the dead the dead killed rise; after the encounters stage.
    pub fn turning_stage(&mut self) -> Result<StageReport> {
        if self.ran
            != [
                "world",
                "fields",
                "undead",
                "perceive",
                "refuge",
                "routine",
                "decide",
                "walk",
                "traffic",
                "ongoing",
                "encounters",
            ]
        {
            crate::bail!("the turning stage runs after the encounters stage of the same tick (ran: {:?})", self.ran);
        }
        let rep = self.turning_run(false)?;
        self.ran.push("turning");
        Ok(rep)
    }

    /// The turning stage alone, on the state as it stands (no other stage this tick, and the
    /// tick is not closed; it recounts first, as the encounters stage would have): for tests
    /// that pin what a turn does.
    pub fn turning_alone(&mut self) -> Result<StageReport> {
        self.turning_run(true)
    }

    /// What happens to those who got out (`Evacuation.step`), after the turning stage.
    pub fn evacuation_stage(&mut self) -> Result<StageReport> {
        if self.ran.last() != Some(&"turning") {
            crate::bail!("the evacuation stage runs after the turning stage of the same tick (ran: {:?})", self.ran);
        }
        let rep = self.evacuation_alone()?;
        self.ran.push("evacuation");
        Ok(rep)
    }

    /// The evacuation stage alone, on the state as it stands: for tests.
    pub fn evacuation_alone(&mut self) -> Result<StageReport> {
        let n0 = self.snap.meta.events.len();
        self.stage_deferred.clear();
        let mut changes = evacuation::step(self)?.changes();
        changes.append(&mut self.stage_deferred);
        let events = self.snap.meta.events[n0..].to_vec();
        Ok(StageReport { tick: self.snap.sim.tick, stage: "evacuation", events, changes })
    }

    /// Hunger, thirst and the day's upkeep (`Sim._needs`), after the evacuation stage.
    pub fn needs_stage(&mut self) -> Result<StageReport> {
        if self.ran.last() != Some(&"evacuation") {
            crate::bail!("the needs stage runs after the evacuation stage of the same tick (ran: {:?})", self.ran);
        }
        let rep = self.needs_alone()?;
        self.ran.push("needs");
        Ok(rep)
    }

    /// The needs stage alone, on the state as it stands: for tests.
    pub fn needs_alone(&mut self) -> Result<StageReport> {
        let n0 = self.snap.meta.events.len();
        self.stage_deferred.clear();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = needs::step(self, &mut g);
        self.snap.sim.rng = g.state().into();
        let mut changes = res?.changes();
        changes.append(&mut self.stage_deferred);
        let events = self.snap.meta.events[n0..].to_vec();
        Ok(StageReport { tick: self.snap.sim.tick, stage: "needs", events, changes })
    }

    /// Life among the living (`Sim._social`), after the needs stage. Enclaves, rations and rule
    /// have their day at 06:00, in the needs stage (`Social.daily`).
    pub fn social_stage(&mut self) -> Result<StageReport> {
        if self.ran.last() != Some(&"needs") {
            crate::bail!("the social stage runs after the needs stage of the same tick (ran: {:?})", self.ran);
        }
        let rep = self.social_alone()?;
        self.ran.push("social");
        Ok(rep)
    }

    /// The social stage alone, on the state as it stands: for tests.
    pub fn social_alone(&mut self) -> Result<StageReport> {
        self.social_run("social", social::step)
    }

    /// The social half of 06:00 alone (`Social.daily`: enclaves, rule, rations): for tests.
    pub fn social_daily_alone(&mut self) -> Result<StageReport> {
        self.social_run("needs", |r, g| {
            let mut t = social::Tally::default();
            enclave::daily(r, g, &mut t)?;
            Ok(t)
        })
    }

    /// Everyone's room (`Interiors.tick`), the last thing in a tick.
    pub fn interiors_stage(&mut self) -> Result<StageReport> {
        if self.ran.last() != Some(&"social") {
            crate::bail!("the interiors stage runs after the social stage of the same tick (ran: {:?})", self.ran);
        }
        let rep = self.interiors_alone()?;
        self.ran.push("interiors");
        Ok(rep)
    }

    /// The end of a whole tick: the clock moves on and, at the end of a day, the county is counted
    /// (`Sim._record_day`) and the outcome decided if there is one.
    pub fn day_stage(&mut self) -> Result<StageReport> {
        if self.ran[..] != STAGES[..STAGES.len() - 1] {
            crate::bail!("a whole tick runs every stage, in order (ran: {:?})", self.ran);
        }
        self.ran.clear();
        let n0 = self.snap.meta.events.len();
        day::close(self)?;
        self.note();
        let events = self.snap.meta.events[n0..].to_vec();
        Ok(StageReport { tick: self.snap.sim.tick, stage: "day", events, changes: vec![] })
    }

    /// How it came out, once it has: `wiped_out` (nobody is left), `recovered` (the state calls it
    /// contained), or `zombies_gone` (it died out by itself). The county can be lived in on after that.
    pub fn outcome(&self) -> Option<&'static str> {
        let s = &self.snap.sim;
        match s.ended.as_ref().map(|e| e.outcome.as_str()) {
            Some("wiped_out") => Some("wiped_out"),
            _ if s.recovery.on_tick >= 0 => Some("recovered"),
            Some(_) => Some("zombies_gone"),
            None => None,
        }
    }

    /// Is there nothing left to run: nobody on either side, or the outcome known and
    /// `run.stop_when_decided` set?
    pub fn over(&self) -> Result<bool> {
        day::over(self)
    }

    /// The interiors stage alone, on the state as it stands: for tests.
    pub fn interiors_alone(&mut self) -> Result<StageReport> {
        let (people, dead) = rooms::step(self)?;
        let changes = [("moved", people), ("moved_dead", dead)]
            .iter()
            .filter(|x| x.1 > 0)
            .map(|(k, v)| format!("interiors.{k}: {v}"))
            .collect();
        Ok(StageReport { tick: self.snap.sim.tick, stage: "interiors", events: vec![], changes })
    }

    /// The name of the room `p` is in, if they are inside and settled.
    pub fn room_of(&mut self, p: usize) -> Result<Option<String>> {
        rooms::room_of(self, p)
    }

    fn social_run(
        &mut self,
        stage: &'static str,
        f: impl FnOnce(&mut Run, &mut Generator) -> Result<social::Tally>,
    ) -> Result<StageReport> {
        let n0 = self.snap.meta.events.len();
        self.stage_deferred.clear();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = f(self, &mut g);
        self.snap.sim.rng = g.state().into();
        let mut changes = res?.changes();
        changes.append(&mut self.stage_deferred);
        let events = self.snap.meta.events[n0..].to_vec();
        Ok(StageReport { tick: self.snap.sim.tick, stage, events, changes })
    }

    fn turning_run(&mut self, recount: bool) -> Result<StageReport> {
        let n0 = self.snap.meta.events.len();
        self.stage_deferred.clear();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = outcome::turning_stage(self, &mut g, recount);
        self.snap.sim.rng = g.state().into();
        let mut changes = res?.changes();
        changes.append(&mut self.stage_deferred);
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "turning",
            events: self.snap.meta.events[n0..].to_vec(),
            changes,
        })
    }

    /// `Sim.kill` on its own, mid-tick (`cause`: a D_ code), returning the events it logged.
    /// For tests and traces.
    pub fn kill(&mut self, p: usize, cause: i8) -> Result<Vec<String>> {
        let n0 = self.snap.meta.events.len();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let mut w = None;
        let res = outcome::kill(self, &mut g, &mut w, p, cause, -1);
        self.snap.sim.rng = g.state().into();
        res?;
        Ok(self.snap.meta.events[n0..].to_vec())
    }

    /// `Social.get`: what `i` thinks of `j` now. For tests and traces.
    pub fn trust(&self, i: usize, j: usize) -> f64 {
        watch::trust_get(self, i, j).unwrap_or(f64::NAN)
    }

    /// `Wounds.hurt` on its own (`part` 0-5, or a likely one): the part hurt, or -1.
    pub fn hurt(&mut self, p: usize, amount: f64, part: Option<usize>, dirty: f64) -> Result<i64> {
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = outcome::hurt(self, &mut g, p, amount, part, dirty);
        self.snap.sim.rng = g.state().into();
        res
    }

    /// The ongoing stage alone, on the state as it stands (no other stage this tick, and the
    /// tick is not closed): for tests that pin what one ongoing action does.
    pub fn ongoing_alone(&mut self) -> Result<StageReport> {
        let n0 = self.snap.meta.events.len();
        self.stage_deferred.clear();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = ongoing::ongoing_stage(self, &mut g);
        self.snap.sim.rng = g.state().into();
        let mut changes = res?.changes();
        changes.append(&mut self.stage_deferred);
        Ok(StageReport {
            tick: self.snap.sim.tick,
            stage: "ongoing",
            events: self.snap.meta.events[n0..].to_vec(),
            changes,
        })
    }

    /// Give car `v` a new destination as a rider's decision does (`Traffic.reroute`): the
    /// building `dest_b`, or the exit `dest_exit`. False when there is no way there (the car
    /// keeps its destination and route). For tests and traces.
    /// `Actions.travel` for one resident to building `dest_b` on foot (as a decision starts a
    /// trip: the party they lead comes along), past whatever is at the door; the decide
    /// stage's counters it moved.
    pub fn leave_for(&mut self, i: usize, dest_b: i32) -> Result<Vec<String>> {
        let mut w = decide::World::new(self)?;
        let mut t = decide::Tally::default();
        let mut g = Generator::from_state(self.snap.sim.rng.into());
        let res = decide::travel_x(self, &mut w, &mut g, i, decide::Dest::B(dest_b), false, false, false, &mut t);
        self.snap.sim.rng = g.state().into();
        res?;
        Ok(t.changes())
    }

    pub fn reroute_car(&mut self, v: usize, dest_b: i32, dest_exit: i32) -> Result<bool> {
        traffic::reroute(self, v, dest_b, dest_exit)
    }

    /// One household through the routine stage (needs the weekly plans).
    pub fn household_trace(&self, hh: usize) -> Result<Value> {
        let Some(pl) = self.plans.as_deref() else { crate::bail!("a household trace needs the weekly plans") };
        if hh >= pl.pop.households.len() {
            crate::bail!("no household {hh}");
        }
        Ok(routine::household_trace(self, pl, hh))
    }

    /// What one resident knows after the perception stage, and how they came to know it: aware
    /// or not, when, how (saw, heard, dog, told, phone, alert, family) and from whom; the
    /// official word (evacuation, cordon); understanding of the dead (know level); fear and
    /// threat; where they are. Reads the state only.
    pub fn person_trace(&self, p: usize) -> Value {
        let s = &self.snap.sim;
        let h = &s.H;
        let how = s.aware_how.as_ref().map_or(0, |v| v.data[p]);
        let from = s.aware_from.as_ref().map_or(-1, |v| v.data[p]);
        json!({
            "tick": s.tick, "p": p, "alive": h.alive.data[p], "asleep": h.asleep.data[p],
            "b": h.b.data[p], "floor": h.floor.data[p], "mode": h.mode.data[p],
            "aware": h.aware.data[p], "aware_tick": h.aware_tick.data[p],
            "how": perceive::how_name(how), "from": from,
            "heard_evac": h.heard_evac.data[p], "cordon_heard": s.cordon_heard.data[p],
            "evac_how": perceive::how_name(s.evac_how.as_ref().map_or(0, |v| v.data[p])),
            "evac_from": s.evac_from.as_ref().map_or(-1, |v| v.data[p]),
            "cordon_how": perceive::how_name(s.cordon_how.as_ref().map_or(0, |v| v.data[p])),
            "cordon_from": s.cordon_from.as_ref().map_or(-1, |v| v.data[p]),
            "know_level": s.know.level.data[p], "fear": f64::from(h.fear.data[p]),
            "threat": f64::from(s.threat.data[p]), "ties_known": s.ties.is_some(),
            "refuge_heard": s.refuge.heard.data[p], "refuges": refuge::reports_of(self, p),
        })
    }

    /// One of the undead as the undead stage left it: where it is and what it is doing, the last
    /// sound or light that set it walking, and the building it targets (pressure, barricade, who
    /// is inside: the danger it brings). For story traces; reads the state only. `pressure` is
    /// counted before the stale drop, as the engine stores it; `zombies_inside` is current.
    pub fn zombie_trace(&self, z: usize) -> Result<Value> {
        let s = &self.snap.sim;
        let zz = &s.Z;
        if z >= zz.n as usize {
            crate::bail!("no zombie {z} (n = {})", zz.n);
        }
        let names = ["idle", "seek", "pursue", "drift", "press", "inside", "contained"];
        let snd = |k: i16| s.SND.0.iter().find(|(_, v)| *v == i64::from(k)).map(|(n, _)| n.clone());
        let tb = i64::from(zz.tb.data[z]);
        let target = (tb >= 0).then(|| {
            let b = tb as usize;
            // z_in_b is the recount's, taken before buildings_step lets the dead in: report the
            // current count (counted here, for the trace only), the recount's, and the difference.
            let now = (0..zz.n as usize).filter(|&i| zz.alive.data[i] && i64::from(zz.b.data[i]) == tb).count() as i64;
            let at_recount = i64::from(s.z_in_b.data[b]);
            json!({"bld": tb, "name": emit::building_label(self, tb), "pressure": s.b_pressure.data[b],
                   "hp": f64::from(s.b_hp.data[b]), "hold": f64::from(s.world.b.hold.data[b]),
                   "breached": s.b_breached.data[b], "occupants": s.b_occ.data[b],
                   "zombies_inside": now, "zombies_inside_at_recount": at_recount,
                   "entered_after_recount": now - at_recount})
        });
        Ok(json!({
            "tick": s.tick, "z": z, "alive": zz.alive.data[z],
            "state": names.get(zz.state.data[z] as usize).copied().unwrap_or("?"),
            "x": f64::from(zz.x.data[z]), "y": f64::from(zz.y.data[z]), "b": zz.b.data[z],
            "floor": zz.floor.data[z], "interest": f64::from(zz.interest.data[z]),
            "tx": f64::from(zz.tx.data[z]), "ty": f64::from(zz.ty.data[z]), "th": zz.th.data[z],
            "lure": {"kind": snd(zz.lure_k.data[z]), "x": f64::from(zz.lure_x.data[z]),
                     "y": f64::from(zz.lure_y.data[z]), "t": zz.lure_t.data[z], "b": zz.lure_b.data[z]},
            "horde": zz.horde.data[z], "target": target,
        }))
    }

    /// `world.b_tree`, built from the buildings' float32 centres when missing or out of date.
    pub(crate) fn ensure_b_tree(&mut self) {
        let w = &self.snap.sim.world;
        if self.b_tree.as_ref().is_some_and(|t| t.len() == w.b.x.data.len()) {
            return;
        }
        let pts = w.b.x.data.iter().zip(&w.b.y.data).map(|(&x, &y)| [f64::from(x), f64::from(y)]).collect();
        self.b_tree = Some(crate::geo::kdtree::KdTree::new(pts));
    }

    /// `n` ticks through the stage `through`: whole ticks through "day", else each closed as a
    /// partial one. Reports with nothing in them are left out.
    pub fn run_ticks(&mut self, n: i64, through: &str) -> Result<Vec<StageReport>> {
        let k = match STAGES.iter().position(|s| *s == through) {
            Some(k) => k,
            None => crate::bail!("no stage {through:?} (ported: {STAGES:?})"),
        };
        let mut out = vec![];
        for _ in 0..n {
            let mut reps = vec![self.world_stage()?];
            if k >= 1 {
                reps.push(self.fields_stage()?);
            }
            if k >= 2 {
                reps.push(self.undead_stage()?);
            }
            if k >= 3 {
                reps.push(self.perceive_stage()?);
            }
            if k >= 4 {
                reps.push(self.refuge_stage()?);
            }
            if k >= 5 {
                reps.push(self.routine_stage()?);
            }
            if k >= 6 {
                reps.push(self.decide_stage()?);
            }
            if k >= 7 {
                reps.push(self.walk_stage()?);
            }
            if k >= 8 {
                reps.push(self.traffic_stage()?);
            }
            if k >= 9 {
                reps.push(self.ongoing_stage()?);
            }
            if k >= 10 {
                reps.push(self.encounters_stage()?);
            }
            if k >= 11 {
                reps.push(self.turning_stage()?);
            }
            if k >= 12 {
                reps.push(self.evacuation_stage()?);
            }
            if k >= 13 {
                reps.push(self.needs_stage()?);
            }
            if k >= 14 {
                reps.push(self.social_stage()?);
            }
            if k >= 15 {
                reps.push(self.interiors_stage()?);
            }
            if k >= 16 {
                reps.push(self.day_stage()?);
            } else {
                self.close_partial_tick();
            }
            out.extend(reps.into_iter().filter(|r| !r.events.is_empty() || !r.changes.is_empty()));
        }
        Ok(out)
    }

    /// `Sim.step`'s last lines, for a tick that ran only the stages ported so far: the clock
    /// advances where `Sim.step` advances it; `_record_day` (a whole-tick summary) is not run.
    /// The tick is recorded as partial with the stages it ran.
    pub fn close_partial_tick(&mut self) {
        let ran = std::mem::take(&mut self.ran);
        self.partial.push((self.snap.sim.tick, ran));
        self.snap.sim.tick += 1;
        self.snap.meta.tick = self.snap.sim.tick;
        self.note();
    }

    /// The C1 harness: `n` ticks of the world stage, each closed as a partial tick.
    pub fn run_world_ticks(&mut self, n: i64) -> Result<Vec<StageReport>> {
        let mut out = vec![];
        for _ in 0..n {
            let r = self.world_stage()?;
            if !r.events.is_empty() || !r.changes.is_empty() {
                out.push(r);
            }
            self.close_partial_tick();
        }
        Ok(out)
    }

    /// Partial ticks since tick zero: those the input snapshot recorded plus this run's.
    pub fn partial_total(&self) -> u64 {
        self.prior_partial + self.partial.len() as u64
    }

    /// The snapshot as it stands, with the harness's record in its provenance: the cumulative
    /// count of partial ticks (carried over from the input, so save/resume counts the same as one
    /// run) and the stages the latest of them ran. Writes nothing when no tick was ever partial;
    /// calling it again gives the same record.
    pub fn snapshot(&mut self) -> &Snapshot {
        let total = self.partial_total();
        if total > 0 {
            let stages: Vec<String> = match self.partial.last() {
                Some(x) => x.1.iter().map(|s| s.to_string()).collect(),
                None => self.prior_stages.clone(),
            };
            if let Value::Object(m) = &mut self.snap.meta.provenance {
                m.insert(
                    "partial_ticks".into(),
                    json!({
                        "count": total,
                        "stages": stages,
                        "note": "harness ticks: only these stages of Sim.step ran; _record_day did not",
                    }),
                );
            }
        }
        if !self.deferred.is_empty() {
            let mut m: serde_json::Map<String, Value> =
                self.deferred.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
            m.insert("note".into(), json!("times a deferred action would have run (not yet ported)"));
            if let Value::Object(p) = &mut self.snap.meta.provenance {
                p.insert("deferred_work".into(), Value::Object(m));
            }
        }
        &self.snap
    }
}

impl Run {
    /// Roadmap 3C: who *could* learn of the alert, as the world stands after the world stage.
    /// The world stage changes the world (the alert, the posts, the cordon schedule, the grid);
    /// it changes no resident. A resident learns of it later in the same step, in `_perceive`
    /// (sim.py: a TV or radio with power in the building they are in, else word of mouth; phones while the network
    /// holds; the radio station every 6 ticks until it goes silent) and `know.tick` (the
    /// broadcast says what it is only after `know.confirm_hours`). This counts the channels
    /// open to each living resident who is here and not yet aware; it draws nothing and
    /// decides nothing for anyone (household decisions wait for living behaviour).
    pub fn alert_reach(&self) -> Value {
        let s = &self.snap.sim;
        let h = &s.H;
        let u = &s.util;
        let t = s.tick;
        let phones = u.grid_down_tick.is_none_or(|g| t < g + 6);
        let radio_on = t < s.radio_off_tick;
        let (mut unaware, mut asleep, mut tv, mut word, mut radio, mut out) = (0, 0, 0, 0, 0, 0);
        for i in 0..h.n as usize {
            if !h.alive.data[i] || h.mode.data[i] == 3 || h.aware.data[i] {
                continue;
            }
            unaware += 1;
            if h.asleep.data[i] {
                asleep += 1;
                continue;
            }
            let b = h.b.data[i];
            if b < 0 {
                out += 1;
            }
            if b >= 0 && u.b_power.data[b as usize] {
                tv += 1;
            } else {
                word += 1;
            }
            if h.radio.data[i] > 0 && radio_on {
                radio += 1;
            }
        }
        json!({
            "tick": t, "alert_tick": s.alert_tick,
            "world": {"panic_level": s.panic_level, "posts": s.posts.len(), "cordon_tick": s.cordon_tick,
                      "roads_closed": s.traffic.roadblock.data.iter().filter(|&&x| x).count(),
                      "phones_ok": phones, "radio_station_on": radio_on},
            "residents": {"aware": h.aware.data.iter().zip(&h.alive.data).filter(|(&a, &l)| a && l).count(),
                          "unaware": unaware, "asleep": asleep,
                          "awake_indoors_with_power": tv, "awake_word_of_mouth_only": word,
                          "awake_outdoors": out, "awake_with_a_radio": radio},
            "note": "channels open this tick; who hears is drawn in _perceive and know.tick, later in the step",
        })
    }
}

impl Run {
    /// Roadmap 3C: what reaches one resident's cell in the sound field just built. The winning
    /// source (what a listener there would follow) and every emitter of the build that reaches
    /// the cell, loudest first, each with its kind, source building and distance. It says what
    /// is in the air, not what the resident hears or makes of it: hearing, knowledge and
    /// decisions are later stages.
    pub fn sound_trace(&self, person: usize) -> Value {
        let s = &self.snap.sim;
        let h = &s.H;
        let f = &s.sound;
        let (x, y) = (h.x.data[person], h.y.data[person]);
        let c = field::cell_of_f32(f, x, y);
        let name =
            |k: i64| s.SND.0.iter().find(|(_, v)| *v == k).map(|(n, _)| n.clone()).unwrap_or_else(|| k.to_string());
        let mut reach: Vec<(f32, &field::Emitter)> =
            self.last_sound.iter().map(|e| (field::level_at(f, e, c), e)).filter(|(l, _)| *l > 0.0).collect();
        reach.sort_by(|a, b| b.0.total_cmp(&a.0));
        let list: Vec<Value> = reach
            .iter()
            .take(12)
            .map(|(l, e)| {
                json!({"level": l, "kind": name(e.4), "bld": e.5, "x": e.0, "y": e.1, "range_m": e.2,
                       "dist_m": (f64::from(e.0 - x)).hypot(f64::from(e.1 - y)).round()})
            })
            .collect();
        json!({
            "tick": s.tick, "person": person, "x": x, "y": y, "bld": h.b.data[person], "cell": c,
            "awake": !h.asleep.data[person], "aware": h.aware.data[person],
            "winner": if f.level.data[c] > 0.0 {
                json!({"level": f.level.data[c], "kind": name(i64::from(f.kind.data[c])), "bld": f.sb.data[c],
                       "x": f.sx.data[c], "y": f.sy.data[c]})
            } else { Value::Null },
            "reaching": reach.len(), "loudest": list,
            "note": "what reaches the cell this tick; hearing it is perception's work, later in the step",
        })
    }
}

/// The fields-stage values a report watches: per field the cells with any level, the loudest
/// level and the cells stamped by the last build; the generators running; the shared generator.
fn watch_fields(r: &Run) -> Vec<(&'static str, String)> {
    let s = &r.snap.sim;
    let stats = |f: &crate::state::generated::Field| {
        let lit = f.level.data.iter().filter(|&&x| x > 0.0).count();
        let mx = f.level.data.iter().fold(0.0f32, |a, &b| a.max(b));
        format!("{lit} cells, max {}, {} stamps", float_repr(f64::from(mx)), f._touched.data.len())
    };
    let g: crate::rng::Pcg64 = s.rng.into();
    vec![
        ("sound", stats(&s.sound)),
        ("light", stats(&s.light)),
        ("moan", stats(&s.moan)),
        ("b_gen_on", s.b_gen_on.data.iter().filter(|&&x| x).count().to_string()),
        ("rng", format!("{:x}/{:x}", g.state, g.inc)),
    ]
}

/// The undead-stage values a report watches, by name: the dead by state, the buildings under
/// pressure and broken into, the hordes, and the generator.
fn watch_undead(r: &Run) -> Vec<(&'static str, String)> {
    let s = &r.snap.sim;
    let z = &s.Z;
    let n = z.n as usize;
    let mut by_state = [0usize; 7];
    for i in 0..n {
        if z.alive.data[i] {
            by_state[(z.state.data[i].clamp(0, 6)) as usize] += 1;
        }
    }
    let names = ["idle", "seek", "pursue", "drift", "press", "inside", "contained"];
    let states =
        names.iter().zip(by_state).filter(|p| p.1 > 0).map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ");
    let pressed = s.b_pressure.data.iter().filter(|&&p| p > 0).count();
    let breached = s.b_breached.data.iter().filter(|&&b| b).count();
    let g: crate::rng::Pcg64 = s.rng.into();
    vec![
        ("Z.states", states),
        ("b_pressure.buildings", pressed.to_string()),
        ("b_breached", breached.to_string()),
        ("hordes", s.hordes.h.0.iter().map(|(k, v)| format!("{k}:{}", v.n)).collect::<Vec<_>>().join(" ")),
        ("rng", format!("{:x}/{:x}", g.state, g.inc)),
    ]
}

/// The world-stage values a report watches, by name.
fn watch(r: &Run) -> Vec<(&'static str, String)> {
    let s = &r.snap.sim;
    let u = &s.util;
    let count = |v: &[bool]| v.iter().filter(|&&x| x).count();
    let g: crate::rng::Pcg64 = u.rng.into();
    vec![
        ("util.stress", float_repr(u.stress)),
        ("util.phase", u.phase.to_string()),
        ("util.grid_up", u.grid_up.to_string()),
        ("util.grid_down_tick", format!("{:?}", u.grid_down_tick)),
        ("util.feeders_on", count(&u.f_on.data).to_string()),
        ("util.feeders_shed", count(&u.f_shed.data).to_string()),
        ("util.buildings_powered", count(&u.b_power.data).to_string()),
        ("util.open_outages", u._open.0.len().to_string()),
        ("util.outages", u.outages.len().to_string()),
        ("util.next_storm", u.next_storm.to_string()),
        ("util.faults", u.faults.to_string()),
        ("util.repairs", u.repairs.to_string()),
        ("util.plant_running", u.plant_running.to_string()),
        ("util.plant_on_gen", u.plant_on_gen.to_string()),
        ("util.plant_fuel", float_repr(u.plant_fuel)),
        ("util.storage", float_repr(u.storage)),
        ("util.water_on", u.water_on.to_string()),
        ("util.outside_staff", u.outside_staff.to_string()),
        ("util.operators_quit", count(&u.op_quit.data).to_string()),
        ("util.daily", u.daily.len().to_string()),
        ("util.rng", format!("{:x}/{:x}", g.state, g.inc)),
        ("_alert_due", s._alert_due.to_string()),
        ("alert_tick", s.alert_tick.to_string()),
        ("cordon_tick", s.cordon_tick.to_string()),
        ("cordon_end_tick", s.cordon_end_tick.to_string()),
        ("traffic.cordon", s.traffic.cordon.to_string()),
        ("traffic.roadblock", count(&s.traffic.roadblock.data).to_string()),
        ("posts", s.posts.len().to_string()),
        ("posts_overrun", s.posts_overrun.to_string()),
    ]
}

fn changes(a: &[(&'static str, String)], b: &[(&'static str, String)]) -> Vec<String> {
    a.iter().zip(b).filter(|(x, y)| x.1 != y.1).map(|(x, y)| format!("{}: {} -> {}", x.0, x.1, y.1)).collect()
}
