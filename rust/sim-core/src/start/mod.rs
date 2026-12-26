//! Phase 3 B3c: the native start of a run, through the final occupancy recount.
//!
//! [`build`] takes the stages B3a made (config, strain, world) and the population B3b made
//! (roster, weekly plans, starting cast), and builds every subsystem's state the way
//! `Sim.__init__` builds it, in the same order, then activates the outbreak
//! (`_seed_outbreak`) and recounts occupancy (`_recount_occupancy`). The result is a B1
//! tick-zero [`Snapshot`] (schema `tickzero`), so the B1 reader, writer, rules and the
//! independent Python comparator all apply to it, plus the native facts the B1 schema has no
//! room for ([`Native`]: one-off hospital stays in absolute ticks, who drives which car,
//! guardians versus carers through the schedule and cast). See docs/engine-phase3-b3c.md.
//!
//! Random streams: every generator is the one Python uses, seeded the same way, so each
//! subsystem's draws are independent of every other's. Two deliberate differences: the
//! utilities stream `[seed, 55]` does not draw the water operators (B3b.2 hired them on the
//! schedule's stream), and the population streams are B3b's `[seed, 22]` children.

pub mod check;
pub mod file;
pub mod pyops;
pub mod report;
pub(crate) mod systems;
pub mod week;

use std::time::Instant;

use crate::bail;
use crate::error::{Error, Result};
use crate::init::py::{float_repr, py_round, to_json, to_json_ascii, Py};
use crate::init::stage::Stages;
use crate::pop::cast::{Cast, Why};
use crate::pop::sched::{self, Schedule, DAY, WEEK};
use crate::pop::Population;
use crate::rng::Generator;
use crate::state::codec::{Cfg, Dict, Nd, Set};
use crate::state::generated::{self as g, Sim, SimHosp, SimStrain};
use crate::state::{Meta, Snapshot};
use pyops::{get_b, get_i, req_f, req_i};

pub const VERSION: &str = "b3c-2";

/// `constants.M_*`
pub const M_INSIDE: i8 = 0;
pub const M_WALK: i8 = 1;
/// `traffic.V_PARKED`
pub const V_PARKED: i8 = 0;

pub(crate) fn nd<T: Clone>(n: usize, v: T) -> Nd<T, 1> {
    Nd { shape: [n], data: vec![v; n] }
}

pub(crate) fn nd_of<T>(v: Vec<T>) -> Nd<T, 1> {
    Nd { shape: [v.len()], data: v }
}

/// One hospital stay, fixed in absolute ticks from the start (tick 0 is the start minute). The
/// weekly plan holds the stay as a block that would recur next week; this is the one-off fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stay {
    pub person: u32,
    pub building: i32,
    /// admitted at this tick (0 or earlier: the stay began before the start)
    pub admitted: i64,
    /// discharged at this tick (after the start)
    pub discharged: i64,
}

/// What the start holds besides the B1 state.
#[derive(Debug, Clone, PartialEq)]
pub struct Native {
    pub version: String,
    /// the selected start: minute of the week
    pub minute: u32,
    /// minutes per tick (`run.tick_minutes`)
    pub dt_min: f64,
    pub stays: Vec<Stay>,
    /// the ordinary recurring week (B3b.2's plans, before any admission); the cast's schedule
    /// is the start week's, exceptions included (see [`week`])
    pub ordinary: Schedule,
    /// (person, tick) sorted by person: until that tick (exclusive) the person's start-week
    /// plan holds; everyone else follows the ordinary week
    pub until: Vec<(u32, i64)>,
    /// patient zero, if the outbreak was activated
    pub patient_zero: Option<u32>,
    /// why the outbreak did or did not start
    pub outbreak_note: String,
    /// what the start was built from (seed, config, versions, roster and plan hashes), hashed:
    /// written into both the tick-zero file's provenance and the companion, so a run (and every
    /// save of it) can tell its own weekly plans from another start's. Empty in older companions.
    pub start_key: String,
}

/// A built start: the tick-zero state and the native facts, with timings per stage.
pub struct Start {
    pub snapshot: Snapshot,
    pub native: Native,
    pub times: Vec<(&'static str, f64)>,
}

/// The clock string `Sim.clock_str()` gives at tick 0.
pub fn clock_str(start_min: f64) -> String {
    let m = start_min;
    format!(
        "day {} {:02}:{:02}",
        pyops::floordiv_f64(m, 1440.0) as i64,
        pyops::floordiv_f64(m % 1440.0, 60.0) as i64,
        (m % 60.0) as i64
    )
}

/// `strain.describe(st)`.
pub fn describe_strain(z: &[(String, f64)], values: &[(String, f64)]) -> String {
    let zg = |k: &str| z.iter().find(|(a, _)| a == k).map_or(0.0, |x| x.1);
    let mut words: Vec<&str> = vec![];
    for (t, hi, lo) in [
        ("speed", "fast", "slow"),
        ("toughness", "hard to put down", "easy to put down"),
        ("endurance", "slow to rot", "quick to rot"),
        ("hearing", "deaf to all but loud noise", "quick to hear"),
    ] {
        let v = zg(t);
        if v > 0.8 {
            words.push(hi);
        } else if v < -0.8 {
            words.push(lo);
        }
    }
    let what = if words.len() > 1 {
        format!("{} and {}", words[..words.len() - 1].join(", "), words[words.len() - 1])
    } else if let Some(w) = words.first() {
        (*w).to_string()
    } else {
        "ordinary".to_string()
    };
    let m = values.iter().find(|(k, _)| k == "infection.timer_median_min").map(|x| x.1);
    let turn = match m {
        Some(m) if m != 0.0 && m < 90.0 => format!("about {} minutes", pyops::round_half_even(m) as i64),
        Some(m) if m != 0.0 => format!("about {:.0} hours", m / 60.0),
        _ => "a few hours".to_string(),
    };
    let mut tail = String::new();
    if zg("scent") > 1.2 {
        tail.push_str("; they find you however quiet you keep");
    }
    if zg("specials") > 1.0 {
        tail.push_str("; more than a few come back as something worse");
    }
    format!("The undead are {what}; a bite turns you in {turn}{tail}.")
}

fn str_float_dict(p: Option<&Py>, what: &str) -> Result<Vec<(String, f64)>> {
    match p {
        Some(Py::Dict(kv)) => kv
            .iter()
            .map(|(k, v)| match (k, v.as_f64()) {
                (Py::Str(k), Some(f)) => Ok((k.clone(), f)),
                _ => bail!("strain {what}: not a str -> number dict"),
            })
            .collect(),
        _ => bail!("strain {what}: not a dict"),
    }
}

/// The JSON text of one event line, as `EventLog.ev` writes it (ints, rounded floats, nested
/// values as json.dumps writes them).
fn event_line(fields: &[(&str, String)]) -> String {
    let mut s = String::from("{");
    for (k, (name, v)) in fields.iter().enumerate() {
        if k > 0 {
            s.push(',');
        }
        s.push_str(&serde_json::to_string(name).unwrap());
        s.push(':');
        s.push_str(v);
    }
    s.push('}');
    s
}

pub(crate) fn json_str(s: &str) -> String {
    // json.dumps with ensure_ascii
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if (c as u32) < 0x80 => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{u:04x}"));
                }
            }
        }
    }
    out.push('"');
    out
}

/// The minute of the week the run starts at (`Scenario::minute`), checked against the cast.
fn check_inputs(st: &Stages, pop: &Population, ordinary: &Schedule, sched: &Schedule, cast: &Cast) -> Result<()> {
    if pop.n() != cast.residents.len() || pop.n() != cast.start.len() || pop.n() != sched.plans.len() {
        bail!("roster ({}), plans ({}) and cast ({}) differ in size", pop.n(), sched.plans.len(), cast.residents.len());
    }
    if ordinary.plans.len() != pop.n() || !ordinary.overrides.is_empty() {
        bail!("the ordinary schedule must be B3b.2's, for this roster, before any hospital stay");
    }
    let scen = crate::pop::cast::Scenario::from_config(&st.config_after)?;
    if scen != cast.scenario {
        bail!("the cast was built for another start ({:?}; the config says {:?})", cast.scenario, scen);
    }
    if pop.provenance.seed != st.seed {
        bail!("the roster was built for seed {} (the run is seed {})", pop.provenance.seed, st.seed);
    }
    // the cast's stays are in the plans exactly once, as `hospitalize_all` writes them: widened
    // to whole 15-minute steps (the cast keeps the exact times; the stays below use those)
    let mut want: Vec<(u32, i32, u16, u16)> = cast.hospital.stays.iter().map(|&x| projected(x)).collect();
    let mut have = sched.overrides.clone();
    want.sort_unstable();
    have.sort_unstable();
    if want != have {
        bail!(
            "the schedule's hospital stays ({}) are not the cast's ({}) on 15-minute steps: the start exceptions must be applied exactly once",
            have.len(),
            want.len()
        );
    }
    Ok(())
}

/// A cast stay `(person, building, start, len)` as `care::hospitalize_all` writes it into the
/// plans: the start rounded down and the end rounded up to whole 15-minute steps, at most a week.
pub fn projected((p, b, start, len): (u32, i32, u16, u16)) -> (u32, i32, u16, u16) {
    let step = sched::STEP;
    let s0 = u32::from(start) / step * step;
    let end = (u32::from(start) + u32::from(len)).div_ceil(step) * step;
    (p, b, s0 as u16, (end - s0).min(WEEK) as u16)
}

/// The one-off stays, in absolute ticks: a stay that began before the start minute (in this
/// week or, wrapping, the last) has a non-positive admission tick.
pub fn stays(cast: &Cast, dt_min: f64) -> Vec<Stay> {
    let m = i64::from(cast.minute);
    let w = i64::from(WEEK);
    let mut out: Vec<Stay> = cast
        .hospital
        .stays
        .iter()
        .map(|&(p, b, s, len)| {
            let mut rel = i64::from(s) - m;
            if rel > 0 {
                rel -= w;
            }
            let end = rel + i64::from(len);
            Stay {
                person: p,
                building: b,
                admitted: pyops::floordiv_f64(rel as f64, dt_min) as i64,
                discharged: (end as f64 / dt_min).ceil() as i64,
            }
        })
        .collect();
    out.sort_by_key(|s| (s.person, s.admitted));
    out
}

/// Build the start. `ordinary` is the schedule B3b.2 made, before the cast admitted anyone;
/// `sched` is the same schedule after the cast (the start week). The cast is consumed: its stays
/// are already in the start week's plans (checked), and the state built from it is the only copy
/// that goes on.
pub fn build(st: &Stages, pop: &Population, ordinary: &Schedule, sched: &Schedule, cast: Cast) -> Result<Start> {
    let mut times = vec![];
    let t = Instant::now();
    check_inputs(st, pop, ordinary, sched, &cast)?;
    let cfg = &st.config_after;
    let seed = st.seed;
    if seed < 0 {
        bail!("run.seed {seed} is negative");
    }
    let useed = seed as u64;
    let n = pop.n();
    let dt_min = req_f(cfg, "run.tick_minutes")?;
    if dt_min.is_nan() || dt_min <= 0.0 {
        bail!("run.tick_minutes {dt_min} must be positive");
    }
    let tpd = pyops::round_half_even(1440.0 / dt_min) as i64;
    let start_hour = req_f(cfg, "run.start_hour")?;
    let start_min = start_hour * 60.0;
    let mut world = st.world.clone();

    // ---- population.generate: the households' stocks go into their homes, once
    systems::add_household_stocks(&mut world, &cast)?;
    times.push(("inputs_s", t.elapsed().as_secs_f64()));

    // ---- people (Humans), as population.generate and the marina knowledge leave them
    let t = Instant::now();
    let (job, shift, work) = sched.b1_columns(pop);
    let mut h = systems::humans(pop, &cast, job, shift, work);
    times.push(("humans_s", t.elapsed().as_secs_f64()));

    // ---- vehicles [seed, 33]
    let t = Instant::now();
    let v = systems::vehicles(&world, &cast, &mut Generator::new(&[useed, 33]))?;
    // ---- the dead [seed, 44]
    let z = systems::zombies(n + 16, &mut Generator::new(&[useed, 44]))?;
    times.push(("vehicles_zombies_s", t.elapsed().as_secs_f64()));

    let t = Instant::now();
    let specials = systems::specials(&h, useed);
    let arms = systems::arms(cfg)?;
    let router = g::Router {
        max_cache: get_i(cfg, "run.routing_cache_trees", 2500)?,
        blocked: nd(world.n_edges as usize, false),
        version: 0,
    };
    let traffic = systems::traffic(&world, cfg)?;
    let cell = req_i(cfg, "world.sound_cell_m")?;
    let sound = systems::field(&world, cell, 0.8, 0.0);
    let walls = systems::walls(&world);
    let watch = g::Watch {
        sight: systems::sight(&world, cfg)?,
        _seen: Dict(vec![]),
        _last_dead: Dict(vec![]),
        _mistakes: Dict(vec![]),
        _benched: Dict(vec![]),
    };
    let light = systems::field(&world, cell, 0.8, 0.0);
    let moan = systems::field(&world, cell, 0.1, 0.0);
    let snd: Vec<(String, i64)> = match cfg.get("sound") {
        Some(Py::Dict(kv)) => kv
            .iter()
            .enumerate()
            .map(|(k, (key, _))| match key {
                Py::Str(s) => Ok((s.clone(), k as i64)),
                _ => bail!("config: a sound key is not a string"),
            })
            .collect::<Result<_>>()?,
        _ => bail!("config has no sound table"),
    };
    let ncell = (sound.nx * sound.ny) as usize;
    let zcap = z.cap as usize;
    times.push(("fields_s", t.elapsed().as_secs_f64()));

    // ---- clock, buildings, the global situation
    let t = Instant::now();
    let nb = world.n_b as usize;
    let shelter_on = get_b(cfg, "shelter.enabled", false);
    let b_shelter_q = if shelter_on { systems::shelter_quality(&world) } else { nd(nb, 1.0f32) };
    let b_near_water = systems::near_water(&world)?;
    let mut urng = Generator::new(&[useed, 44]);
    let (lo, hi) = pyops::pair(cfg, "time.power_fail_day")?;
    let power_fail_tick = (urng.uniform(lo, hi + 1.0)? * tpd as f64) as i64;
    let (lo, hi) = pyops::pair(cfg, "time.water_fail_after_power")?;
    let water_fail_tick = power_fail_tick + (urng.uniform(lo, hi + 1.0)? * tpd as f64) as i64;
    let (lo, hi) = pyops::pair(cfg, "time.radio_station_staff_leave_day")?;
    let radio_off_tick = (urng.uniform(lo, hi + 1.0)? * tpd as f64) as i64;
    let counters = [
        "crashes",
        "zombies_destroyed",
        "drowned",
        "crippled",
        "bites",
        "turned",
        "raids",
        "turned_away",
        "escaped",
        "shots",
        "breaches",
        "near_misses",
    ];

    // ---- subsystems, in the constructor's order
    let social = systems::social(&world, cfg, n)?;
    let mood = systems::mood(n, useed)?;
    let hordes = systems::hordes(&world, cfg, &snd)?;
    let stealth = systems::stealth(&h, cfg, useed)?;
    let util = systems::utilities(&mut world, cfg, sched, &h, useed, dt_min, tpd)?;
    // the operators B3b.2 hired run the plant `_find_plant` picks: the same building
    if util.plant != i64::from(sched.water_plant) {
        bail!("the utilities' water plant {} is not the schedule's {}", util.plant, sched.water_plant);
    }
    let supplies = systems::supplies(&world, useed);
    times.push(("subsystems_s", t.elapsed().as_secs_f64()));

    // ---- _seed_outbreak
    let t = Instant::now();
    let outbreak = get_b(cfg, "run.outbreak", true);
    let clock = clock_str(start_min);
    let mut events = vec![];
    let mut counts: Vec<(String, i64)> = vec![];
    let pz = cast.hospital.patient_zero;
    let note;
    if !outbreak {
        events.push(event_line(&[
            ("t", "0".into()),
            ("k", "\"start\"".into()),
            ("clock", json_str(&clock)),
            ("note", json_str("no outbreak: an ordinary run of days")),
        ]));
        counts.push(("start".into(), 1));
        note = "no outbreak: an ordinary run of days".to_string();
    } else if let Some(p) = pz {
        let p = p as usize;
        h.infected.data[p] = true;
        h.bitten_tick.data[p] = 0;
        let timer = req_f(cfg, "infection.patient_zero_timer_min")?;
        h.turn_tick.data[p] = (pyops::round_half_even(timer / dt_min) as i64).max(1) as i32;
        h.aware.data[p] = false;
        events.push(event_line(&[
            ("t", "0".into()),
            ("k", "\"start\"".into()),
            ("a", p.to_string()),
            ("bld", h.b.data[p].to_string()),
            ("clock", json_str(&clock)),
            ("note", json_str("ambulance brings a man with a fever and a bite on his forearm into the emergency room")),
        ]));
        counts.push(("start".into(), 1));
        if let Some(s) = &st.strain {
            let z = str_float_dict(s.get("z"), "z")?;
            let values = str_float_dict(s.get("values"), "values")?;
            let vir = s.get("virulence").and_then(Py::as_f64).ok_or_else(|| Error::new("strain: no virulence"))?;
            events.push(event_line(&[
                ("t", "0".into()),
                ("k", "\"strain\"".into()),
                ("virulence", float_repr(py_round(vir, 2))),
                ("z", to_json_ascii(s.get("z").unwrap())),
                ("values", to_json_ascii(s.get("values").unwrap())),
                ("text", json_str(&describe_strain(&z, &values))),
            ]));
            counts.push(("strain".into(), 1));
        }
        h.notable.data[p] = true;
        let more = others_bitten(cfg, useed, &mut h, dt_min, p)?;
        for (q, timer) in &more {
            events.push(event_line(&[
                ("t", "0".into()),
                ("k", "\"bitten\"".into()),
                ("a", q.to_string()),
                ("z", "-1".into()),
                ("bld", h.b.data[*q].to_string()),
                ("timer_min", (timer.round() as i64).to_string()),
                ("x", (h.x.data[*q].round() as i64).to_string()),
                ("y", (h.y.data[*q].round() as i64).to_string()),
            ]));
        }
        if !more.is_empty() {
            counts.push(("bitten".into(), more.len() as i64));
        }
        note = format!("patient zero #{p} brought into the emergency room at tick 0");
    } else {
        // no hospital or no candidate: the reference engine cannot start; natively the run goes
        // on as an ordinary run of days, and says why
        let why = cast.hospital.patient_zero_note.clone();
        events.push(event_line(&[
            ("t", "0".into()),
            ("k", "\"start\"".into()),
            ("clock", json_str(&clock)),
            ("note", json_str(&format!("no outbreak: {why}"))),
        ]));
        counts.push(("start".into(), 1));
        note = format!("no outbreak: {why}");
    }
    let patient_zero = if outbreak { pz } else { None };

    // ---- _recount_occupancy: living people inside a building
    let mut b_occ = vec![0i32; nb];
    for i in 0..n {
        if h.alive.data[i] && h.mode.data[i] == M_INSIDE && h.b.data[i] >= 0 {
            b_occ[h.b.data[i] as usize] += 1;
        }
    }
    times.push(("outbreak_recount_s", t.elapsed().as_secs_f64()));

    let hosp = SimHosp {
        patient_zero: pz.map_or(-1, i64::from),
        patients: cast.hospital.inpatients.iter().map(|&x| i64::from(x)).collect(),
        er: cast.hospital.emergency.iter().map(|&x| i64::from(x)).collect(),
    };
    let strain = match &st.strain {
        None => None,
        Some(s) => Some(SimStrain {
            virulence: s.get("virulence").and_then(Py::as_f64).ok_or_else(|| Error::new("strain: no virulence"))?,
            z: Dict(str_float_dict(s.get("z"), "z")?),
            values: Dict(str_float_dict(s.get("values"), "values")?),
        }),
    };
    let i32m = |v: i32| nd(n, v);
    let sim = Sim {
        cfg: Cfg(to_json(cfg)),
        seed,
        strain,
        rng: Generator::new(&[useed, 7]).state().into(),
        world,
        H: h,
        hosp,
        V: v,
        Z: z,
        specials,
        arms,
        wounds: g::Wounds {},
        router,
        traffic,
        sound,
        walls,
        watch,
        light,
        moan,
        SND: Dict(snd),
        scratch_cells: nd(ncell, false),
        scratch_used: nd(zcap, false),
        tick: 0,
        dt_min,
        dt_s: dt_min * 60.0,
        ticks_per_day: tpd,
        n_ticks: req_i(cfg, "run.days")? * tpd,
        start_min,
        b_hp: Nd { shape: [nb], data: st.world.b.hp.data.clone() },
        b_breached: nd(nb, false),
        b_hold_until: nd(nb, 0),
        door_holders: Dict(vec![]),
        b_open: nd(nb, false),
        b_pressure: nd(nb, 0),
        b_noise_tick: nd(nb, -10_000),
        b_occ: nd_of(b_occ),
        z_in_b: nd(nb, 0),
        b_filled: nd(nb, false),
        b_gen_on: nd(nb, false),
        shelter_on,
        b_shelter_q,
        b_dog_tick: nd(nb, -10_000),
        b_dog_logged: None,
        b_scent_tick: None,
        b_near_water,
        occ_dirty: true,
        _pidx: None,
        _recent: Dict(vec![]),
        _zidx: None,
        _swept: None,
        ties: Some(ties_of(pop)),
        aware_how: None,
        aware_from: None,
        evac_how: None,
        evac_from: None,
        cordon_how: None,
        cordon_from: None,
        power_fail_tick,
        water_fail_tick,
        radio_off_tick,
        alert_tick: -1,
        _alert_due: -1,
        cordon_tick: -1,
        cordon_end_tick: -1,
        panic_level: 0.0,
        counters: Dict(counters.iter().map(|k| (k.to_string(), 0)).collect()),
        forage_total: 0.0,
        perf: Dict(["quiet", "sticky", "full", "full_now"].iter().map(|k| (k.to_string(), 0)).collect()),
        pending_lures: vec![],
        help_calls: vec![],
        cordon_heard: nd(n, false),
        ended: None,
        line_open_heard: nd(n, false),
        last_treated: i32m(-1_000_000),
        _host_refused: Dict(vec![]),
        _shun: Dict(vec![]),
        _door_logged: Dict(vec![]),
        _stray_logged: Set(vec![]),
        _taken_in: Set(vec![]),
        noises: vec![],
        saw: nd(n, false),
        saw_turn: nd(n, false),
        bite_seen: nd(n, false),
        threat_prev: nd(n, 0.0),
        threats_today: nd(n, 0.0),
        posts: vec![],
        posts_overrun: false,
        reanimate: vec![],
        drowned_this_tick: vec![],
        seen_scratch_turn: None,
        bare: None,
        met: None,
        met_tick: None,
        z_off: None,
        z_seen: None,
        z_hunt: None,
        radio_batt: None,
        _last_call: None,
        _unanswered: None,
        curve: vec![],
        z_cnt3: nd(ncell, 0.0),
        z_cnt1: nd(ncell, 0.0),
        // the same array as z_cnt3 until the first full recount (the undead stage)
        z_near: None,
        z_far: None,
        threat: nd(n, 0.0),
        log: g::EventLog { n: events.len() as i64, counts: Dict(counts) },
        live_every: 0,
        social,
        scarcity: g::Scarcity {
            ration: nd(n, 1.0),
            ration_g: i32m(-1),
            ration_b: i32m(-1),
            hoard_until: i32m(0),
            fed_note: i32m(-1_000_000_000),
            barred: Dict(vec![]),
        },
        rule: g::Rule {},
        mood,
        hordes,
        intents: g::Intents {
            of: Dict(vec![]),
            overdue: Dict(vec![]),
            busy: Dict(vec![]),
            next_id: 1,
            debt: Dict(vec![]),
            guilt: Dict(vec![]),
            shut_out: Dict(vec![]),
            counts: Dict(vec![("errands".into(), 0), ("back".into(), 0)]),
            stops: None,
        },
        actions: g::Actions {
            tow: i32m(-1),
            walked_out: Set(vec![]),
            isolated: nd(n, false),
            concealed: nd(n, false),
            confessed: nd(n, false),
            lock_on_arrival: nd(n, false),
            fled_tick: i32m(-1_000_000),
            flee_to: i32m(-1),
            flee_set: i32m(-1_000_000),
            offroad_tick: i32m(-1_000_000),
            window_tick: i32m(-1_000_000),
            _win_count: Dict(vec![]),
            abandon_tick: i32m(-1_000_000),
            commute: nd(n, false),
            last_help: i32m(-1_000_000),
            until: i32m(0),
            boat_leg: Dict(vec![]),
            _chose: None,
        },
        ai: g::AI {
            last_b: i32m(-2),
            last_bucket: nd(n, -1),
            last_log: i32m(-1_000_000),
            plan_a: nd(n, -1),
            plan_t: i32m(-1),
            plan_tick: i32m(-1_000_000),
            paused: nd(n, false),
            prev_a: nd(n, -1),
            prev_t: i32m(-1),
            prev_tick: i32m(-1_000_000),
            left_b: i32m(-1),
            left_t: i32m(-1_000_000),
            scare_x: nd(n, 0.0),
            scare_y: nd(n, 0.0),
            scare_t: i32m(-1_000_000),
            scare_n: nd(n, 0),
            ran_x: nd(n, 0.0),
            ran_y: nd(n, 0.0),
            close_since: i32m(-1),
        },
        know: g::Know {
            level: nd(n, 0),
            fight_only: nd(n, false),
            target_z: Dict(vec![]),
            rolled: Set(vec![]),
            _frail: None,
            shrugged: Dict(vec![]),
            fever: Set(vec![]),
            carer: Dict(vec![]),
        },
        stealth,
        scout: g::Scout {
            last: Dict(vec![]),
            sought: Dict(vec![]),
            learned: Dict(vec![]),
            counts: Dict(["trips", "back", "chased", "lost", "found"].iter().map(|k| (k.to_string(), 0)).collect()),
        },
        news: g::News {
            on: get_b(cfg, "news.enabled", false),
            pending: Dict(vec![]),
            knows: Dict(vec![]),
            r#where: Dict(vec![]),
        },
        refuge: g::Refuge { places: Dict(vec![]), heard: nd(n, false), named: false, news: None },
        interiors: g::Interiors {
            h: nd(n, -1),
            z: nd(zcap, -1),
            _key: nd(n, -1),
            _zkey: nd(zcap, -1),
            _lay: Dict(vec![]),
            _res: None,
        },
        evacuation: g::Evacuation {
            rng: Generator::new(&[useed, 89]).state().into(),
            queue: vec![],
            closed: Dict(vec![]),
            screen_until: -1,
            held: Dict(vec![]),
            returned: Set(vec![]),
            rest_until: Dict(vec![]),
            incidents: 0,
            pressure: 0.0,
            departures: Dict(vec![]),
        },
        util,
        _dry: Dict(vec![]),
        supplies,
        recovery: g::Recovery {
            rng: Generator::new(&[useed, 91]).state().into(),
            on_tick: -1,
            calm_days: 0,
            swept: 0,
            houses: 0,
            treated: 0,
            stood_down: 0,
            places: None,
            life: None,
            ease: None,
            setbacks: None,
            did: None,
            base: None,
            open: None,
            front: None,
        },
        restore: systems::restore(cfg, useed)?,
        patient_zero: pz.map_or(-1, i64::from),
    };
    let walls_on = sim.walls.on;
    let others: Vec<String> = g::OTHERS
        .iter()
        .filter(|&&(p, _, always)| always || (walls_on && p == "sim.walls.tree"))
        .map(|&(p, _, _)| p.to_string())
        .collect();
    let start_key = crate::sha256::hex(
        serde_json::json!({
            "seed": seed, "config": sim.cfg.0, "start_version": VERSION,
            "roster": crate::pop::file::structure_hash(pop),
            "engine_version": env!("CARGO_PKG_VERSION"),
            "ordinary": ordinary.profile_hash, "week": sched.profile_hash,
        })
        .to_string()
        .as_bytes(),
    );
    let meta = Meta {
        seed,
        tick: 0,
        config_before: to_json(&st.config.resolved),
        config_after: sim.cfg.0.clone(),
        strain: st.strain.as_ref().map(to_json_ascii),
        events,
        map_sha256: st.map_sha256.clone(),
        others,
        provenance: serde_json::json!({
            "writer": "rust",
            "engine_version": env!("CARGO_PKG_VERSION"),
            "start_version": VERSION,
            "start_key": start_key,
            "world_source": st.world_source,
        }),
    };
    let t = Instant::now();
    let stays = stays(&cast, dt_min);
    let until = week::until(pop, ordinary, sched, &stays);
    let ordinary = ordinary.clone();
    times.push(("week_s", t.elapsed().as_secs_f64()));
    let native = Native {
        version: VERSION.into(),
        minute: cast.minute,
        dt_min,
        stays,
        ordinary,
        until,
        patient_zero,
        outbreak_note: note,
        start_key,
    };
    let licensed: Vec<bool> = cast.residents.iter().map(|r| r.licensed).collect();
    let mut meta = meta;
    if let serde_json::Value::Object(m) = &mut meta.provenance {
        m.insert("plans_digest".into(), serde_json::json!(plans_digest(pop, sched, &native, &licensed)));
    }
    Ok(Start { snapshot: Snapshot { meta, sim }, native, times })
}

/// A digest of everything the routine stage reads from the companion: the clock (start minute,
/// tick length), each resident's age, household and home, the households, both weeks' plans
/// (blocks and jobs) and care links, the exceptions' ends, the stays and the driving licences.
/// `zsim start` writes it into the tick-zero file; a run recomputes it from the companion it is
/// given and refuses plans that differ in anything it would follow. Not a hash of either file,
/// so neither file has to name the other's bytes.
pub fn plans_digest(pop: &Population, week: &Schedule, native: &Native, licensed: &[bool]) -> String {
    let mut b: Vec<u8> = Vec::with_capacity(1 << 20);
    let mut put = |x: i64| b.extend_from_slice(&x.to_le_bytes());
    put(1); // digest version
    put(i64::from(native.minute));
    put(native.dt_min.to_bits() as i64);
    put(pop.people.len() as i64);
    for p in &pop.people {
        put(i64::from(p.age));
        put(i64::from(p.household));
        put(i64::from(p.home));
    }
    put(pop.households.len() as i64);
    for h in &pop.households {
        put(i64::from(h.home));
        put(h.members.len() as i64);
        for &m in &h.members {
            put(i64::from(m));
        }
    }
    for s in [&native.ordinary, week] {
        put(s.plans.len() as i64);
        for pl in &s.plans {
            put(i64::from(pl.activity.code()));
            match &pl.job {
                None => put(-1),
                Some(j) => {
                    put(i64::from(j.site));
                    put(i64::from(j.pattern.days));
                    put(i64::from(j.pattern.start));
                    put(i64::from(j.pattern.len));
                    put(place_code(j.place));
                }
            }
            put(pl.blocks.len() as i64);
            for k in &pl.blocks {
                put(i64::from(k.start));
                put(i64::from(k.len));
                put(place_code(k.place));
                put(k.doing as i64);
            }
        }
        put(s.care.len() as i64);
        for l in &s.care {
            for x in
                [i64::from(l.child), i64::from(l.start), i64::from(l.len), i64::from(l.carer), i64::from(l.building)]
            {
                put(x);
            }
            put(i64::from(l.kind.code()));
        }
    }
    put(native.until.len() as i64);
    for &(p, t) in &native.until {
        put(i64::from(p));
        put(t);
    }
    put(native.stays.len() as i64);
    for st in &native.stays {
        for x in [i64::from(st.person), i64::from(st.building), st.admitted, st.discharged] {
            put(x);
        }
    }
    put(licensed.len() as i64);
    for &l in licensed {
        put(i64::from(l));
    }
    crate::sha256::hex(&b)
}

fn place_code(p: crate::pop::sched::Place) -> i64 {
    match p {
        crate::pop::sched::Place::Home => -1,
        crate::pop::sched::Place::Mobile => -2,
        crate::pop::sched::Place::Building(b) => i64::from(b),
    }
}

/// The minute of the week of a weekday and hour, as the cast fixes it.
pub fn week_minute(dow: u8, hour: f64) -> u32 {
    u32::from(dow) * DAY + ((hour * 60.0).floor() as u32).min(DAY - 1)
}

/// People the state puts on the road at the start (no building), by the cast's reason.
pub fn road_people(cast: &Cast) -> Vec<u32> {
    cast.start.iter().enumerate().filter(|(_, p)| p.why == Why::Road).map(|(i, _)| i as u32).collect()
}

/// Water operators on the schedule (B3b.2 hired them), sorted: `Utilities.operators`.
pub fn operators(sched: &Schedule) -> Vec<i64> {
    let mut v: Vec<i64> = sched
        .plans
        .iter()
        .enumerate()
        .filter(|(_, p)| p.job.as_ref().is_some_and(|j| j.role == sched::Role::WaterOperator))
        .map(|(i, _)| i as i64)
        .collect();
    v.sort_unstable();
    v
}

/// The population's typed relationships for the snapshot (`sim.ties`, C4a): (a, b, rel code) in
/// the population's edge order. Kept with the state so they survive every save and resume.
pub fn ties_of(pop: &Population) -> (Nd<i32, 1>, Nd<i32, 1>, Nd<i8, 1>) {
    let n = pop.edges.len();
    let a: Vec<i32> = pop.edges.iter().map(|e| e.a as i32).collect();
    let b: Vec<i32> = pop.edges.iter().map(|e| e.b as i32).collect();
    let k: Vec<i8> = pop.edges.iter().map(|e| e.rel.code()).collect();
    (Nd { shape: [n], data: a }, Nd { shape: [n], data: b }, Nd { shape: [n], data: k })
}

/// A run's start from a configuration, all of it: the state at tick 0 and the companion file with
/// the residents' weekly plans. `root` is where the maps are; `sets` are `key=value` overrides.
pub fn from_config(
    root: &std::path::Path,
    config: Option<&std::path::Path>,
    sets: &[String],
) -> Result<(Snapshot, Vec<u8>)> {
    use crate::init::stage;
    use crate::pop::{self, cast, sched};
    let st = stage::run(root, config, sets)?;
    let cfg = &st.config_after;
    let n = stage::int_of(cfg.path("county.population"), "county.population")?;
    let mut pop = pop::generate(&st.world, &pop::Profile::from_config(cfg)?, &pop::NameTables::bundled()?, st.seed, n)?;
    pop.provenance.overrides =
        st.config.overrides.iter().map(|(k, v)| format!("{k}={}", crate::init::py::to_json(v))).collect();
    pop.provenance.map_sha256 = st.map_sha256.clone();
    let sp = sched::SchedProfile::from_config(cfg)?;
    let mut week = sched::generate(&st.world, &pop, &sp, st.seed)?;
    let ordinary = week.clone();
    let cp = cast::CastProfile::from_config(cfg)?;
    let scen = cast::Scenario::from_config(cfg)?;
    let c = cast::generate(&st.world, &pop, &mut week, &sp, &cp, &scen, st.seed)?;
    let s = build(&st, &pop, &ordinary, &week, c.clone())?;
    drop(ordinary);
    // the two belong together by their start key and the digest of the plans
    let native = file::encode(&pop, &week, &c, &s.native, "");
    Ok((s.snapshot, native))
}

/// Those who were bitten before it begins, besides the man in the ambulance (`infection.first_cases` in all):
/// grown-ups at home, of different households, who think nothing of it. How long each has, minutes.
fn others_bitten(
    cfg: &Py,
    seed: u64,
    h: &mut crate::state::generated::Humans,
    dt_min: f64,
    zero: usize,
) -> Result<Vec<(usize, f64)>> {
    let n = (cfg.path("infection.first_cases").and_then(Py::as_f64).unwrap_or(1.0).max(1.0) as usize) - 1;
    let mut out: Vec<(usize, f64)> = vec![];
    if n == 0 {
        return Ok(out);
    }
    let (med, sigma) = (req_f(cfg, "infection.timer_median_min")?, req_f(cfg, "infection.timer_sigma")?);
    let (lo, hi) = (req_f(cfg, "infection.timer_min_min")?, req_f(cfg, "infection.timer_max_min")?);
    let mut g = Generator::new(&[seed, 71]);
    let fits = |h: &crate::state::generated::Humans, p: usize| {
        (18..70).contains(&h.age.data[p])
            && h.mobile.data[p]
            && !h.patient.data[p]
            && h.b.data[p] >= 0
            && h.b.data[p] == h.home.data[p]
    };
    let mut all: Vec<usize> = (0..h.n as usize).filter(|&p| p != zero && fits(h, p)).collect();
    while out.len() < n && !all.is_empty() {
        let p = all[g.integers(0, all.len() as i64)? as usize];
        all.retain(|&q| h.hh.data[q] != h.hh.data[p]);
        let timer = g.lognormal(med.ln(), sigma)?.clamp(lo, hi);
        h.infected.data[p] = true;
        h.bitten_tick.data[p] = 0;
        h.turn_tick.data[p] = (pyops::round_half_even(timer / dt_min) as i64).max(1) as i32;
        h.notable.data[p] = true;
        out.push((p, timer));
    }
    Ok(out)
}
