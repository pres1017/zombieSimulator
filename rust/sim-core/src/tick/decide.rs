//! C4d: resident decisions (`Sim._decide`, `AI.decide`), after routines and before anyone
//! moves. Python's `zombiesim/ai.py` is the design reference, not the specification
//! (docs/rust-migration-priorities.md).
//!
//! C4d.1, the decision core: who decides this tick, the short cuts (immobile, locked away,
//! following, quiet, unchanged), the situation each resident sees, the options open to them, the
//! nerve cut and the weighted pick, the plan they keep through running and hiding (the `mind`
//! block), and when they think again; family and band groups (following, leaving, helping) and the
//! confused going up to one of the dead. The chosen action starts here; a trip is left pending
//! for the movement stage (target, destination and speed; no route), as routines leave theirs.
//!
//! C4d.2, people and crises: raids and enclaves (a raid leader on the road, a clearing party,
//! an enclave's own place), errands and scouts (food and water runs, `intents.py`), bites
//! (isolate, conceal, confess, and the bite thought to be only a bite), cars on the road (wait,
//! off-road, abandon; a new destination for a car under way), bunkers, lures, deputies at the
//! roadblocks and radio rescues. Movement, traffic and combat carry them out later.
//!
//! Leaving a building with the dead inside or pressing at the doors is a fight on the way out
//! (`encounter::exit_building`, `decide.door_*` counters): whoever comes through goes on.

use crate::tick::hash::HashMap;
use std::collections::{BTreeMap, BTreeSet};

use super::recovery;
use super::Ev;
use super::Run;
use crate::error::Result;
use crate::rng::Generator;
use crate::state::generated::{IntentsOfVal, IntentsOfValKeyUnion, Sim};

// modes
const M_INSIDE: i8 = 0;
const M_WALK: i8 = 1;
const M_VEHICLE: i8 = 2;
const M_ESCAPED: i8 = 3;
const M_DEAD: i8 = 4;
const Z_INSIDE: i8 = 5;

// buildings
const B_HOUSE: i8 = 0;
const B_APARTMENT: i8 = 1;
const B_FARMHOUSE: i8 = 2;
const B_CABIN: i8 = 3;
const B_PHARMACY: i8 = 6;
const B_GUNSHOP: i8 = 7;
const B_HOSPITAL: i8 = 8;
const B_CLINIC: i8 = 9;
const B_SHERIFF: i8 = 15;
const B_NURSING: i8 = 16;
const B_BUNKER: i8 = 22;
const B_SHED: i8 = 23;
const B_DOCK: i8 = 24;
pub(super) const RESIDENTIAL: [i8; 5] = [B_HOUSE, B_APARTMENT, B_FARMHOUSE, B_CABIN, B_NURSING];
const J_GUNSHOP: i8 = 13;
const V_PARKED: i8 = 0;
const V_MOVING: i8 = 1;
const V_STUCK: i8 = 2;
const V_OFFROAD: i8 = 3;
const V_ABANDONED: i8 = 4;
const V_PICKUP: i8 = 1;
const V_SEMI: i8 = 2;
pub(super) const J_DEPUTY: i8 = 5;

// actions
pub const A_STAY: i8 = 1;
pub const A_FORTIFY: i8 = 2;
pub const A_REUNITE: i8 = 3;
pub const A_EVACUATE: i8 = 4;
pub const A_FLEE: i8 = 5;
pub const A_FIGHT: i8 = 6;
pub const A_HIDE: i8 = 7;
pub const A_FREEZE: i8 = 8;
pub const A_SCAVENGE: i8 = 9;
pub const A_SEEK_MEDICAL: i8 = 10;
pub const A_SEEK_SAFE: i8 = 11;
pub const A_GO_RURAL: i8 = 12;
pub const A_HELP: i8 = 13;
pub const A_JOIN: i8 = 14;
pub const A_FORAGE: i8 = 15;
pub const A_LURE: i8 = 16;
pub const A_OFFROAD: i8 = 17;
pub const A_ABANDON_CAR: i8 = 18;
pub const A_WAIT_CAR: i8 = 19;
pub const A_ISOLATE: i8 = 20;
pub const A_CONCEAL: i8 = 21;
pub const A_CONFESS: i8 = 22;
pub const A_FOLLOW: i8 = 23;
pub const A_LEAVE_GROUP: i8 = 24;
pub const A_RAID: i8 = 25;
pub const A_BUNKER: i8 = 26;
pub const A_HARVEST: i8 = 28;
pub const A_GUARD: i8 = 29;
pub const A_RESCUE: i8 = 30;
pub const A_ERRAND: i8 = 31;
pub const A_APPROACH: i8 = 32;

const ON_THE_WAY: [i8; 7] = [A_SCAVENGE, A_SEEK_MEDICAL, A_SEEK_SAFE, A_GO_RURAL, A_JOIN, A_RESCUE, A_ERRAND];
/// How much a parent wants to go for a young child of theirs when they have an idea where the child is.
const FETCH: f64 = 9.0;
/// Setting out weighs so much less where the children of others wait and would have to come along.
const MINDING: f64 = 0.35;
const OUTDOOR_MOVES: [i8; 9] =
    [A_REUNITE, A_EVACUATE, A_SCAVENGE, A_SEEK_MEDICAL, A_SEEK_SAFE, A_GO_RURAL, A_JOIN, A_RESCUE, A_GUARD];
/// going to a place that another could do for
const OUT_FOR: [i8; 7] = [A_SCAVENGE, A_SEEK_MEDICAL, A_SEEK_SAFE, A_GO_RURAL, A_JOIN, A_RESCUE, A_ERRAND];
const REACTIVE: [i8; 8] = [A_FLEE, A_FIGHT, A_HIDE, A_FREEZE, A_LURE, A_HELP, A_BUNKER, A_APPROACH];

const SHAKEN_TICKS: i64 = 24;
/// out of the same building and no further apart than this: they came out together
const SAME_WAY_OUT_M: f64 = 60.0;
/// days in, whoever still has a place that holds and enough to eat stays there
const SETTLED_DAYS: f64 = 3.0;
/// days before a farm they left is where they think of going again
const LEFT_DAYS: i64 = 3;
/// at a roadblock: on the spot they were sent to, up to 20 m off each way
const POST_M: f64 = 40.0;
const MAX_PER_TICK: usize = 6000;

pub fn action_name(a: i8) -> &'static str {
    match a {
        0 => "routine",
        1 => "stay",
        2 => "fortify",
        3 => "reunite",
        4 => "evacuate",
        5 => "flee",
        6 => "fight",
        7 => "hide",
        8 => "freeze",
        9 => "scavenge",
        10 => "seek_medical",
        11 => "seek_safe",
        12 => "go_rural",
        13 => "help",
        14 => "join",
        15 => "forage",
        16 => "lure",
        17 => "offroad",
        18 => "abandon_car",
        19 => "wait_car",
        20 => "isolate",
        21 => "conceal",
        22 => "confess",
        23 => "follow",
        24 => "leave_group",
        25 => "raid",
        26 => "bunker",
        27 => "treat",
        28 => "harvest",
        29 => "guard",
        30 => "rescue",
        31 => "errand",
        32 => "approach",
        _ => "?",
    }
}

/// What one decision stage did.
#[derive(Default)]
pub(crate) struct Tally {
    due: u64,
    capped: u64,
    immobile: u64,
    isolated: u64,
    quiet: u64,
    sticky: u64,
    full: u64,
    full_now: u64,
    no_options: u64,
    armed: u64,
    changed: u64,
    on_the_way: u64,
    departed: u64,
    door_exits: u64,
    door_fights: u64,
    door_slipped: u64,
    door_deaths: u64,
    nowhere: u64,
    following: u64,
    helped: u64,
    left_group: u64,
    on_a_raid: u64,
    rerouted: u64,
    reroute_failed: u64,
    party_cannot_walk: u64,
    kept_here: u64,
    lost_them: u64,
    led_out: u64,
    party_back_in: u64,
    car_called_off: u64,
    errands: u64,
    on_an_errand: u64,
}

impl Tally {
    pub(crate) fn changes(&self) -> Vec<String> {
        let mut out = vec![];
        let mut put = |k: &str, v: u64| {
            if v > 0 {
                out.push(format!("decide.{k}: {v}"));
            }
        };
        put("due", self.due);
        put("over_cap", self.capped);
        put("immobile", self.immobile);
        put("isolated", self.isolated);
        put("quiet", self.quiet);
        put("sticky", self.sticky);
        put("full", self.full);
        put("full_now", self.full_now);
        put("no_options", self.no_options);
        put("armed", self.armed);
        put("changed", self.changed);
        put("on_the_way", self.on_the_way);
        put("departed", self.departed);
        put("door_exits", self.door_exits);
        put("door_fights", self.door_fights);
        put("door_slipped", self.door_slipped);
        put("door_deaths", self.door_deaths);
        put("nowhere_to_go", self.nowhere);
        put("following", self.following);
        put("helped", self.helped);
        put("left_group", self.left_group);
        put("on_a_raid", self.on_a_raid);
        put("rerouted", self.rerouted);
        put("reroute_failed", self.reroute_failed);
        put("party_cannot_walk", self.party_cannot_walk);
        put("kept_here", self.kept_here);
        put("lost_them", self.lost_them);
        put("led_out", self.led_out);
        put("party_back_in", self.party_back_in);
        put("car_called_off", self.car_called_off);
        put("errands", self.errands);
        put("on_an_errand", self.on_an_errand);
        out
    }
}

/// Where an option leads: nowhere in particular, a building, or a place looked up only if the
/// option wins (Python's lambda targets).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tgt {
    None,
    B(i32),
    Supplies { water: bool, meds: bool },
    Medical,
    Shelter,
    Rural,
    People,
}

impl Tgt {
    fn lazy(self) -> bool {
        !matches!(self, Tgt::None | Tgt::B(_))
    }
    /// The building, as Python's int target (-1 for none); a lazy target has none yet.
    fn b(self) -> i32 {
        match self {
            Tgt::B(b) => b,
            _ => -1,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Opt {
    a: i8,
    s: f64,
    req: f64,
    t: Tgt,
}

/// `ai.Ctx`
struct Ctx {
    b: i32,
    inside: bool,
    btype: i8,
    close: i64,
    near: i64,
    far: i64,
    z_bld: i64,
    z_floor: i64,
    pressure: i64,
    breached: bool,
    danger: f64,
    ne: f64,
    night: bool,
    food_days: f64,
    water_days: f64,
    water_ok: bool,
    vehicle: bool,
    people_here: i64,
    /// the group's leader (-1: in none), whether that is them, its size, and a quiet group
    gleader: i64,
    leader: bool,
    gsize: usize,
    gquiet: bool,
    /// in an enclave (`group.kind == "enclave"`), and the group's base building
    in_enclave: bool,
    gbase: i64,
    family_apart: bool,
    child_apart: bool,
    /// ...and there is a place where they would look for the child.
    child_lead: bool,
    home: i32,
    at_home: bool,
    days: f64,
    rural: bool,
}

/// What the stage reads over and over, built once per stage.
#[derive(Default)]
pub(crate) struct World {
    /// the dead inside, now, by (building, floor) and by building
    pub(super) zf: HashMap<(i32, i8), i64>,
    /// who has been found, and gains nothing by hiding
    found: super::mind::Found,
    /// `H.known` (places each resident has heard of) by person: an index into the saved dict
    pub(super) known_ix: HashMap<i64, usize>,
    pub(super) base_known: HashMap<i64, BTreeSet<i64>>,
    pub(super) safe_places: BTreeMap<i64, f64>,
    /// doors those asked about so far keep away from for now: person -> (building, until), taken
    /// from `sim._shun` when first asked (`World::doors`); none: they keep away from nowhere
    shun: HashMap<i64, Option<BTreeMap<i64, i64>>>,
    /// where each resident's doors are in `sim._shun`
    shun_ix: HashMap<i64, usize>,
    /// places whose food they lately had no room for (`sim._dry`): person -> (building, when)
    pub(super) dry: HashMap<i64, BTreeMap<i64, i64>>,
    pub(super) parked: HashMap<i32, Vec<usize>>,
    pub(super) medics: Vec<i32>,
    pub(super) farms: Vec<usize>,
    pub(super) night: bool,
    pub(super) tick: i64,
    pub(super) shelter_on: bool,
    pub(super) know_on: bool,
    pub(super) mind_on: bool,
    /// how a group is run (`rule.enabled`)
    pub(super) rule_on: bool,
    /// the road nodes' tree and `out_ptr`/`out_edges_sorted`, built when a car first goes
    /// off-road in a stage
    pub(super) roads: Option<(crate::geo::kdtree::KdTree, Vec<i64>, Vec<i64>)>,
    /// who each traveler tows (filtered by `actions.tow` when read)
    pub(super) towed: HashMap<usize, Vec<usize>>,
    pub(super) shrugged: BTreeSet<i64>,
    /// `social.trust.rows` by person (rows are only ever appended)
    pub(super) trust_ix: HashMap<i64, usize>,
    /// `social.groups` by id (rebuilt when a group forms or ends)
    pub(super) gix: HashMap<i64, usize>,
    /// who was inside each building when the stage began, by id (`Sim.people_in`, which drops
    /// anyone no longer there)
    pub(super) in_b: HashMap<i32, Vec<usize>>,
}

/// Places `p` found (or heard) had none of something (`sim.bare`): ((building, what), when). Read
/// where they are kept: a county that scavenges for weeks has a hundred thousand of these.
pub(super) fn bare_of(r: &Run, p: usize) -> Option<&[((i64, i64), i64)]> {
    let all = &r.snap.sim.bare.as_ref()?.0;
    all.binary_search_by_key(&(p as i64), |x| x.0).ok().map(|k| all[k].1 .0.as_slice())
}

pub(super) fn ftf(v: f32) -> f64 {
    f64::from(v)
}

pub(super) fn cell(r: &Run, x: f64, y: f64) -> usize {
    super::field::cell_of(&r.snap.sim.sound, x, y)
}

fn z_near(r: &Run, c: usize) -> i64 {
    super::z_near(&r.snap.sim).data[c] as i64
}

pub(super) fn z_far(r: &Run, c: usize) -> i64 {
    super::z_far(&r.snap.sim).data[c] as i64
}

pub(super) fn days_elapsed(r: &Run) -> f64 {
    r.snap.sim.tick as f64 / r.snap.sim.ticks_per_day as f64
}

pub(super) fn nerve_eff(r: &Run, i: usize) -> f64 {
    let h = &r.snap.sim.H;
    let nv = ftf(h.nerve.data[i]);
    (nv - ftf(h.fear.data[i]) * (1.0 - nv / 12.0)).max(0.0)
}

pub(super) fn has_water(r: &Run, b: usize) -> bool {
    let s = &r.snap.sim;
    let wb = &s.world.b;
    if wb.well.data[b] || wb.lakeside.data[b] || wb.island.data[b] || s.b_near_water.data[b] {
        return true;
    }
    if wb.town.data[b] >= 0 {
        return s.util.water_on;
    }
    s.util.b_power.data[b] && wb.r#type.data[b] != B_BUNKER && wb.r#type.data[b] != B_DOCK
}

pub(super) fn town_at(r: &Run, x: f64, y: f64) -> i64 {
    for (k, t) in r.snap.sim.world.towns.iter().enumerate() {
        if (x - t.x).hypot(y - t.y) < t.r {
            return k as i64;
        }
    }
    -1
}

impl World {
    pub(super) fn new(r: &Run) -> Result<Self> {
        let s = &r.snap.sim;
        let mut zf = HashMap::default();
        for k in 0..s.Z.n as usize {
            if s.Z.alive.data[k] && s.Z.b.data[k] >= 0 && s.Z.state.data[k] == Z_INSIDE {
                *zf.entry((s.Z.b.data[k], s.Z.floor.data[k])).or_insert(0) += 1;
            }
        }
        let set = |v: &crate::state::codec::Set<i64>| v.0.iter().copied().collect::<BTreeSet<i64>>();
        let base_known = s.social.base_known.0.iter().map(|(k, v)| (*k, set(v))).collect();
        let safe_places = s.social.safe_places.0.iter().map(|(k, v)| (*k, v.gate)).collect();
        let dmap = |d: &crate::state::codec::Dict<i64, crate::state::codec::Dict<i64, i64>>| {
            d.0.iter().map(|(k, v)| (*k, v.0.iter().copied().collect::<BTreeMap<i64, i64>>())).collect()
        };
        let mut parked: HashMap<i32, Vec<usize>> = HashMap::default();
        // `traffic.parked_at`, in the order vehicles were parked there (by vehicle id for a fresh
        // start, as Python builds it)
        for (b, vs) in &s.V.parked_at.0 {
            parked.insert(*b as i32, vs.iter().map(|&v| v as usize).collect());
        }
        let h = &s.H;
        let nb = s.world.b.x.data.len();
        let mut medics = vec![0i32; nb];
        for p in 0..h.n as usize {
            if h.alive.data[p]
                && h.mode.data[p] == M_INSIDE
                && h.b.data[p] >= 0
                && h.medical.data[p] >= 6.0
                && h.aware.data[p]
                && !h.asleep.data[p]
            {
                medics[h.b.data[p] as usize] += 1;
            }
        }
        let farms = (0..nb).filter(|&b| s.world.b.r#type.data[b] == B_FARMHOUSE).collect();
        Ok(World {
            zf,
            found: super::mind::Found::new(r),
            known_ix: s.H.known.0.iter().enumerate().map(|(k, (p, _))| (*p, k)).collect(),
            base_known,
            safe_places,
            shun: HashMap::default(),
            shun_ix: s._shun.0.iter().enumerate().map(|(k, x)| (x.0, k)).collect(),
            dry: dmap(&s._dry),
            parked,
            medics,
            farms,
            night: super::emit::is_night(r),
            tick: s.tick,
            shelter_on: s.shelter_on,
            know_on: r.cfg.b("know.enabled")?,
            mind_on: r.cfg.get("mind.enabled").and_then(serde_json::Value::as_bool).unwrap_or(false),
            rule_on: r.cfg.get("rule.enabled").and_then(serde_json::Value::as_bool).unwrap_or(false),
            roads: None,
            towed: {
                let mut m: HashMap<usize, Vec<usize>> = HashMap::default();
                for (f, &l) in s.actions.tow.data.iter().enumerate() {
                    if l >= 0 {
                        m.entry(l as usize).or_default().push(f);
                    }
                }
                m
            },
            shrugged: s.know.shrugged.0.iter().map(|(k, _)| *k).collect(),
            trust_ix: s.social.trust.rows.0.iter().enumerate().map(|(k, (p, _))| (*p, k)).collect(),
            gix: s.social.groups.0.iter().enumerate().map(|(k, (g, _))| (*g, k)).collect(),
            in_b: {
                let mut m: HashMap<i32, Vec<usize>> = HashMap::default();
                for p in 0..h.n as usize {
                    if h.alive.data[p] && h.b.data[p] >= 0 && h.mode.data[p] == M_INSIDE {
                        m.entry(h.b.data[p]).or_default().push(p);
                    }
                }
                m
            },
        })
    }

    /// The doors `i` keeps away from, to read or to change; `save_shun` puts them back.
    fn doors(&mut self, r: &Run, i: i64) -> &mut Option<BTreeMap<i64, i64>> {
        self.shun.entry(i).or_insert_with(|| {
            let all = &r.snap.sim._shun.0;
            // (someone may have been added or taken out since this began)
            let at = self.shun_ix.get(&i).and_then(|&k| all.get(k)).filter(|x| x.0 == i);
            at.or_else(|| all.iter().find(|x| x.0 == i)).map(|x| x.1 .0.iter().copied().collect())
        })
    }

    /// `i` keeps away from building `b` until `until`.
    pub(super) fn shut(&mut self, r: &Run, i: i64, b: i64, until: i64) {
        self.doors(r, i).get_or_insert_with(BTreeMap::new).insert(b, until);
    }

    /// The doors that were asked about or shut (`sim._shun`), with those that ran out pruned, back
    /// into the state. Nobody else's are touched: with thousands of them, copying all of them there
    /// and back several times a tick was a good part of a long run's time.
    pub(super) fn save_shun(&self, r: &mut Run) {
        let all = &mut r.snap.sim._shun.0;
        all.sort_by_key(|x| x.0);
        for (i, doors) in &self.shun {
            let doors = doors.as_ref().map(|d| crate::state::codec::Dict(d.iter().map(|(b, t)| (*b, *t)).collect()));
            match (all.binary_search_by_key(i, |x| x.0), doors) {
                (Ok(k), Some(d)) => all[k].1 = d,
                (Ok(k), None) => {
                    all.remove(k);
                }
                (Err(k), Some(d)) => all.insert(k, (*i, d)),
                (Err(_), None) => {}
            }
        }
    }

    pub(super) fn known<'a>(&self, r: &'a Run, i: usize) -> &'a [i64] {
        self.known_ix.get(&(i as i64)).map_or(&[], |&k| r.snap.sim.H.known.0[k].1 .0.as_slice())
    }

    pub(super) fn people_in(&self, b: i32) -> Vec<usize> {
        self.in_b.get(&b).cloned().unwrap_or_default()
    }

    /// `Sim.people_in(b)` as it stands now (rare callers: a scan)
    pub(super) fn people_in_now(&self, r: &Run, b: i32) -> Vec<usize> {
        let h = &r.snap.sim.H;
        (0..h.n as usize).filter(|&p| h.alive.data[p] && h.b.data[p] == b && h.mode.data[p] == M_INSIDE).collect()
    }

    fn on_floor(&self, b: i32, floor: i8) -> i64 {
        self.zf.get(&(b, floor)).copied().unwrap_or(0)
    }

    /// `Sim.refused_for`: the doors `i` keeps away from for now (expired ones pruned, as Python
    /// prunes them when it asks).
    pub(super) fn refused(&mut self, r: &Run, i: usize) -> BTreeSet<i64> {
        let tick = self.tick;
        let doors = self.doors(r, i as i64);
        let Some(m) = doors else { return BTreeSet::new() };
        m.retain(|_, t| *t > tick);
        let out = m.keys().copied().collect();
        if m.is_empty() {
            *doors = None;
        }
        out
    }

    fn known_places(&self, r: &Run, i: usize) -> BTreeSet<i64> {
        let h = &r.snap.sim.H;
        let town = i64::from(r.snap.sim.world.b.town.data[h.home.data[i] as usize]);
        let mut out = self.base_known.get(&town).cloned().unwrap_or_default();
        out.insert(i64::from(h.home.data[i]));
        if h.work.data[i] >= 0 {
            out.insert(i64::from(h.work.data[i]));
        }
        out.extend(self.known(r, i).iter().copied());
        out
    }

    /// `traffic.parked_vehicle`: a usable car parked at `b`, the household's own first.
    fn parked_vehicle(&self, r: &Run, b: i32, p: usize) -> Option<usize> {
        let v = &r.snap.sim.V;
        let mut best = None;
        for &k in self.parked.get(&b).map(Vec::as_slice).unwrap_or(&[]) {
            if v.state.data[k] != V_PARKED || v.fuel.data[k] < 2.0 {
                continue;
            }
            if v.hh.data[k] == r.snap.sim.H.hh.data[p] || v.owner.data[k] == p as i32 {
                return Some(k);
            }
            if best.is_none() {
                best = Some(k);
            }
        }
        best
    }
}

/// The stage: everyone due decides, urgent first under load, in id order.
pub(crate) fn decide_stage(r: &mut Run, g: &mut Generator) -> Result<Tally> {
    let mut t = Tally::default();
    super::perceive::kin_ready(r);
    recovery::interrupted(r);
    let tick = r.snap.sim.tick;
    let ids: Vec<usize> = {
        let h = &r.snap.sim.H;
        // whoever has their back to a broken door stays there till their time is up (`hold_door`)
        let holding: Vec<(i64, i64)> = r.snap.sim.door_holders.0.iter().map(|(b, x)| (*b, x.0)).collect();
        let due = |p: usize| {
            h.alive.data[p]
                && !holding.contains(&(i64::from(h.b.data[p]), p as i64))
                && !recovery::ordinary(&r.snap.sim, p)
                && !h.dependent.data[p]
                && h.mode.data[p] != M_ESCAPED
                && (h.decide_now.data[p] || (i64::from(h.next_decide.data[p]) <= tick && !h.asleep.data[p]))
                && !(h.moving.data[p] && !h.decide_now.data[p] && h.mode.data[p] == M_WALK)
        };
        let all: Vec<usize> = (0..h.n as usize).filter(|&p| due(p)).collect();
        t.due = all.len() as u64;
        if all.len() > MAX_PER_TICK {
            let urgent: Vec<usize> = all.iter().copied().filter(|&p| h.decide_now.data[p]).collect();
            let room = MAX_PER_TICK.saturating_sub(urgent.len());
            // whoever has waited longest first: under a long rush nobody waits for ever
            let mut rest: Vec<usize> = all.iter().copied().filter(|&p| !h.decide_now.data[p]).collect();
            rest.sort_by_key(|&p| h.next_decide.data[p]);
            let mut ids = urgent;
            ids.extend(rest.into_iter().take(room));
            t.capped = (all.len() - ids.len()) as u64;
            ids
        } else {
            all
        }
    };
    // most ticks nobody is due but the immobile (who only wait): no need to read the world
    let full = {
        let s = &r.snap.sim;
        ids.iter().any(|&i| s.H.mobile.data[i] && !(s.actions.isolated.data[i] && s.H.mode.data[i] == M_INSIDE))
    };
    if !full {
        for i in ids {
            let s = &mut r.snap.sim;
            if !s.H.alive.data[i] || s.H.mode.data[i] == M_DEAD || s.H.dependent.data[i] {
                continue;
            }
            if !s.H.mobile.data[i] {
                s.H.next_decide.data[i] = (tick + 48) as i32;
                t.immobile += 1;
            } else {
                s.H.decide_now.data[i] = false;
                s.H.next_decide.data[i] = (tick + 48) as i32;
                t.isolated += 1;
            }
        }
        return Ok(t);
    }
    let mut w = World::new(r)?;
    // cars a routine driver or passenger already took this tick stay parked until movement pulls
    // them out: nobody else drives off in them
    {
        let h = &r.snap.sim.H;
        let taken: BTreeSet<usize> = (0..h.n as usize)
            .filter(|&p| h.alive.data[p] && h.moving.data[p] && h.rode.data[p] >= 0)
            .map(|p| h.rode.data[p] as usize)
            .collect();
        if !taken.is_empty() {
            for list in w.parked.values_mut() {
                list.retain(|k| !taken.contains(k));
            }
        }
    }
    let tow0 = r.snap.sim.actions.tow.data.clone();
    for i in ids {
        // (a child the others look to, whom someone has just taken by the hand, goes where they go
        // and thinks again there: they do not lead the others off somewhere else meanwhile)
        let tow = r.snap.sim.actions.tow.data[i];
        if tow >= 0
            && tow != tow0[i]
            && r.snap.sim.H.age.data[i] < 13
            && group_of(r, &w, i).is_some_and(|gr| gr.leader == i as i64)
        {
            r.snap.sim.H.decide_now.data[i] = false;
            continue;
        }
        if r.snap.sim.H.alive.data[i] {
            decide(r, &mut w, g, i, &mut t)?;
        }
    }
    w.save_shun(r);
    keep_parties_together(r, &w, &mut t);
    led_out(r, &mut w, &mut t)?;
    super::perceive::recount_occupancy(r);
    Ok(t)
}

/// A band's thanks, once each is out: whoever someone offered to lead out (`help`) trusts them
/// for it ("led us out") when both have actually left the building, together (one party, or in
/// sight of each other outside: someone who got out by themselves another way owes nothing), and
/// only then;
/// once (the band's party0 is who is still owed, saved with the band). Someone who died, left
/// the band or is no longer with the leader is owed nothing.
fn led_out(r: &mut Run, w: &mut World, t: &mut Tally) -> Result<()> {
    let mut paid = vec![];
    for (gid, grp) in &mut r.snap.sim.social.groups.0 {
        if grp.kind != "band" || grp.party0.is_empty() {
            continue;
        }
        let h = &r.snap.sim.H;
        let (l, base) = (grp.leader as usize, grp.base_b as i32);
        let out = |p: usize| h.alive.data[p] && h.b.data[p] != base;
        if !h.alive.data[l] || h.group.data[l] != *gid as i32 {
            grp.party0.clear();
            continue;
        }
        if !out(l) {
            continue;
        }
        for &v in &grp.party0 {
            let vu = v as usize;
            let near = f64::from((h.x.data[vu] - h.x.data[l]).hypot(h.y.data[vu] - h.y.data[l])) <= SAME_WAY_OUT_M;
            let together = r.snap.sim.actions.tow.data[vu] == l as i32
                || (h.b.data[vu] == h.b.data[l] && (h.b.data[l] >= 0 || near));
            if h.group.data[vu] == *gid as i32 && out(vu) && together {
                paid.push((v, l as i64));
            }
        }
        grp.party0.clear();
    }
    for (v, l) in paid {
        super::undead::trust_adjust(r, v, l, 1.5, "led us out")?;
        r.log(Ev::new("led_out").i("a", l).i("b", v));
        t.led_out += 1;
    }
    w.trust_ix = r.snap.sim.social.trust.rows.0.iter().enumerate().map(|(k, (p, _))| (*p, k)).collect();
    Ok(())
}

/// After everyone has decided: each party still travels as one. A leader who stopped in the
/// street calls off the car they were about to take; a leader who went back indoors brings
/// their party in with them (as movement does in Python); everyone towed shares the leader's
/// car or lack of one, and destination.
fn keep_parties_together(r: &mut Run, w: &World, t: &mut Tally) {
    let _ = w;
    let s = &r.snap.sim;
    let n = s.H.n as usize;
    let mut parties: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for p in 0..n {
        let l = s.actions.tow.data[p];
        if l >= 0 && s.H.alive.data[p] {
            parties.entry(l as usize).or_default().push(p);
        }
    }
    // someone on foot who is going nowhere has no car waiting for them
    let s = &mut r.snap.sim;
    for p in 0..n {
        let h = &mut s.H;
        if h.alive.data[p]
            && h.mode.data[p] == M_WALK
            && h.b.data[p] < 0
            && !h.moving.data[p]
            && h.rode.data[p] >= 0
            && s.actions.tow.data[p] < 0
            && !parties.contains_key(&p)
        {
            h.rode.data[p] = -1;
            t.car_called_off += 1;
        }
    }
    for (l, party) in parties {
        let s = &mut r.snap.sim;
        let (lb, lmode, lmove, lrode) = (s.H.b.data[l], s.H.mode.data[l], s.H.moving.data[l], s.H.rode.data[l]);
        if lb >= 0 && lmode == M_INSIDE {
            for &f in &party {
                let fl = s.H.floor.data[l];
                let (x, y) = (s.H.x.data[l], s.H.y.data[l]);
                let h = &mut s.H;
                h.b.data[f] = lb;
                h.mode.data[f] = M_INSIDE;
                h.floor.data[f] = fl;
                h.x.data[f] = x;
                h.y.data[f] = y;
                h.moving.data[f] = false;
                h.rode.data[f] = -1;
                h.target_b.data[f] = -1;
                s.actions.tow.data[f] = -1;
                s.actions.commute.data[f] = false;
                t.party_back_in += 1;
            }
            continue;
        }
        if lmode == M_WALK && !lmove && lrode >= 0 {
            s.H.rode.data[l] = -1;
            t.car_called_off += 1;
        }
        // (somebody who caught up with them may be one too many for it: then all go on foot, and the leader
        // thinks again)
        let v = usize::try_from(s.H.rode.data[l]).ok().filter(|_| lmode == M_WALK);
        if v.is_some_and(|v| party.len() >= super::routine::seats(s.V.kind.data[v])) {
            s.H.rode.data[l] = -1;
            s.H.decide_now.data[l] = true;
            t.car_called_off += 1;
        }
        let (lrode, tb, dx, dy) = (s.H.rode.data[l], s.H.target_b.data[l], s.H.dest_x.data[l], s.H.dest_y.data[l]);
        for &f in &party {
            let h = &mut s.H;
            h.rode.data[f] = lrode;
            h.target_b.data[f] = tb;
            h.dest_x.data[f] = dx;
            h.dest_y.data[f] = dy;
        }
    }
}

/// [`decide`] for the leader of a new group ([`super::parting`]).
pub(super) fn think(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, t: &mut Tally) -> Result<()> {
    decide(r, w, g, i, t)
}

/// `AI.decide` for one resident.
fn decide(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    {
        let h = &r.snap.sim.H;
        if !h.alive.data[i] || h.mode.data[i] == M_ESCAPED || h.mode.data[i] == M_DEAD || h.dependent.data[i] {
            return Ok(());
        }
    }
    if !r.snap.sim.H.mobile.data[i] {
        r.snap.sim.H.next_decide.data[i] = (tick + 48) as i32;
        t.immobile += 1;
        return Ok(());
    }
    if r.snap.sim.actions.isolated.data[i] && r.snap.sim.H.mode.data[i] == M_INSIDE {
        r.snap.sim.H.decide_now.data[i] = false;
        r.snap.sim.H.next_decide.data[i] = (tick + 48) as i32;
        t.isolated += 1;
        return Ok(());
    }
    // a raid leader on the road keeps going unless the dead are right there
    {
        let s = &r.snap.sim;
        let h = &s.H;
        if h.group.data[i] >= 0 && h.action.data[i] == A_RAID && s.threat.data[i] < 1.0 {
            let lead = group_of(r, w, i).is_some_and(|gr| {
                gr.kind == "raid" && gr.leader == i as i64 && (h.moving.data[i] || h.mode.data[i] == M_VEHICLE)
            });
            if lead {
                let h = &mut r.snap.sim.H;
                h.decide_now.data[i] = false;
                h.next_decide.data[i] = (tick + 12) as i32;
                t.on_a_raid += 1;
                return Ok(());
            }
        }
    }
    // someone fetching for others keeps going unless the dead are right there (intents steer
    // them); a scout stays on what they went out for, stopped or not
    if let Some(e) = r.snap.sim.intents.of.0.iter().find(|(k, _)| *k == i as i64).map(|x| &x.1) {
        let s = &r.snap.sim;
        let h = &s.H;
        let calm = s.threat.data[i] < 1.0;
        let next = if calm && (h.moving.data[i] || h.mode.data[i] == M_VEHICLE) {
            Some(12)
        } else if calm && e.walk {
            Some(6)
        } else {
            None
        };
        if let Some(k) = next {
            let h = &mut r.snap.sim.H;
            h.decide_now.data[i] = false;
            h.next_decide.data[i] = (tick + k) as i32;
            t.on_an_errand += 1;
            return Ok(());
        }
    }
    // a follower out in the street whom nobody leads goes where their people are (Python has them
    // "follow" where they stand, for days); with no idea where that is, they are on their own
    if stray(r, w, i) && whereabouts(r, w, i).is_none() {
        leave_group(r, w, i, false, "lost them")?;
        t.lost_them += 1;
    }
    // the danger is past and their own home is safe: a grown follower of someone else's takes
    // their leave and goes home (their own family goes together, where its leader goes)
    if recovery::should_go_home(r, i) && r.snap.sim.H.age.data[i] >= 18 {
        let hh = &r.snap.sim.H.hh.data;
        let other = |l: i64| l != i as i64 && hh[l as usize] != hh[i];
        if group_of(r, w, i).is_some_and(|gr| gr.kind != "raid" && other(gr.leader)) {
            leave_group(r, w, i, false, "went home")?;
        }
    }
    if super::apart::stays_put(r, w, i) {
        let h = &mut r.snap.sim.H;
        h.decide_now.data[i] = false;
        h.next_decide.data[i] = (tick + 12) as i32;
        return Ok(());
    }
    // a parent among other people goes for a child of theirs who is somewhere else
    super::apart::think(r, i);
    let lead = super::apart::has_a_lead(r, i);
    if lead && r.snap.sim.threat.data[i] < 0.5 && r.snap.sim.H.mode.data[i] == M_INSIDE {
        let hh = &r.snap.sim.H.hh.data;
        if group_of(r, w, i).is_some_and(|gr| {
            gr.kind != "raid" && gr.leader >= 0 && gr.leader != i as i64 && hh[gr.leader as usize] != hh[i]
        }) {
            leave_group(r, w, i, false, "went for their child")?;
        }
    }
    // a follower with nothing threatening them just keeps following
    {
        let s = &r.snap.sim;
        let h = &s.H;
        let follows = h.action.data[i] == A_FOLLOW
            && s.threat.data[i] < 0.5
            && h.mode.data[i] != M_VEHICLE
            && !(h.infected.data[i] && h.knows_bitten.data[i])
            && h.thirst.data[i] < 0.75
            && h.hunger.data[i] < 2.0;
        if follows && group_of(r, w, i).is_some_and(|g| g.leader != i as i64) {
            let j = g.integers(0, 24)?;
            catch_up(r, w, g, i, t)?;
            let wait = if left_standing(r, i) { 12 } else { 96 + j };
            let h = &mut r.snap.sim.H;
            h.decide_now.data[i] = false;
            h.next_decide.data[i] = (tick + wait) as i32;
            t.following += 1;
            return Ok(());
        }
    }
    if !lead && quiet(r, w, g, i)? {
        let calm = r.cfg.i("humans.decide_interval_calm_ticks")?;
        let j = g.integers(0, 12)?;
        r.snap.sim.H.next_decide.data[i] = (tick + 2 * calm + j) as i32;
        t.quiet += 1;
        perf(r, "quiet");
        return Ok(());
    }
    let bucket = bucket(r, i);
    if !lead && sticky(r, g, i, bucket)? {
        let j = g.integers(0, 6)?;
        r.snap.sim.H.next_decide.data[i] = (tick + if bucket >= 2 { 12 } else { 24 } + j) as i32;
        t.sticky += 1;
        perf(r, "sticky");
        return Ok(());
    }
    let now = r.snap.sim.H.decide_now.data[i];
    if now {
        t.full_now += 1;
        perf(r, "full_now");
    } else {
        t.full += 1;
        perf(r, "full");
    }
    r.snap.sim.ai.last_b.data[i] = r.snap.sim.H.b.data[i];
    r.snap.sim.ai.last_bucket.data[i] = bucket as i8;
    arm(r, g, i, t)?;
    let c = context(r, w, i);
    let mut opts = options(r, w, &c, i)?;
    ease_off(r, &c, i, &mut opts);
    if c.inside && c.danger < 1.0 && !c.child_apart && opts.iter().any(|o| OUTDOOR_MOVES.contains(&o.a)) {
        // whoever is the last to stay with children who wait for their own people stays as long as they can
        let party = followers_here(r, w, i);
        if party.iter().any(|&k| super::apart::expects_own(r, i, c.b, k)) {
            opts.iter_mut().filter(|o| OUTDOOR_MOVES.contains(&o.a)).for_each(|o| o.s *= MINDING);
        }
    }
    if w.found.has(&r.snap.sim.H, i) {
        no_hiding(r, i, &mut opts);
    }
    if c.inside && opts.iter().any(|o| OUTDOOR_MOVES.contains(&o.a)) && kept_here(r, w, i).is_some() {
        // someone with them can't walk and there is no car for them all: nobody moves house. For
        // food or help one of them goes alone, and comes back.
        opts.retain(|o| !OUTDOOR_MOVES.contains(&o.a) || [A_SCAVENGE, A_SEEK_MEDICAL].contains(&o.a));
        t.kept_here += 1;
    }
    if c.inside {
        // someone is out getting it for them already
        let coming = |what: &str| {
            let of = &r.snap.sim.intents.of.0;
            of.iter().any(|(_, e)| e.base == i64::from(c.b) && e.what == what && e.r#for.contains(&(i as i64)))
        };
        opts.retain(|o| match o.t {
            Tgt::Supplies { water, meds: false } if o.a == A_SCAVENGE => !coming(if water { "water" } else { "food" }),
            _ => true,
        });
    }
    r.snap.sim.H.decide_now.data[i] = false;
    if opts.is_empty() {
        r.snap.sim.H.next_decide.data[i] = (tick + 6) as i32;
        t.no_options += 1;
        return Ok(());
    }
    let ne = c.ne;
    let (cur, cur_t) = (r.snap.sim.H.action.data[i], r.snap.sim.H.target_b.data[i]);
    let (inc, inc_t) = if w.mind_on { incumbent(r, &c, i, cur, cur_t) } else { (cur, cur_t) };
    let bonus = r.cfg.f("humans.commitment")?;
    for o in &mut opts {
        if o.a == inc && (o.t.lazy() || o.t.b() < 0 || o.t.b() == inc_t) {
            o.s *= bonus;
        }
    }
    // out on a clearing party: they came to fight, unless the crowd is far bigger than they
    // bargained for
    if let Some(gr) = group_of(r, w, i) {
        if gr.kind == "raid" && gr.mission == "clear" && c.close > 0 && c.close < 4 * (gr.members.len().max(1) as i64) {
            let h = &r.snap.sim.H;
            let fight = h.gun.data[i] > 0 && h.ammo.data[i] > 0 || h.melee.data[i] >= 4.0;
            for o in &mut opts {
                o.s *= match o.a {
                    A_FIGHT => 2.5,
                    A_FLEE => 0.5,
                    _ => 1.0,
                };
                if o.a == A_FIGHT {
                    o.req *= 0.7;
                }
            }
            if fight && !opts.iter().any(|o| o.a == A_FIGHT) {
                opts.push(Opt { a: A_FIGHT, s: 6.0, req: 3.5, t: Tgt::None });
            }
        }
    }
    let mut avail: Vec<Opt> = opts.iter().copied().filter(|o| o.req <= ne + 1e-6).collect();
    if avail.is_empty() {
        let m = opts.iter().copied().reduce(|a, b| if b.req < a.req { b } else { a }).unwrap();
        avail = vec![m];
    }
    let temp = r.cfg.f("humans.choice_temperature")?;
    let top_of = |v: &[Opt]| v.iter().copied().reduce(|a, b| if b.s > a.s { b } else { a }).unwrap();
    let mut top = top_of(&avail);
    let kept = if w.mind_on { keep(r, w, &c, i, &avail, inc, inc_t)? } else { None };
    let mut picked = None;
    if kept.is_none() {
        loop {
            let scores: Vec<f64> = avail.iter().map(|o| o.s).collect();
            let k = weighted_pick(g, &scores, temp);
            let mut o = avail[k];
            if o.t.lazy() {
                let b = resolve(r, w, g, i, o.t)?;
                if b < 0 {
                    // nowhere to go: this option was never really there
                    let gone = avail.remove(k);
                    opts.retain(|x| !same_opt(x, &gone));
                    if avail.is_empty() {
                        r.snap.sim.H.next_decide.data[i] = (tick + 12) as i32;
                        t.nowhere += 1;
                        return Ok(());
                    }
                    top = top_of(&avail);
                    continue;
                }
                o.t = Tgt::B(b);
                avail[k] = o;
            }
            picked = Some(o);
            break;
        }
    }
    let o = kept.or(picked).unwrap();
    let (a, s, tgt) = (o.a, o.s, o.t.b());
    let h = &mut r.snap.sim.H;
    h.decisions.data[i] += 1;
    let odd = s < 0.5 * top.s;
    if odd {
        h.against_odds.data[i] += 1;
    }
    let dropped: Vec<Opt> =
        opts.iter().copied().filter(|o| !avail.iter().any(|x| same_opt(x, o)) && o.s > top.s).collect();
    let at = if a == A_GUARD { r.snap.sim.ai.plan_t.data[i] } else { h.target_b.data[i] };
    let changed = a != h.action.data[i] || tgt != at;
    if changed {
        t.changed += 1;
    }
    let fright = fright(r, w, i, a, c.close > 0 && dropped.iter().any(|o| o.a == A_FLEE));
    if fright > 0 || r.snap.sim.fright.is_some() {
        let n = r.snap.sim.H.n as usize;
        let of = r.snap.sim.fright.get_or_insert_with(|| crate::state::codec::Nd { shape: [n], data: vec![0; n] });
        of.data[i] = fright;
    }
    log_decision(r, w, &c, i, a, tgt, odd, &avail, &dropped, changed)?;
    let h = &r.snap.sim.H;
    if fright == HELD && h.mode.data[i] == M_WALK && h.b.data[i] < 0 {
        stand(r, i, a);
    } else if a == cur
        && tgt == cur_t
        && tgt >= 0
        && ON_THE_WAY.contains(&a)
        && h.moving.data[i]
        && (h.mode.data[i] == M_WALK || h.mode.data[i] == M_VEHICLE)
    {
        t.on_the_way += 1;
        perf(r, "on_the_way");
    } else {
        start(r, w, g, i, a, tgt, t)?;
    }
    if w.mind_on {
        turned_back(r, w, &c, i, (cur, cur_t), (a, tgt));
        remember(r, w, &c, i, a, tgt)?;
        if cur == A_ERRAND && a == A_FOLLOW && c.danger >= 1.0 {
            // sent out, and back in to the others with the dead at the door: they wait for them to
            // move off, longer each time (they went in and out again every half hour, all day)
            scare(r, &c, i)?;
        }
    }
    next_time(r, g, &c, i, a)
}

/// One of the undead has them already: hiding, freezing and shutting themselves away have failed, and
/// plans (a doctor, a longer journey) can wait. They get out, or fight for it.
fn no_hiding(r: &Run, i: usize, opts: &mut Vec<Opt>) {
    let later = |a: i8| GOES_TO_GROUND.contains(&a) || !(REACTIVE.contains(&a) || a == A_FOLLOW || a == A_STAY);
    for o in opts.iter_mut().filter(|o| later(o.a)) {
        o.s *= SITS_BY;
    }
    let h = &r.snap.sim.H;
    if h.age.data[i] >= 13 && !opts.iter().any(|o| o.a == A_FIGHT) {
        opts.push(Opt { a: A_FIGHT, s: 4.0 * (0.5 + ftf(h.melee.data[i]) / 10.0), req: 0.0, t: Tgt::None });
    }
}

/// On the way back to ordinary life, with nothing of the dead about: no more moving on, digging in
/// or searching ruins. The shops bring food to a home (`needs::shopping`); only real want, or a
/// home that isn't safe, still sends them out.
fn ease_off(r: &Run, c: &Ctx, i: usize, opts: &mut Vec<Opt>) {
    let s = &r.snap.sim;
    if recovery::life(s, i) != recovery::EASING || c.danger > 0.0 || !c.inside {
        return;
    }
    let fed = s.H.hunger.data[i] <= 1.5 && s.H.thirst.data[i] <= 1.0 && s.supplies.level > 0.0;
    opts.retain(|o| match o.a {
        A_GO_RURAL | A_JOIN | A_EVACUATE | A_FORTIFY | A_HARVEST | A_FORAGE => false,
        A_SEEK_SAFE => o.t.b() == c.home || c.breached,
        A_SCAVENGE => !fed || matches!(o.t, Tgt::Supplies { meds: true, .. }),
        _ => true,
    });
}

fn same_opt(a: &Opt, b: &Opt) -> bool {
    a.a == b.a && a.s == b.s && a.req == b.req && a.t == b.t
}

fn perf(r: &mut Run, k: &str) {
    let p = &mut r.snap.sim.perf.0;
    match p.iter_mut().find(|(n, _)| n == k) {
        Some((_, v)) => *v += 1,
        None => p.push((k.to_string(), 1)),
    }
}

/// Fear holds them where they are, or they go on as they were and have not the nerve to run (`sim.fright`).
pub const HELD: i8 = 1;
const GOES_ON: i8 = 2;

/// Whether fear keeps `i` from running when they choose `a`: they freeze, or they stay with one of the undead by them
/// although to run was the better thing to do (`flee`), for want of nerve. In the street they stand where they are,
/// unless they are on their way in a car or somebody has them by the hand ([`by_the_hand`]).
fn fright(r: &mut Run, w: &World, i: usize, a: i8, flee: bool) -> i8 {
    let h = &r.snap.sim.H;
    if a != A_FREEZE && !(a == A_STAY && flee && h.fear.data[i] > 6.0) {
        return 0;
    }
    if h.mode.data[i] == M_WALK && (h.rode.data[i] >= 0 || by_the_hand(r, w, i)) {
        GOES_ON
    } else {
        HELD
    }
}

/// Whether somebody pulls `i` along who is too frightened to run: a small child is taken by whoever leads them, and
/// anybody by a grown-up of their own who walks with them.
fn by_the_hand(r: &mut Run, w: &World, i: usize) -> bool {
    super::perceive::kin_ready(r);
    let s = &r.snap.sim;
    let h = &s.H;
    let l = s.actions.tow.data[i];
    let top = if l >= 0 { l as usize } else { i };
    if !h.moving.data[top] {
        return false;
    }
    if l >= 0 && (h.dependent.data[i] || h.age.data[i] < 13) {
        return true;
    }
    let theirs = |q: usize| h.hh.data[q] == h.hh.data[i] || s.ties.is_some() && super::perceive::is_kin(r, i, q);
    let mut with = towed_by(r, w, top);
    with.push(top);
    with.into_iter().any(|q| q != i && h.age.data[q] >= 16 && h.mobile.data[q] && !h.dependent.data[q] && theirs(q))
}

/// How long ago fear last held `i` in the street, ticks.
fn since_held(s: &Sim, i: usize, tick: i64) -> i64 {
    let held = s.fright.as_ref().is_some_and(|f| f.data[i] == HELD) && s.H.mode.data[i] == M_WALK;
    if held {
        tick - i64::from(s.H.action_tick.data[i])
    } else {
        i64::MAX
    }
}

/// Too frightened to run, in the street: `i` stands there. Whoever led them goes on, and whoever they led stays with
/// them until somebody of their own takes them away.
fn stand(r: &mut Run, i: usize, a: i8) {
    let tick = r.snap.sim.tick;
    let s = &mut r.snap.sim;
    s.H.action_tick.data[i] = tick as i32;
    s.H.action.data[i] = a;
    s.H.target_b.data[i] = -1;
    s.H.moving.data[i] = false;
    s.actions.commute.data[i] = false;
    s.actions.tow.data[i] = -1;
    s.H.path.0.retain(|(q, _)| *q != i as i64);
}

/// `_weighted_pick`: one `rng.random()` draw against the cumulative weights, as `rng.choice`.
fn weighted_pick(g: &mut Generator, scores: &[f64], temp: f64) -> usize {
    let mx = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let inv = 1.0 / temp;
    let wts: Vec<f64> = scores.iter().map(|s| (s / mx).powf(inv)).collect();
    let tot: f64 = wts.iter().sum();
    let mut u = g.random();
    let mut acc = 0.0;
    let mut cdf = Vec::with_capacity(wts.len());
    for x in &wts {
        acc += x / tot;
        cdf.push(acc);
    }
    u *= *cdf.last().unwrap();
    cdf.iter().position(|&c| u < c).unwrap_or(cdf.len() - 1)
}

fn bucket(r: &Run, i: usize) -> i64 {
    let s = &r.snap.sim;
    if s.threat.data[i] > 0.0 {
        return 3;
    }
    let c = cell(r, ftf(s.H.x.data[i]), ftf(s.H.y.data[i]));
    if z_near(r, c) > 0 {
        2
    } else if z_far(r, c) > 0 {
        1
    } else {
        0
    }
}

/// Fed, watered, hurt nowhere, carrying on as before: no need to think it all through again.
fn calm_body(r: &Run, i: usize) -> bool {
    let h = &r.snap.sim.H;
    !(h.hunger.data[i] > 0.5 || h.thirst.data[i] > 0.5 || h.injury.data[i] > 1.5 || h.wound_inf.data[i])
}

/// `AI._sticky`
fn sticky(r: &Run, g: &mut Generator, i: usize, bucket: i64) -> Result<bool> {
    let s = &r.snap.sim;
    let h = &s.H;
    if h.decide_now.data[i] || h.mode.data[i] != M_INSIDE || bucket >= 3 {
        return Ok(false);
    }
    if s.ai.last_b.data[i] != h.b.data[i] || i64::from(s.ai.last_bucket.data[i]) != bucket {
        return Ok(false);
    }
    let a = h.action.data[i];
    if ![A_STAY, A_HIDE, A_FOLLOW, A_FORAGE, A_FORTIFY, A_ISOLATE, A_CONCEAL, A_BUNKER].contains(&a) {
        return Ok(false);
    }
    if !calm_body(r, i) {
        return Ok(false);
    }
    if h.infected.data[i] && h.knows_bitten.data[i] && !(a == A_ISOLATE || s.actions.concealed.data[i]) {
        return Ok(false);
    }
    Ok(g.random() < 0.6)
}

/// `AI._quiet`
fn quiet(r: &Run, w: &World, g: &mut Generator, i: usize) -> Result<bool> {
    let s = &r.snap.sim;
    let h = &s.H;
    if h.decide_now.data[i] || h.mode.data[i] != M_INSIDE || days_elapsed(r) < 2.5 || s.threat.data[i] > 0.0 {
        return Ok(false);
    }
    if !calm_body(r, i) || (h.infected.data[i] && h.knows_bitten.data[i]) {
        return Ok(false);
    }
    if ![A_STAY, A_FOLLOW, A_FORAGE].contains(&h.action.data[i]) {
        return Ok(false);
    }
    let b = h.b.data[i] as usize;
    let wb = &s.world.b;
    if z_far(r, cell(r, ftf(h.x.data[i]), ftf(h.y.data[i]))) > 0 || s.b_pressure.data[b] > 0 {
        return Ok(false);
    }
    let share = ftf(wb.food.data[b]) / f64::from(s.b_occ.data[b].max(1)) + ftf(h.food.data[i]);
    if share < 5.0 || !(has_water(r, b) || wb.water.data[b] > 3.0) {
        return Ok(false);
    }
    let _ = w;
    // every third time, think it through anyway (loneliness, rumours, the urge to move on)
    Ok(g.random() < 0.67)
}

/// `AI.context`
fn context(r: &Run, w: &World, i: usize) -> Ctx {
    let s = &r.snap.sim;
    let h = &s.H;
    let wb = &s.world.b;
    let b = h.b.data[i];
    let inside = b >= 0;
    let (x, y) = (ftf(h.x.data[i]), ftf(h.y.data[i]));
    let cl = cell(r, x, y);
    let mut close = s.z_cnt3.data[cl] as i64;
    let near = z_near(r, cl);
    let far = z_far(r, cl);
    let (mut z_bld, mut z_floor, mut pressure, mut breached) = (0, 0, 0, false);
    let mut btype = -1;
    if inside {
        let bu = b as usize;
        btype = wb.r#type.data[bu];
        z_bld = i64::from(s.z_in_b.data[bu]);
        z_floor = if z_bld > 0 { w.on_floor(b, h.floor.data[i]) } else { 0 };
        pressure = i64::from(s.b_pressure.data[bu]);
        if btype == B_BUNKER {
            pressure = 0;
            close = 0;
        } else {
            close = z_floor + if s.b_breached.data[bu] { close } else { 0 };
        }
        breached = s.b_breached.data[bu];
    }
    let danger =
        (close as f64 + near as f64 / 6.0 + far as f64 / 40.0 + pressure as f64 / 25.0 + z_bld as f64 / 4.0).min(4.0);
    let mut food_days = ftf(h.food.data[i]);
    let mut water_days = ftf(h.water.data[i]);
    let people_here = if inside { i64::from(s.b_occ.data[b as usize]) } else { 1 };
    let mut water_ok = false;
    if inside {
        let share = people_here.max(1) as f64;
        food_days += ftf(wb.food.data[b as usize]) / share;
        water_days += ftf(wb.water.data[b as usize]) / share;
        water_ok = has_water(r, b as usize);
    }
    if water_ok {
        water_days = 99.0;
    }
    let town = if inside { i64::from(wb.town.data[b as usize]) } else { town_at(r, x, y) };
    let (family_apart, child_apart) = family_apart(r, i);
    let home = h.home.data[i];
    let grp = group_of(r, w, i);
    Ctx {
        gleader: grp.map_or(-1, |g| g.leader),
        leader: grp.is_none_or(|g| g.leader == i as i64),
        gsize: grp.map_or(1, |g| g.members.len()),
        gquiet: grp.is_some_and(|g| g.quiet),
        in_enclave: grp.is_some_and(|g| g.kind == "enclave"),
        gbase: grp.map_or(-1, |g| g.base_b),
        b,
        inside,
        btype,
        close,
        near,
        far,
        z_bld,
        z_floor,
        pressure,
        breached,
        danger,
        ne: nerve_eff(r, i),
        night: w.night,
        food_days,
        water_days,
        water_ok,
        vehicle: inside && w.parked_vehicle(r, b, i).is_some(),
        people_here,
        family_apart,
        child_apart,
        child_lead: child_apart && super::apart::has_a_lead(r, i),
        home,
        at_home: b == home,
        days: days_elapsed(r),
        rural: town < 0,
    }
}

/// `Sim.family_apart`: is anyone of the family they live with elsewhere, and is a child of
/// theirs? Family by typed kin ties (an unrelated housemate is not family); apart means not seen
/// here: not in the same building or car, not in the same group. Where the others are is not
/// known from this (see `family_meeting_point`).
pub(super) fn family_apart(r: &Run, i: usize) -> (bool, bool) {
    let h = &r.snap.sim.H;
    let (mut apart, mut child) = (false, false);
    for &m in &h.hh_members[h.hh.data[i] as usize] {
        let m = m as usize;
        if m == i
            || !h.alive.data[m]
            || h.mode.data[m] == M_ESCAPED
            || (h.infected.data[m] && h.knows_bitten.data[m] && !h.aware.data[i])
            || !super::perceive::is_kin(r, i, m)
            || seen_with(r, i, m)
            // (out for the day, at work or at school: they'll be back)
            || (h.aware.data[m] && recovery::life(&r.snap.sim, m) == recovery::ORDINARY)
            // (they have heard that the child is out of the county: there is nobody to look for here)
            || super::apart::is_out(r, i, m)
        {
            continue;
        }
        apart = true;
        if h.dependent.data[m] || h.age.data[m] < super::apart::YOUNG {
            child = child || h.age.data[i] >= 18;
        }
    }
    (apart, child)
}

/// `m` is with `i`, as `i` can see: the same building, the same car, the same group.
pub(super) fn seen_with(r: &Run, i: usize, m: usize) -> bool {
    let h = &r.snap.sim.H;
    let (b, v) = (h.b.data[i], h.veh.data[i]);
    (b >= 0 && h.b.data[m] == b)
        || (v >= 0 && h.veh.data[m] == v)
        || (h.group.data[m] >= 0 && h.group.data[m] == h.group.data[i])
}

/// Where `i` expects to find `m` now: where the weekly plans put them (school, work, a carer's),
/// or home when the plans have them on the road or the run has none; and not where `i` is
/// standing, since `m` is plainly not there (then home, or nowhere if that is here too). A young
/// child of theirs once the outbreak is known: see `apart::place`.
pub(super) fn expected_at(r: &Run, i: usize, m: usize) -> i32 {
    let s = &r.snap.sim;
    let home = s.H.home.data[m];
    let want = super::apart::place(r, i, m).unwrap_or_else(|| match r.plans.as_deref().map(|p| p.want(m, s.tick).0) {
        Some(super::routine::Loc::In(b)) => b,
        _ => home,
    });
    let here = s.H.b.data[i];
    if want >= 0 && want != here {
        want
    } else if home != here {
        home
    } else {
        -1
    }
}

/// Arm yourself from what's in the house (`Sim.b_ammo_take`, `Sim.pick_gun`).
fn arm(r: &mut Run, g: &mut Generator, i: usize, t: &mut Tally) -> Result<()> {
    let s = &r.snap.sim;
    let h = &s.H;
    let b = h.b.data[i];
    if b < 0 {
        return Ok(());
    }
    let bu = b as usize;
    let wb = &s.world.b;
    let ty = wb.r#type.data[bu];
    if !(h.gun.data[i] == 0
        && wb.guns.data[bu] > 0
        && h.firearm.data[i] >= 2.0
        && h.age.data[i] >= 16
        && (b == h.home.data[i] || ty == B_GUNSHOP || ty == B_SHERIFF || h.group.data[i] >= 0))
    {
        return Ok(());
    }
    r.snap.sim.world.b.guns.data[bu] -= 1;
    let gun = pick_gun(ty, g);
    let s = &mut r.snap.sim;
    s.H.gun.data[i] = gun;
    if s.world.b.ammo.data[bu] > 0.0 {
        let take = f64::from(s.world.b.ammo.data[bu]).min(300.0);
        s.world.b.ammo.data[bu] -= take as f32;
        s.H.ammo.data[i] += take as i32;
    }
    t.armed += 1;
    let ev = Ev::new("armed").i("a", i as i64).i("bld", i64::from(b));
    r.log(ev);
    Ok(())
}

/// `Sim.pick_gun`: what kind of gun a building of type `ty` has on its racks (one draw).
pub(super) fn pick_gun(ty: i8, g: &mut Generator) -> i8 {
    let p: [f64; 4] = match ty {
        B_SHERIFF => [0.3, 0.05, 0.35, 0.3],
        B_GUNSHOP => [0.35, 0.2, 0.2, 0.25],
        B_FARMHOUSE | B_CABIN => [0.25, 0.4, 0.25, 0.1],
        _ => [0.42, 0.18, 0.25, 0.15],
    };
    // rng.choice([1, 2, 3, 4], p=p): one draw against the cumulative weights
    let mut cdf = [0.0; 4];
    let mut acc = 0.0;
    for k in 0..4 {
        acc += p[k];
        cdf[k] = acc;
    }
    let u = g.random() * cdf[3];
    (cdf.iter().position(|&c| u < c).unwrap_or(3) + 1) as i8
}

/// What is left of the wish to stay where they are when one of the undead is on their floor.
const SITS_BY: f64 = 0.1;
/// What is of no more use once one of the undead has found them.
pub(super) const GOES_TO_GROUND: [i8; 4] = [A_HIDE, A_FREEZE, A_ISOLATE, A_CONCEAL];

fn danger_now(c: &Ctx) -> bool {
    c.close > 0 || (c.inside && c.z_floor > 0)
}

fn scare_hold(r: &Run, i: usize) -> Result<i64> {
    let n = i64::from(r.snap.sim.ai.scare_n.data[i]);
    let h = r.cfg.f("mind.scare_max_hours")?.min(r.cfg.f("mind.scare_hours")? * 2f64.powi((n - 1).max(0) as i32));
    Ok((h * 60.0 / r.snap.sim.dt_min) as i64)
}

/// `AI.lying_low`: the dead that drove them off are still about.
pub(super) fn lying_low(r: &Run, i: usize) -> Result<bool> {
    let ai = &r.snap.sim.ai;
    if r.snap.sim.tick - i64::from(ai.scare_t.data[i]) >= scare_hold(r, i)? {
        return Ok(false);
    }
    let h = &r.snap.sim.H;
    let d = (ftf(h.x.data[i]) - ftf(ai.ran_x.data[i])).hypot(ftf(h.y.data[i]) - ftf(ai.ran_y.data[i]));
    Ok(d < r.cfg.f("mind.lie_low_m")?)
}

fn low(r: &Run, c: &Ctx, i: usize) -> Result<bool> {
    Ok(c.z_bld == 0 && lying_low(r, i)?)
}

/// `AI._incumbent`: what they mean to be doing.
fn incumbent(r: &Run, c: &Ctx, i: usize, cur: i8, cur_t: i32) -> (i8, i32) {
    let ai = &r.snap.sim.ai;
    if (REACTIVE.contains(&cur) || (cur == A_STAY && ai.paused.data[i])) && !danger_now(c) && ai.plan_a.data[i] >= 0 {
        return (ai.plan_a.data[i], ai.plan_t.data[i]);
    }
    (cur, cur_t)
}

/// `AI._keep`: carry on with the plan unless something else looks clearly better.
fn keep(r: &Run, w: &mut World, c: &Ctx, i: usize, avail: &[Opt], inc_a: i8, inc_t: i32) -> Result<Option<Opt>> {
    if inc_a < 0 {
        return Ok(None);
    }
    let ai = &r.snap.sim.ai;
    let mut ratio;
    if danger_now(c) {
        if !REACTIVE.contains(&inc_a) {
            return Ok(None);
        }
        ratio = r.cfg.f("mind.keep_ratio_danger")?;
    } else {
        let hold = r.cfg.f("mind.plan_hold_hours")? * 60.0 / r.snap.sim.dt_min;
        if (inc_a, inc_t) != (ai.plan_a.data[i], ai.plan_t.data[i])
            || (r.snap.sim.tick - i64::from(ai.plan_tick.data[i])) as f64 >= hold
        {
            return Ok(None);
        }
        if OUTDOOR_MOVES.contains(&inc_a) && low(r, c, i)? {
            return Ok(None);
        }
        ratio = r.cfg.f("mind.keep_ratio")?;
    }
    ratio /= r.cfg.f("humans.commitment")?;
    let refused = w.refused(r, i);
    let mut mine: Option<Opt> = None;
    let mut other = 0.0f64;
    for o in avail {
        if o.a == inc_a && mine.is_none() {
            if o.t.lazy() {
                if inc_t >= 0 && inc_t != c.b && !refused.contains(&i64::from(inc_t)) {
                    mine = Some(Opt { t: Tgt::B(inc_t), ..*o });
                    continue;
                }
            } else if o.t.b() < 0 || o.t.b() == inc_t {
                mine = Some(*o);
                continue;
            }
        }
        other = other.max(o.s);
    }
    Ok(mine.filter(|m| m.s * ratio >= other))
}

/// `AI._settle`: after running from the dead, shaken; while they are still about, lying low.
fn settle(r: &Run, w: &mut World, c: &Ctx, i: usize, opts: Vec<Opt>, may_wait: bool) -> Result<Vec<Opt>> {
    let s = &r.snap.sim;
    let h = &s.H;
    let ai = &s.ai;
    let tick = s.tick;
    let safe_here = c.z_bld == 0 && !c.breached;
    let shaken = tick - i64::from(s.actions.fled_tick.data[i]) < SHAKEN_TICKS && safe_here;
    let lowv = low(r, c, i)?;
    let refused = w.refused(r, i);
    let dire = h.thirst.data[i] > 1.2 || h.hunger.data[i] > 3.0;
    let ret = r.cfg.f("mind.return_hours")? * 60.0 / s.dt_min;
    let back =
        if ((tick - i64::from(ai.prev_tick.data[i])) as f64) < ret && !danger_now(c) { ai.prev_a.data[i] } else { -1 };
    let back_t = ai.prev_t.data[i];
    let keep = r.cfg.f("mind.keep_ratio")?;
    let base = if lowv {
        r.cfg.f("mind.lie_low")?
    } else if shaken {
        0.35
    } else {
        1.0
    };
    let wait = r.cfg.f("mind.wait_out")?;
    let n = f64::from(ai.scare_n.data[i].max(1));
    let mut left = if tick - i64::from(ai.left_t.data[i]) < s.ticks_per_day / 2 { ai.left_b.data[i] } else { -1 };
    if left >= 0 && (left == c.home || (c.gleader >= 0 && i64::from(left) == c.gbase)) {
        left = -1;
    }
    let mut out = Vec::with_capacity(opts.len() + 1);
    for mut o in opts {
        if OUTDOOR_MOVES.contains(&o.a) {
            let mut f = base;
            if left >= 0 && !o.t.lazy() && o.t.b() == left {
                f *= 0.3;
            }
            // hunger and thirst win out, and a parent goes again for a child, if less so each
            // time they are driven back
            if (o.a == A_SCAVENGE && dire) || (o.a == A_REUNITE && c.child_apart) {
                f = f.max(0.5 / n);
            }
            // (where they'd look for their family is settled on setting out: `start`)
            let to = if o.a == A_REUNITE {
                family_meeting_point(r, i)
            } else if o.t.lazy() {
                -1
            } else {
                o.t.b()
            };
            if to >= 0 && refused.contains(&i64::from(to)) {
                f *= 0.1;
            }
            o.s *= f;
        } else if lowv && o.a == A_STAY {
            o.s = o.s.max(wait);
        }
        if o.a == back && (o.t.lazy() || o.t.b() < 0 || o.t.b() == back_t) {
            o.s /= keep;
        }
        out.push(o);
    }
    if lowv && may_wait && wait > 0.0 && !out.iter().any(|o| o.a == A_STAY) {
        out.push(Opt { a: A_STAY, s: wait, req: 0.0, t: Tgt::None });
    }
    Ok(out)
}

/// The refuges `i` last heard were open (C4b's reports, never the true state of a place they
/// are not at).
fn heard_open(r: &Run, i: usize) -> Vec<i32> {
    let mut out = vec![];
    if let Some((pp, b, st, ..)) = &r.snap.sim.refuge.news {
        let lo = pp.data.partition_point(|&x| x < i as i32);
        for k in lo..pp.data.len() {
            if pp.data[k] != i as i32 {
                break;
            }
            if st.data[k] == super::refuge::OPEN {
                out.push(b.data[k]);
            }
        }
    }
    out
}

/// `Refuge.options`, on what `i` has heard.
fn refuge_options(
    r: &Run,
    w: &World,
    c: &Ctx,
    i: usize,
    req_out: f64,
    add: &mut dyn FnMut(i8, f64, f64, Tgt),
) -> Result<()> {
    let s = &r.snap.sim;
    if !r.cfg.get("refuge.enabled").and_then(serde_json::Value::as_bool).unwrap_or(false) || !s.refuge.heard.data[i] {
        return Ok(());
    }
    let places: BTreeMap<i64, &crate::state::generated::RefugePlacesVal> =
        s.refuge.places.0.iter().map(|(k, v)| (*k, v)).collect();
    if places.is_empty() {
        return Ok(());
    }
    let h = &s.H;
    let wb = &s.world.b;
    // there: they see for themselves whether it is still taking people in
    if c.inside {
        if let Some(p) = places.get(&i64::from(c.b)) {
            if p.open {
                add(A_STAY, r.cfg.f("refuge.stay")?, 0.0, Tgt::None);
                return Ok(());
            }
        }
    }
    let reach = r.cfg.f("refuge.reach_m")?;
    let (mut best, mut bs) = (-1i32, 0.0f64);
    let mut heard = heard_open(r, i);
    heard.sort_unstable();
    for b in heard {
        let Some(p) = places.get(&i64::from(b)) else { continue };
        let bu = b as usize;
        let d = (ftf(wb.x.data[bu]) - ftf(h.x.data[i])).hypot(ftf(wb.y.data[bu]) - ftf(h.y.data[i]));
        let mut sc = 1.0 / (1.0 + d / reach);
        if p.kind == "hospital" {
            let hurt = h.injury.data[i] > 1.0 || (w.know_on && w.shrugged.contains(&(i as i64))) || h.wound_inf.data[i];
            sc *= if hurt { 2.0 } else { 0.6 };
        }
        if sc > bs {
            best = b;
            bs = sc;
        }
    }
    if best < 0 {
        return Ok(());
    }
    let mut sc = r.cfg.f("refuge.pull")? * bs * (1.3 - ftf(h.independence.data[i]) / 10.0).max(0.2);
    if w.know_on {
        let frail = i64::from(h.age.data[i]) >= r.cfg.i("know.frail_age")?
            || ftf(h.fitness.data[i]) < r.cfg.f("know.frail_fitness")?;
        if frail {
            sc *= 1.4;
        }
    }
    if c.family_apart {
        sc *= 0.6;
    }
    let kids = h.hh_members[h.hh.data[i] as usize].iter().any(|&m| {
        m as usize != i && h.alive.data[m as usize] && (h.dependent.data[m as usize] || h.age.data[m as usize] < 13)
    });
    if kids {
        sc *= 1.3;
    }
    if c.gsize <= 1 && c.people_here <= 1 {
        sc *= 1.3;
    }
    if w.know_on && s.know.level.data[i] >= 3 {
        sc *= 0.4;
    }
    if c.inside && c.food_days > 3.0 && c.water_days > 2.0 {
        sc *= 0.6;
    }
    if c.danger >= 3.0 {
        sc *= 0.4;
    }
    add(A_SEEK_SAFE, sc, (req_out - 0.5).max(0.5), Tgt::B(best));
    Ok(())
}

/// `AI.options`, for the families ported here (the rest wait: see [`later`]).
fn options(r: &mut Run, w: &mut World, c: &Ctx, i: usize) -> Result<Vec<Opt>> {
    let tick = r.snap.sim.tick;
    // the dead beside them since when (cornered)
    {
        let cs = &mut r.snap.sim.ai.close_since.data[i];
        if c.close > 0 {
            if *cs < 0 {
                *cs = tick as i32;
            }
        } else {
            *cs = -1;
        }
    }
    let r: &Run = r;
    let s = &r.snap.sim;
    let h = &s.H;
    let wb = &s.world.b;
    let ne = c.ne;
    let nerve = ftf(h.nerve.data[i]);
    let fit = ftf(h.fitness.data[i]);
    let mut opts: Vec<Opt> = vec![];
    let mut add = |a: i8, sc: f64, req: f64, t: Tgt| {
        if sc > 0.01 {
            opts.push(Opt { a, s: sc, req, t });
        }
    };
    let mut req_out = 2.0 + c.danger * 0.9;
    if c.night && !h.knows_sound_rule.data[i] {
        req_out += 0.5;
    }
    let act = h.action.data[i];
    let since = tick - i64::from(h.action_tick.data[i]);
    let mut stuck = c.close > 0 && act == A_FREEZE && since >= 2;
    let cornered_ticks = r.cfg.get("humans.cornered_ticks").and_then(serde_json::Value::as_i64).unwrap_or(i64::MAX);
    let cornered = c.close > 0 && tick - i64::from(s.ai.close_since.data[i]) >= cornered_ticks;
    stuck = stuck || cornered;
    let bolt_near = r.cfg.get("humans.cornered_bolt_near").and_then(serde_json::Value::as_i64).unwrap_or(i64::MAX);
    let bolt = stuck && c.pressure == 0 && (c.near <= 4 || (cornered && c.near <= bolt_near));
    // (nobody stands rooted to the street for long: the next thought of whoever did is to get away)
    let rooted = !c.inside && c.close > 0 && since_held(s, i, tick) <= 1;
    let (stuck, bolt) = (stuck || rooted, bolt || rooted);
    let winning = h.recent_kills.data[i] > 2.0 && h.ammo.data[i] > 20;
    let bravado =
        if (winning || c.pressure > 0) && nerve >= 7.0 { (1.0 - 0.14 * (nerve - 6.0).max(0.0)).max(0.12) } else { 1.0 };
    let melee = ftf(h.melee.data[i]);
    let armed = h.gun.data[i] > 0 && h.ammo.data[i] > 0;
    let kills = ftf(h.recent_kills.data[i]);
    let age = i64::from(h.age.data[i]);

    // -------------------------------------------- bitten, and knowing what it means
    if h.knows_bitten.data[i] && h.infected.data[i] && bite_is_fatal_known(r, w, i) {
        let comp = ftf(h.compassion.data[i]);
        // facing it takes nerve; most people tell themselves it's just a bite
        let seen = if s.alert_tick >= 0 {
            1.0 + ((tick - s.alert_tick) as f64 / s.ticks_per_day as f64).min(2.0)
        } else {
            1.0
        };
        add(A_ISOLATE, 1.4 * comp / 5.0 * (1.0 + ftf(h.medical.data[i]) / 5.0) * seen, 4.5, Tgt::None);
        if !s.actions.concealed.data[i] {
            add(A_CONCEAL, 2.4 * (11.0 - comp) / 5.0 * (1.0 + ftf(h.fear.data[i]) / 10.0), 0.0, Tgt::None);
        }
        if c.gleader >= 0 && c.gsize > 1 && !s.actions.confessed.data[i] {
            let tl = if !c.leader { trust(r, w, i, c.gleader as usize)? } else { 6.0 };
            add(A_CONFESS, 1.4 * tl / 5.0, 0.0, Tgt::None);
        }
    }
    // a bite they think is only a bite; or sitting with someone who has one (know.py)
    if w.know_on {
        if w.shrugged.contains(&(i as i64)) {
            bite_options(r, w, c, i, &mut add)?;
        } else if sitting(r, i) {
            add(A_STAY, 8.0, 0.0, Tgt::None);
        }
    }
    // -------------------------------------------- in a vehicle
    if h.mode.data[i] == M_VEHICLE {
        let v = h.veh.data[i] as usize;
        let stuck_v = i64::from(s.V.stuck.data[v]);
        let thirst = ftf(h.thirst.data[i]) + ftf(h.hunger.data[i]) * 0.3;
        if stuck_v >= 2 {
            add(
                A_WAIT_CAR,
                3.0 * (1.0 - stuck_v as f64 / 40.0).max(0.15) * if c.close == 0 { 1.3 } else { 0.4 },
                0.0,
                Tgt::None,
            );
            // only the one at the wheel can take it across the fields, on their own skill
            if [V_PICKUP, V_SEMI].contains(&s.V.kind.data[v])
                && driver_of(r, v) == i as i64
                && h.driving.data[i] >= 6.0
                && tick - i64::from(s.actions.offroad_tick.data[i]) > s.ticks_per_day / 2
            {
                add(A_OFFROAD, 2.2 * ftf(h.driving.data[i]) / 6.0 * (1.0 + stuck_v as f64 / 10.0), 3.5, Tgt::None);
            }
            add(
                A_ABANDON_CAR,
                0.4 + stuck_v as f64 / 30.0 + c.close as f64 * 3.0 + c.near as f64 * 0.15 + thirst * 4.0,
                (2.0 - thirst).max(0.0),
                Tgt::None,
            );
        } else {
            add(A_WAIT_CAR, 3.0, 0.0, Tgt::None);
            // a night locked in a car somebody left (`social::car_shelter`): out of it by day
            if s.V.state.data[v] == V_ABANDONED && !c.night && c.near == 0 {
                add(A_ABANDON_CAR, 6.0, 0.5, Tgt::None);
            }
            // a jam that creeps along never counts as stuck, but nobody sits in one until they die of thirst
            if thirst > 0.75 {
                add(A_ABANDON_CAR, 0.4 + thirst * 4.0, (2.0 - thirst).max(0.0), Tgt::None);
            }
        }
        // a car that is moving just drives on; bailing out is for a car going nowhere
        if c.close > 0 && (stuck_v >= 1 || s.V.speed.data[v] < 2.0) {
            add(A_FLEE, 3.0 + c.close as f64, 1.5, Tgt::None);
        }
        drop(add);
        return Ok(opts);
    }
    // -------------------------------------------- follower in a group
    if c.gleader >= 0 && !c.leader {
        let l = c.gleader as usize;
        let tl = trust(r, w, i, l)?;
        let mut fs = 4.0 * (0.4 + tl / 6.0);
        if w.mind_on {
            if c.close > 0 && s.actions.tow.data[i] == l as i32 && h.moving.data[l] {
                fs = fs.max(6.0 + c.close as f64); // the leader is getting them out: keep with them
            } else if h.b.data[l] != c.b && low(r, c, i)? {
                fs *= 0.25; // they ran, and the leader is back where the dead were
            }
        }
        if c.inside && c.close > 0 && !h.moving.data[l] {
            // the leader is not getting them out: whoever hides does so with them, and nobody just stands by
            let hides = h.b.data[l] == c.b && h.floor.data[l] == h.floor.data[i] && h.action.data[l] == A_HIDE;
            add(A_HIDE, if hides { fs } else { 2.5 }, 0.0, Tgt::None);
            fs *= SITS_BY;
        }
        if cornered && !c.inside {
            // (pinned down in the street: they hide, as anybody would, or fight with their back to the wall)
            add(A_HIDE, 1.9 * (1.0 + (6.0 - ne).max(0.0) / 4.0), 0.0, Tgt::None);
        }
        add(A_FOLLOW, fs, 0.0, Tgt::None);
        if age >= 13 {
            add(A_LEAVE_GROUP, (4.5 - tl).max(0.0) * 0.6 * (1.0 + ftf(h.independence.data[i]) / 8.0), 2.5, Tgt::None);
        }
        // a child of theirs somewhere else in the county: no leader keeps a parent from going to get them
        if c.child_apart {
            add(A_REUNITE, 6.5 * if c.danger >= 3.0 { 0.5 } else { 1.0 }, (req_out - 1.5).max(0.0), Tgt::None);
        }
        if c.close > 0 {
            add(A_FLEE, 5.0 + c.close as f64, if bolt { 0.0 } else { 1.0 }, Tgt::None);
            if cornered {
                add(A_FIGHT, 4.0 * (0.5 + melee / 10.0), 0.0, Tgt::None);
            }
            if armed_any(r, i) || melee >= 5.0 {
                add(A_FIGHT, 2.5 * ne / 5.0, 4.5, Tgt::None);
            }
        }
        // nobody is bringing water or food back: go and get some, with or without the leader's say
        let (thirst, hunger) = (ftf(h.thirst.data[i]), ftf(h.hunger.data[i]));
        let dry = !c.water_ok && c.water_days < 1.0 && thirst > 0.75;
        let empty = c.food_days < 1.0 && hunger > 2.0;
        if dry || empty {
            let urgent = (if dry { thirst / 1.5 } else { 0.0 }).max(if empty { (hunger - 1.0) / 3.0 } else { 0.0 });
            add(
                A_SCAVENGE,
                4.0 + 6.0 * urgent.min(1.5),
                (2.0 + c.danger * 0.9 - 2.0 * urgent).max(0.5),
                Tgt::Supplies { water: dry, meds: false },
            );
        }
        drop(add);
        let may_wait = h.b.data[l] != c.b;
        return if w.mind_on { settle(r, w, c, i, opts, may_wait) } else { Ok(opts) };
    }
    // someone who doesn't yet understand what they are: a sick man, a riot, a lunatic (know.py)
    let confused = w.know_on && s.know.level.data[i] <= 1 && age >= 13;
    let (k_flee, k_fear) =
        if confused { (r.cfg.f("know.confused_flee")?, r.cfg.f("know.confused_fear")?) } else { (1.0, 1.0) };
    if confused && (c.close > 0 || (c.inside && c.z_floor > 0) || (!c.inside && c.near > 0)) {
        // they go to help, to talk him down, to hold him down: more the kind and the hot-headed
        let mut sc =
            r.cfg.f("know.approach_score")? * (0.4 + (ftf(h.compassion.data[i]) + ftf(h.violence.data[i])) / 14.0);
        if c.close == 0 && c.z_floor == 0 {
            sc *= 0.6 / (1.0 + c.near as f64 / 8.0) * if c.night { 0.5 } else { 1.0 };
        }
        add(A_APPROACH, sc, 1.0, Tgt::None);
    }
    // -------------------------------------------- immediate danger
    if c.close > 0 || (c.inside && c.z_bld > 0 && c.z_floor > 0) {
        add(
            A_FLEE,
            (6.0 + 1.5 * c.close as f64) * (0.5 + fit / 10.0) * k_flee,
            if bolt { 0.0 } else { 1.2 },
            Tgt::None,
        );
        if armed || melee >= 5.0 {
            let skill = if armed { ftf(h.firearm.data[i]) / 5.0 } else { melee / 6.0 };
            add(A_FIGHT, 3.0 * skill * ne / 5.0 * (1.0 + (kills * 0.1).min(1.5)), 5.0, Tgt::None);
        }
        if cornered && age >= 13 {
            add(A_FIGHT, 4.0 * (0.5 + melee / 10.0), 0.0, Tgt::None);
        }
        let hide = 2.5
            * (1.0 + (6.0 - ne).max(0.0) / 4.0)
            * if c.inside { 1.2 } else { 0.5 }
            * if stuck && !bolt { 1.5 } else { 1.0 }
            * k_fear;
        add(A_HIDE, hide, if stuck { 0.0 } else { 1.0 }, Tgt::None);
        if ne < 2.5 && !rooted {
            let after = r.cfg.i("mind.freeze_after_ticks")?;
            let moving_on = w.mind_on && [A_HIDE, A_FLEE, A_FIGHT].contains(&act) && since < after;
            let seasoned_k = r.cfg.get("humans.freeze_seasoned").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            let seasoned = 1.0 / (1.0 + seasoned_k * ftf(h.threats_survived.data[i]));
            add(
                A_FREEZE,
                (2.5 - ne) * 3.5 * if stuck || moving_on { 0.15 } else { 1.0 } * k_fear * seasoned,
                0.0,
                Tgt::None,
            );
        }
        let bunker = if c.inside { wb.child.data[c.b as usize] } else { -1 };
        if bunker >= 0 && w.on_floor(c.b, 0) == 0 {
            add(A_BUNKER, 3.0 * bravado * (1.4 - nerve / 15.0), 1.5, Tgt::B(bunker));
        }
        // help others get out
        if c.inside {
            let vuln = vulnerable(r, w, i).len();
            if vuln >= 2 && tick - i64::from(s.actions.last_help.data[i]) > 72 {
                let knows = h.work.data[i] == c.b || h.home.data[i] == c.b;
                let sc = 3.0 * ftf(h.compassion.data[i]) / 5.0
                    * (ftf(h.leadership.data[i]) + ftf(h.medical.data[i]) / 2.0)
                    / 6.0
                    * if knows { 1.5 } else { 1.0 };
                add(A_HELP, sc, 6.0, Tgt::None);
            }
        }
    }
    // a building under siege (the dead outside, not yet in)
    if c.inside && c.pressure > 0 && c.close == 0 {
        let bu = c.b as usize;
        if armed {
            add(
                A_FIGHT,
                3.2 * ftf(h.firearm.data[i]) / 5.0 * ne / 5.0 * (1.0 + (kills * 0.05).min(2.0)),
                5.0,
                Tgt::None,
            );
        }
        let sound = if h.knows_sound_rule.data[i] { 1.5 } else { 1.0 };
        add(A_HIDE, 3.0 * (1.0 + (6.0 - ne).max(0.0) / 4.0) * bravado * sound, 1.0, Tgt::None);
        if wb.child.data[bu] >= 0 && w.on_floor(c.b, 0) == 0 {
            add(A_BUNKER, 3.5 * bravado, 1.5, Tgt::B(wb.child.data[bu]));
        }
        let hp_frac = ftf(s.b_hp.data[bu]) / ftf(wb.hp.data[bu]).max(1.0);
        if c.pressure as f64 > ftf(wb.hold.data[bu]) * 0.6 || hp_frac < 0.4 {
            add(A_FLEE, 2.5 * (0.5 + fit / 10.0) * (1.6 - hp_frac), 4.0, Tgt::None);
        }
        if h.knows_sound_rule.data[i] && h.survival.data[i] >= 4.0 && c.pressure < 30 {
            add(A_LURE, 3.5 * ftf(h.survival.data[i]) / 6.0, 4.0, Tgt::None);
        }
    }
    // -------------------------------------------- calm, planning
    if c.inside {
        let bu = c.b as usize;
        let mut sc = 3.0 * (1.0 + (5.0 - ne).max(0.0) / 5.0);
        sc *= if c.food_days > 3.0 && c.water_days > 2.0 { 1.3 } else { 0.35 };
        sc *= if c.at_home { 1.35 } else { 1.0 };
        sc *= if c.in_enclave && (i64::from(c.b) == c.gbase || !w.rule_on) { 1.5 } else { 1.0 };
        sc *= bravado;
        // (who might come home is waited for there, but not a child who has to be fetched)
        if c.at_home && c.family_apart && !c.child_lead && c.days < 3.0 {
            sc *= 1.6;
        }
        if c.danger >= 3.0 {
            sc *= 0.7;
        }
        if c.close > 0 || c.z_floor > 0 {
            // one of them is in there with them: nobody sits on the sofa
            sc *= if confused { k_fear.min(SITS_BY) } else { SITS_BY };
        }
        let q = ftf(s.b_shelter_q.data[bu]);
        if w.shelter_on {
            sc *= 0.5 + 0.5 * q;
        }
        add(A_STAY, sc, 0.0, Tgt::None);
        let move_below = r.cfg.f("shelter.move_below")?;
        if w.shelter_on
            && q < move_below
            && c.close == 0
            && c.pressure == 0
            && c.z_bld == 0
            && !c.in_enclave
            && age >= 13
        {
            let sc = 4.0 * (move_below - q) / move_below * if c.night { 0.5 } else { 1.0 };
            add(A_SEEK_SAFE, sc, req_out - 0.5, Tgt::Shelter);
        }
        let hp0 = ftf(wb.hp.data[bu]);
        let hp_max = hp0 * 2.5;
        let mend_below = r.cfg.get("humans.mend_below").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
        let mend = ftf(s.b_hp.data[bu]) < hp0 * mend_below;
        if ftf(s.b_hp.data[bu]) < hp_max * 0.9 && (c.days < 30.0 || mend) && c.btype != B_BUNKER {
            let sc = 1.6 * (ftf(h.mechanic.data[i]) + fit) / 10.0
                * (1.0 + c.danger * 0.3)
                * if c.gquiet { 0.4 } else { 1.0 };
            add(A_FORTIFY, sc, 3.0, Tgt::None);
        }
    } else {
        // outdoors with nothing chasing: get inside somewhere (a sick man in the street isn't a reason to)
        add(A_STAY, 2.0 + c.danger * k_fear, 0.0, Tgt::None);
    }
    // where the broadcast said to go, as they heard it
    refuge_options(r, w, c, i, req_out, &mut add)?;
    // an enclave's leader away from it heads back to their people (rule.py)
    if c.in_enclave && c.leader && c.gbase >= 0 && i64::from(c.b) != c.gbase && w.rule_on {
        add(A_SEEK_SAFE, 8.0 * if c.danger < 3.0 { 1.0 } else { 0.5 }, req_out - 1.0, Tgt::B(c.gbase as i32));
    }
    // all clear: home, if it is still standing and empty of the dead
    if s.recovery.on_tick >= 0
        && c.home >= 0
        && !(c.in_enclave && c.leader)
        && !c.at_home
        && !s.b_breached.data[c.home as usize]
        && s.z_in_b.data[c.home as usize] == 0
    {
        add(A_SEEK_SAFE, 6.0, 0.5, Tgt::B(c.home));
    }
    // family: a spouse apart is looked for in the first days; a young child apart, for as long as it takes
    if c.child_apart || (c.family_apart && c.days < 6.0) {
        let mut wt = if c.child_lead {
            FETCH
        } else if c.child_apart {
            7.0
        } else {
            4.5 * (-(c.days - 1.0).max(0.0) / 2.0).exp()
        };
        if c.danger >= 3.0 {
            wt *= 0.5;
        }
        add(A_REUNITE, wt, req_out - if c.child_apart { 1.5 } else { 0.0 }, Tgt::None);
    }
    // evacuation: never without the children, and never a child on their own
    let ev = &s.evacuation;
    let held = |d: &crate::state::codec::Dict<i64, i64>| d.0.iter().find(|(k, _)| *k == i as i64).map_or(0, |x| x.1);
    let ready = held(&ev.held).max(held(&ev.rest_until)) <= tick;
    let leave_ok = !c.child_apart && age >= 13 && ready;
    let has_car = c.vehicle || h.mode.data[i] == M_VEHICLE;
    let cordon_known = s.cordon_heard.data[i] && s.traffic.cordon;
    if leave_ok && c.days < 4.0 && !cordon_known && !h.patient.data[i] {
        let mut sc = if h.heard_evac.data[i] {
            5.0
        } else if s.saw.data[i] {
            1.2
        } else {
            0.3
        } * if !c.rural { 1.2 } else { 0.55 };
        sc *= (1.0 - ftf(h.attachment.data[i]) / 10.5).max(0.05);
        sc *= if has_car { 1.3 } else { 0.35 };
        // (Python: 0.45, and a night shift drove straight out of the county past their homes)
        sc *= if c.family_apart { 0.1 } else { 1.0 };
        sc *= if age > 72 { 0.5 } else { 1.0 };
        if c.inside && c.btype == B_FARMHOUSE && (wb.hens.data[c.b as usize] > 0 || wb.dogs.data[c.b as usize] > 0) {
            sc *= 0.5;
        }
        add(A_EVACUATE, sc, req_out, Tgt::None);
    } else if leave_ok
        && c.days >= 4.0
        && s.line_open_heard.data[i]
        && !s.traffic.cordon
        && !h.patient.data[i]
        && !(c.in_enclave && c.leader)
    {
        let mut sc = 2.4 * (1.0 + c.danger * 0.2) * if has_car { 1.3 } else { 0.5 + fit / 12.0 };
        sc *= (1.0 - ftf(h.attachment.data[i]) / 12.0).max(0.1);
        sc *= if c.food_days < 3.0 || c.water_days < 2.0 {
            1.4
        } else if c.in_enclave {
            0.8
        } else {
            1.0
        };
        sc *= if age > 70 { 0.4 } else { 1.0 };
        sc *= if s.recovery.on_tick >= 0 { 0.15 } else { 1.0 };
        if c.inside && c.food_days >= 10.0 && (c.water_ok || c.water_days >= 5.0) && c.danger < 1.0 && c.btype != B_SHED
        {
            sc *= r.cfg.get("humans.settled_evac").and_then(serde_json::Value::as_f64).unwrap_or(1.0);
        }
        add(A_EVACUATE, sc, req_out + 1.0, Tgt::None);
    }
    // needs
    let hunger = ftf(h.hunger.data[i]);
    let thirst = ftf(h.thirst.data[i]);
    let food_need =
        ((4.0 - c.food_days) / 4.0).clamp(0.0, 1.0) + if hunger > 1.0 && c.food_days < 2.0 { 0.5 } else { 0.0 };
    let water_need = if c.water_ok {
        0.0
    } else {
        ((2.0 - c.water_days) / 2.0).clamp(0.0, 1.0) + if thirst > 0.8 && c.water_days < 1.0 { 0.8 } else { 0.0 }
    };
    let chronic_need =
        if h.chronic.data[i] && h.chronic_days.data[i] < 3.0 && !(c.inside && wb.chronic.data[c.b as usize] > 1.0) {
            1.0
        } else {
            0.0
        };
    let need = food_need.max(water_need).max(chronic_need * 0.8);
    if need > 0.05 {
        let (ww, wm) = (water_need > food_need, chronic_need > food_need.max(water_need));
        add(A_SCAVENGE, 7.0 * need, (req_out * 0.85 - need * 2.0).max(0.5), Tgt::Supplies { water: ww, meds: wm });
    }
    let mut med_need = ftf(h.injury.data[i]) / 6.0 + if h.wound_inf.data[i] { 2.0 } else { 0.0 } + chronic_need * 1.2;
    if med_need > 0.4 && !(c.inside && medic_present(r, w, c.b, i)) {
        if tick - i64::from(s.last_treated.data[i]) < s.ticks_per_day / 4 && !h.wound_inf.data[i] {
            med_need *= 0.2;
        }
        add(A_SEEK_MEDICAL, 4.5 * med_need, (req_out - 1.0 - med_need).max(0.5), Tgt::Medical);
    }
    // my own stronghold: the shop with a bunker under it, the prepper's farm
    let sh = stronghold_of(r, i);
    if sh >= 0 && sh != c.b && !c.in_enclave {
        let sc = 3.2 * (0.5 + nerve / 10.0) * if c.danger >= 1.0 { 1.3 } else { 1.0 };
        add(A_SEEK_SAFE, sc, req_out - 1.0, Tgt::B(sh));
    }
    // safe places heard about
    if !c.in_enclave && c.days >= 1.0 {
        let (tgt, appeal) = best_safe_place(r, w, i);
        if tgt >= 0 && tgt != c.b {
            let alone = if c.gsize <= 1 && c.people_here <= 1 { 1.0 } else { 0.0 };
            add(A_SEEK_SAFE, 3.0 * appeal * (1.0 + need + 0.6 * alone + c.danger * 0.25), req_out, Tgt::B(tgt));
        }
    }
    // leave town for the country: at first to get out of it, later only for a reason (Python has
    // people with a stocked place of their own move out to a farm and back again all summer)
    let own = c.inside && (c.b == c.home || c.b == sh || (c.gleader >= 0 && i64::from(c.b) == c.gbase));
    let settled = own && c.days >= SETTLED_DAYS && c.danger < 0.5 && need <= 0.3 && !s.b_breached.data[c.b as usize];
    if !c.rural && c.days >= 0.5 && !c.in_enclave && !settled {
        let mut sc = 2.2 * (1.0 + (ftf(h.survival.data[i]) + ftf(h.farming.data[i])) / 10.0) * (1.0 + c.danger * 0.35);
        sc *= if c.night && h.knows_sound_rule.data[i] { 1.4 } else { 1.0 };
        sc *= if need > 0.3 { 1.5 } else { 1.0 };
        add(A_GO_RURAL, sc, req_out + 0.5, Tgt::Rural);
    }
    // loneliness
    if c.gsize <= 1 && c.people_here <= 1 && c.days >= 2.0 {
        let sc = 1.4 * ftf(h.sociability.data[i]) / 5.0
            * (1.0 + (c.days / 6.0).min(3.0))
            * (1.0 - ftf(h.independence.data[i]) / 14.0);
        add(A_JOIN, sc, req_out, Tgt::People);
    }
    // food production
    if c.inside {
        let bu = c.b as usize;
        let forage_house = r.cfg.get("humans.forage_house").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
        if c.food_days < 40.0
            && ([B_FARMHOUSE, B_CABIN, B_DOCK].contains(&c.btype)
                || wb.lakeside.data[bu]
                || wb.island.data[bu]
                || (c.rural && c.btype == B_HOUSE && forage_house > 0.0))
        {
            let sc = 2.4 * (ftf(h.survival.data[i]) + ftf(h.farming.data[i])) / 10.0 * (1.0 + food_need * 2.0);
            add(A_FORAGE, sc, 3.0 + c.danger * 0.5, Tgt::None);
        }
        if wb.crop.data[bu] > 50.0 && wb.combine.data[bu] && c.food_days < 12.0 {
            let crew = h.mechanic.data[i] >= 5.0
                || h.driving.data[i] >= 6.0
                || group_of(r, w, i).is_some_and(|g| {
                    g.members.iter().any(|&m| {
                        let m = m as usize;
                        h.mechanic.data[m] >= 6.0 && h.alive.data[m] && h.b.data[m] == h.b.data[i]
                    })
                });
            if crew {
                let mut sc = 4.0 * (12.0 - c.food_days) / 12.0;
                if h.knows_sound_rule.data[i] && c.food_days > 3.0 {
                    sc *= 0.25;
                }
                add(A_HARVEST, sc, 4.0, Tgt::None);
            }
        }
    }
    // deputies: man the roadblocks
    if h.job.data[i] == J_DEPUTY && c.days < 3.0 {
        if let Some(post) = roadblock_post(r, i) {
            let sc = 4.5 * (0.5 + nerve / 10.0) * if c.child_apart { 0.5 } else { 1.0 };
            add(A_GUARD, sc, 4.0, Tgt::B(post as i32));
        }
    }
    // someone called for help on the radio
    if let Some((caller, tb)) = help_call_for(r, w, i)? {
        let tr = trust(r, w, i, caller as usize)?;
        let sc = 1.8 * ftf(h.compassion.data[i]) / 5.0 * (0.4 + tr / 5.0);
        add(A_RESCUE, sc, 5.0, Tgt::B(tb as i32));
    }
    drop(add);
    if w.mind_on {
        return settle(r, w, c, i, opts, true);
    }
    if tick - i64::from(s.actions.fled_tick.data[i]) < SHAKEN_TICKS && c.z_bld == 0 && !c.breached {
        for o in &mut opts {
            if OUTDOOR_MOVES.contains(&o.a) {
                o.s *= 0.35;
            }
        }
    }
    Ok(opts)
}

fn medic_present(r: &Run, w: &World, b: i32, exclude: usize) -> bool {
    let h = &r.snap.sim.H;
    let mut n = w.medics[b as usize];
    if h.b.data[exclude] == b && h.medical.data[exclude] >= 6.0 && h.aware.data[exclude] && !h.asleep.data[exclude] {
        n -= 1;
    }
    n > 0
}

/// `Sim.stronghold_of`: a fortified place of their own, standing.
fn stronghold_of(r: &Run, i: usize) -> i32 {
    let s = &r.snap.sim;
    let h = &s.H;
    let wb = &s.world.b;
    for b in [h.home.data[i], h.work.data[i]] {
        if b < 0 {
            continue;
        }
        let bu = b as usize;
        if (wb.child.data[bu] >= 0 || (wb.r#type.data[bu] == B_GUNSHOP && h.job.data[i] == J_GUNSHOP))
            && !s.b_breached.data[bu]
        {
            return b;
        }
    }
    -1
}

/// `Sim.best_safe_place`: the most appealing enclave they have heard of (groups' enclaves are
/// C4d.2, but places already named in the save are read), or the island cabin by boat.
pub(super) fn best_safe_place(r: &Run, w: &mut World, i: usize) -> (i32, f64) {
    let s = &r.snap.sim;
    let h = &s.H;
    let wb = &s.world.b;
    let known: BTreeSet<i64> = w.known(r, i).iter().copied().collect();
    if known.is_empty() {
        return (-1, 0.0);
    }
    let my = [&h.farming, &h.medical, &h.mechanic, &h.firearm, &h.fitness, &h.driving]
        .iter()
        .map(|a| ftf(a.data[i]))
        .fold(f64::NEG_INFINITY, f64::max);
    let refused = w.refused(r, i);
    let (mut best, mut ba) = (-1i32, 0.0f64);
    let (x, y) = (ftf(h.x.data[i]), ftf(h.y.data[i]));
    for (&b, &gate) in &w.safe_places {
        if !known.contains(&b) || refused.contains(&b) {
            continue;
        }
        let bu = b as usize;
        let mut appeal = if gate <= 0.0 || my >= gate { 1.0 } else { 0.35 };
        if gate > 0.0 {
            appeal *= (1.0 - ftf(h.independence.data[i]) / 11.0).max(0.05);
        }
        let d = (ftf(wb.x.data[bu] - h.x.data[i])).hypot(ftf(wb.y.data[bu] - h.y.data[i]));
        appeal /= 1.0 + d / 15000.0;
        if s.b_breached.data[bu] && d <= SEE_M {
            appeal *= 0.1;
        }
        if appeal > ba {
            best = b as i32;
            ba = appeal;
        }
    }
    let poi = |k: &str| s.world.pois.0.iter().find(|(n, _)| n == k).map_or(-1, |x| x.1);
    let (isl, marina) = (poi("island_cabin"), poi("marina"));
    if isl >= 0
        && marina >= 0
        && known.contains(&isl)
        && i64::from(h.b.data[i]) != isl
        && wb.boats.data[marina as usize] > 0
        && !refused.contains(&isl)
    {
        let mu = marina as usize;
        let d = (ftf(wb.x.data[mu]) - x).hypot(ftf(wb.y.data[mu]) - y);
        let appeal = 0.8 / (1.0 + d / 15000.0);
        if appeal > ba {
            best = isl as i32;
            ba = appeal;
        }
    }
    (best, ba)
}

fn near_ids(r: &Run, i: usize, radius: f64) -> Vec<usize> {
    let h = &r.snap.sim.H;
    r.b_tree
        .as_ref()
        .expect("b_tree built at the start of the stage")
        .query_ball_point([ftf(h.x.data[i]), ftf(h.y.data[i])], radius)
}

/// The dead within three cells of each candidate (`z_cnt3` at its centre).
fn zc(r: &Run, b: usize) -> f64 {
    let wb = &r.snap.sim.world.b;
    f64::from(r.snap.sim.z_cnt3.data[cell(r, ftf(wb.x.data[b]), ftf(wb.y.data[b]))])
}

fn argmin_by(cand: &[usize], f: impl Fn(usize) -> f64) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for &b in cand {
        let v = f(b);
        if best.is_none_or(|(_, bv)| v < bv) {
            best = Some((b, v));
        }
    }
    best.map(|x| x.0)
}

/// Look up a lazy target: -1 when there is nowhere to go.
fn resolve(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, t: Tgt) -> Result<i32> {
    Ok(match t {
        Tgt::None => -1,
        Tgt::B(b) => b,
        Tgt::Supplies { water, meds } => find_supplies(r, w, i, water, meds),
        Tgt::Medical => find_medical(r, w, i),
        Tgt::Shelter => better_shelter(r, w, i)?,
        Tgt::Rural => rural_target(r, w, g, i)?,
        Tgt::People => find_people(r, w, i),
    })
}

/// What a place can be out of (`sim.bare`).
pub(crate) const WATER: i64 = 0;
pub(crate) const FOOD: i64 = 1;
pub(crate) const MEDS: i64 = 2;
/// (an enclave with nobody to deal with, or nothing for them)
pub(crate) const TRADE: i64 = 3;

/// (nobody there who could treat them)
pub(crate) const CARE: i64 = 4;

/// days before anyone goes back to a place they found bare, or were told was
const BARE_DAYS: i64 = 3;

/// `Sim.find_supplies`
pub(super) fn find_supplies(r: &Run, w: &mut World, i: usize, water: bool, meds: bool) -> i32 {
    let s = &r.snap.sim;
    let h = &s.H;
    let wb = &s.world.b;
    let mut cand: BTreeSet<i64> = w.known_places(r, i);
    let near = near_ids(r, i, SEE_M);
    cand.extend(near.iter().map(|&b| b as i64));
    if water && !s.util.water_on {
        for b in near_ids(r, i, 4000.0) {
            if s.b_near_water.data[b] || wb.well.data[b] {
                cand.insert(b as i64);
            }
        }
    }
    let refused = w.refused(r, i);
    let tick = s.tick;
    // not where there lately was none of this (a farm with nothing to eat may still have a well) or
    // they had no room for its food, nor where they have been on this errand
    let what = if meds {
        MEDS
    } else if water {
        WATER
    } else {
        FOOD
    };
    let lately = |t: i64| tick - t < BARE_DAYS * s.ticks_per_day;
    let mut dry: BTreeSet<i64> = BTreeSet::new();
    if let Some(d) = w.dry.get(&(i as i64)).filter(|_| what == FOOD) {
        dry.extend(d.iter().filter(|x| lately(*x.1)).map(|x| *x.0));
    }
    if let Some(d) = bare_of(r, i) {
        dry.extend(d.iter().filter(|(k, t)| k.1 == what && lately(*t)).map(|(k, _)| k.0));
    }
    let stops = s.intents.stops.as_ref().and_then(|d| d.0.iter().find(|x| x.0 == i as i64));
    dry.extend(stops.iter().flat_map(|x| &x.1));
    let (x, y) = (ftf(h.x.data[i]), ftf(h.y.data[i]));
    let mut best: Option<(i32, f64)> = None;
    for &b in &cand {
        let bu = b as usize;
        let d = (ftf(wb.x.data[bu]) - x).hypot(ftf(wb.y.data[bu]) - y);
        // what they can tell from where they are: crowds and the dead only within sight
        let seen = d <= SEE_M;
        if b == i64::from(h.b.data[i])
            || wb.r#type.data[bu] == B_BUNKER
            || (seen && s.b_occ.data[bu] >= 2 * wb.cap.data[bu])
            || refused.contains(&b)
            || dry.contains(&b)
        {
            continue;
        }
        // what they expect to find there (a shop's usual shelves, a household's pantry, visible
        // water), never what is actually inside: a place found bare is reported dry above
        let supply = expected_stock(r, bu, water, meds);
        let occupied_home = seen && RESIDENTIAL.contains(&wb.r#type.data[bu]) && s.b_occ.data[bu] > 0;
        if supply.partial_cmp(&2.0) != Some(std::cmp::Ordering::Greater)
            || occupied_home
            || w.safe_places.contains_key(&b)
        {
            continue;
        }
        let danger = if seen { zc(r, bu) + f64::from(s.z_in_b.data[bu]) * 0.5 } else { 0.0 };
        let score = supply.min(60.0) / (1.0 + d / 1500.0) / (1.0 + danger);
        if best.is_none_or(|(_, v)| score > v) {
            best = Some((b as i32, score));
        }
    }
    best.map_or(-1, |x| x.0)
}

/// How far a resident can tell, from where they stand, how crowded a place is and whether the
/// dead are about it (the neighbourhood they search on foot).
pub(super) const SEE_M: f64 = 900.0;

/// What anyone would expect to find at `b` (food, water or chronic medicine), from what kind of
/// place it is: a shop's or pharmacy's usual shelves (as the map stocked them), a household's
/// ordinary pantry (more in the country), water by a well, a lake or a running tap. Never the
/// actual stock, which is learned by going there.
pub(super) fn expected_stock(r: &Run, b: usize, water: bool, meds: bool) -> f64 {
    let s = &r.snap.sim;
    let wb = &s.world.b;
    let sup = &s.supplies;
    let shelf = |ids: &[i64], vals: &[f64]| ids.binary_search(&(b as i64)).map_or(0.0, |k| vals[k]);
    let home = RESIDENTIAL.contains(&wb.r#type.data[b]) && wb.r#type.data[b] != B_NURSING;
    let rural = wb.town.data[b] < 0;
    if meds {
        return shelf(&sup.pharm.data, &sup.shelf_chronic.data);
    }
    if water {
        let mut v = shelf(&sup.shops.data, &sup.shelf_water.data) + if home { 5.0 } else { 0.0 };
        if wb.well.data[b] || wb.lakeside.data[b] || s.b_near_water.data[b] {
            v += 50.0;
        }
        if s.util.water_on {
            v += 30.0;
        }
        return v;
    }
    shelf(&sup.shops.data, &sup.shelf_food.data)
        + if home {
            if rural {
                60.0
            } else {
                20.0
            }
        } else {
            0.0
        }
}

/// `Sim.find_medical`
fn find_medical(r: &Run, w: &mut World, i: usize) -> i32 {
    let s = &r.snap.sim;
    let h = &s.H;
    let wb = &s.world.b;
    let mut cand = w.known_places(r, i);
    cand.extend(near_ids(r, i, 3000.0).into_iter().map(|b| b as i64));
    let refused = w.refused(r, i);
    // where they lately found nobody to help them and nothing to take
    let no_care = |b: i64| {
        let found = bare_of(r, i).and_then(|d| d.iter().find(|x| x.0 == (b, CARE)));
        found.is_some_and(|&(_, t)| s.tick - t < BARE_DAYS * s.ticks_per_day)
    };
    let (x, y) = (ftf(h.x.data[i]), ftf(h.y.data[i]));
    let mut best: Option<(i32, f64)> = None;
    for &b in &cand {
        if no_care(b) {
            continue;
        }
        let bu = b as usize;
        let d = (ftf(wb.x.data[bu]) - x).hypot(ftf(wb.y.data[bu]) - y);
        // up close they can tell who is there and whether the dead are; further off, they go by
        // what kind of place it is (a clinic or a hospital has staff; a pharmacy, medicine)
        let here = b == i64::from(h.b.data[i]);
        let seen = here || d <= SEE_M;
        if refused.contains(&b) || (seen && s.b_occ.data[bu] >= 2 * wb.cap.data[bu]) {
            continue;
        }
        let t = wb.r#type.data[bu];
        let mut medic = if here { w.medics[bu] > 0 } else { [B_CLINIC, B_HOSPITAL].contains(&t) };
        if here && h.medical.data[i] >= 6.0 && w.medics[bu] <= 1 {
            medic = false;
        }
        let stock = if here {
            ftf(wb.meds.data[bu]) + ftf(wb.chronic.data[bu]) / 100.0
        } else {
            1.0 + expected_stock(r, bu, false, true) / 100.0
        };
        let shop = [B_PHARMACY, B_CLINIC, B_HOSPITAL].contains(&t) && stock > 0.5;
        if !(medic || shop) {
            continue;
        }
        let danger = if seen { f64::from(s.z_in_b.data[bu]) + f64::from(s.b_pressure.data[bu]) / 10.0 } else { 0.0 };
        let sc = if medic { 3.0 } else { 1.0 } / (1.0 + d / 3000.0) / (1.0 + danger);
        if best.is_none_or(|(_, v)| sc > v) {
            best = Some((b as i32, sc));
        }
    }
    best.map_or(-1, |x| x.0)
}

/// `Sim.better_shelter`
fn better_shelter(r: &Run, w: &mut World, i: usize) -> Result<i32> {
    let s = &r.snap.sim;
    let h = &s.H;
    let wb = &s.world.b;
    let b0 = h.b.data[i];
    let q0 = if b0 >= 0 { ftf(s.b_shelter_q.data[b0 as usize]) } else { 0.0 };
    let better_by = r.cfg.f("shelter.better_by")?;
    let cand = near_ids(r, i, r.cfg.f("shelter.move_m")?);
    let refused = w.refused(r, i);
    let (x, y) = (ftf(h.x.data[i]), ftf(h.y.data[i]));
    // the state of a place (broken in, the dead at it, full) only within sight
    let seen = |b: usize| (ftf(wb.x.data[b]) - x).hypot(ftf(wb.y.data[b]) - y) <= SEE_M;
    let cand: Vec<usize> = cand
        .into_iter()
        .filter(|&b| {
            b as i32 != b0
                && ftf(s.b_shelter_q.data[b]) >= q0 + better_by
                && !(seen(b)
                    && (s.b_breached.data[b]
                        || s.z_in_b.data[b] != 0
                        || s.b_pressure.data[b] != 0
                        || s.b_occ.data[b] >= wb.cap.data[b]))
                && wb.r#type.data[b] != B_BUNKER
                && !wb.island.data[b]
                && !refused.contains(&(b as i64))
        })
        .collect();
    Ok(argmin_by(&cand, |b| {
        let near = seen(b);
        (ftf(wb.x.data[b]) - x).hypot(ftf(wb.y.data[b]) - y)
            + if near { 300.0 * zc(r, b) } else { 0.0 }
            + if near && RESIDENTIAL.contains(&wb.r#type.data[b]) && s.b_occ.data[b] > 0 { 600.0 } else { 0.0 }
    })
    .map_or(-1, |b| b as i32))
}

/// `Sim.find_people`
fn find_people(r: &Run, w: &mut World, i: usize) -> i32 {
    let (b, _) = best_safe_place(r, w, i);
    if b >= 0 {
        return b;
    }
    let s = &r.snap.sim;
    let h = &s.H;
    let wb = &s.world.b;
    let refused = w.refused(r, i);
    let near: Vec<usize> = near_ids(r, i, SEE_M)
        .into_iter()
        .filter(|&b| {
            s.b_occ.data[b] >= 2
                && b as i32 != h.b.data[i]
                && s.z_in_b.data[b] == 0
                && s.b_occ.data[b] < 2 * wb.cap.data[b]
                && !refused.contains(&(b as i64))
        })
        .collect();
    let (x, y) = (ftf(h.x.data[i]), ftf(h.y.data[i]));
    argmin_by(&near, |b| (ftf(wb.x.data[b]) - x).hypot(ftf(wb.y.data[b]) - y)).map_or(-1, |b| b as i32)
}

/// `Sim.rural_target`: a country place they know; chimney smoke by day; else a remote farm.
pub(super) fn rural_target(r: &mut Run, w: &mut World, g: &mut Generator, i: usize) -> Result<i32> {
    let mut refused = w.refused(r, i);
    // not straight back to the one they have just left for good reason
    let ai = &r.snap.sim.ai;
    if r.snap.sim.tick - i64::from(ai.left_t.data[i]) < LEFT_DAYS * r.snap.sim.ticks_per_day {
        refused.insert(i64::from(ai.left_b.data[i]));
    }
    let known = w.known_places(r, i);
    let found = {
        let s = &r.snap.sim;
        let h = &s.H;
        let wb = &s.world.b;
        let (x, y) = (ftf(h.x.data[i]), ftf(h.y.data[i]));
        let marina = s.world.pois.0.iter().find(|(n, _)| n == "marina").map_or(-1, |x| x.1);
        let boat = marina >= 0 && wb.boats.data[marina as usize] > 0;
        let cand: Vec<usize> = known
            .iter()
            .map(|&b| b as usize)
            .filter(|&b| {
                wb.town.data[b] < 0
                    && [B_FARMHOUSE, B_CABIN, B_HOUSE].contains(&wb.r#type.data[b])
                    && !s.b_breached.data[b]
                    && !refused.contains(&(b as i64))
                    && s.b_occ.data[b] < 2 * wb.cap.data[b]
                    && (boat || !wb.island.data[b])
            })
            .collect();
        argmin_by(&cand, |b| (ftf(wb.x.data[b]) - x).hypot(ftf(wb.y.data[b]) - y))
    };
    if let Some(b) = found {
        return Ok(b as i32);
    }
    // chimney smoke in the daytime
    if !w.night {
        let smoke = {
            let s = &r.snap.sim;
            let h = &s.H;
            let wb = &s.world.b;
            let (x, y) = (ftf(h.x.data[i]), ftf(h.y.data[i]));
            let cand: Vec<usize> = near_ids(r, i, 7000.0)
                .into_iter()
                .filter(|&b| {
                    wb.stove.data[b]
                        && s.b_occ.data[b] > 0
                        && wb.town.data[b] < 0
                        && s.b_occ.data[b] < 2 * wb.cap.data[b]
                        && !refused.contains(&(b as i64))
                })
                .collect();
            argmin_by(&cand, |b| (ftf(wb.x.data[b]) - x).hypot(ftf(wb.y.data[b]) - y))
        };
        if let Some(b) = smoke {
            learn(r, w, i, b as i64, "smoke");
            return Ok(b as i32);
        }
    }
    // otherwise: some remote farm out past the edge of town
    let _ = g.integers(0, 1_000_000_000)?;
    if w.farms.is_empty() {
        return Ok(-1);
    }
    let mut sample = [0i64; 24];
    g.integers_fill(0, w.farms.len() as i64, &mut sample)?;
    let s = &r.snap.sim;
    let h = &s.H;
    let wb = &s.world.b;
    let (x, y) = (ftf(h.x.data[i]), ftf(h.y.data[i]));
    let ok: Vec<(usize, f64)> = sample
        .iter()
        .map(|&k| w.farms[k as usize])
        .map(|b| (b, (ftf(wb.x.data[b]) - x).hypot(ftf(wb.y.data[b]) - y)))
        .filter(|&(b, d)| d > 3500.0 && d < 14000.0 && !s.b_breached.data[b] && s.b_occ.data[b] == 0)
        .collect();
    if ok.is_empty() {
        return Ok(-1);
    }
    let mut u = vec![0.0; ok.len()];
    g.uniform_fill(0.0, 1.0, &mut u)?;
    let mut best: Option<(usize, f64)> = None;
    for (k, &(b, d)) in ok.iter().enumerate() {
        let c = cell(r, ftf(wb.x.data[b]), ftf(wb.y.data[b]));
        let remote = -(z_far(r, c) as f64) - d / 4000.0 + u[k];
        if best.is_none_or(|(_, v)| remote > v) {
            best = Some((b, remote));
        }
    }
    Ok(best.map_or(-1, |x| x.0 as i32))
}

/// `Social.learn`: a place they now know of.
pub(super) fn learn(r: &mut Run, w: &mut World, i: usize, b: i64, via: &str) {
    if learn_quiet(r, w, i, b) {
        r.log(Ev::new("learn").i("a", i as i64).i("bld", b).s("via", via));
    }
}

/// [`learn`] without the line in the log; whether it was news to them.
pub(super) fn learn_quiet(r: &mut Run, w: &mut World, i: usize, b: i64) -> bool {
    if b == i64::from(r.snap.sim.H.home.data[i]) || w.known(r, i).contains(&b) {
        return false;
    }
    let known = &mut r.snap.sim.H.known.0;
    match w.known_ix.get(&(i as i64)) {
        Some(&k) => {
            // a set: kept sorted, as the save writes it
            let set = &mut known[k].1 .0;
            let at = set.partition_point(|&x| x < b);
            set.insert(at, b);
        }
        None => {
            w.known_ix.insert(i as i64, known.len());
            known.push((i as i64, crate::state::codec::Set(vec![b])));
        }
    }
    true
}

/// `Sim.walk_speed`
pub(super) fn walk_speed(r: &Run, i: usize) -> Result<f64> {
    let h = &r.snap.sim.H;
    let mut s = r.cfg.f("humans.walk_base_mps")? + r.cfg.f("humans.walk_per_fitness")? * ftf(h.fitness.data[i]);
    s *= (1.0 - ftf(h.injury.data[i]) / 12.0).max(0.25);
    // legs shattered, gone black, or gone (body.limbs_out)
    let legs = [4usize, 5].iter().filter(|&&k| h.part.data[i * 6 + k] >= 1.0 || h.pstage.data[i * 6 + k] >= 3).count();
    if legs > 0 {
        s *= if legs == 1 { 0.45 } else { 0.25 };
    }
    if h.hunger.data[i] > 5.0 {
        s *= 0.8;
    }
    if h.dependent.data[i] {
        s = s.min(0.9);
    }
    let ratio = load_kg(r, i)? / carry_kg(r, i)?.max(1.0);
    if ratio > 0.2 {
        let (floor, full) = (r.cfg.f("humans.carry.slow_floor")?, r.cfg.f("humans.carry.slow_at_full")?);
        s *= floor.max(if ratio <= 1.0 { 1.0 - full * ratio } else { 1.0 - full - 0.5 * (ratio - 1.0) });
    }
    Ok(s)
}

/// `Sim.carry_kg`: what person i can carry on foot all day, in kg.
pub(super) fn carry_kg(r: &Run, i: usize) -> Result<f64> {
    let h = &r.snap.sim.H;
    let kg = ftf(h.weight.data[i])
        * (r.cfg.f("humans.carry.base_frac")? + r.cfg.f("humans.carry.frac_per_strength")? * ftf(h.strength.data[i]));
    Ok((kg * (1.0 - ftf(h.injury.data[i]) / 10.0).max(0.2)).min(r.cfg.f("humans.carry.max_kg")?))
}

/// `Sim.load_kg`: what person i carries now.
pub(super) fn load_kg(r: &Run, i: usize) -> Result<f64> {
    let h = &r.snap.sim.H;
    let gun_kg = r
        .cfg
        .get("humans.carry.gun_kg")
        .and_then(serde_json::Value::as_array)
        .and_then(|v| v.get(h.gun.data[i] as usize).and_then(serde_json::Value::as_f64));
    Ok(ftf(h.food.data[i]) * r.cfg.f("humans.carry.food_kg")?
        + ftf(h.water.data[i]) * r.cfg.f("humans.carry.water_kg")?
        + gun_kg.unwrap_or(0.0)
        + f64::from(h.ammo.data[i]) * r.cfg.f("humans.carry.round_kg")?)
}

/// Where a trip leads.
#[derive(Clone, Copy)]
pub(super) enum Dest {
    B(i32),
    Exit(usize),
    Xy(f64, f64),
}

/// `Actions.travel`, up to the start of the trip: the trip itself is the movement stage's. A
/// way out past the dead is a fight at the door ([`door_fight`]).
#[allow(clippy::too_many_arguments)]
pub(super) fn travel(
    r: &mut Run,
    w: &mut World,
    g: &mut Generator,
    i: usize,
    dest: Dest,
    drive_ok: bool,
    night_walk: bool,
    t: &mut Tally,
) -> Result<()> {
    travel_x(r, w, g, i, dest, drive_ok, night_walk, false, t)
}

/// [`travel`], `alone` (nobody they lead comes along: an errand's runner).
#[allow(clippy::too_many_arguments)]
pub(super) fn travel_x(
    r: &mut Run,
    w: &mut World,
    g: &mut Generator,
    i: usize,
    dest: Dest,
    drive_ok: bool,
    night_walk: bool,
    alone: bool,
    t: &mut Tally,
) -> Result<()> {
    let tick = r.snap.sim.tick;
    let (b0, mode) = (r.snap.sim.H.b.data[i], r.snap.sim.H.mode.data[i]);
    if let Dest::B(b) = dest {
        if b < 0 {
            return Ok(());
        }
        if b == b0 && mode == M_INSIDE {
            r.snap.sim.H.moving.data[i] = false;
            return Ok(());
        }
    }
    // whom someone leads out here stays with them: a child always, anyone while they run from the
    // dead (a party that scattered at every scare would never be whole again)
    // (from a leader who stands there frozen, whoever can run does)
    let h = &r.snap.sim.H;
    let led = r.snap.sim.actions.tow.data[i];
    if mode == M_WALK && led >= 0 {
        let held = !h.moving.data[led as usize];
        if h.dependent.data[i] || h.action.data[i] == A_FLEE && !(held && h.age.data[i] >= 13) {
            return Ok(());
        }
    }
    let (tx, ty, dest_b) = {
        let s = &r.snap.sim;
        match dest {
            Dest::B(b) => (ftf(s.world.b.x.data[b as usize]), ftf(s.world.b.y.data[b as usize]), b),
            Dest::Exit(k) => {
                let n = s.world.exits[k].node as usize;
                (ftf(s.world.node_x.data[n]), ftf(s.world.node_y.data[n]), -1)
            }
            Dest::Xy(x, y) => (x, y, -1),
        }
    };
    // already in a car: change where it is going, and the way there
    if mode == M_VEHICLE {
        let v = r.snap.sim.H.veh.data[i] as usize;
        let exit = if let Dest::Exit(k) = dest { k as i32 } else { -1 };
        let db = if dest_b < 0 && exit < 0 {
            r.b_tree.as_ref().expect("b_tree").query([tx, ty], 1, f64::INFINITY)[0].1 as i32
        } else {
            dest_b
        };
        // a new way from where the car is (`Traffic.reroute`): the new destination only with a
        // way there; none, and the car keeps its old destination and route together
        if super::traffic::reroute(r, v, db, exit)? {
            t.rerouted += 1;
        } else {
            t.reroute_failed += 1;
        }
        r.snap.sim.H.moving.data[i] = true;
        return Ok(());
    }
    // already on the way in a car that has not pulled out yet (a pending trip): the same party,
    // the same car, a new destination
    {
        let h = &r.snap.sim.H;
        if mode == M_WALK && h.b.data[i] < 0 && h.moving.data[i] && h.rode.data[i] >= 0 {
            let party = towed_by(r, w, i);
            set_out(r, i, &party, dest_b, tx, ty, f64::from(h.speed.data[i]), h.rode.data[i]);
            t.rerouted += 1;
            return Ok(());
        }
    }
    let s = &r.snap.sim;
    let h = &s.H;
    let dist = (tx - ftf(h.x.data[i])).hypot(ty - ftf(h.y.data[i]));
    // the party: those they lead out of here, and those already on the way with them
    let mut party = if alone { vec![] } else { followers_here(r, w, i) };
    if !alone {
        for f in towed_by(r, w, i) {
            if !party.contains(&f) {
                party.push(f);
            }
        }
    }
    // (and they take the small ones of their own along who would stand there with the one who froze)
    if mode == M_WALK && led >= 0 && !r.snap.sim.H.moving.data[led as usize] && r.snap.sim.H.age.data[i] >= 16 {
        let hh = &r.snap.sim.H.hh.data;
        let small = |f: usize| r.snap.sim.H.dependent.data[f] || r.snap.sim.H.age.data[f] < 13;
        let own = towed_by(r, w, led as usize).into_iter().filter(|&f| f != i && hh[f] == hh[i] && small(f));
        let own: Vec<usize> = own.filter(|f| !party.contains(f)).collect();
        party.extend(own);
    }
    // a crowd doesn't walk behind one leader
    let mut others = vec![];
    let mut leaves = false;
    if !alone && !party.is_empty() {
        match super::parting::way(r, w, i, &party)? {
            Some(super::parting::Way::Errand(own)) => party = own,
            Some(super::parting::Way::Leaves(own)) => (party, leaves) = (own, true),
            Some(super::parting::Way::Parts(own, rest)) => (party, others) = (own, rest),
            None => {}
        }
    }
    let no_engines = group_of(r, w, i).is_some_and(|gr| gr.no_engines);
    let (s, h) = (&r.snap.sim, &r.snap.sim.H);
    let wb = &s.world.b;
    let island = (dest_b >= 0 && wb.island.data[dest_b as usize]) || (b0 >= 0 && wb.island.data[b0 as usize]);
    let recent_jam = tick - i64::from(s.actions.abandon_tick.data[i]) < s.ticks_per_day / 2;
    let mut car = None;
    if mode == M_INSIDE
        && drive_ok
        && !no_engines
        && !island
        && (dist > 1500.0 || party.iter().any(|&f| !h.mobile.data[f]))
        && !recent_jam
        && !(night_walk && h.knows_sound_rule.data[i])
        && h.age.data[i] >= 15
    {
        // the whole party rides, or nobody does: no child is put on the road on foot beside a
        // car (Python sends whoever has no seat walking alone)
        car = w.parked_vehicle(r, b0, i).filter(|&v| party.len() < super::routine::seats(r.snap.sim.V.kind.data[v]));
    }
    // on foot: someone who cannot walk is not left behind, and is not walked out either
    if car.is_none() && party.iter().any(|&f| !r.snap.sim.H.mobile.data[f]) {
        let h = &mut r.snap.sim.H;
        h.target_b.data[i] = dest_b;
        h.dest_x.data[i] = tx as f32;
        h.dest_y.data[i] = ty as f32;
        h.moving.data[i] = false;
        t.party_cannot_walk += 1;
        return Ok(());
    }
    if leaves {
        super::parting::leaves(r, w, i, &party)?;
    }
    // the dead inside or at the doors: getting out is a fight (`Actions.exit_building`), for
    // the one leading and then each of the party still inside with them. Python lets drivers
    // reach the car untouched; here the door is the door, car or not.
    if mode == M_INSIDE && b0 >= 0 && {
        let s = &r.snap.sim;
        let bu = b0 as usize;
        let bb = if s.world.b.r#type.data[bu] == B_BUNKER { s.world.b.parent.data[bu] as usize } else { bu };
        s.z_in_b.data[bb] > 0 || s.b_pressure.data[bb] > 0
    } {
        let mut c = super::encounter::Ctx::new(r)?;
        c.w = Some(std::mem::take(w));
        let res = door_fight(r, g, &mut c, i, b0, &mut party, t);
        *w = c.w.take().expect("world");
        if !res? {
            return Ok(());
        }
    }
    let speed = match car {
        Some(v) => {
            if let Some(list) = w.parked.get_mut(&b0) {
                list.retain(|&k| k != v);
            }
            f64::from(super::routine::CAR_MPS)
        }
        None => {
            let mut sp = walk_speed(r, i)?;
            for &f in &party {
                sp = sp.min(walk_speed(r, f)?);
            }
            sp
        }
    };
    let rode = car.map_or(-1, |v| v as i32);
    if !alone {
        super::apart::leave_waiting(r, w, i, &party)?;
    }
    super::apart::leave_word(r, w, i, &party, dest_b, matches!(dest, Dest::Exit(_)));
    set_out(r, i, &party, dest_b, tx, ty, speed, rode);
    for &f in &party {
        w.towed.entry(i).or_default().push(f);
    }
    t.departed += 1;
    if car.is_some() {
        let ev = Ev::new("drive").i("a", i as i64).i("v", rode as i64);
        let ev = match dest {
            Dest::B(b) => ev.i("to", i64::from(b)),
            Dest::Exit(k) => ev.i("exit", k as i64),
            Dest::Xy(..) => ev,
        };
        r.log(ev.i("n", 1 + party.len() as i64));
    }
    // (what they leave behind shows that they went in a hurry: a home, not a place they were passing through)
    let act = r.snap.sim.H.action.data[i];
    if mode == M_INSIDE && b0 >= 0 && r.snap.sim.H.home.data[i] == b0 && [4, 5, 11, 12].contains(&act) {
        let ev = Ev::new("leaves_home").i("a", i as i64).i("bld", i64::from(b0)).i("n", 1 + party.len() as i64);
        r.log(ev.s("why", action_name(act)).i("car", i64::from(car.is_some())));
    }
    if others.is_empty() {
        return Ok(());
    }
    super::parting::part(r, w, g, i, &party, others, t)
}

/// The way out of `b0` past the dead (`Actions.exit_building`): `i` first; if they make it,
/// each of the party still in there after them. Those who die drop out of the party. False if
/// `i` did not come out alive (the party stays inside).
#[allow(clippy::too_many_arguments)]
fn door_fight(
    r: &mut Run,
    g: &mut Generator,
    c: &mut super::encounter::Ctx,
    i: usize,
    b0: i32,
    party: &mut Vec<usize>,
    t: &mut Tally,
) -> Result<bool> {
    let log = |d: super::encounter::DoorFight, t: &mut Tally| {
        t.door_exits += 1;
        t.door_fights += u64::from(d.fought);
        t.door_slipped += u64::from(d.slipped);
        t.door_deaths += u64::from(!d.alive);
    };
    let d = super::encounter::exit_building(r, g, c, i)?;
    log(d, t);
    if !d.alive {
        return Ok(false);
    }
    let mut kept = Vec::with_capacity(party.len());
    for &f in party.iter() {
        let (alive, mode, fb) = {
            let h = &r.snap.sim.H;
            (h.alive.data[f], h.mode.data[f], h.b.data[f])
        };
        if alive && mode == M_INSIDE && fb == b0 {
            let d = super::encounter::exit_building(r, g, c, f)?;
            log(d, t);
            if !d.alive {
                continue;
            }
        }
        if r.snap.sim.H.alive.data[f] {
            kept.push(f);
        }
    }
    *party = kept;
    Ok(true)
}

/// Who keeps `i` where they are: someone they would lead out of here who cannot walk, with no
/// car here that takes them all.
fn kept_here(r: &Run, w: &World, i: usize) -> Option<usize> {
    let b = r.snap.sim.H.b.data[i];
    let party = followers_here(r, w, i);
    let f = party.iter().copied().find(|&f| !r.snap.sim.H.mobile.data[f])?;
    let car = w.parked_vehicle(r, b, i).filter(|_| r.snap.sim.H.age.data[i] >= 15);
    match car {
        Some(v) if party.len() < super::routine::seats(r.snap.sim.V.kind.data[v]) => None,
        _ => Some(f),
    }
}

/// Those `i` tows now (a pending party: on the way with them, not set off on their own).
fn towed_by(r: &Run, w: &World, i: usize) -> Vec<usize> {
    let s = &r.snap.sim;
    let mut out: Vec<usize> = w
        .towed
        .get(&i)
        .map(|v| v.iter().copied().filter(|&f| s.actions.tow.data[f] == i as i32 && s.H.alive.data[f]).collect())
        .unwrap_or_default();
    out.sort_unstable();
    out.dedup();
    out
}

/// `i` and the party set out together (or, already out, go on to somewhere new): one
/// destination, one pace, one car or none; the party towed by `i`, as routines leave theirs.
#[allow(clippy::too_many_arguments)]
fn set_out(r: &mut Run, i: usize, party: &[usize], dest_b: i32, tx: f64, ty: f64, speed: f64, rode: i32) {
    let s = &mut r.snap.sim;
    for (k, &p) in std::iter::once(&i).chain(party).enumerate() {
        let h = &mut s.H;
        h.b.data[p] = -1;
        h.mode.data[p] = M_WALK;
        h.floor.data[p] = 0;
        h.moving.data[p] = true;
        h.asleep.data[p] = false;
        h.target_b.data[p] = dest_b;
        h.dest_x.data[p] = tx as f32;
        h.dest_y.data[p] = ty as f32;
        h.speed.data[p] = speed as f32;
        h.rode.data[p] = rode;
        s.H.path.0.retain(|(q, _)| *q != p as i64);
        if k > 0 {
            s.actions.tow.data[p] = i as i32;
            s.actions.commute.data[p] = false;
        } else {
            // (someone led by another who sets off somewhere themselves lets go of them: two who
            // each follow the other would walk in circles until they die of thirst)
            s.actions.tow.data[p] = -1;
        }
    }
}

/// `f` goes where `leader` goes from now on, and whoever followed `f` with them; a leader who was following
/// `f`, straight or through others, no longer does. (Everyone on the way together follows the same one.)
pub(super) fn lead(r: &mut Run, w: &mut World, leader: usize, f: usize) {
    let theirs = towed_by(r, w, f);
    let tow = &mut r.snap.sim.actions.tow.data;
    // (nobody is led in a circle, so the way up from the leader ends)
    let mut top = leader;
    while top != f && tow[top] >= 0 {
        top = tow[top] as usize;
    }
    if top == f {
        tow[leader] = -1;
        top = leader;
    }
    for q in std::iter::once(f).chain(theirs).filter(|&q| q != top) {
        tow[q] = top as i32;
        w.towed.entry(top).or_default().push(q);
    }
}

/// `Sim.nearest_shelter`
pub(super) fn nearest_shelter(r: &Run, w: &mut World, i: usize, away: bool) -> Result<i32> {
    let s = &r.snap.sim;
    let h = &s.H;
    let wb = &s.world.b;
    let (x, y) = (ftf(h.x.data[i]), ftf(h.y.data[i]));
    let mut cand = near_ids(r, i, 700.0);
    if cand.is_empty() {
        let tree = r.b_tree.as_ref().expect("b_tree");
        cand = tree.query([x, y], 8, f64::INFINITY).into_iter().map(|x| x.1).filter(|&b| b < wb.x.data.len()).collect();
    }
    let refused = w.refused(r, i);
    let mut cand: Vec<usize> = cand
        .into_iter()
        .filter(|&b| {
            // (a far fallback's state is not known from here: only within sight)
            let seen = (ftf(wb.x.data[b]) - x).hypot(ftf(wb.y.data[b]) - y) <= SEE_M;
            b as i32 != h.b.data[i]
                && !(seen
                    && (s.b_breached.data[b]
                        || s.z_in_b.data[b] != 0
                        || s.b_pressure.data[b] != 0
                        || s.b_occ.data[b] >= 2 * wb.cap.data[b]))
                && wb.r#type.data[b] != B_BUNKER
                && !wb.island.data[b]
                && !refused.contains(&(b as i64))
        })
        .collect();
    if cand.is_empty() {
        return Ok(-1);
    }
    let mut desp = 0.0;
    if w.shelter_on {
        let close = f64::from(s.z_cnt3.data[cell(r, x, y)]);
        desp = (close / r.cfg.f("shelter.desperate_close")?).min(1.0);
        if away {
            desp = desp.max(0.5);
        }
        let (min_q, any_at) = (r.cfg.f("shelter.min_q")?, r.cfg.f("shelter.any_at")?);
        cand.retain(|&b| ftf(s.b_shelter_q.data[b]) >= min_q || desp >= any_at);
        if cand.is_empty() {
            return Ok(-1);
        }
    }
    let poor_m = r.cfg.f("shelter.poor_m")?;
    let cen = if away { zombie_centroid(r, x, y, 400.0) } else { None };
    Ok(argmin_by(&cand, |b| {
        let (bx, by) = (ftf(wb.x.data[b]), ftf(wb.y.data[b]));
        let d = (bx - x).hypot(by - y);
        let full = s.b_occ.data[b] >= wb.cap.data[b];
        let mut sc = d + 250.0 * zc(r, b) + if full { 400.0 } else { 0.0 };
        if w.shelter_on {
            sc += (1.0 - ftf(s.b_shelter_q.data[b])) * poor_m * (1.0 - desp);
        }
        if let Some((cx, cy)) = cen {
            let toward = ((bx - x) * (cx - x) + (by - y) * (cy - y)) / (d + 1.0);
            sc += toward.max(0.0) * 2.0;
            sc += if d < 120.0 { 300.0 } else { 0.0 };
        }
        sc
    })
    .map_or(-1, |b| b as i32))
}

/// `Sim.zombie_centroid`: where the dead in the street within `rad` are, on average.
fn zombie_centroid(r: &Run, x: f64, y: f64, rad: f64) -> Option<(f64, f64)> {
    let z = &r.snap.sim.Z;
    let (mut sx, mut sy, mut n) = (0.0f64, 0.0f64, 0usize);
    for k in 0..z.n as usize {
        let (zx, zy) = (ftf(z.x.data[k]), ftf(z.y.data[k]));
        if (zx - x).abs() < rad
            && (zy - y).abs() < rad
            && z.alive.data[k]
            && z.b.data[k] < 0
            && (zx - x).hypot(zy - y) < rad
        {
            sx += zx;
            sy += zy;
            n += 1;
        }
    }
    (n > 0).then_some((sx / n as f64, sy / n as f64))
}

/// `Sim.evac_exit`: the exit they were told of, unless closed; else the nearest major one open.
fn evac_exit(r: &Run, i: usize) -> usize {
    let s = &r.snap.sim;
    let w = &s.world;
    let closed = |name: &str| s.evacuation.closed.0.iter().find(|(n, _)| n == name).map_or(0, |x| x.1);
    let e = w.evac_exit as usize;
    if s.H.heard_evac.data[i] && closed(&w.exits[e].name) <= s.tick {
        return e;
    }
    let (x, y) = (ftf(s.H.x.data[i]), ftf(s.H.y.data[i]));
    let major: Vec<usize> = (0..w.exits.len()).filter(|&k| !w.exits[k].minor.unwrap_or(false)).collect();
    let open: Vec<usize> = major.iter().copied().filter(|&k| closed(&w.exits[k].name) <= s.tick).collect();
    let pick = if open.is_empty() { major } else { open };
    argmin_by(&pick, |k| {
        let n = w.exits[k].node as usize;
        (ftf(w.node_x.data[n]) - x).hypot(ftf(w.node_y.data[n]) - y)
    })
    .unwrap_or(e)
}

/// `Sim.family_meeting_point`: a child of theirs under 16 not with them first, where they expect
/// the child to be; else where the children are with them; else home. Never anyone's actual
/// whereabouts unseen.
fn family_meeting_point(r: &Run, i: usize) -> i32 {
    let h = &r.snap.sim.H;
    let mut near = -1;
    for &m in &h.hh_members[h.hh.data[i] as usize] {
        let m = m as usize;
        if m == i
            || !h.alive.data[m]
            || h.mode.data[m] == M_ESCAPED
            || !(h.dependent.data[m] || h.age.data[m] < super::apart::YOUNG)
            || !super::perceive::is_kin(r, i, m)
        {
            continue;
        }
        if seen_with(r, i, m) {
            if h.b.data[i] >= 0 {
                near = h.b.data[i];
            }
            continue;
        }
        if !super::apart::is_missed(r, i, m) {
            continue;
        }
        let b = expected_at(r, i, m);
        if b >= 0 {
            return b;
        }
    }
    if near >= 0 {
        near
    } else {
        h.home.data[i]
    }
}

/// `Actions.start` for the actions ported here.
pub(super) fn start(
    r: &mut Run,
    w: &mut World,
    g: &mut Generator,
    i: usize,
    a: i8,
    tgt: i32,
    t: &mut Tally,
) -> Result<()> {
    let tick = r.snap.sim.tick;
    let prev = r.snap.sim.H.action.data[i];
    {
        let s = &mut r.snap.sim;
        s.actions.commute.data[i] = false;
        s.H.action.data[i] = a;
        if a != prev {
            s.H.action_tick.data[i] = tick as i32;
        }
        s.H.target_b.data[i] = tgt;
    }
    let mode = r.snap.sim.H.mode.data[i];
    match a {
        A_STAY => {
            if mode == M_WALK && !r.snap.sim.H.moving.data[i] {
                let b = nearest_shelter(r, w, i, false)?;
                travel(r, w, g, i, Dest::B(b), true, false, t)?;
            }
        }
        A_HIDE => {
            if mode == M_WALK {
                r.snap.sim.H.moving.data[i] = false;
            }
        }
        A_FORTIFY | A_FORAGE => r.snap.sim.actions.until.data[i] = (tick + 24) as i32,
        A_HARVEST => {
            r.snap.sim.actions.until.data[i] = (tick + 36) as i32;
            let b = r.snap.sim.H.b.data[i];
            r.log(Ev::new("harvest_start").i("a", i as i64).i("bld", i64::from(b)));
        }
        A_REUNITE => {
            let b = family_meeting_point(r, i);
            travel(r, w, g, i, Dest::B(b), true, false, t)?;
        }
        A_EVACUATE => {
            let ex = evac_exit(r, i);
            let days = days_elapsed(r);
            let walked = &mut r.snap.sim.actions.walked_out;
            if days >= 4.0 && a != prev && !walked.0.contains(&(i as i64)) {
                walked.0.push(i as i64);
                let n = r.snap.sim.actions.tow.data.iter().filter(|&&x| x == i as i32).count() as i64;
                let name = r.snap.sim.world.exits[ex].name.clone();
                let mut ev = Ev::new("walk_out").i("a", i as i64).s("exit", &name);
                if mode == M_VEHICLE {
                    ev = ev.raw("car", "true".into());
                }
                if n > 0 {
                    ev = ev.i("n", n);
                }
                r.log(ev);
            }
            travel(r, w, g, i, Dest::Exit(ex), true, false, t)?;
        }
        A_FLEE => {
            r.snap.sim.actions.fled_tick.data[i] = tick as i32;
            if mode == M_VEHICLE {
                abandon(r, w, g, i, t)?;
            } else {
                flee(r, w, g, i, t)?;
            }
        }
        A_APPROACH => approach(r, w, g, i, t)?,
        A_HELP => help(r, w, g, i, t)?,
        A_LEAVE_GROUP => {
            leave_group(r, w, i, false, "decided to go")?;
            r.snap.sim.actions.tow.data[i] = -1;
            t.left_group += 1;
        }
        A_SCAVENGE if tgt >= 0 && food_run(r, w, g, i, tgt, t)? => {}
        A_SCAVENGE | A_SEEK_MEDICAL if tgt >= 0 => {
            let alone = r.snap.sim.H.mode.data[i] == M_INSIDE && kept_here(r, w, i).is_some();
            travel_x(r, w, g, i, Dest::B(tgt), true, false, alone, t)?;
        }
        A_SEEK_SAFE | A_GO_RURAL | A_JOIN | A_RESCUE | A_ERRAND | A_RAID if tgt >= 0 => {
            travel(r, w, g, i, Dest::B(tgt), true, a == A_GO_RURAL, t)?;
        }
        A_GUARD if tgt >= 0 => {
            // at the post already: there they stand (Python sends them to another spot by the road
            // every few minutes, and a post counts nobody who is walking)
            let (h, post) = (&r.snap.sim.H, &r.snap.sim.posts[tgt as usize]);
            let (dx, dy) = (ftf(h.x.data[i]) - post.x, ftf(h.y.data[i]) - post.y);
            if h.mode.data[i] == M_WALK && h.b.data[i] < 0 && dx.hypot(dy) <= POST_M {
                r.snap.sim.H.moving.data[i] = false;
                return Ok(());
            }
            let (x, y) = post_xy(r, g, tgt as usize)?;
            travel(r, w, g, i, Dest::Xy(x, y), true, false, t)?;
        }
        A_LURE => lure(r, g, i)?,
        A_BUNKER => bunker(r, w, g, i, tgt)?,
        A_OFFROAD => {
            let v = r.snap.sim.H.veh.data[i];
            if v < 0 || driver_of(r, v as usize) != i as i64 {
                // not at the wheel (never offered): sit tight
                r.snap.sim.H.action.data[i] = A_WAIT_CAR;
            } else {
                r.snap.sim.actions.offroad_tick.data[i] = tick as i32;
                if !start_offroad(r, w, v as usize) {
                    r.snap.sim.H.action.data[i] = A_WAIT_CAR;
                }
            }
        }
        A_ABANDON_CAR => abandon(r, w, g, i, t)?,
        A_WAIT_CAR => {
            let v = r.snap.sim.H.veh.data[i];
            let s = &mut r.snap.sim;
            if v >= 0 {
                let v = v as usize;
                if s.H.knows_sound_rule.data[i] && s.V.engine.data[v] && s.V.stuck.data[v] > 3 {
                    s.V.engine.data[v] = false;
                }
            }
        }
        A_ISOLATE => {
            if prev != A_ISOLATE {
                isolate(r, w, i)?;
            }
        }
        A_CONCEAL => {
            if !r.snap.sim.actions.concealed.data[i] {
                r.snap.sim.actions.concealed.data[i] = true;
                r.log(Ev::new("conceal").i("a", i as i64));
            }
            // ...and carry on as before: with the group, or wherever they were
            let follower = group_of(r, w, i).is_some_and(|gr| gr.leader != i as i64);
            r.snap.sim.H.action.data[i] = if follower {
                A_FOLLOW
            } else if prev != A_CONCEAL {
                prev
            } else {
                A_STAY
            };
        }
        A_CONFESS => confess(r, w, g, i, t)?,
        A_FOLLOW => catch_up(r, w, g, i, t)?,
        _ => {}
    }
    Ok(())
}

/// Someone who follows a leader but stands in the street with nobody leading them.
fn stray(r: &Run, w: &World, i: usize) -> bool {
    let s = &r.snap.sim;
    s.H.mode.data[i] == M_WALK
        && s.H.b.data[i] < 0
        && s.H.rode.data[i] < 0
        && s.actions.tow.data[i] < 0
        && s.H.action.data[i] == A_FOLLOW
        && group_of(r, w, i).is_some_and(|g| g.leader != i as i64)
}

/// In the street, going nowhere and led by nobody: whoever "follows" like this thinks again soon.
fn left_standing(r: &Run, i: usize) -> bool {
    let s = &r.snap.sim;
    let h = &s.H;
    h.mode.data[i] == M_WALK && h.b.data[i] < 0 && !h.moving.data[i] && s.actions.tow.data[i] < 0
}

/// Where a follower in the street finds their people: with the leader close by, else (as a
/// building) at the group's own place or behind the door they can see the leader is at.
enum Whereabouts {
    Beside(usize),
    At(i32),
}

fn whereabouts(r: &Run, w: &mut World, i: usize) -> Option<Whereabouts> {
    let g = group_of(r, w, i)?;
    let (l, base) = (g.leader as usize, g.base_b);
    let h = &r.snap.sim.H;
    let d = (ftf(h.x.data[l]) - ftf(h.x.data[i])).hypot(ftf(h.y.data[l]) - ftf(h.y.data[i]));
    if h.mode.data[l] == M_WALK && d <= SAME_WAY_OUT_M {
        return Some(Whereabouts::Beside(l));
    }
    let at = i64::from(h.b.data[l]);
    let refused = w.refused(r, i);
    let open = |b: i64| b >= 0 && !refused.contains(&b) && !super::scarcity::barred_from(r, i, b);
    if h.mode.data[l] == M_INSIDE && d <= SEE_M && open(at) {
        return Some(Whereabouts::At(at as i32));
    }
    open(base).then_some(Whereabouts::At(base as i32))
}

/// A follower in the street falls in behind the leader, or goes to where the others are. A
/// leader who was walking behind them takes over.
fn catch_up(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, t: &mut Tally) -> Result<()> {
    if !stray(r, w, i) {
        return Ok(());
    }
    match whereabouts(r, w, i) {
        Some(Whereabouts::Beside(l)) => {
            let led = r.snap.sim.actions.tow.data[l] >= 0;
            lead(r, w, l, i);
            let s = &mut r.snap.sim;
            s.H.moving.data[i] = true;
            s.H.path.0.retain(|(k, _)| *k != i as i64);
            if led && s.actions.tow.data[l] < 0 {
                s.H.decide_now.data[l] = true;
            }
        }
        Some(Whereabouts::At(b)) => {
            let h = &r.snap.sim.H;
            if !(h.moving.data[i] && h.target_b.data[i] == b) {
                travel(r, w, g, i, Dest::B(b), true, false, t)?;
            }
        }
        None => {}
    }
    Ok(())
}

/// `Actions._flee`
fn flee(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    let (b, floor) = (r.snap.sim.H.b.data[i], r.snap.sim.H.floor.data[i]);
    if b >= 0
        && r.snap.sim.world.b.floors.data[b as usize] > 1
        && floor > 0
        && nerve_eff(r, i) < 3.5
        && r.snap.sim.z_in_b.data[b as usize] > 0
    {
        // panicked: run for the lifts, which open in the lobby
        move_inside(r, g, i, b, 0)?;
        r.log(Ev::new("lifts").i("a", i as i64).i("bld", i64::from(b)));
        return Ok(());
    }
    let keep = r.snap.sim.actions.flee_to.data[i];
    let dest = if keep >= 0
        && keep != b
        && tick - i64::from(r.snap.sim.actions.flee_set.data[i]) < 24
        && shelter_ok(r, w, i, keep as usize)
    {
        keep
    } else {
        let d = nearest_shelter(r, w, i, true)?;
        r.snap.sim.actions.flee_to.data[i] = d;
        r.snap.sim.actions.flee_set.data[i] = tick as i32;
        d
    };
    if dest >= 0 {
        let drive_ok = b >= 0 && r.snap.sim.z_in_b.data[b as usize] == 0;
        return travel(r, w, g, i, Dest::B(dest), drive_ok, false, t);
    }
    if r.snap.sim.H.mode.data[i] == M_WALK {
        // no door to run for: straight away from them
        let h = &r.snap.sim.H;
        let (x, y) = (ftf(h.x.data[i]), ftf(h.y.data[i]));
        let ang = if let Some((cx, cy)) = zombie_centroid(r, x, y, 600.0) {
            (y - cy).atan2(x - cx) + g.normal(0.0, 0.3)?
        } else if h.moving.data[i] && (ftf(h.dest_x.data[i]) != x || ftf(h.dest_y.data[i]) != y) {
            (ftf(h.dest_y.data[i]) - y).atan2(ftf(h.dest_x.data[i]) - x)
        } else {
            g.uniform(0.0, 2.0 * std::f64::consts::PI)?
        };
        return travel(r, w, g, i, Dest::Xy(x + 400.0 * ang.cos(), y + 400.0 * ang.sin()), true, false, t);
    }
    Ok(())
}

/// `Sim.shelter_ok`
fn shelter_ok(r: &Run, w: &mut World, i: usize, b: usize) -> bool {
    let s = &r.snap.sim;
    if s.b_breached.data[b]
        || s.z_in_b.data[b] > 0
        || s.b_pressure.data[b] > 0
        || s.b_occ.data[b] >= 2 * s.world.b.cap.data[b]
    {
        return false;
    }
    !w.refused(r, i).contains(&(b as i64))
}

/// Someone out for a place whom the dead turn back for the second time gives that place up for the
/// rest of the day, and thinks of another or stays where they are. (Python's people went for the
/// same door, or for two in turn, every quarter of an hour until they were caught.)
/// Nobody gives up their own home that way, or the place they were sent out from.
fn turned_back(r: &Run, w: &mut World, c: &Ctx, i: usize, was: (i8, i32), now: (i8, i32)) {
    let (out, b) = (OUT_FOR.contains(&was.0), i64::from(was.1));
    let s = &r.snap.sim;
    let base = s.intents.of.0.iter().find(|x| x.0 == i as i64).map(|x| x.1.base);
    if !out || b < 0 || now == was || c.danger < 1.0 || was.1 == s.H.home.data[i] || base == Some(b) || was.1 == c.b {
        return;
    }
    if !(REACTIVE.contains(&now.0) || now.0 == A_STAY || OUTDOOR_MOVES.contains(&now.0)) {
        return;
    }
    let shun = w.doors(r, i as i64).get_or_insert_with(BTreeMap::new);
    // (that they were turned back once is kept under the place's negative)
    let (once, until) = (-1 - b, s.tick + s.ticks_per_day / 3);
    if shun.get(&once).is_some_and(|&t| t > s.tick) {
        let t = shun.entry(b).or_insert(until);
        *t = until.max(*t);
    } else {
        shun.insert(once, until);
    }
}

/// The `mind` block after a choice: driven off (a scare), waiting them out (paused), or a plan.
fn remember(r: &mut Run, w: &mut World, c: &Ctx, i: usize, a: i8, tgt: i32) -> Result<()> {
    let tick = r.snap.sim.tick as i32;
    if a == A_FLEE && (c.close > 0 || c.pressure > 0 || c.z_floor > 0) {
        return scared(r, w, c, i);
    }
    let plan_a = r.snap.sim.ai.plan_a.data[i];
    if a == A_STAY && OUTDOOR_MOVES.contains(&plan_a) && low(r, c, i)? {
        r.snap.sim.ai.paused.data[i] = true;
        return Ok(());
    }
    if !REACTIVE.contains(&a) || (a == A_HIDE && !danger_now(c)) {
        let ai = &mut r.snap.sim.ai;
        if a != ai.plan_a.data[i] || tgt != ai.plan_t.data[i] {
            if ai.plan_a.data[i] >= 0 {
                ai.prev_a.data[i] = ai.plan_a.data[i];
                ai.prev_t.data[i] = ai.plan_t.data[i];
                ai.prev_tick.data[i] = tick;
            }
            ai.plan_tick.data[i] = tick;
            if OUTDOOR_MOVES.contains(&a) && c.inside && tgt != c.b {
                ai.left_b.data[i] = c.b;
                ai.left_t.data[i] = tick;
            }
        }
        ai.plan_a.data[i] = a;
        ai.plan_t.data[i] = tgt;
        ai.paused.data[i] = false;
    }
    Ok(())
}

/// `i` was driven off by the dead: when, and where they were (what `lying_low` goes by).
fn scare(r: &mut Run, c: &Ctx, i: usize) -> Result<(f64, f64)> {
    let tick = r.snap.sim.tick;
    let (x, y) = (ftf(r.snap.sim.H.x.data[i]), ftf(r.snap.sim.H.y.data[i]));
    let (sx, sy) = if c.inside && (c.z_floor > 0 || c.z_bld > 0 || c.breached) {
        let wb = &r.snap.sim.world.b;
        (ftf(wb.x.data[c.b as usize]), ftf(wb.y.data[c.b as usize]))
    } else {
        zombie_centroid(r, x, y, 150.0).unwrap_or((x, y))
    };
    let rad = r.cfg.f("mind.scare_radius_m")?;
    let hold = scare_hold(r, i)?;
    let ai = &r.snap.sim.ai;
    let again = tick - i64::from(ai.scare_t.data[i]) < hold + r.snap.sim.ticks_per_day / 4
        && (sx - ftf(ai.scare_x.data[i])).hypot(sy - ftf(ai.scare_y.data[i])) < 1.5 * rad;
    let n = if again { (ai.scare_n.data[i] + 1).min(4) } else { 1 };
    {
        let ai = &mut r.snap.sim.ai;
        ai.scare_n.data[i] = n;
        ai.scare_x.data[i] = sx as f32;
        ai.scare_y.data[i] = sy as f32;
        ai.scare_t.data[i] = tick as i32;
        ai.ran_x.data[i] = x as f32;
        ai.ran_y.data[i] = y as f32;
    }
    Ok((sx, sy))
}

/// `AI.scared`: remember where the dead drove them off, and keep away from the doors around it.
fn scared(r: &mut Run, w: &mut World, c: &Ctx, i: usize) -> Result<()> {
    let (sx, sy) = scare(r, c, i)?;
    let rad = r.cfg.f("mind.scare_radius_m")?;
    let until = r.snap.sim.tick + scare_hold(r, i)?;
    let keep = i64::from(r.snap.sim.actions.flee_to.data[i]);
    let mut doors: Vec<i64> =
        r.b_tree.as_ref().expect("b_tree").query_ball_point([sx, sy], rad).into_iter().map(|b| b as i64).collect();
    let pt = r.snap.sim.ai.plan_t.data[i];
    if pt >= 0 {
        let wb = &r.snap.sim.world.b;
        let d = (ftf(wb.x.data[pt as usize]) - sx).hypot(ftf(wb.y.data[pt as usize]) - sy);
        if d < r.cfg.f("mind.scare_plan_m")? {
            doors.push(i64::from(pt));
        }
    }
    let shun = w.doors(r, i as i64).get_or_insert_with(BTreeMap::new);
    for b in doors {
        if b != keep && shun.get(&b).copied().unwrap_or(0) < until {
            shun.insert(b, until);
        }
    }
    Ok(())
}

/// When to think again.
fn next_time(r: &mut Run, g: &mut Generator, c: &Ctx, i: usize, a: i8) -> Result<()> {
    let nxt = if c.close > 0 || c.pressure > 0 || c.z_bld > 0 || [A_FIGHT, A_FLEE, A_FREEZE, A_APPROACH].contains(&a) {
        r.cfg.i("humans.decide_interval_alert_ticks")?
    } else if c.danger > 1.5 || [A_HIDE, A_WAIT_CAR, A_ABANDON_CAR].contains(&a) || a == A_FOLLOW && left_standing(r, i)
    {
        12
    } else if c.danger > 0.5 {
        24
    } else if r.snap.sim.H.moving.data[i] {
        36
    } else if a == A_FOLLOW {
        r.cfg.i("humans.decide_interval_calm_ticks")? * 2
    } else {
        r.cfg.i("humans.decide_interval_calm_ticks")?
    };
    let j = g.integers(0, 3)?;
    // (fear roots nobody to the street for more than five minutes)
    let wait = if since_held(&r.snap.sim, i, r.snap.sim.tick) == 0 { 1 } else { nxt + j };
    r.snap.sim.H.next_decide.data[i] = (r.snap.sim.tick + wait) as i32;
    Ok(())
}

/// The `decide` event, as `run.log_decisions` asks (`all`, `notable`, `none`).
#[allow(clippy::too_many_arguments)]
fn log_decision(
    r: &mut Run,
    w: &World,
    c: &Ctx,
    i: usize,
    a: i8,
    tgt: i32,
    odd: bool,
    avail: &[Opt],
    dropped: &[Opt],
    changed: bool,
) -> Result<()> {
    let mode = r.cfg.get("run.log_decisions").and_then(serde_json::Value::as_str).unwrap_or("notable").to_string();
    let tick = r.snap.sim.tick;
    let noteworthy =
        (odd || (!dropped.is_empty() && c.close > 0)) && tick - i64::from(r.snap.sim.ai.last_log.data[i]) >= 12;
    if !(mode == "all" || (mode == "notable" && (changed || noteworthy))) {
        return Ok(());
    }
    r.snap.sim.ai.last_log.data[i] = tick as i32;
    let mut sorted: Vec<&Opt> = avail.iter().collect();
    sorted.sort_by(|x, y| y.s.partial_cmp(&x.s).unwrap_or(std::cmp::Ordering::Equal));
    let r2 = |v: f64| crate::init::py::py_round(v, 2);
    let opts: Vec<serde_json::Value> =
        sorted.iter().take(5).map(|o| serde_json::json!([action_name(o.a), r2(o.s)])).collect();
    let h = &r.snap.sim.H;
    let mut ev = Ev::new("decide").i("a", i as i64).s("pick", action_name(a));
    if tgt >= 0 {
        // (a roadblock is one of the sheriff's posts, not a building)
        ev = ev.i(if a == A_GUARD { "post" } else { "tgt" }, i64::from(tgt));
    }
    ev = ev.raw("opts", serde_json::Value::Array(opts).to_string());
    if !dropped.is_empty() {
        let cut: Vec<&str> = dropped.iter().take(3).map(|o| action_name(o.a)).collect();
        let need: Vec<f64> = dropped.iter().take(3).map(|o| crate::init::py::py_round(o.req, 1)).collect();
        ev = ev.raw("cut", serde_json::json!(cut).to_string()).raw("need", serde_json::json!(need).to_string());
    }
    ev = ev
        .f("ne", crate::init::py::py_round(c.ne, 1))
        .f("fear", crate::init::py::py_round(ftf(h.fear.data[i]), 1))
        .f("danger", crate::init::py::py_round(c.danger, 1));
    if odd {
        ev = ev.raw("odd", "true".into());
    }
    if let Some(how) = r.snap.sim.fright.as_ref().map(|v| v.data[i]).filter(|&how| how > 0) {
        ev = ev.raw("froze", (how == HELD).to_string());
    }
    if r.cfg.get("run.log_why").and_then(serde_json::Value::as_bool).unwrap_or(false) {
        let fam = if c.child_apart { 2 } else { i64::from(c.family_apart) };
        let why = serde_json::json!([
            c.close,
            c.near,
            c.far,
            c.pressure,
            c.z_bld,
            crate::init::py::py_round(c.food_days.min(99.0), 1),
            crate::init::py::py_round(c.water_days.min(99.0), 1),
            crate::init::py::py_round(ftf(h.hunger.data[i]), 1),
            crate::init::py::py_round(ftf(h.thirst.data[i]), 1),
            crate::init::py::py_round(ftf(h.injury.data[i]), 1),
            fam,
            match (c.gleader >= 0, c.in_enclave, c.leader) {
                (false, _, _) => 0,
                (true, true, true) => 4,
                (true, true, false) => 3,
                (true, false, true) => 2,
                (true, false, false) => 1,
            },
            c.people_here,
            i64::from(c.night),
            i64::from(h.knows_sound_rule.data[i]),
            i64::from(h.infected.data[i] && h.knows_bitten.data[i]),
            i64::from(c.vehicle || h.mode.data[i] == M_VEHICLE)
        ]);
        ev = ev.raw("w", why.to_string());
    }
    let _ = w;
    r.log(ev);
    Ok(())
}

/// `Know.approach`: go up to them: the one they mean (a turned loved one), or the nearest.
fn approach(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, t: &mut Tally) -> Result<()> {
    let tz = &mut r.snap.sim.know.target_z.0;
    let mut z = match tz.iter().position(|(k, _)| *k == i as i64) {
        Some(k) => tz.remove(k).1,
        None => -1,
    };
    let s = &r.snap.sim;
    if z >= 0 && !s.Z.alive.data[z as usize] {
        z = -1;
    }
    let b = s.H.b.data[i];
    if z >= 0 {
        let zu = z as usize;
        if s.Z.b.data[zu] >= 0 && s.Z.b.data[zu] == b {
            // up (or down) to their floor
            let fl = s.Z.floor.data[zu];
            return move_inside(r, g, i, b, fl);
        }
        if s.Z.b.data[zu] < 0 {
            let (x, y) = (ftf(s.Z.x.data[zu]), ftf(s.Z.y.data[zu]));
            return travel(r, w, g, i, Dest::Xy(x, y), true, false, t);
        }
    }
    if b >= 0 {
        return Ok(()); // the one on their floor: they are already in it
    }
    let (x, y) = (ftf(s.H.x.data[i]), ftf(s.H.y.data[i]));
    if let Some((cx, cy)) = zombie_centroid(r, x, y, 150.0) {
        return travel(r, w, g, i, Dest::Xy(cx, cy), true, false, t);
    }
    Ok(())
}

/// `Sim.move_inside`, within the building they are in: another floor.
pub(super) fn move_inside(r: &mut Run, g: &mut Generator, i: usize, b: i32, floor: i8) -> Result<()> {
    let (bx, by) = (ftf(r.snap.sim.world.b.x.data[b as usize]), ftf(r.snap.sim.world.b.y.data[b as usize]));
    let (dx, dy) = (g.uniform(-6.0, 6.0)?, g.uniform(-6.0, 6.0)?);
    let h = &mut r.snap.sim.H;
    h.b.data[i] = b;
    h.mode.data[i] = M_INSIDE;
    h.floor.data[i] = floor;
    h.moving.data[i] = false;
    h.boat.data[i] = false;
    h.x.data[i] = (bx + dx) as f32;
    h.y.data[i] = (by + dy) as f32;
    r.snap.sim.H.path.0.retain(|(k, _)| *k != i as i64);
    Ok(())
}

pub(super) type Group = crate::state::generated::Group;

/// The group `i` is in, if any.
pub(super) fn group_of<'a>(r: &'a Run, w: &World, i: usize) -> Option<&'a Group> {
    let gid = i64::from(r.snap.sim.H.group.data[i]);
    if gid < 0 {
        return None;
    }
    w.gix.get(&gid).map(|&k| &r.snap.sim.social.groups.0[k].1)
}

impl World {
    pub(super) fn reindex_groups(&mut self, r: &Run) {
        self.gix = r.snap.sim.social.groups.0.iter().enumerate().map(|(k, (g, _))| (*g, k)).collect();
    }
}

/// `Social.get`: how much `i` trusts `j`.
pub(super) fn trust(r: &Run, w: &World, i: usize, j: usize) -> Result<f64> {
    let rows = &r.snap.sim.social.trust.rows.0;
    let row = match w.trust_ix.get(&(i as i64)) {
        Some(&k) => Some(&rows[k]),
        // (rows are only ever appended: one not in the index is one of those added since)
        None => rows[w.trust_ix.len().min(rows.len())..].iter().find(|(p, _)| *p == i as i64),
    };
    if let Some((_, (js, vs))) = row {
        if let Ok(k) = js.0.binary_search(&(j as i32)) {
            return Ok(vs.0[k]);
        }
    }
    super::undead::base_trust(r, i as i64, j as i64)
}

/// Who comes into question to lead before who else: a grown-up who can walk, then the sixteen- and
/// seventeen-year-olds, then children (and whoever has to be carried). A child leads brothers and sisters
/// when there is nobody older with them, not their mother.
pub(crate) fn comes_first(h: &crate::state::generated::Humans, m: usize) -> u8 {
    match h.age.data[m] {
        x if x >= 18 && h.mobile.data[m] => 2,
        16..18 => 1,
        _ => 0,
    }
}

/// Of those who might lead, with how well they would, the ones who come into question first.
pub(super) fn first_in_line(h: &crate::state::generated::Humans, all: &mut Vec<(usize, f64)>) {
    let best = all.iter().map(|x| comes_first(h, x.0)).max();
    all.retain(|x| Some(comes_first(h, x.0)) == best);
}

pub(super) fn youth(age: i16) -> f64 {
    if age < 16 {
        6.0
    } else if age < 18 {
        4.0
    } else if age < 21 {
        1.5
    } else {
        0.0
    }
}

/// `Social.leave`
pub(super) fn leave_group(r: &mut Run, w: &mut World, i: usize, quiet: bool, why: &str) -> Result<()> {
    leave_group_g(r, w, None, i, quiet, why)
}

/// [`leave_group`]; `g`, when a leader has died: the dice for who takes over (`rule::succession`).
pub(super) fn leave_group_g(
    r: &mut Run,
    w: &mut World,
    g: Option<&mut Generator>,
    i: usize,
    quiet: bool,
    why: &str,
) -> Result<()> {
    let gid = i64::from(r.snap.sim.H.group.data[i]);
    if gid < 0 {
        return Ok(());
    }
    super::surplus::leaving(r, w, i, gid);
    {
        let h = &mut r.snap.sim.H;
        h.group.data[i] = -1;
        if h.action.data[i] == A_FOLLOW {
            h.action.data[i] = A_STAY;
        }
        h.decide_now.data[i] = true;
    }
    let Some(&k) = w.gix.get(&gid) else { return Ok(()) };
    let leader = {
        let g = &mut r.snap.sim.social.groups.0[k].1;
        g.members.retain(|&m| m != i as i64);
        g.leader
    };
    if !quiet {
        r.log(Ev::new("group_leave").i("g", gid).i("a", i as i64).i("leader", leader).s("why", why));
    }
    if leader == i as i64 {
        pick_leader(r, w, g, gid)?;
    }
    let k = w.gix.get(&gid).copied();
    if let Some(k) = k {
        if r.snap.sim.social.groups.0[k].1.members.is_empty() {
            dissolve(r, w, gid);
        }
    }
    Ok(())
}

/// `Social.pick_leader`: who leads now. A leader's death with two near-equal heirs is contested
/// (`rule::succession`). `Run::hush_leaders`: who minds the place is not news.
fn pick_leader(r: &mut Run, w: &mut World, g: Option<&mut Generator>, gid: i64) -> Result<()> {
    let k = w.gix[&gid];
    let members = r.snap.sim.social.groups.0[k].1.members.clone();
    let old = r.snap.sim.social.groups.0[k].1.leader;
    let h = &r.snap.sim.H;
    let mut alive: Vec<usize> =
        members.iter().map(|&m| m as usize).filter(|&m| h.alive.data[m] && !h.dependent.data[m]).collect();
    // (whoever stays leads those who stay; if all of them go, who comes first is not news)
    let stays = |m: &usize| !r.leaving.contains(m);
    let all_go = !alive.iter().any(stays);
    if !all_go {
        alive.retain(stays);
    }
    if alive.is_empty() {
        for &m in &members {
            r.snap.sim.H.group.data[m as usize] = -1;
        }
        r.snap.sim.social.groups.0[k].1.members.clear();
        dissolve(r, w, gid);
        return Ok(());
    }
    let mut scores: Vec<(usize, f64)> = vec![];
    for &m in &alive {
        let mut tsum = 0.0;
        for &o in &alive {
            if o != m {
                tsum += trust(r, w, o, m)?;
            }
        }
        let sc = ftf(h.leadership.data[m])
            + 0.5 * ftf(h.nerve.data[m])
            + if h.job.data[m] == 5 { 1.5 } else { 0.0 }
            + tsum / (alive.len().max(2) - 1) as f64 * 0.3
            - youth(h.age.data[m]);
        scores.push((m, sc));
    }
    first_in_line(&r.snap.sim.H, &mut scores);
    let hush = r.hush_leaders || all_go;
    // (a leader who dies out of sight of all of them has only not come back, as far as they know:
    // someone takes the lead meanwhile, and nobody fights over the place)
    let died = old >= 0 && !r.snap.sim.H.alive.data[old as usize];
    let mut known = false;
    if died {
        let saw = super::outcome::witnesses(r, old as usize)?;
        known = alive.iter().any(|&m| saw.contains(&m) || super::news::knows(r, m, old as usize));
    }
    let mut new = first_max(&scores);
    let mut said = false;
    if let Some(g) = g {
        if !hush && known {
            (new, said) = super::rule::succession(r, w, g, gid, old as usize, &scores, new)?;
        }
    }
    let k = w.gix[&gid];
    r.snap.sim.social.groups.0[k].1.leader = new as i64;
    let h = &mut r.snap.sim.H;
    if h.action.data[new] == A_FOLLOW {
        h.action.data[new] = A_STAY;
    }
    h.decide_now.data[new] = true;
    if new as i64 != old && !hush && !said {
        let mut ev = Ev::new("new_leader").i("g", gid).i("a", new as i64).i("old", old);
        if old >= 0 {
            ev = ev.s(
                "why",
                if known {
                    "died"
                } else if died {
                    "away"
                } else {
                    "left"
                },
            );
        }
        if r.snap.sim.H.age.data[new] < 16 {
            ev = ev.i("young", i64::from(r.snap.sim.H.age.data[new]));
        }
        r.log(ev);
    }
    Ok(())
}

/// The first of the best (`max` with a key).
pub(super) fn first_max(xs: &[(usize, f64)]) -> usize {
    let mut best = xs[0];
    for &x in &xs[1..] {
        if x.1 > best.1 {
            best = x;
        }
    }
    best.0
}

/// `Social.dissolve`: a raid still out ends with it; an enclave's place is nobody's.
pub(super) fn dissolve(r: &mut Run, w: &mut World, gid: i64) {
    super::raids::fell_apart(r, w, gid);
    let Some(&k) = w.gix.get(&gid) else { return };
    let base = r.snap.sim.social.groups.0[k].1.base_b;
    let places = &mut r.snap.sim.social.safe_places.0;
    if let Some(j) = places.iter().position(|(b, p)| *b == base && p.gid == gid) {
        places.remove(j);
        w.safe_places.remove(&base);
    }
    let members = std::mem::take(&mut r.snap.sim.social.groups.0[k].1.members);
    for m in members {
        let m = m as usize;
        let h = &mut r.snap.sim.H;
        if i64::from(h.group.data[m]) == gid {
            h.group.data[m] = -1;
            if h.action.data[m] == A_FOLLOW {
                h.action.data[m] = A_STAY;
            }
            h.decide_now.data[m] = true;
        }
    }
    r.snap.sim.social.groups.0.remove(k);
    w.reindex_groups(r);
    r.log(Ev::new("group_end").i("g", gid));
}

/// `Social.join`: `i` throws in with group `gid` (leaving any other), logged.
pub(super) fn join_group(r: &mut Run, w: &mut World, gid: i64, i: usize) -> Result<()> {
    join_quiet(r, w, gid, i)?;
    let leader = r.snap.sim.social.groups.0[w.gix[&gid]].1.leader;
    r.log(Ev::new("group_join").i("g", gid).i("a", i as i64).i("leader", leader));
    Ok(())
}

pub(super) fn join_quiet(r: &mut Run, w: &mut World, gid: i64, i: usize) -> Result<()> {
    let tick = r.snap.sim.tick;
    let old = i64::from(r.snap.sim.H.group.data[i]);
    if old == gid {
        return Ok(());
    }
    if old >= 0 {
        leave_group(r, w, i, true, "")?;
    }
    let k = w.gix[&gid];
    let s = &mut r.snap.sim;
    s.social.groups.0[k].1.members.push(i as i64);
    s.H.group.data[i] = gid as i32;
    let joined = s.social.joined.get_or_insert_with(|| crate::state::codec::Dict(vec![]));
    match joined.0.iter_mut().find(|(k, _)| *k == i as i64) {
        Some((_, v)) => *v = tick,
        None => joined.0.push((i as i64, tick)),
    }
    let leader = s.social.groups.0[k].1.leader;
    if i as i64 == leader {
        return Ok(());
    }
    // (a grown-up who comes back to children takes them on, and doesn't trot after the eldest)
    let young = leader >= 0 && s.H.alive.data[leader as usize] && comes_first(&s.H, leader as usize) < 2;
    if young && comes_first(&s.H, i) == 2 && s.H.group.data[leader as usize] == gid as i32 {
        super::rule::lead(r, w, gid, i);
        r.snap.sim.H.decide_now.data[i] = true;
        r.log(Ev::new("new_leader").i("g", gid).i("a", i as i64).i("old", leader).s("why", "grown"));
    } else {
        s.H.action.data[i] = A_FOLLOW;
    }
    Ok(())
}

/// `Social.new_group`: a group led by `leader` with `members`, logged; its id.
pub(super) fn form_group(
    r: &mut Run,
    w: &mut World,
    kind: &str,
    leader: usize,
    members: &[usize],
    base_b: i64,
) -> Result<i64> {
    form_group_x(r, w, kind, leader, members, base_b, "", "")
}

/// [`form_group`] with a name, and `what` it is in the log.
#[allow(clippy::too_many_arguments)]
pub(super) fn form_group_x(
    r: &mut Run,
    w: &mut World,
    kind: &str,
    leader: usize,
    members: &[usize],
    base_b: i64,
    name: &str,
    what: &str,
) -> Result<i64> {
    let tick = r.snap.sim.tick;
    let gid = r.snap.sim.social.next_gid;
    r.snap.sim.social.next_gid += 1;
    let mut grp = super::emit::new_group(gid, kind, leader as i64, base_b, tick);
    grp.name = name.into();
    r.snap.sim.social.groups.0.push((gid, grp));
    w.reindex_groups(r);
    for m in std::iter::once(leader).chain(members.iter().copied().filter(|&m| m != leader)) {
        join_quiet(r, w, gid, m)?;
    }
    let members: Vec<String> =
        r.snap.sim.social.groups.0[w.gix[&gid]].1.members.iter().map(|m| m.to_string()).collect();
    let mut ev = Ev::new("group_formed")
        .i("g", gid)
        .s("kind", kind)
        .i("a", leader as i64)
        .raw("members", format!("[{}]", members.join(",")));
    if base_b >= 0 {
        ev = ev.i("bld", base_b);
    }
    if !what.is_empty() {
        ev = ev.s("what", what);
    }
    r.log(ev);
    Ok(gid)
}

/// `Actions._help`: lead the vulnerable on their floor out, as a band.
fn help(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, t: &mut Tally) -> Result<()> {
    let tick = r.snap.sim.tick;
    let vuln: Vec<usize> = vulnerable(r, w, i).into_iter().take(14).collect();
    r.snap.sim.actions.last_help.data[i] = tick as i32;
    if vuln.is_empty() {
        return flee(r, w, g, i, t);
    }
    let b = r.snap.sim.H.b.data[i];
    let name = format!("led out by {} {}", r.snap.sim.H.first[i], r.snap.sim.H.last[i]);
    // Social.new_group("band", i, vuln, base_b=b, name=...)
    let gid = r.snap.sim.social.next_gid;
    r.snap.sim.social.next_gid += 1;
    let mut grp = super::emit::new_group(gid, "band", i as i64, i64::from(b), tick);
    grp.name = name;
    r.snap.sim.social.groups.0.push((gid, grp));
    w.reindex_groups(r);
    for m in std::iter::once(i).chain(vuln.iter().copied().filter(|&m| m != i)) {
        if i64::from(r.snap.sim.H.group.data[m]) == gid {
            continue;
        }
        if r.snap.sim.H.group.data[m] >= 0 {
            leave_group(r, w, m, true, "")?;
        }
        let k = w.gix[&gid];
        r.snap.sim.social.groups.0[k].1.members.push(m as i64);
        r.snap.sim.H.group.data[m] = gid as i32;
        let joined = r.snap.sim.social.joined.get_or_insert_with(|| crate::state::codec::Dict(vec![]));
        match joined.0.iter_mut().find(|(k, _)| *k == m as i64) {
            Some((_, v)) => *v = tick,
            None => joined.0.push((m as i64, tick)),
        }
        if m != i {
            r.snap.sim.H.action.data[m] = A_FOLLOW;
        }
    }
    // the thanks ("led us out") are owed, not given: paid once each is actually out with them
    // (`led_out`); a band's party0 holds who is still owed, so a save keeps it
    r.snap.sim.social.groups.0[w.gix[&gid]].1.party0 = vuln.iter().map(|&v| v as i64).collect();
    let members: Vec<String> =
        r.snap.sim.social.groups.0[w.gix[&gid]].1.members.iter().map(|m| m.to_string()).collect();
    r.log(
        Ev::new("group_formed")
            .i("g", gid)
            .s("kind", "band")
            .i("a", i as i64)
            .raw("members", format!("[{}]", members.join(",")))
            .i("bld", i64::from(b)),
    );
    let fl = r.snap.sim.H.floor.data[i];
    for &v in &vuln {
        if !r.snap.sim.H.aware.data[v] {
            // told, by the one leading them out
            let s = &mut r.snap.sim;
            let n = s.H.n as usize;
            s.H.aware.data[v] = true;
            s.H.aware_tick.data[v] = tick as i32;
            s.aware_how.get_or_insert_with(|| crate::state::codec::Nd { shape: [n], data: vec![0; n] }).data[v] =
                super::perceive::HOW_TOLD;
            s.aware_from.get_or_insert_with(|| crate::state::codec::Nd { shape: [n], data: vec![-1; n] }).data[v] =
                i as i32;
        }
        if r.snap.sim.H.b.data[v] == b {
            r.snap.sim.H.floor.data[v] = fl;
        }
    }
    // someone came: the calls for help from here were heard
    if let Some(u) = &mut r.snap.sim._unanswered {
        u.0.retain(|(k, _)| *k != i64::from(b));
    }
    let people: Vec<String> = vuln.iter().map(|v| v.to_string()).collect();
    r.log(
        Ev::new("help")
            .i("a", i as i64)
            .i("bld", i64::from(b))
            .raw("people", format!("[{}]", people.join(",")))
            .i("g", gid),
    );
    t.helped += 1;
    flee(r, w, g, i, t)
}

/// `Sim.vulnerable_nearby`: those on their floor who can walk but would not get out alone.
fn vulnerable(r: &Run, w: &World, i: usize) -> Vec<usize> {
    let h = &r.snap.sim.H;
    let b = h.b.data[i];
    if b < 0 {
        return vec![];
    }
    let mut out = vec![];
    for p in w.people_in(b) {
        if p == i || h.b.data[p] != b || !h.alive.data[p] || !h.mobile.data[p] || h.floor.data[p] != h.floor.data[i] {
            continue;
        }
        if let Some(gr) = group_of(r, w, p) {
            let l = gr.leader as usize;
            if gr.leader != p as i64 && l != i && h.alive.data[l] && h.b.data[l] == b {
                continue;
            }
        }
        if h.infected.data[p] && h.knows_bitten.data[p] {
            continue;
        }
        if !h.aware.data[p] || nerve_eff(r, p) < 5.0 || h.patient.data[p] {
            out.push(p);
        }
    }
    out
}

fn armed_any(r: &Run, i: usize) -> bool {
    let h = &r.snap.sim.H;
    h.gun.data[i] > 0 && h.ammo.data[i] > 0
}

/// `Sim.followers_here`: a leader's followers with them, and the household's young children in
/// the same building.
fn followers_here(r: &Run, w: &World, i: usize) -> Vec<usize> {
    let h = &r.snap.sim.H;
    let mut out = vec![];
    if let Some(g) = group_of(r, w, i) {
        if g.leader == i as i64 {
            for &m in &g.members {
                let m = m as usize;
                if m == i || !h.alive.data[m] || h.action.data[m] != A_FOLLOW || h.mode.data[m] != h.mode.data[i] {
                    continue;
                }
                let with = if h.b.data[i] >= 0 {
                    h.b.data[m] == h.b.data[i]
                } else {
                    (h.x.data[m] - h.x.data[i]).abs() + (h.y.data[m] - h.y.data[i]).abs() < 60.0
                };
                if with {
                    out.push(m);
                }
            }
        }
    }
    if h.age.data[i] >= 16 {
        for &m in &h.hh_members[h.hh.data[i] as usize] {
            let m = m as usize;
            if m != i
                && !out.contains(&m)
                && h.alive.data[m]
                && (h.dependent.data[m] || h.age.data[m] < 13)
                && h.b.data[m] == h.b.data[i]
                && h.b.data[i] >= 0
            {
                out.push(m);
            }
        }
        // and the children they are looking after for someone who isn't there, unless one of the
        // household who stays will
        if h.b.data[i] >= 0 && super::routine::has_charges_in(r, i, h.b.data[i]) {
            let mut staying = w.people_in_now(r, h.b.data[i]);
            staying.retain(|q| !out.contains(q));
            out.extend(super::routine::in_care_of(r, &staying, i));
        }
    }
    // (the children of others wait where their own people would come for them)
    let wait = super::apart::waiting(r, w, i, h.b.data[i], &out);
    out.retain(|k| !wait.contains(k));
    out
}

// ------------------------------------------------------------------ C4d.2: bites

/// `Sim.bite_is_fatal_known`: does this person know that a bite means you turn?
fn bite_is_fatal_known(r: &Run, w: &World, i: usize) -> bool {
    let s = &r.snap.sim;
    if w.know_on {
        return s.know.level.data[i] >= 2 && !s.know.fight_only.data[i];
    }
    s.saw_turn.data[i] || (s.alert_tick >= 0 && s.tick - s.alert_tick > 6)
}

/// `Know.bite_options`: what someone does with a bite they think is only a bite.
fn bite_options(r: &Run, w: &World, c: &Ctx, i: usize, add: &mut dyn FnMut(i8, f64, f64, Tgt)) -> Result<()> {
    let s = &r.snap.sim;
    let h = &s.H;
    let home_ok = |b: i32| b >= 0 && !s.b_breached.data[b as usize] && s.z_in_b.data[b as usize] == 0;
    if s.know.fever.0.contains(&(i as i64)) {
        if c.inside {
            add(A_STAY, 9.0, 0.0, Tgt::None); // lie down, it'll pass
        } else if home_ok(c.home) {
            add(A_SEEK_SAFE, 7.0, 0.5, Tgt::B(c.home)); // get home to bed
        }
        return Ok(());
    }
    let t0 = s.know.shrugged.0.iter().find(|(k, _)| *k == i as i64).map_or(-1, |x| x.1);
    if i64::from(s.last_treated.data[i]) < t0 && !(c.inside && medic_present(r, w, c.b, i)) {
        let sc = r.cfg.f("know.bite_medical")? * (1.2 - ftf(h.independence.data[i]) / 12.0);
        add(A_SEEK_MEDICAL, sc, 1.0, Tgt::Medical);
    }
    if !c.at_home && home_ok(c.home) {
        let sc = r.cfg.f("know.bite_home")? * (0.5 + ftf(h.attachment.data[i]) / 10.0);
        add(A_SEEK_SAFE, sc, 1.0, Tgt::B(c.home));
    }
    Ok(())
}

/// `Know.sitting`: sitting with someone who has the fever, in the same building.
fn sitting(r: &Run, i: usize) -> bool {
    let s = &r.snap.sim;
    let h = &s.H;
    let p = s.know.carer.0.iter().find(|(k, _)| *k == i as i64).map_or(-1, |x| x.1);
    p >= 0 && h.alive.data[p as usize] && h.b.data[p as usize] >= 0 && h.b.data[p as usize] == h.b.data[i]
}

/// `Actions.start(A_ISOLATE)`: shut themselves away, telling those around them.
fn isolate(r: &mut Run, w: &World, i: usize) -> Result<()> {
    r.snap.sim.actions.isolated.data[i] = true;
    let b = r.snap.sim.H.b.data[i];
    let here: Vec<usize> = if b >= 0 { w.people_in_now(r, b) } else { vec![] };
    let mut ev = Ev::new("isolate").i("a", i as i64).i("bld", i64::from(b));
    if b >= 0 {
        let told: Vec<i64> = here.iter().take(12).map(|&p| p as i64).collect();
        ev = ev.raw("told", serde_json::json!(told).to_string());
    }
    ev = ev.room(super::rooms::lock_room(r, i)?);
    r.log(ev);
    for p in here {
        if p != i {
            super::undead::trust_adjust(r, p as i64, i as i64, 1.0, "honest about the bite")?;
        }
    }
    Ok(())
}

/// `Actions._confess`: tell the group about the bite; the group's answer stands.
fn confess(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, t: &mut Tally) -> Result<()> {
    let Some(gr) = group_of(r, w, i).cloned() else {
        return start(r, w, g, i, A_ISOLATE, -1, t);
    };
    {
        let a = &mut r.snap.sim.actions;
        a.confessed.data[i] = true;
        a.concealed.data[i] = false;
    }
    let h = &r.snap.sim.H;
    let l = if gr.leader != i as i64 {
        gr.leader as usize
    } else {
        let mut best: Option<usize> = None;
        for &m in &gr.members {
            let m = m as usize;
            if m != i && best.is_none_or(|b| h.leadership.data[m] > h.leadership.data[b]) {
                best = Some(m);
            }
        }
        best.unwrap_or(i)
    };
    r.log(Ev::new("confess").i("a", i as i64).i("b", l as i64).i("g", gr.gid));
    let kept = l == i || r.snap.sim.H.compassion.data[l] >= 4.5 || trust(r, w, l, i)? >= 6.0;
    if kept {
        for &m in &gr.members {
            if m != i as i64 {
                super::undead::trust_adjust(r, m, i as i64, 1.0, "told us")?;
            }
        }
        if r.snap.sim.H.mode.data[i] == M_INSIDE && r.snap.sim.H.b.data[i] >= 0 {
            lock_away(r, i, l)?;
        } else {
            // in a car or on foot there is no door to lock: it waits for the next building
            r.snap.sim.actions.lock_on_arrival.data[i] = true;
            r.snap.sim.H.action.data[i] = if gr.leader != i as i64 { A_FOLLOW } else { A_STAY };
        }
    } else {
        leave_group(r, w, i, false, "sent away after a bite")?;
        r.log(Ev::new("exiled").i("a", i as i64).i("b", l as i64));
        if r.snap.sim.H.mode.data[i] == M_INSIDE {
            let dest = nearest_shelter(r, w, i, true)?;
            if dest >= 0 {
                travel(r, w, g, i, Dest::B(dest), true, false, t)?;
            }
        }
        r.snap.sim.H.action.data[i] = A_STAY;
    }
    Ok(())
}

/// `Actions.lock_away`: shut a bitten person in a room of the building they are in.
pub(super) fn lock_away(r: &mut Run, i: usize, by: usize) -> Result<()> {
    let s = &mut r.snap.sim;
    s.actions.lock_on_arrival.data[i] = false;
    if s.actions.isolated.data[i] {
        return Ok(());
    }
    s.actions.isolated.data[i] = true;
    s.H.action.data[i] = A_ISOLATE;
    let b = s.H.b.data[i];
    let room = super::rooms::lock_room(r, i)?;
    r.log(Ev::new("locked_away").i("a", i as i64).i("b", by as i64).i("bld", i64::from(b)).room(room));
    Ok(())
}

// ------------------------------------------------------------------ C4d.2: cars on the road

/// `Traffic.leave_vehicle`: `p` gets out of `v` where it stands.
pub(super) fn leave_vehicle(r: &mut Run, g: &mut Generator, p: usize, v: usize) -> Result<()> {
    let s = &mut r.snap.sim;
    let mut empty = false;
    if let Some(k) = s.V.occ.0.iter().position(|(k, _)| *k == v as i64) {
        let occ = &mut s.V.occ.0[k].1;
        if let Some(j) = occ.iter().position(|&q| q == p as i64) {
            occ.remove(j);
        }
        if occ.is_empty() {
            s.V.occ.0.remove(k);
            empty = true;
        }
    } else {
        empty = true;
    }
    s.H.veh.data[p] = -1;
    s.H.mode.data[p] = M_WALK;
    // on foot now: `rode` set on someone in the street marks a car trip yet to pull out
    s.H.rode.data[p] = -1;
    s.H.x.data[p] = s.V.x.data[v];
    s.H.y.data[p] = s.V.y.data[v];
    if empty {
        let st = s.V.state.data[v];
        if st == V_MOVING || st == V_STUCK {
            s.V.state.data[v] = V_ABANDONED;
            s.V.engine.data[v] = g.random() < 0.3; // some leave it running
            s.V.speed.data[v] = 0.0;
        }
        if s.V.state.data[v] == V_OFFROAD {
            s.V.state.data[v] = V_ABANDONED;
        }
        s.traffic.active.0.retain(|&x| x != v as i64);
    }
    Ok(())
}

/// `Actions._abandon`: everyone out of the car, and on foot to the nearest shelter away from
/// the dead (the group's own walk with the driver; anyone else thinks for themselves).
fn abandon(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, t: &mut Tally) -> Result<()> {
    let v = r.snap.sim.H.veh.data[i];
    if v < 0 {
        return Ok(());
    }
    let v = v as usize;
    let occ: Vec<usize> = r
        .snap
        .sim
        .V
        .occ
        .0
        .iter()
        .find(|(k, _)| *k == v as i64)
        .map(|x| x.1.iter().map(|&p| p as usize).collect())
        .unwrap_or_default();
    let tick = r.snap.sim.tick;
    for &p in &occ {
        leave_vehicle(r, g, p, v)?;
        r.snap.sim.actions.abandon_tick.data[p] = tick as i32;
    }
    {
        let h = &r.snap.sim.H;
        let (x, y) = (crate::init::py::py_round(ftf(h.x.data[i]), 0), crate::init::py::py_round(ftf(h.y.data[i]), 0));
        r.log(
            Ev::new("abandon_car")
                .i("a", i as i64)
                .i("v", v as i64)
                .i("n", occ.len() as i64)
                .i("x", x as i64)
                .i("y", y as i64),
        );
    }
    let followers: Vec<usize> = occ.iter().copied().filter(|&p| p != i && r.snap.sim.H.alive.data[p]).collect();
    for &f in &followers {
        let same = {
            let h = &r.snap.sim.H;
            h.group.data[f] >= 0 && h.group.data[f] == h.group.data[i]
        };
        if same {
            lead(r, w, i, f);
        } else {
            r.snap.sim.H.decide_now.data[f] = true;
        }
    }
    let dest = nearest_shelter(r, w, i, true)?;
    if dest >= 0 {
        walk_to(r, i, dest)?;
        for &f in &followers {
            if r.snap.sim.actions.tow.data[f] >= 0 {
                r.snap.sim.H.mode.data[f] = M_WALK;
                r.snap.sim.H.moving.data[f] = true;
            }
        }
        t.departed += 1;
    }
    r.snap.sim.H.decide_now.data[i] = false;
    Ok(())
}

/// `Actions._walk` for someone already outside: a pending walk to building `b` (movement plans
/// the route).
fn walk_to(r: &mut Run, i: usize, b: i32) -> Result<()> {
    let speed = walk_speed(r, i)?;
    let s = &mut r.snap.sim;
    let (tx, ty) = (s.world.b.x.data[b as usize], s.world.b.y.data[b as usize]);
    let h = &mut s.H;
    h.dest_x.data[i] = tx;
    h.dest_y.data[i] = ty;
    h.target_b.data[i] = b;
    h.mode.data[i] = M_WALK;
    h.moving.data[i] = true;
    h.b.data[i] = -1;
    h.speed.data[i] = speed as f32;
    s.H.path.0.retain(|(k, _)| *k != i as i64);
    s.actions.tow.data[i] = -1;
    Ok(())
}

/// `World.water_at` for one point.
pub(super) fn water_at(r: &Run, x: f64, y: f64) -> bool {
    let w = &r.snap.sim.world;
    let wc = crate::geo::map::water_cell(w);
    let ix = ((x / wc) as i64).clamp(0, w.nx - 1) as usize;
    let iy = ((y / wc) as i64).clamp(0, w.ny - 1) as usize;
    w.water.data[iy * w.water.shape[1] + ix]
}

/// `World.line_crosses_water` (a point every 25 m)
pub(super) fn line_crosses_water(r: &Run, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
    let d = (x1 - x0).hypot(y1 - y0);
    let n = ((d / 25.0) as usize).max(2);
    (0..n).any(|k| {
        let t = k as f64 / (n - 1) as f64;
        water_at(r, x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)
    })
}

/// Who is at the wheel of `v`: the first of its riders (as Python's traffic has it), or -1.
fn driver_of(r: &Run, v: usize) -> i64 {
    r.snap.sim.V.occ.0.iter().find(|(k, _)| *k == v as i64).and_then(|x| x.1.first().copied()).unwrap_or(-1)
}

/// `Traffic.start_offroad`: across the fields to a quieter road (a pickup or a truck).
fn start_offroad(r: &mut Run, w: &mut World, v: usize) -> bool {
    let e = r.snap.sim.V.edge.data[v];
    if e < 0 {
        return false;
    }
    if w.roads.is_none() {
        let wd = &r.snap.sim.world;
        let tree = crate::geo::kdtree::KdTree::new(
            wd.node_x.data.iter().zip(&wd.node_y.data).map(|(&a, &b)| [f64::from(a), f64::from(b)]).collect(),
        );
        let (order, ptr) = crate::geo::derived::out_edges(&wd.e_u.data, wd.node_x.data.len());
        w.roads = Some((tree, order, ptr));
    }
    let (tree, order, ptr) = w.roads.as_ref().unwrap();
    let s = &r.snap.sim;
    let wd = &s.world;
    let n_nodes = wd.node_x.data.len();
    let (x, y) = (ftf(s.V.x.data[v]), ftf(s.V.y.data[v]));
    let mut best: Option<(usize, f64)> = None;
    for (dist, k) in tree.query([x, y], 60, 3000.0) {
        if !dist.is_finite() || dist < 300.0 || k >= n_nodes {
            continue;
        }
        let outs = &order[ptr[k] as usize..ptr[k + 1] as usize];
        if outs.iter().any(|&o| wd.e_class.data[o as usize] <= 1) {
            continue; // stay off the highways
        }
        let load: usize =
            outs.iter().map(|&o| s.traffic.q.0.iter().find(|(qe, _)| *qe == o).map_or(0, |x| x.1.len())).sum();
        if load > 3 || line_crosses_water(r, x, y, ftf(wd.node_x.data[k]), ftf(wd.node_y.data[k])) {
            continue;
        }
        let score = dist + load as f64 * 500.0;
        if best.is_none_or(|(_, b)| score < b) {
            best = Some((k, score));
        }
    }
    let Some((k, _)) = best else { return false };
    let (nx, ny) = (r.snap.sim.world.node_x.data[k], r.snap.sim.world.node_y.data[k]);
    let s = &mut r.snap.sim;
    if let Some(q) = s.traffic.q.0.iter_mut().find(|(qe, _)| *qe == i64::from(e)) {
        if let Some(j) = q.1.iter().position(|&x| x == v as i64) {
            q.1.remove(j);
        }
    }
    s.V.edge.data[v] = -1;
    s.V.state.data[v] = V_OFFROAD;
    s.V.ox.data[v] = nx;
    s.V.oy.data[v] = ny;
    match s.V.route.0.iter_mut().find(|(k2, _)| *k2 == v as i64) {
        Some(x) => x.1.clear(),
        None => s.V.route.0.push((v as i64, Default::default())),
    }
    s.V.stuck.data[v] = 0;
    let a = driver_of(r, v);
    let rd = |f: f64| crate::init::py::py_round(f, 0) as i64;
    r.log(
        Ev::new("offroad")
            .i("v", v as i64)
            .i("a", a)
            .i("x", rd(x))
            .i("y", rd(y))
            .i("to_x", rd(f64::from(nx)))
            .i("to_y", rd(f64::from(ny))),
    );
    true
}

// ------------------------------------------------------------------ C4d.2: bunkers, lures

/// `Actions._bunker`: down into the bunker under the building, with the followers here.
fn bunker(r: &mut Run, w: &World, g: &mut Generator, i: usize, bunker: i32) -> Result<()> {
    if bunker < 0 {
        return Ok(());
    }
    let parent = r.snap.sim.world.b.parent.data[bunker as usize];
    if r.snap.sim.H.b.data[i] != parent || w.on_floor(parent, 0) > 0 {
        r.snap.sim.H.decide_now.data[i] = true;
        return Ok(());
    }
    let followers = followers_here(r, w, i);
    move_inside(r, g, i, bunker, 0)?;
    for f in followers {
        move_inside(r, g, f, bunker, 0)?;
    }
    r.log(Ev::new("bunker").i("a", i as i64).i("bld", i64::from(bunker)));
    Ok(())
}

/// `Actions._lure`: tin cans thrown away from where the dead are coming from.
fn lure(r: &mut Run, g: &mut Generator, i: usize) -> Result<()> {
    let (b, x, y) = {
        let h = &r.snap.sim.H;
        (h.b.data[i], ftf(h.x.data[i]), ftf(h.y.data[i]))
    };
    let ang = match zombie_centroid(r, x, y, 600.0) {
        None => g.uniform(0.0, 2.0 * std::f64::consts::PI)?,
        Some((cx, cy)) => {
            let jit = g.normal(0.0, 0.6)?;
            let side = if g.integers(0, 2)? == 0 { -1.0 } else { 1.0 };
            (y - cy).atan2(x - cx) + jit + std::f64::consts::FRAC_PI_2 * side
        }
    };
    let (lx, ly) = (x + 380.0 * ang.cos(), y + 380.0 * ang.sin());
    let tc = r.cfg.get("sound.tin_cans").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
    let (rng_m, loud) = (
        tc.first().and_then(serde_json::Value::as_f64).unwrap_or(350.0),
        tc.get(1).and_then(serde_json::Value::as_f64).unwrap_or(0.7),
    );
    let kind = super::emit::snd(r, "tin_cans");
    super::field::emit(&mut r.snap.sim.sound, lx, ly, rng_m, loud, kind, -1);
    let tick = r.snap.sim.tick;
    r.snap.sim.noises.push((tick, lx, ly, kind, i as i64, i64::from(b)));
    r.snap.sim.pending_lures.push((lx, ly));
    let rd = |f: f64| crate::init::py::py_round(f, 0) as i64;
    r.log(Ev::new("lure").i("a", i as i64).i("bld", i64::from(b)).i("x", rd(lx)).i("y", rd(ly)));
    r.snap.sim.H.next_decide.data[i] = (tick + 2) as i32;
    Ok(())
}

// ------------------------------------------------------------------ C4d.2: roadblocks, rescue

/// `Sim.roadblock_needs_staff` and `roadblock_post`: the roadblock deputy `i` would man, if any:
/// the one they are at or on the way to; otherwise the one with the fewest on it (the first of
/// equals), if that is under three. (Python sends whoever has just reached a post on to the
/// other one, now the emptier, and back again, all day long.)
fn roadblock_post(r: &Run, i: usize) -> Option<usize> {
    let s = &r.snap.sim;
    if s.posts_overrun {
        return None;
    }
    let (plan, at) = (s.ai.plan_a.data[i], s.ai.plan_t.data[i]);
    if plan == A_GUARD && at >= 0 && (at as usize) < s.posts.len() {
        return Some(at as usize);
    }
    let k = (0..s.posts.len()).min_by_key(|&k| s.posts[k].staff)?;
    (s.posts[k].staff < 3).then_some(k)
}

/// `Sim.help_call_for`: a call for help on the radio this resident would answer (caller,
/// building), if any: they hear it, have a car here, and it is recent, near enough, and from
/// someone outside their group they trust enough (or they are that kind of person).
fn help_call_for(r: &Run, w: &mut World, i: usize) -> Result<Option<(i64, i64)>> {
    let s = &r.snap.sim;
    if s.help_calls.is_empty() {
        return Ok(None);
    }
    let h = &s.H;
    let wb = &s.world.b;
    let b = h.b.data[i];
    if h.radio.data[i] < 2 && !(b >= 0 && wb.radio.data[b as usize] >= 1) {
        return Ok(None);
    }
    if h.mode.data[i] != M_INSIDE || w.parked_vehicle(r, b, i).is_none() {
        return Ok(None);
    }
    let shut = w.refused(r, i); // (driven off twice on the way there)
    let gi = h.group.data[i];
    let (xi, yi) = (h.x.data[i], h.y.data[i]);
    let doubting = h.compassion.data[i] < 7.5;
    // (Python bisects to the first call young enough when the list is in tick order: the same
    // calls as skipping the old ones here)
    for c in &s.help_calls {
        if s.tick - c.tick > 24 {
            continue;
        }
        let caller = c.caller;
        if caller == i as i64 || (gi >= 0 && gi == h.group.data[caller as usize]) {
            continue;
        }
        if shut.contains(&c.b) {
            continue;
        }
        if doubting && trust(r, w, i, caller as usize)? < 3.5 {
            continue;
        }
        let cb = c.b as usize;
        if ftf(wb.x.data[cb] - xi).hypot(ftf(wb.y.data[cb] - yi)) > 20000.0 {
            continue;
        }
        return Ok(Some((caller, c.b)));
    }
    Ok(None)
}

/// `Sim.post_xy`: somewhere at roadblock post `k`.
fn post_xy(r: &Run, g: &mut Generator, k: usize) -> Result<(f64, f64)> {
    let p = &r.snap.sim.posts[k];
    let dx = g.uniform(-20.0, 20.0)?;
    let dy = g.uniform(-20.0, 20.0)?;
    Ok((p.x + dx, p.y + dy))
}

// ------------------------------------------------------------------ C4d.2: errands

/// `ERRAND_DAYS`: an errand that takes longer than this is given up
const ERRAND_DAYS: f64 = 1.5;

/// `Actions._food_run`: a leader with their people around them in a shelter that is holding
/// doesn't march everyone to the store: they go alone and bring it back (an errand), and the
/// others mind the place. False if this is no such case: they go as they always did.
fn food_run(r: &mut Run, w: &mut World, g: &mut Generator, i: usize, src: i32, t: &mut Tally) -> Result<bool> {
    if !r.cfg.get("humans.food_run_alone").and_then(serde_json::Value::as_bool).unwrap_or(false) {
        return Ok(false);
    }
    let s = &r.snap.sim;
    let h = &s.H;
    let b = h.b.data[i];
    if b < 0
        || h.mode.data[i] != M_INSIDE
        || s.b_breached.data[b as usize]
        || s.z_in_b.data[b as usize] > 0
        || s.intents.of.0.iter().any(|(k, _)| *k == i as i64)
    {
        return Ok(false);
    }
    let Some(gr) = group_of(r, w, i) else { return Ok(false) };
    if gr.leader != i as i64 {
        return Ok(false);
    }
    let ppl: Vec<usize> = w
        .people_in_now(r, b)
        .into_iter()
        .filter(|&q| q != i && (h.group.data[q] == h.group.data[i] || h.hh.data[q] == h.hh.data[i]))
        .collect();
    // (Python counts 16 as grown; here, as for routines, an adult is 18: `pop::ADULT_AGE`)
    // (someone here can't be moved: one goes, whoever is left behind)
    let kept = kept_here(r, w, i).is_some();
    if !kept && !ppl.iter().any(|&q| !h.dependent.data[q] && grown(h, q) && h.mobile.data[q]) {
        return Ok(false); // nobody grown to leave the children with: they all go
    }
    let wb = &s.world.b;
    let heads = (ppl.len() + 1) as f64;
    let water_days = (ftf(wb.water.data[b as usize])
        + ppl.iter().map(|&q| ftf(h.water.data[q])).sum::<f64>()
        + ftf(h.water.data[i]))
        / heads;
    let food_days =
        (ftf(wb.food.data[b as usize]) + ppl.iter().map(|&q| ftf(h.food.data[q])).sum::<f64>() + ftf(h.food.data[i]))
            / heads;
    let what = if !has_water(r, b as usize) && water_days < food_days { "water" } else { "food" };
    let key = IntentsOfValKeyUnion::V0(what.to_string());
    let busy = s.intents.busy.0.iter().any(|((bb, k), _)| *bb == i64::from(b) && *k == key);
    if busy {
        // someone in the building is already out for it: theirs to wait for if it is for them too
        // (a school full of families does not wait for one stranger's shopping)
        let of = &s.intents.of.0;
        let ours = of.iter().any(|(_, e)| e.base == i64::from(b) && e.what == what && e.r#for.contains(&(i as i64)));
        if ours {
            r.snap.sim.H.action.data[i] = A_STAY;
        }
        return Ok(ours);
    }
    let mut src = src;
    if what == "water" {
        src = find_supplies(r, w, i, true, false);
        if src < 0 || src == b {
            return Ok(false);
        }
    }
    let left = if what == "water" { water_days } else { food_days };
    // a child is nobody's first choice to send, whoever the others look to: someone grown goes
    // if one of them can (the fittest and steadiest)
    let mut runner = (i, ppl);
    if !grown(&r.snap.sim.H, i) {
        let s = &r.snap.sim;
        let h = &s.H;
        let able = |q: usize| {
            grown(h, q)
                && h.aware.data[q]
                && h.mobile.data[q]
                && !h.dependent.data[q]
                && !h.asleep.data[q]
                && !(h.infected.data[q] && h.knows_bitten.data[q])
                && h.group.data[q] == h.group.data[i]
                && !s.actions.isolated.data[q]
                && !s.intents.of.0.iter().any(|(k, _)| *k == q as i64)
        };
        let up_to_it = |q: usize| h.fitness.data[q] + h.nerve.data[q];
        let best = runner.1.iter().copied().filter(|&q| able(q));
        if let Some(q) = best.max_by(|&a, &b| up_to_it(a).total_cmp(&up_to_it(b)).then(b.cmp(&a))) {
            runner.1.retain(|&o| o != q);
            runner.1.insert(0, i);
            runner.0 = q;
        }
    }
    let (who, people) = runner;
    if !kept && !super::mood::left_unminded(r, &w.people_in_now(r, b), who).is_empty() {
        return Ok(false); // a neighbour's child is theirs to mind tonight: they all go
    }
    open_errand(r, w, g, who, Errand { what, base: b, src, people: &people, left, ..Default::default() }, t)?;
    if who != i {
        r.snap.sim.H.action.data[i] = A_STAY;
    }
    Ok(true)
}

/// What someone sets out for on behalf of the people they leave at `base`.
#[derive(Default)]
pub(super) struct Errand<'a> {
    /// water, food, meds, trade or scout
    pub what: &'a str,
    pub base: i32,
    pub src: i32,
    pub people: &'a [usize],
    /// days of it left when they go
    pub left: f64,
    /// whose medicine it is
    pub patient: Option<usize>,
    /// what is offered in trade (what, how much), and to which enclave
    pub offer: Option<(String, f64)>,
    pub partner: Option<i64>,
    /// a scout's: what they go out to learn, and about whom
    pub why: Option<&'a str>,
    pub about: Option<usize>,
    /// more for the log
    pub note: Vec<(&'a str, i64)>,
}

/// `Intents.open`
pub(super) fn open_errand(
    r: &mut Run,
    w: &mut World,
    g: &mut Generator,
    p: usize,
    x: Errand,
    t: &mut Tally,
) -> Result<()> {
    let tick = r.snap.sim.tick;
    let (base, scout) = (x.base, x.what == "scout");
    let sent_by = group_of(r, w, p)
        .map(|gr| gr.leader)
        .filter(|&l| l != p as i64 && super::rule::at(r, l as usize, i64::from(base)));
    let fr: Vec<i64> = x.people.iter().filter(|&&q| q != p).map(|&q| q as i64).collect();
    let tpd = r.snap.sim.ticks_per_day;
    let it = &mut r.snap.sim.intents;
    let id = it.next_id;
    let key = match x.patient {
        Some(q) => IntentsOfValKeyUnion::V1((x.what.to_string(), q as i64)),
        None => IntentsOfValKeyUnion::V0(x.what.to_string()),
    };
    let e = IntentsOfVal {
        id,
        what: x.what.to_string(),
        key: key.clone(),
        base: i64::from(base),
        src: i64::from(x.src),
        r#for: fr.clone(),
        patient: x.patient.map_or(-1, |q| q as i64),
        stage: "out".into(),
        since: tick,
        until: tick + (ERRAND_DAYS * tpd as f64) as i64,
        got: 0.0,
        tries: 0,
        detours: 0,
        offer: x.offer.clone(),
        partner: x.partner.unwrap_or(-1),
        walk: scout,
        why: x.why.map(String::from),
        about: scout.then_some(x.about.map(|q| q as i64)),
        what_got: None,
        end: None,
    };
    it.next_id += 1;
    match it.of.0.iter_mut().find(|(k, _)| *k == p as i64) {
        Some(x) => x.1 = e,
        None => it.of.0.push((p as i64, e)),
    }
    let bk = (i64::from(base), key);
    match it.busy.0.iter_mut().find(|(k, _)| *k == bk) {
        Some(x) => x.1 = p as i64,
        None => it.busy.0.push((bk, p as i64)),
    }
    super::errands::count(r, "errands", 1);
    // room for what they go for: the food and water in their pack stay with the others, but for
    // what they need on the way (as much as a runner keeps when they get back)
    let s = &mut r.snap.sim;
    if ["food", "water", "meds"].contains(&x.what) && base >= 0 && s.H.b.data[p] == base && !fr.is_empty() {
        let bu = base as usize;
        for (pack, shelf, keep) in [
            (&mut s.H.water.data[p], &mut s.world.b.water.data[bu], 1.0),
            (&mut s.H.food.data[p], &mut s.world.b.food.data[bu], 2.0),
        ] {
            let leave = (*pack - keep).max(0.0);
            *pack -= leave;
            *shelf += leave;
        }
    }
    for f in r.snap.sim.actions.tow.data.iter_mut() {
        if *f == p as i32 {
            *f = -1;
        }
    }
    r.snap.sim.actions.tow.data[p] = -1;
    let people: Vec<i64> = fr.iter().take(12).copied().collect();
    let mut ev = Ev::new("errand")
        .i("a", p as i64)
        .i("id", id)
        .s("what", x.what)
        .i("bld", i64::from(base))
        .i("to", i64::from(x.src))
        .i("n", fr.len() as i64)
        .raw("people", serde_json::json!(people).to_string());
    if let Some(q) = x.patient {
        ev = ev.i("patient", q as i64);
    }
    if let Some(l) = sent_by {
        ev = ev.i("sent_by", l);
    }
    ev = ev.f("days_left", crate::init::py::py_round(x.left, 1));
    if let Some((kind, amount)) = &x.offer {
        ev = ev.raw("offer", serde_json::json!([kind, amount]).to_string());
    }
    if let Some(why) = x.why {
        ev = ev.s("why", why);
    }
    if let Some(q) = x.about {
        ev = ev.i("about", q as i64);
    }
    for (k, v) in x.note {
        ev = ev.i(k, v);
    }
    r.log(ev);
    let h = &mut r.snap.sim.H;
    h.action.data[p] = A_ERRAND;
    h.action_tick.data[p] = tick as i32;
    h.target_b.data[p] = x.src;
    // whoever stays behind minds the place: an errand is one person's walk, not the group's; only
    // children nobody else there would mind come along. A scout goes on foot, and alone.
    let alone = scout || super::mood::left_unminded(r, &w.people_in_now(r, base), p).is_empty();
    t.errands += 1;
    travel_x(r, w, g, p, Dest::B(x.src), !scout, false, alone, t)
}

/// Could `p` go out from `here` (everyone in the building) and leave no child behind unminded:
/// someone of theirs stays, or the children can come along.
pub(super) fn can_leave(r: &Run, w: &World, here: &[usize], p: usize) -> bool {
    let kids = super::mood::left_unminded(r, here, p);
    kids.is_empty() || {
        let with = followers_here(r, w, p);
        kids.iter().all(|&k| with.contains(&k)) && with.iter().all(|&f| r.snap.sim.H.mobile.data[f])
    }
}

/// Old enough to be left minding the others (`pop::ADULT_AGE`, as routines count adults).
fn grown(h: &crate::state::generated::Humans, q: usize) -> bool {
    h.age.data[q] as u16 >= crate::pop::ADULT_AGE
}

// ------------------------------------------------------------------ for perception (know.py)

/// `Know.go_to`: someone goes to a turned loved one (`actions.start(A_APPROACH)`); `w` is built
/// on first use and kept for the rest of the perception stage.
pub(crate) fn go_to(r: &mut Run, g: &mut Generator, w: &mut Option<World>, i: usize, z: usize) -> Result<()> {
    let tick = r.snap.sim.tick;
    {
        let tz = &mut r.snap.sim.know.target_z.0;
        match tz.iter_mut().find(|(k, _)| *k == i as i64) {
            Some(x) => x.1 = z as i64,
            None => tz.push((i as i64, z as i64)),
        }
    }
    if w.is_none() {
        r.ensure_b_tree();
        *w = Some(World::new(r)?);
    }
    let mut t = Tally::default();
    start(r, w.as_mut().unwrap(), g, i, A_APPROACH, -1, &mut t)?;
    r.snap.sim.H.next_decide.data[i] = (tick + 3) as i32;
    Ok(())
}

/// `Sim.move_inside`, for perception
pub(crate) fn move_inside_pub(r: &mut Run, g: &mut Generator, i: usize, b: i32, floor: i8) -> Result<()> {
    move_inside(r, g, i, b, floor)
}
