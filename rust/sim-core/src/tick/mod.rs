//! Phase 3 C1: the first stage of a tick, on the native state.
//!
//! `Sim.step` (zombiesim/sim.py) runs, in this order: reset the tick's scratch
//! (`drowned_this_tick`, `_vis`), **`_world_events`** (the clock-driven world: utilities, the radio
//! station, reports and the official alert, roadblocks, the cordon, panic, a roadblock overrun),
//! then `_emit` and the sound, light and moan fields, the dead, the living and everything else,
//! and only at the very end `tick += 1` (and `_record_day` on a day boundary). See
//! docs/engine-phase3-c1.md for the full trace and who owns what.
//!
//! This module ports the stage up to the boundary immediately before field emission
//! ([`Run::world_stage`]). Until the later stages exist, [`Run::close_partial_tick`] advances
//! the clock exactly where `Sim.step` does, and records that the tick ran only the stages
//! ported so far: a partial tick is never reported as a complete one ([`Run::partial`]).

pub mod cfg;
pub mod utilities;
mod world;

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::error::Result;
use crate::init::py::{float_repr, py_round};
use crate::rng::Generator;
use crate::start::json_str;
use crate::state::generated::Sim;
use crate::state::Snapshot;
use cfg::CfgView;

/// The stages of `Sim.step`, in order. Only the first is ported (C1).
pub const STAGES: [&str; 1] = ["world"];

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
    ran: Vec<&'static str>,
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
        let mut edge_of = HashMap::new();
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
        Ok(Run { snap, cfg, edge_of, partial: vec![], prior_partial, prior_stages, ran: vec![] })
    }

    pub fn sim(&self) -> &Sim {
        &self.snap.sim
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

    /// `Sim.step`'s last lines, for a tick that ran only the stages ported so far: the clock
    /// advances where `Sim.step` advances it; `_record_day` (a whole-tick summary) is not run.
    /// The tick is recorded as partial with the stages it ran.
    pub fn close_partial_tick(&mut self) {
        let ran = std::mem::take(&mut self.ran);
        self.partial.push((self.snap.sim.tick, ran));
        self.snap.sim.tick += 1;
        self.snap.meta.tick = self.snap.sim.tick;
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
