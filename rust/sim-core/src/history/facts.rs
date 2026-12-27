//! Who and what the history is about, as they were when the run began: names, families, homes, the
//! map. Read once from the run's start (`base.zsav`), a few columns of it.

use std::collections::HashMap;

use crate::error::Result;
use crate::pop::Rel;
use crate::state::codec::{decode_key, Cfg, Codec, Cols, Dict, Nd, Source};
use crate::state::generated::WorldTownsItem;
use crate::state::one;

const B_NAMES: [&str; 25] = [
    "house",
    "apartment block",
    "farm",
    "cabin",
    "grocery store",
    "store",
    "pharmacy",
    "gun shop",
    "hospital",
    "clinic",
    "school",
    "church",
    "office",
    "factory",
    "food depot",
    "sheriff's office",
    "fire station",
    "gas station",
    "restaurant",
    "radio station",
    "motel",
    "nursing home",
    "bunker",
    "shed",
    "boat dock",
];

/// What someone does for a living, by `sim.H.job`.
pub const JOBS: [&str; 22] = [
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
/// What someone died of, by `sim.H.death`.
pub const DEATHS: [&str; 9] = [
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

pub struct Facts {
    first: Vec<String>,
    last: Vec<String>,
    pub age: Vec<i16>,
    pub male: Vec<bool>,
    pub hh: Vec<i32>,
    pub home: Vec<i32>,
    pub work: Vec<i32>,
    /// By [`JOBS`].
    pub job: Vec<i8>,
    pub members: Vec<Vec<i64>>,
    /// Each one's family and housemates: who, and what they are to them.
    ties: HashMap<i64, Vec<(i64, &'static str)>>,
    pub b_type: Vec<i8>,
    pub b_x: Vec<f32>,
    pub b_y: Vec<f32>,
    b_names: HashMap<i64, String>,
    towns: Vec<WorldTownsItem>,
    pub width: f64,
    pub per_day: i64,
    pub tick_min: f64,
    /// Minutes past midnight at tick 0.
    pub start_min: f64,
    /// How the outbreak began is a riddle to whoever watches (`tick::origin::SURPRISE`).
    pub riddle: bool,
}

/// What `b` is to `a` and `a` to `b`, for a tie from `a` to `b`.
fn words(r: Rel) -> (&'static str, &'static str) {
    match r {
        Rel::Partner => ("partner", "partner"),
        Rel::Parent => ("child", "parent"),
        Rel::Guardian => ("ward", "guardian"),
        Rel::Grandparent => ("grandchild", "grandparent"),
        Rel::Sibling | Rel::HalfSibling | Rel::StepSibling => ("sibling", "sibling"),
        Rel::Housemate => ("housemate", "housemate"),
        Rel::NamedAfter => ("", ""),
    }
}

/// What a building of type `t` is called.
pub fn building_kind(t: i64) -> &'static str {
    usize::try_from(t).ok().and_then(|t| B_NAMES.get(t)).copied().unwrap_or("building")
}

impl Facts {
    pub fn read(src: &dyn Source) -> Result<Facts> {
        let mut c = Cols::new(src);
        fn get<T: Codec>(c: &mut Cols, name: &str) -> Result<T> {
            Ok(one(T::decode(c, name, 1)?))
        }
        fn of<T: Codec>(c: &mut Cols, p: &str, key: &str) -> Result<T> {
            Ok(one(decode_key::<T>(c, p, key, 1, false)?).expect("not optional"))
        }
        let first = get(&mut c, "sim.H.first")?;
        let last = get(&mut c, "sim.H.last")?;
        let mut ties: HashMap<i64, Vec<(i64, &'static str)>> = HashMap::new();
        type Ties = (Nd<i32, 1>, Nd<i32, 1>, Nd<i8, 1>);
        // (a start from Python has none, and then a household is all that is known of a family)
        if src.names().iter().any(|n| n.starts_with("sim.ties")) {
            let (a, b, rel): Ties = get(&mut c, "sim.ties")?;
            for ((&a, &b), &k) in a.data.iter().zip(&b.data).zip(&rel.data) {
                let Some(rel) = Rel::ALL.into_iter().find(|r| r.code() == k) else { continue };
                let (of_a, of_b) = words(rel);
                for (p, q, w) in [(a, b, of_a), (b, a, of_b)] {
                    let v = ties.entry(i64::from(p)).or_default();
                    // (a parent is a guardian too: the first word said, and the nearest, stands)
                    if !w.is_empty() && !v.iter().any(|x| x.0 == i64::from(q)) {
                        v.push((i64::from(q), w));
                    }
                }
            }
        }
        let names: Dict<i64, String> = get(&mut c, "sim.world.b_names")?;
        let cfg: Cfg = get(&mut c, "sim.cfg")?;
        let cfg: serde_json::Value = serde_json::from_str(&cfg.0).unwrap_or_default();
        Ok(Facts {
            first,
            last,
            age: get::<Nd<i16, 1>>(&mut c, "sim.H.age")?.data,
            male: get::<Nd<bool, 1>>(&mut c, "sim.H.male")?.data,
            hh: get::<Nd<i32, 1>>(&mut c, "sim.H.hh")?.data,
            home: get::<Nd<i32, 1>>(&mut c, "sim.H.home")?.data,
            work: get::<Nd<i32, 1>>(&mut c, "sim.H.work")?.data,
            job: get::<Nd<i8, 1>>(&mut c, "sim.H.job")?.data,
            members: get(&mut c, "sim.H.hh_members")?,
            ties,
            b_type: of::<Nd<i8, 1>>(&mut c, "sim.world.b", "type")?.data,
            b_x: of::<Nd<f32, 1>>(&mut c, "sim.world.b", "x")?.data,
            b_y: of::<Nd<f32, 1>>(&mut c, "sim.world.b", "y")?.data,
            b_names: names.0.into_iter().collect(),
            towns: get(&mut c, "sim.world.towns")?,
            width: get(&mut c, "sim.world.width")?,
            per_day: get(&mut c, "sim.ticks_per_day")?,
            tick_min: get(&mut c, "sim.dt_min")?,
            start_min: get(&mut c, "sim.start_min")?,
            riddle: cfg["run"]["origin"] == crate::tick::origin::SURPRISE,
        })
    }

    pub fn people(&self) -> usize {
        self.first.len()
    }

    pub fn person(&self, p: i64) -> String {
        let p = p as usize;
        match (self.first.get(p), self.last.get(p)) {
            (Some(a), Some(b)) => format!("{a} {b}"),
            _ => format!("person {p}"),
        }
    }

    /// Everyone of this name, first and last.
    pub fn named(&self, name: &str) -> Vec<i64> {
        let is = |p: &usize| {
            name.strip_prefix(self.first[*p].as_str()).and_then(|x| x.strip_prefix(' ')) == Some(&self.last[*p])
        };
        (0..self.people()).filter(is).map(|p| p as i64).collect()
    }

    /// The people `p` would look for: their household and their family elsewhere, and what each is
    /// to them.
    pub fn close_to(&self, p: i64) -> Vec<(i64, &'static str)> {
        let mut v = self.ties.get(&p).cloned().unwrap_or_default();
        for &m in self.hh.get(p as usize).and_then(|&h| self.members.get(h as usize)).into_iter().flatten() {
            if m != p && !v.iter().any(|x| x.0 == m) {
                v.push((m, "household"));
            }
        }
        v
    }

    /// "a house in Drane", or its own name.
    pub fn building(&self, b: i64) -> String {
        let k = b as usize;
        if let Some(n) = self.b_names.get(&b) {
            return n.clone();
        }
        let Some(&t) = self.b_type.get(k) else { return format!("building {b}") };
        let name = B_NAMES.get(t as usize).copied().unwrap_or("building");
        let place = self.place(f64::from(self.b_x[k]), f64::from(self.b_y[k]));
        let a = if name.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
        let within = if place.contains(" km ") { "" } else { "in " };
        format!("{a} {name} {within}{place}")
    }

    /// "Drane", or "4 km south of Drane".
    pub fn place(&self, x: f64, y: f64) -> String {
        let edge = |t: &&WorldTownsItem| (t.x - x).hypot(t.y - y) - t.r;
        let Some(t) = self.towns.iter().min_by(|a, b| edge(a).total_cmp(&edge(b))) else {
            return "the county".into();
        };
        if edge(&t) < 300.0 {
            return t.name.clone();
        }
        let ang = (y - t.y).atan2(x - t.x).to_degrees();
        let dirs = ["east", "northeast", "north", "northwest", "west", "southwest", "south", "southeast"];
        let dir = dirs[((ang + 22.5).rem_euclid(360.0) / 45.0).floor() as usize % 8];
        format!("{:.0} km {dir} of {}", (x - t.x).hypot(y - t.y) / 1000.0, t.name)
    }

    /// The towns: name, center and radius, m.
    pub fn towns(&self) -> impl Iterator<Item = (&str, f64, f64, f64)> {
        self.towns.iter().map(|t| (t.name.as_str(), t.x, t.y, t.r))
    }

    /// "day 3 14:05": the first evening is day 0.
    pub fn clock(&self, tick: i64) -> String {
        let m = (self.start_min + tick as f64 * self.tick_min) as i64;
        format!("day {} {:02}:{:02}", m.div_euclid(1440), m.rem_euclid(1440) / 60, m.rem_euclid(60))
    }
}
