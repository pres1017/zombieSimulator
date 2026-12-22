//! A run as the desktop tools read one: the folder `python -m zombiesim run` leaves behind, for
//! its viewer (`view`), its story miner (`mine`, `direct`) and its map (`map`).
//!
//! It is one more onlooker (sim-core `observe`): it writes down the updates it is given, and need
//! not know whether they are of a run in play or of one played back. The formats are the Python
//! engine's (zombiesim/events.py, sim.py); this is the only place that knows them.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Map, Value};
use sim_core::fixture::Array;
use sim_core::history::record::{house, state, CELL_M, OUT};
use sim_core::npz::{self, Item};
use sim_core::observe::{Figure, Lens, Observer, Player, Update, CRAWLS};
use sim_core::save::store::tick_of;
use sim_core::save::{self, SaveError, Store};
use sim_core::state::generated::UtilitiesOutagesItemItemUnion as Cause;
use sim_core::state::generated::{Sim, SimCurveItem, WorldFootValUnion, WorldWaterCellUnion};
use sim_core::tick::Run;

use crate::measure;

const M_ESCAPED: i8 = 3;
const M_DEAD: i8 = 4;
/// Nobody who has moved less is drawn anew, m.
const GRAIN: f32 = 3.0;
/// Sounds heard this far away are drawn, m.
const LOUD: f32 = 300.0;

const JOBS: [&str; 22] = [
    "unemployed",
    "retired",
    "student",
    "nurse",
    "doctor",
    "sheriff's deputy",
    "truck driver",
    "farmer",
    "teacher",
    "store clerk",
    "mechanic",
    "factory worker",
    "office worker",
    "gun shop owner",
    "pharmacist",
    "warehouse worker",
    "radio host",
    "cook",
    "firefighter",
    "hospital orderly",
    "caregiver",
    "water plant operator",
];
const DEATHS: [&str; 9] = [
    "alive",
    "turned",
    "killed by the undead",
    "starved",
    "dehydration",
    "infected wound",
    "untreated illness",
    "car crash",
    "killed by the living",
];
const SKILLS: [&str; 10] =
    ["nerve", "fitness", "firearm", "melee", "medical", "driving", "farming", "mechanic", "leadership", "survival"];

type Done<T = ()> = Result<T, String>;

fn at<E: std::fmt::Display>(p: &Path) -> impl Fn(E) -> String + '_ {
    move |e| format!("{}: {e}", p.display())
}

/// Whole or not at all: someone may be reading (the viewer follows a run in play).
fn put(p: PathBuf, b: &[u8]) -> Done {
    let tmp = p.with_extension("tmp");
    fs::write(&tmp, b).and_then(|_| fs::rename(&tmp, &p)).map_err(at(&p))
}

fn round(x: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (x * k).round() / k
}

fn dict<K: ToString, V: Clone + Into<Value>>(d: &[(K, V)]) -> Value {
    Value::Object(d.iter().map(|(k, v)| (k.to_string(), v.clone().into())).collect())
}

/// Clock and calendar of a run.
#[derive(Clone, Copy)]
struct Clock {
    start_min: f64,
    tick_min: f64,
}

impl Clock {
    fn minute(&self, t: i64) -> f64 {
        self.start_min + t as f64 * self.tick_min
    }
    fn day(&self, t: i64) -> i64 {
        (self.minute(t) / 1440.0).floor() as i64
    }
    fn hour(&self, t: i64) -> i64 {
        (self.minute(t) / 60.0).floor() as i64
    }
}

pub struct Export {
    dir: PathBuf,
    /// Ticks from one frame to the next.
    /// A frame every so many ticks (0: none), of those after `from`.
    every: i64,
    from: i64,
    clock: Clock,
    log: File,
    index: File,
    /// Bytes of log written, and lines not yet.
    at: u64,
    lines: Vec<String>,
    /// How many of each kind there were.
    kinds: BTreeMap<String, u64>,
    frames: Vec<(String, Vec<i32>, usize)>,
    /// The tick of the first of the frames held, and of the last one drawn.
    held: Option<i64>,
    last: Option<i64>,
    /// How each building was at the start: one like that is not worth a row in a day's first frame.
    doors: Vec<i32>,
    /// The undead as last drawn (a row of a frame), to say of whom that they are no more.
    undead: Vec<Vec<i32>>,
    /// Frames drawn.
    count: usize,
    /// Who was drawn alive.
    alive: Vec<bool>,
    began: Instant,
}

impl Export {
    /// Make the folder, with what does not change. `start`: the run at its start.
    pub fn begin(dir: &Path, start: &Run, (every, from): (i64, i64)) -> Done<Export> {
        if dir.join("events.jsonl.gz").exists() || dir.join("world.json").exists() {
            return Err(format!("{}: there is a run in it already", dir.display()));
        }
        let s = start.sim();
        fs::create_dir_all(dir.join("frames")).map_err(at(dir))?;
        put(dir.join("world.npz"), &world_npz(s)?)?;
        put(dir.join("world.json"), world_json(s).to_string().as_bytes())?;
        put(dir.join("people.jsonl.gz"), &npz::gzip(people(start)?.as_bytes()))?;
        let make = |name: &str| File::create(dir.join(name)).map_err(at(dir));
        Ok(Export {
            dir: dir.to_path_buf(),
            every,
            from,
            clock: Clock { start_min: s.start_min, tick_min: s.dt_min },
            log: make("events.jsonl.gz")?,
            index: make("events.idx")?,
            at: 0,
            lines: vec![],
            kinds: BTreeMap::new(),
            frames: vec![],
            held: None,
            last: None,
            doors: s.b_hp.data.iter().map(|h| h.round() as i32).collect(),
            undead: vec![],
            count: 0,
            alive: vec![false; s.H.n as usize],
            began: Instant::now(),
        })
    }

    /// What to look at a run through for this.
    pub fn lens(&self) -> Lens {
        Lens {
            every: self.every.max(1),
            grain: GRAIN,
            events: None,
            sounds: Some(LOUD),
            corners: true,
            ..Lens::default()
        }
    }

    /// The moments a frame is made of: the end of every `every`th tick, called by that tick.
    pub fn wants(&self, tick: i64) -> bool {
        self.every > 0 && tick > self.from && (tick - 1) % self.every == 0
    }

    /// Must the update of this moment have everything in it? (Each day can be read alone.)
    pub fn wants_whole(&self, tick: i64) -> bool {
        self.last.is_none_or(|t| self.clock.day(t) != self.clock.day(tick - 1))
    }

    /// A line of the log, in the words those tools know.
    pub fn line(&mut self, l: String) {
        // to them `led_out` is a whole band brought to safety; here it is one of them who got out
        let l = match () {
            _ if l.contains("\"k\":\"led_out\"") => l.replacen("led_out", "led_by", 1),
            _ if l.contains("\"k\":\"band_safe\"") => l.replacen("band_safe", "led_out", 1),
            _ => l,
        };
        let kind = l.split("\"k\":\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or_default();
        *self.kinds.entry(kind.to_string()).or_default() += 1;
        self.lines.push(l);
    }

    /// Draw a frame.
    pub fn frame(&mut self, u: &Update) -> Done {
        if u.blank {
            return Ok(());
        }
        let t = u.tick - 1;
        // an hour to a file, as the viewer expects them of a run in play
        if self.held.is_some_and(|h| self.clock.hour(h) != self.clock.hour(t)) {
            self.close_hour()?;
        }
        self.held = self.held.or(Some(t));
        self.last = Some(t);
        self.count += 1;
        let spread = |f: &Figure, side: f64| {
            // of the past only the square they were in is known: not all in the middle of it
            let (k, j) = ((f64::from(f.who) * 0.754_877_666).fract(), (f64::from(f.who) * 0.569_840_291).fract());
            let off = |k: f64| if f.floor < 0 && f.at == OUT { (k - 0.5) * side } else { 0.0 };
            ((f64::from(f.x) + off(k)).round() as i32, (f64::from(f.y) + off(j)).round() as i32)
        };
        let mut h = vec![];
        for f in &u.people {
            let up = f.s & (state::DEAD | state::GONE) == 0;
            // (of the dead one last row, and none in a day's first frame)
            if up || !u.whole && self.alive[f.who as usize] {
                let (x, y) = spread(f, CELL_M);
                let on_the_way = f.at < OUT || f.s & state::ROUND != 0;
                h.extend([f.who, x, y, i32::from(f.act), i32::from(f.s & state::INFECTED != 0), i32::from(up)]);
                h.extend([f.at.max(OUT), i32::from(f.floor.max(0)), i32::from(on_the_way), i32::from(f.room)]);
            }
            self.alive[f.who as usize] = up;
        }
        let mut z = vec![];
        for f in &u.undead {
            let (x, y) = spread(f, 5.0 * CELL_M);
            let crawls = i32::from(f.s & CRAWLS != 0);
            let row = [f.who, x, y, i32::from(f.act.max(0)), 1, f.at, i32::from(f.floor.max(0)), crawls, f.room.into()];
            let k = f.who as usize;
            if self.undead.len() <= k {
                self.undead.resize(k + 1, vec![]);
            }
            self.undead[k] = row.to_vec();
            z.extend(row);
        }
        for &k in &u.undead_left {
            let row = &mut self.undead[k as usize];
            row[4] = 0;
            z.extend(row.iter());
        }
        let mut b = vec![];
        for x in &u.houses {
            let broken = x.s & house::BREACHED != 0;
            let hp = if x.hp >= 0 {
                x.hp
            } else if broken {
                0
            } else {
                self.doors[x.b as usize]
            };
            let pressing = x.pressing.max(0);
            let busy = x.living + x.undead + pressing > 0 || broken || hp != self.doors[x.b as usize];
            if busy || !u.whole {
                b.extend([x.b, x.living, pressing, hp, i32::from(broken), x.undead]);
            }
        }
        // one of each kind of sound in a hundred meters is plenty to draw
        let mut heard = BTreeMap::new();
        for x in &u.sounds {
            let row = [x.x as i32, x.y as i32, x.range as i32, x.kind];
            heard.entry((x.kind, row[1] / 100, row[0] / 100)).or_insert(row);
        }
        let s = heard.into_values().flatten().collect();
        let p = u.corners.iter().flat_map(|c| [c.who, c.x.round() as i32, c.y.round() as i32]).collect();
        for (name, rows, cols) in [("h", h, 10), ("z", z, 9), ("b", b, 6), ("s", s, 4), ("p", p, 3)] {
            self.frames.push((format!("{name}_{t}"), rows, cols));
        }
        Ok(())
    }

    /// Write what is held: a file of frames, a piece of the log.
    fn close_hour(&mut self) -> Done {
        if let Some(t) = self.held.take() {
            let hour = self.clock.hour(t).rem_euclid(24);
            let of: Vec<Item> =
                self.frames.iter().map(|(n, rows, cols)| Item::rows(n.clone(), Array::I32(rows), *cols)).collect();
            let name = format!("day_{:03}_h{hour:02}.npz", self.clock.day(t));
            put(self.dir.join("frames").join(name), &npz::write(&of).map_err(|e| e.to_string())?)?;
            self.frames.clear();
        }
        self.close_log()
    }

    fn close_log(&mut self) -> Done {
        if self.lines.is_empty() {
            return Ok(());
        }
        let ends = [self.lines.first(), self.lines.last()].map(|l| l.and_then(|l| tick_of(l)));
        let n = self.lines.len();
        let b = npz::gzip((std::mem::take(&mut self.lines).join("\n") + "\n").as_bytes());
        let l = json!({"o": self.at, "n": b.len(), "t0": ends[0], "t1": ends[1], "e": n});
        self.at += b.len() as u64;
        self.log.write_all(&b).and_then(|_| writeln!(self.index, "{l}")).map_err(at(&self.dir))
    }

    /// A run in play: let whoever follows it have it up to here. `ticks`: how long it is to go on.
    pub fn show(&mut self, run: &Run, ticks: i64) -> Done {
        self.close_hour()?;
        self.progress(run, ticks, true)
    }

    fn progress(&self, run: &Run, ticks: i64, running: bool) -> Done {
        let mut m = self.meta(run);
        let s = run.sim();
        let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        m.extend([
            ("tick".into(), json!(s.tick - 1)),
            ("ticks".into(), json!(ticks)),
            ("running".into(), json!(running)),
            ("wall".into(), json!(round(wall, 1))),
            ("elapsed_s".into(), json!(round(self.began.elapsed().as_secs_f64(), 1))),
        ]);
        put(self.dir.join("progress.json"), Value::Object(m).to_string().as_bytes())
    }

    /// The end of it: what became of everyone.
    pub fn finish(mut self, end: &Run) -> Done {
        self.close_hour()?;
        let s = end.sim();
        put(self.dir.join("power.json"), power(s).to_string().as_bytes())?;
        put(self.dir.join("lives.jsonl.gz"), &npz::gzip(lives(s).as_bytes()))?;
        let mut m = self.meta(end);
        let sh = &s.supplies;
        let food = &s.world.b.food.data;
        let bare = sh.shops.data.iter().zip(&sh.shelf_food.data);
        let r = &s.recovery;
        m.extend([
            ("ticks".into(), json!(s.tick)),
            ("elapsed_s".into(), json!(round(self.began.elapsed().as_secs_f64(), 1))),
            ("events".into(), json!(self.kinds)),
            ("outcome".into(), json!(s.ended.as_ref().map_or("ongoing", |e| &e.outcome))),
            ("outcome_day".into(), json!(s.ended.as_ref().map(|e| e.day))),
            (
                "supplies".into(),
                json!({"level": round(sh.level, 3), "bought": sh.bought.round(),
                       "shops_empty": bare.filter(|x| f64::from(food[*x.0 as usize]) < 0.05 * x.1).count()}),
            ),
            (
                "recovery".into(),
                json!({"all_clear_day": (r.on_tick >= 0).then(|| round(r.on_tick as f64 / s.ticks_per_day as f64, 1)),
                       "swept": r.swept, "houses": r.houses, "treated": r.treated, "stood_down": r.stood_down}),
            ),
        ]);
        put(self.dir.join("summary.json"), format!("{:#}", Value::Object(m)).as_bytes())?;
        if self.dir.join("progress.json").exists() {
            self.progress(end, s.tick, false)?;
        }
        Ok(())
    }

    /// `Sim._meta`: how the run stands.
    fn meta(&self, run: &Run) -> Map<String, Value> {
        let s = run.sim();
        let c =
            Observer::new(run, Lens { people: false, undead: false, houses: false, events: None, ..Lens::default() })
                .look(run)
                .census;
        let h = &s.H;
        let out =
            |f: &dyn Fn(usize) -> bool| (0..h.n as usize).filter(|&p| h.mode.data[p] == M_ESCAPED && f(p)).count();
        let u = &s.util;
        let day = |t: Option<i64>| t.map(|t| round(t as f64 / s.ticks_per_day as f64, 1));
        let sounds: Vec<&String> =
            run.cfg.get("sound").and_then(Value::as_object).into_iter().flat_map(|m| m.keys()).collect();
        let daily: Vec<Value> = u
            .daily
            .iter()
            .map(|d| {
                json!({
            "day": d.day, "stress": d.stress, "grid": d.grid, "powered": d.powered, "water": d.water,
            "plant": d.plant, "fuel": d.fuel, "operators": d.operators})
            })
            .collect();
        let utilities = json!({
            "mode": u.mode, "presence": round(u.presence, 2), "stress_end": round(u.stress, 3),
            "incident_pressure": round(s.evacuation.pressure, 3), "grid_down_day": day(u.grid_down_tick),
            "water_fail_day": day(u.water_fail_tick), "water_back": u.water_back, "plant": u.plant,
            "operators": u.operators.data, "faults": u.faults, "repairs": u.repairs, "deliveries": u.deliveries,
            "daily": daily,
        });
        let v = json!({
            "county": s.world.name, "seed": s.seed, "tick_minutes": s.dt_min, "start_hour": s.start_min / 60.0,
            "snapshot_every": self.every, "ticks_per_day": s.ticks_per_day, "frame_format": 2, "sound_kinds": sounds,
            "engine": "rust", "population": h.n, "living": c.healthy, "zombies": c.undead, "infected": c.infected,
            "dead": h.mode.data.iter().filter(|&&m| m == M_DEAD).count(), "escaped": c.gone,
            "escaped_healthy": out(&|p| h.alive.data[p] && !h.infected.data[p]),
            "escaped_infected": out(&|p| h.alive.data[p] && h.infected.data[p]),
            "turned_outside": out(&|p| !h.alive.data[p]),
            "returned": s.evacuation.returned.0.len(), "outside_incidents": s.evacuation.incidents,
            "counters": dict(&s.counters.0), "curve": s.curve.iter().map(curve).collect::<Vec<_>>(),
            "patient_zero": s.patient_zero, "power_fail_day": day(u.grid_down_tick), "water_fail_day": day(u.water_fail_tick),
            "utilities": utilities,
            "alert": (s.alert_tick >= 0).then(|| {
                let m = self.clock.minute(s.alert_tick) as i64;
                format!("day {} {:02}:{:02}", m / 1440, m % 1440 / 60, m % 60)
            }),
            "strain": s.strain.as_ref().map(|x| json!({
                "virulence": x.virulence, "z": dict(&x.z.0), "values": dict(&x.values.0)})),
        });
        match v {
            Value::Object(m) => m,
            _ => unreachable!(),
        }
    }
}

fn curve(c: &SimCurveItem) -> Value {
    json!({
        "day": c.day, "tick": c.tick, "living": c.living, "infected": c.infected, "dead": c.dead,
        "escaped": c.escaped, "escaped_healthy": c.escaped_healthy, "escaped_infected": c.escaped_infected,
        "turned_outside": c.turned_outside, "returned": c.returned, "outside_incidents": c.outside_incidents,
        "zombies": c.zombies, "groups": c.groups, "enclaves": c.enclaves, "aware": c.aware,
    })
}

fn world_npz(s: &Sim) -> Done<Vec<u8>> {
    let w = &s.world;
    let grid = |name: &str, data| Item { name: name.into(), data, shape: vec![w.ny as usize, w.nx as usize] };
    let mut v = vec![
        grid("water", Array::B1(&w.water.data)),
        grid("deep", Array::B1(&w.deep.data)),
        Item::list("node_x", Array::F32(&w.node_x.data)),
        Item::list("node_y", Array::F32(&w.node_y.data)),
        Item::list("e_u", Array::I32(&w.e_u.data)),
        Item::list("e_v", Array::I32(&w.e_v.data)),
        Item::list("e_len", Array::F32(&w.e_len.data)),
        Item::list("e_class", Array::I8(&w.e_class.data)),
        Item::list("e_lanes", Array::I8(&w.e_lanes.data)),
        Item::list("e_speed", Array::F32(&w.e_speed.data)),
        Item::list("e_bridge", Array::B1(&w.e_bridge.data)),
    ];
    macro_rules! of_buildings {
        ($($kind:ident: $($name:ident)*;)*) => {
            $($(v.push(Item::list(
                format!("b_{}", stringify!($name).trim_start_matches("r#")),
                Array::$kind(&w.b.$name.data),
            ));)*)*
        };
    }
    of_buildings! {
        I8: r#type floors generator radio boats dogs;
        I16: town guns hens;
        I32: cap node parent child;
        F32: x y hp hold food water meds chronic ammo fuel crop gen_fuel;
        B1: well stove combine fenced floodlight island lakeside core;
    }
    let elev: Vec<i16> =
        w.elev.iter().flat_map(|e| &e.data).map(|&m| (f64::from(m) * 10.0).round_ties_even() as i16).collect();
    if w.elev.is_some() {
        v.push(grid("elev_dm", Array::I16(&elev)));
    }
    for (name, of) in w.foot.iter().flat_map(|f| &f.0) {
        let (data, shape) = match of {
            WorldFootValUnion::V0(a) => (Array::F32(&a.data), a.shape.to_vec()),
            WorldFootValUnion::V1(a) => (Array::B1(&a.data), a.shape.to_vec()),
            WorldFootValUnion::V2(a) => (Array::I32(&a.data), a.shape.to_vec()),
        };
        v.push(Item { name: format!("foot_{name}"), data, shape });
    }
    npz::write(&v).map_err(|e| e.to_string())
}

fn world_json(s: &Sim) -> Value {
    let w = &s.world;
    let some = |m: Value| match m {
        Value::Object(m) => Value::Object(m.into_iter().filter(|x| !x.1.is_null()).collect()),
        v => v,
    };
    let mut out = json!({
        "name": w.name, "seat": w.seat, "width": w.width, "height": w.height,
        "water_cell": match w.water_cell { WorldWaterCellUnion::V0(m) => m as f64, WorldWaterCellUnion::V1(m) => m },
        "exits": w.exits.iter()
            .map(|e| some(json!({"node": e.node, "name": e.name, "minor": e.minor, "cls": e.cls}))).collect::<Vec<_>>(),
        "towns": w.towns.iter().map(|t| some(json!({
            "name": t.name, "x": t.x, "y": t.y, "pop": t.pop, "seat": t.seat, "r": t.r, "hamlet": t.hamlet,
        }))).collect::<Vec<_>>(),
        "pois": dict(&w.pois.0), "b_names": dict(&w.b_names.0),
        "lake": some(json!({"name": w.lake.name, "x": w.lake.x, "y": w.lake.y,
                            "island_x": w.lake.island_x, "island_y": w.lake.island_y})),
        "river_name": w.river_name, "attribution": w.attribution.as_deref().unwrap_or(""), "evac_exit": w.evac_exit,
    });
    if let Some(p) = &w.projection {
        out["projection"] = dict(&p.0);
    }
    out
}

fn skills(s: &Sim, p: usize) -> Value {
    let h = &s.H;
    let of = [
        &h.nerve,
        &h.fitness,
        &h.firearm,
        &h.melee,
        &h.medical,
        &h.driving,
        &h.farming,
        &h.mechanic,
        &h.leadership,
        &h.survival,
    ];
    dict(&SKILLS.iter().zip(of).map(|(k, v)| (k, round(v.data[p].into(), 1))).collect::<Vec<_>>())
}

/// Everyone as they were at the start, one to a line (`Sim._write_people`).
fn people(run: &Run) -> Done<String> {
    let s = run.sim();
    let h = &s.H;
    let cfg = |k: &str| run.cfg.f(&format!("humans.carry.{k}")).map_err(|e| e.to_string());
    let (base, more, most) = (cfg("base_frac")?, cfg("frac_per_strength")?, cfg("max_kg")?);
    let mut out = String::new();
    for p in 0..h.n as usize {
        let (kg, strong) = (f64::from(h.weight.data[p]), f64::from(h.strength.data[p]));
        let well = (1.0 - f64::from(h.injury.data[p]) / 10.0).max(0.2);
        let trait_of = |v: f32| round(v.into(), 2);
        let v = json!({
            "id": p, "name": format!("{} {}", h.first[p], h.last[p]), "age": h.age.data[p], "male": h.male.data[p],
            "job": JOBS[h.job.data[p] as usize], "hh": h.hh.data[p], "home": h.home.data[p], "work": h.work.data[p],
            "stats": skills(s, p), "weight": kg.round(), "strength": round(strong, 1),
            "carry": round((kg * (base + more * strong) * well).min(most), 1),
            "traits": {"compassion": trait_of(h.compassion.data[p]), "sociability": trait_of(h.sociability.data[p]),
                       "trust_rate": trait_of(h.trust_rate.data[p]), "independence": trait_of(h.independence.data[p]),
                       "violence": trait_of(h.violence.data[p]), "attachment": trait_of(h.attachment.data[p])},
        });
        out += &v.to_string();
        out.push('\n');
    }
    Ok(out)
}

/// What became of everyone something happened to (`Sim._write_lives`).
fn lives(s: &Sim) -> String {
    let h = &s.H;
    let mut out = String::new();
    for p in 0..h.n as usize {
        let away = h.mode.data[p] == M_ESCAPED;
        let alive = h.alive.data[p];
        if !h.aware.data[p] && alive && !away {
            continue;
        }
        let end = match () {
            _ if !alive => h.death_tick.data[p].into(),
            _ if away => h.escaped_tick.data[p].into(),
            _ => s.tick,
        };
        let fate = match (alive, h.infected.data[p]) {
            (false, _) => "turned outside",
            (_, true) => "escaped infected",
            _ => "escaped healthy",
        };
        let first = &h.stats0.data[p * SKILLS.len()..(p + 1) * SKILLS.len()];
        let mut seen: Vec<&str> = h
            .visited
            .0
            .iter()
            .filter(|x| x.0 == p as i64)
            .flat_map(|x| &x.1 .0)
            .map(|&t| sim_core::history::facts::building_kind(t))
            .collect();
        seen.sort_unstable();
        let v = json!({
            "id": p, "name": format!("{} {}", h.first[p], h.last[p]), "age": h.age.data[p],
            "job": JOBS[h.job.data[p] as usize], "alive": alive && !away, "escaped": away,
            "outside_fate": away.then_some(fate), "death": DEATHS[h.death.data[p] as usize], "end_tick": end,
            "days": round(end as f64 / s.ticks_per_day as f64, 2),
            "stats0": dict(&SKILLS.iter().zip(first).map(|(k, &v)| (k, round(v.into(), 1))).collect::<Vec<_>>()),
            "stats1": skills(s, p), "kills": h.kills.data[p], "saves": h.saves.data[p],
            "near_miss": h.near_miss.data[p], "against_odds": h.against_odds.data[p], "decisions": h.decisions.data[p],
            "dist_km": round(f64::from(h.dist.data[p]) / 1000.0, 1),
            "max_trust_drop": round(h.max_trust_drop.data[p].into(), 1), "visited": seen, "group": h.group.data[p],
            "home": h.home.data[p], "end_x": h.x.data[p].round(), "end_y": h.y.data[p].round(),
            "knows_sound_rule": h.knows_sound_rule.data[p], "infected": h.infected.data[p],
        });
        out += &v.to_string();
        out.push('\n');
    }
    out
}

/// The grid and every time a part of it was down (`Utilities.power_json`).
fn power(s: &Sim) -> Value {
    let u = &s.util;
    let plain = |x: &Option<Cause>| match x {
        None => Value::Null,
        Some(Cause::V0(n)) => json!(n),
        Some(Cause::V1(s)) => json!(s),
    };
    let mut outages: Vec<Value> = u.outages.iter().map(|o| o.iter().map(plain).collect()).collect();
    outages.extend(u._open.0.iter().map(|(f, (t, why))| json!([f, t, null, why])));
    json!({"cell": u.cell, "nxc": u.nxc, "keys": u.keys.data, "outages": outages, "grid_down_tick": u.grid_down_tick,
           "water_off": u.water_off, "plant": u.plant})
}

/// What `zsim run --export` does beside the run.
pub struct Beside {
    out: Export,
    /// From the moment frames are wanted; without them there is nothing to look out for.
    eyes: Option<Observer>,
    lines: i64,
    ticks: i64,
}

impl Beside {
    /// `run`: at its start. `ticks`: how many it is to be played.
    pub fn new(dir: &Path, run: &Run, frames: (i64, i64), ticks: i64) -> Done<Beside> {
        if run.sim().tick != 0 {
            return Err(
                "only a run watched from its start can be exported as it is played; `zsim export` has the past of any"
                    .into(),
            );
        }
        let mut out = Export::begin(dir, run, frames)?;
        run.snap.meta.events.iter().for_each(|l| out.line(l.clone()));
        let mut b = Beside { eyes: None, out, lines: run.sim().log.n, ticks };
        b.open_eyes(run);
        b.out.progress(run, ticks, true)?;
        Ok(b)
    }

    /// The first frame wanted is of the next tick or a later one: watch from here on.
    fn open_eyes(&mut self, run: &Run) {
        if self.eyes.is_none() && self.out.every > 0 && run.sim().tick >= self.out.from {
            self.eyes = Some(Observer::new(run, self.out.lens()));
        }
    }

    /// After each tick, before the run is saved.
    pub fn after_tick(&mut self, run: &Run) -> Done {
        let held = &run.snap.meta.events;
        let n = (run.sim().log.n - std::mem::replace(&mut self.lines, run.sim().log.n)) as usize;
        held[held.len() - n..].iter().for_each(|l| self.out.line(l.clone()));
        let tick = run.sim().tick;
        if let Some(eyes) = &mut self.eyes {
            eyes.note(run);
            if self.out.wants(tick) {
                if self.out.wants_whole(tick) {
                    eyes.afresh();
                }
                self.out.frame(&eyes.look(run))?;
            }
        }
        self.open_eyes(run);
        if self.out.clock.hour(tick) != self.out.clock.hour(tick - 1) {
            self.out.show(run, self.ticks)?;
        }
        Ok(())
    }

    pub fn finish(self, run: &Run) -> Done {
        self.out.finish(run)
    }
}

/// `zsim export DIR OUT [--save SEQ] [--frames N] [--from TICK] [--again]`: the run in DIR, up to
/// a save (the latest), as a folder the Python viewer and story tools open. Frames every N ticks
/// (1), from tick `--from`; `--frames 0`: none. They are drawn from what was recorded, where
/// people outdoors are known to 10 m and the undead to 50. `--again` plays the run once more from
/// its start instead, for everything there is to see, and checks that it comes to the same.
pub fn cmd_export(args: &[String]) -> Result<u8, String> {
    let (mut dirs, mut seq, mut every, mut from, mut again) = (vec![], None, 1, 0, false);
    let mut a = args.iter();
    while let Some(x) = a.next() {
        let mut int = || {
            a.next()
                .and_then(|v| v.parse::<i64>().ok())
                .filter(|v| *v >= 0)
                .ok_or(format!("export: {x} needs a number"))
        };
        match x.as_str() {
            "--save" => seq = Some(int()? as u64),
            "--frames" => every = int()?,
            "--from" => from = int()?,
            "--again" => again = true,
            s if s.starts_with('-') => return Err(format!("export: unknown argument {s:?}")),
            s => dirs.push(Path::new(s)),
        }
    }
    let [dir, to] = dirs[..] else {
        return Err("usage: export DIR OUT [--save SEQ] [--frames N] [--from TICK] [--again]".into());
    };
    let say = |e: SaveError| e.to_string();
    let t0 = Instant::now();
    let mut store = Store::open_read_only(dir).map_err(say)?;
    let start = store.restore_start().map_err(say)?.run;
    let end = match seq {
        Some(s) => store.restore(s),
        None => store.restore_latest(),
    }
    .map_err(say)?;
    let ck = end.from.ok_or(format!("{}: the run has no save yet", dir.display()))?;
    let mut end = end.run;
    let mut n = 0;
    let mut drawn = json!("the record");
    if again {
        let mut run = start;
        let mut b = Beside::new(to, &run, (every, from), ck.tick)?;
        while run.sim().tick < ck.tick {
            run.run_ticks(1, "day").map_err(|e| e.to_string())?;
            b.after_tick(&run)?;
            run.snap.meta.events.clear();
        }
        // (the log is not part of what a save's state is, and this run's was let go)
        let same = save::digest(run.snapshot()).map_err(|e| e.to_string())? == {
            end.snap.meta.events.clear();
            save::digest(end.snapshot()).map_err(|e| e.to_string())?
        };
        n = b.out.count;
        b.finish(&run)?;
        if !same {
            return Err(format!("played again, the run comes to something else than its save {}: it was made by another engine, or with a changed one", ck.seq));
        }
        drawn = json!("the run, played again");
    } else {
        let mut out = Export::begin(to, &start, (every, from))?;
        drop(start);
        let h = Arc::new(store.history(&ck).map_err(say)?);
        let mut lines = store.log(&ck, i64::MIN, i64::MAX).map_err(say)?.into_iter().peekable();
        let mut p = Player::new(h.clone(), Lens { corners: false, sounds: None, ..out.lens() }).map_err(say)?;
        for t in 1..=ck.tick {
            // (what the clock of midnight says is of the tick before it)
            while lines.peek().and_then(|l| tick_of(l)).is_some_and(|at| at < t) {
                lines.next().into_iter().for_each(|l| out.line(l));
            }
            if !out.wants(t) {
                continue;
            }
            let u = if out.wants_whole(t) { p.seek(t) } else { p.step(t - p.tick()) }.map_err(say)?;
            out.frame(&u)?;
        }
        lines.for_each(|l| out.line(l));
        n += out.count;
        out.finish(&end)?;
        if let Some((_, e)) = h.lost().first() {
            return Err(format!("exported, but part of the past is missing: {e}"));
        }
    }
    let bytes = |d: &Path| -> u64 {
        fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| f.metadata().ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum()
    };
    println!(
        "{}",
        json!({
            "ticks": ck.tick, "save": ck.seq, "frames": n, "drawn_from": drawn, "s": t0.elapsed().as_secs_f64(),
            "bytes": bytes(to) + bytes(&to.join("frames")), "frame_bytes": bytes(&to.join("frames")),
            "peak_rss_mib": measure::peak_rss_mib(),
        })
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever wants no frames, or none yet, has nobody looking: nothing is gathered for them.
    #[test]
    fn nobody_looks_out_for_frames_that_are_not_wanted() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let config = root.join("configs/small.yaml");
        let (snap, native) = sim_core::start::from_config(&root, Some(&config), &[]).unwrap();
        let d = std::env::temp_dir().join(format!("zsim-beside-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (mut store, mut run) = Store::create(&d.join("run"), snap, native).unwrap();
        let mut none = Beside::new(&d.join("none"), &run, (0, 0), 60).unwrap();
        let mut late = Beside::new(&d.join("late"), &run, (12, 40), 60).unwrap();
        for t in 1..=60 {
            run.run_ticks(1, "day").unwrap();
            none.after_tick(&run).unwrap();
            late.after_tick(&run).unwrap();
            store.after_tick(&mut run).unwrap();
            assert!(none.eyes.is_none());
            assert_eq!(late.eyes.is_some(), t >= 40, "tick {t}");
        }
        assert_eq!((none.out.count, late.out.count), (0, 1)); // (the frame of tick 48)
                                                              // the log and how far it has got are written all the same
        none.finish(&run).unwrap();
        late.finish(&run).unwrap();
        let log = |x: &str| fs::read(d.join(x).join("events.jsonl.gz")).unwrap();
        assert!(log("none").len() > 1000 && log("none") == log("late"));
        let told: Value = serde_json::from_slice(&fs::read(d.join("none/progress.json")).unwrap()).unwrap();
        assert_eq!(told["tick"], 59);
        fs::remove_dir_all(&d).unwrap();
    }
}
