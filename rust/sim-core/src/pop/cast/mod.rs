//! Milestone B3b.3: the starting cast. What each resident is like and carries, what each home
//! holds, which cars there are, and where everyone is at the moment the run starts.
//!
//! [`generate`] builds on the B3b.1 roster and the B3b.2 weekly plans. It adds:
//!
//! - **Residents** ([`Resident`]): skills and traits (the ten legacy stats and six traits),
//!   chronic needs, body weight and strength, personal kit (melee weapon, protective gear, a
//!   carried gun and ammunition, a two-way radio) and capabilities (licensed to drive, a young
//!   dependent, able to walk).
//! - **Household supplies** ([`Supplies`]): one record per occupied ordinary household, never per
//!   building, so households sharing an apartment building never share or double a stock.
//!   [`building_stocks`] sums them per building exactly once for B3c.
//! - **Vehicles** ([`Vehicle`]): owned by a household member who can drive; any licensed member
//!   of the household may drive it.
//! - **Knowledge**: residents living within `marina_m` of the marina know the marina and the
//!   island cabin (the existing lake rule), only when the map has both.
//! - **The start** ([`Start`]): the run's weekday and hour are applied once. Hospital stays
//!   (inpatients, emergency patients and, when the scenario has an outbreak, patient zero) are
//!   written into the weekly plans with [`super::sched::care::hospitalize_all`] exactly once, so
//!   care is re-planned around them. Then everyone is placed where their plan puts them at that
//!   minute: building, coordinates, floor and sleep. Permitted visitors go to the floor of the
//!   relative they came to see.
//!
//! Nothing is infected, advanced or moved after the start: B3c builds the subsystems, the
//! utilities, the occupancy recount and the outbreak.
//!
//! Randomness: children of the `[seed, 22]` population root. Bodies keep child 0 and kit child 1
//! (their identities since Python); traits 5, supplies 6, hospital 7, start positions 8 are new
//! (see `tools/phase3/rng_streams_native.tsv`). Names (child 2) are never read.

pub mod check;
pub mod file;
pub mod profile;
pub mod report;
pub mod start;
pub mod supplies;
pub mod traits;

pub use profile::CastProfile;

use super::sched::{self, SchedProfile, Schedule};
use super::{Population, RelIndex};
use crate::error::Result;
use crate::init::py::Py;
use crate::rng::Generator;
use crate::state::generated::World;
use crate::{bail, Error};

pub const CAST_VERSION: &str = "b3b.3-1";

/// New children of the population root (B3b.3).
pub const STREAM_TRAITS: u64 = 5;
pub const STREAM_SUPPLIES: u64 = 6;
pub const STREAM_HOSPITAL: u64 = 7;
pub const STREAM_START: u64 = 8;

/// Legacy stat order (`humans.STAT_NAMES`).
pub const STAT_NAMES: [&str; 10] =
    ["nerve", "fitness", "firearm", "melee", "medical", "driving", "farming", "mechanic", "leadership", "survival"];
/// Legacy trait order (`humans.TRAIT_NAMES`).
pub const TRAIT_NAMES: [&str; 6] =
    ["compassion", "sociability", "trust_rate", "independence", "violence", "attachment"];

pub mod stat {
    pub const NERVE: usize = 0;
    pub const FITNESS: usize = 1;
    pub const FIREARM: usize = 2;
    pub const MELEE: usize = 3;
    pub const MEDICAL: usize = 4;
    pub const DRIVING: usize = 5;
    pub const FARMING: usize = 6;
    pub const MECHANIC: usize = 7;
    pub const LEADERSHIP: usize = 8;
    pub const SURVIVAL: usize = 9;
}

/// Protective gear bits (`body.G_*`).
pub const G_HARDHAT: i8 = 1;
pub const G_HELMET: i8 = 2;
pub const G_VEST: i8 = 4;
pub const G_JACKET: i8 = 8;

/// Who someone is at the start, beyond the roster and the plan.
#[derive(Debug, Clone, PartialEq)]
pub struct Resident {
    /// the ten legacy stats in [`STAT_NAMES`] order (0-10; fitness capped at 2.5 for inpatients)
    pub stats: [f32; 10],
    /// the six legacy traits in [`TRAIT_NAMES`] order
    pub traits: [f32; 6],
    pub veteran: bool,
    /// needs daily medication, and how many days of it they hold
    pub chronic: bool,
    pub chronic_days: f32,
    /// kg
    pub weight: f32,
    /// 0-10
    pub strength: f32,
    /// 0 hands, 1 knife, 2 bat, 3 pipe, 4 axe, 5 machete
    pub melee_w: i8,
    /// G_* bits
    pub gear: i8,
    /// carried gun: 0 none, 1 handgun, 2 rifle, 3 shotgun, 4 carbine
    pub gun: i8,
    pub ammo: i32,
    /// 0 none, 2 two-way or CB radio (a receiver at home is a household supply)
    pub radio: i8,
    /// capability: old enough to drive (16+); any licensed member may drive the household's cars
    pub licensed: bool,
    /// capability: a young child who follows a household adult (legacy: under 10)
    pub dependent: bool,
    /// capability: can walk (bedridden inpatients cannot)
    pub mobile: bool,
}

/// What one occupied ordinary household keeps at home. Keyed by household, never by building.
#[derive(Debug, Clone, PartialEq)]
pub struct Supplies {
    pub household: u32,
    pub home: i32,
    /// person-days of food
    pub food: f32,
    pub dogs: i8,
    /// guns kept in the house, and their ammunition
    pub guns: i16,
    pub ammo: i32,
    /// a battery or crank radio receiver
    pub radio: bool,
    /// days of the members' chronic medication
    pub chronic: f32,
    /// a stocked medicine cabinet
    pub meds: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum VKind {
    Car,
    Pickup,
    Semi,
}

impl VKind {
    pub const ALL: [VKind; 3] = [VKind::Car, VKind::Pickup, VKind::Semi];
    /// Legacy V_* code.
    pub fn code(self) -> i8 {
        self as i8
    }
    pub fn from_code(c: i8) -> Option<VKind> {
        VKind::ALL.get(usize::try_from(c).ok()?).copied()
    }
    pub fn name(self) -> &'static str {
        match self {
            VKind::Car => "car",
            VKind::Pickup => "pickup",
            VKind::Semi => "semi",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Vehicle {
    pub kind: VKind,
    pub household: u32,
    /// a licensed member of the household
    pub owner: u32,
    /// where it is kept (the household's home)
    pub home: i32,
    /// where it is at the start: a building, or -1 on the road with its driver
    pub at: i32,
    pub x: f32,
    pub y: f32,
    /// who has it at the start (None: parked at home)
    pub driver: Option<u32>,
}

/// Why someone is where they are at the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Why {
    Home,
    Work,
    School,
    ExtendedCare,
    Childcare,
    /// with a neighbor or relative (care handoff)
    Handoff,
    College,
    Inpatient,
    Emergency,
    PatientZero,
    /// visiting a relative in hospital
    Visitor,
    /// on the road for mobile work (no building)
    Road,
}

impl Why {
    pub const ALL: [Why; 12] = [
        Why::Home,
        Why::Work,
        Why::School,
        Why::ExtendedCare,
        Why::Childcare,
        Why::Handoff,
        Why::College,
        Why::Inpatient,
        Why::Emergency,
        Why::PatientZero,
        Why::Visitor,
        Why::Road,
    ];
    pub fn code(self) -> i8 {
        Why::ALL.iter().position(|&w| w == self).unwrap() as i8
    }
    pub fn from_code(c: i8) -> Option<Why> {
        Why::ALL.get(usize::try_from(c).ok()?).copied()
    }
    pub fn name(self) -> &'static str {
        match self {
            Why::Home => "home",
            Why::Work => "work",
            Why::School => "school",
            Why::ExtendedCare => "extended_care",
            Why::Childcare => "childcare",
            Why::Handoff => "handoff",
            Why::College => "college",
            Why::Inpatient => "inpatient",
            Why::Emergency => "emergency",
            Why::PatientZero => "patient_zero",
            Why::Visitor => "visitor",
            Why::Road => "road",
        }
    }
    pub fn patient(self) -> bool {
        matches!(self, Why::Inpatient | Why::Emergency | Why::PatientZero)
    }
}

/// Where one person is at the start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place0 {
    /// a building, or -1 on the road (never used as an index)
    pub building: i32,
    pub x: f32,
    pub y: f32,
    pub floor: i8,
    pub asleep: bool,
    pub why: Why,
}

/// The selected start: weekday and hour, and whether patient zero comes in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scenario {
    /// 0 = Monday
    pub dow: u8,
    pub hour: f64,
    /// patient zero is brought in as the run starts (run.outbreak, and `tick::origin::at_the_start`)
    pub outbreak: bool,
}

impl Scenario {
    /// `run.start_day_of_week`, `run.start_hour` and `run.outbreak` (defaults Friday 20:00, true).
    pub fn from_config(cfg: &Py) -> Result<Scenario> {
        let dow = match cfg.path("run.start_day_of_week") {
            None => 4,
            Some(Py::Int(i)) if (0..7).contains(i) => *i as u8,
            Some(v) => bail!("run.start_day_of_week: expected 0-6, got {v:?}"),
        };
        let hour = match cfg.path("run.start_hour") {
            None => 20.0,
            Some(Py::Int(i)) => *i as f64,
            Some(Py::Float(f)) => *f,
            Some(v) => bail!("run.start_hour: expected a number, got {v:?}"),
        };
        if !(0.0..24.0).contains(&hour) {
            bail!("run.start_hour: {hour} is not between 0 and 24");
        }
        let outbreak = match cfg.path("run.outbreak") {
            None => true,
            Some(Py::Bool(b)) => *b,
            Some(v) => bail!("run.outbreak: expected true or false, got {v:?}"),
        };
        let outbreak = outbreak && crate::tick::origin::at_the_start(cfg)?;
        Ok(Scenario { dow, hour, outbreak })
    }

    /// Minute of the week (from Monday 00:00) the run starts at: the start hour truncated to its
    /// minute, on the start weekday.
    pub fn minute(&self) -> u32 {
        // truncated to the whole minute: 23:59:59.9 is 23:59 of the same day, never the next
        // day's midnight or this day's
        u32::from(self.dow) * sched::DAY + ((self.hour * 60.0).floor() as u32).min(sched::DAY - 1)
    }
}

impl Default for Scenario {
    fn default() -> Self {
        Scenario { dow: 4, hour: 20.0, outbreak: true }
    }
}

/// Who is in hospital at the start and who came to see them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HospitalStart {
    /// the hospital building, -1 when the map has none
    pub building: i32,
    pub inpatients: Vec<u32>,
    pub emergency: Vec<u32>,
    /// (visitor, the patient they came to see)
    pub visitors: Vec<(u32, u32)>,
    /// the stays written into the weekly plans: (person, building, start, len)
    pub stays: Vec<(u32, i32, u16, u16)>,
    /// preselected for B3c (not infected here); None with no outbreak or no candidate
    pub patient_zero: Option<u32>,
    /// why there is no patient zero, or how they were chosen
    pub patient_zero_note: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CastStats {
    pub veterans: u64,
    pub chronic: u64,
    pub households_with_supplies: u64,
    pub households_without_vehicle: u64,
    pub households_sharing_one_vehicle: u64,
    /// licensed drivers away by car at the start with no household vehicle left (a ride)
    pub rides: u64,
    pub visitors_refused: u64,
    pub marina_known: u64,
    /// patients who looked after a child in the plan before their stay (their care was re-planned)
    pub patient_carers: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cast {
    pub version: String,
    pub profile: String,
    pub profile_hash: String,
    pub scenario: Scenario,
    /// minute of the week the run starts
    pub minute: u32,
    pub residents: Vec<Resident>,
    /// one per occupied ordinary household, in household order
    pub supplies: Vec<Supplies>,
    pub vehicles: Vec<Vehicle>,
    pub start: Vec<Place0>,
    pub hospital: HospitalStart,
    /// extra known places: (person, building), sorted
    pub known: Vec<(u32, i32)>,
    pub stats: CastStats,
}

impl Cast {
    /// Licensed members of the vehicle's household (who may drive it).
    pub fn drivers_of(&self, pop: &Population, v: usize) -> Vec<u32> {
        let h = &pop.households[self.vehicles[v].household as usize];
        h.members.iter().copied().filter(|&m| self.residents[m as usize].licensed).collect()
    }
}

pub(crate) fn stream(seed: i64, key: u64) -> Generator {
    sched::stream(seed, key)
}

/// Food, guns, ammunition, radios, dogs and medicine per building: the household supplies summed
/// once per household. B3c adds these to the map's own stocks exactly once.
pub fn building_stocks(cast: &Cast) -> std::collections::BTreeMap<i32, Supplies> {
    let mut out: std::collections::BTreeMap<i32, Supplies> = std::collections::BTreeMap::new();
    for s in &cast.supplies {
        let e = out.entry(s.home).or_insert(Supplies {
            household: u32::MAX,
            home: s.home,
            food: 0.0,
            dogs: 0,
            guns: 0,
            ammo: 0,
            radio: false,
            chronic: 0.0,
            meds: 0.0,
        });
        e.food += s.food;
        e.dogs = (e.dogs + s.dogs).min(3);
        e.guns += s.guns;
        e.ammo += s.ammo;
        e.radio |= s.radio;
        e.chronic += s.chronic;
        e.meds += s.meds;
    }
    out
}

fn guard(pop: &Population, sched: &Schedule, seed: i64) -> Result<()> {
    if seed < 0 {
        bail!("run.seed {seed} is negative");
    }
    if pop.relations != super::Relations::Known {
        bail!("the starting cast needs known relationships (an imported B1 roster has none)");
    }
    if sched.plans.len() != pop.n() {
        bail!("the schedule has {} plans for {} residents", sched.plans.len(), pop.n());
    }
    if !sched.overrides.is_empty() {
        return Err(Error::new(format!(
            "the start exceptions were already applied ({} hospital stays in the schedule)",
            sched.overrides.len()
        )));
    }
    Ok(())
}

/// The starting cast for a roster and its weekly plans. The hospital stays are written into
/// `sched` (once: a schedule that already has overrides is refused).
#[allow(clippy::too_many_arguments)]
pub fn generate(
    world: &World,
    pop: &Population,
    sched: &mut Schedule,
    sp: &SchedProfile,
    prof: &CastProfile,
    scen: &Scenario,
    seed: i64,
) -> Result<Cast> {
    guard(pop, sched, seed)?;
    if prof.patient_min_age < sp.supervise_nights_below {
        bail!(
            "cast.patient_min_age {} is below {}: a patient that young needs an adult at the hospital at the start, \
             which B3b.3 does not place; raise cast.patient_min_age",
            prof.patient_min_age,
            sp.supervise_nights_below
        );
    }
    let minute = scen.minute();
    // 1. the hospital at the start (stream 7): admissions read only ages, sexes and jobs
    let mut hosp_rng = stream(seed, STREAM_HOSPITAL);
    let hospital = start::admit(world, pop, sched, prof, scen, minute, &mut hosp_rng)?;
    generate_with(world, pop, sched, sp, prof, scen, seed, hospital, hosp_rng)
}

/// The rest of [`generate`] for given admissions (`hosp_rng` continues stream 7). The stays are
/// written into the plans once; everything that depends on a job (stats, bodies, kit, duty
/// weapons, household guns, semis) is then derived from the reconciled plans, so a relief worker
/// hired for a required post is equipped for the post.
#[allow(clippy::too_many_arguments)]
pub fn generate_with(
    world: &World,
    pop: &Population,
    sched: &mut Schedule,
    sp: &SchedProfile,
    prof: &CastProfile,
    scen: &Scenario,
    seed: i64,
    mut hospital: HospitalStart,
    mut hosp_rng: Generator,
) -> Result<Cast> {
    guard(pop, sched, seed)?;
    if let Some(&(p, ..)) = hospital.stays.iter().find(|x| pop.people[x.0 as usize].age < sp.supervise_nights_below) {
        bail!(
            "person {p} is {} and would need an adult at the hospital at the start, which B3b.3 does not place",
            pop.people[p as usize].age
        );
    }
    let rel = RelIndex::new(pop);
    let minute = scen.minute();
    // 2. the stays go into the plans once (care re-planned, required posts reconciled)
    let carers: std::collections::BTreeSet<u32> = sched.care.iter().map(|l| l.carer).collect();
    let patient_carers = hospital.stays.iter().filter(|x| carers.contains(&x.0)).count() as u64;
    // (no stay, no change: re-running the reconciliation alone could hire someone in a tiny
    // county, a permanent change that is not the start week's exception)
    if !hospital.stays.is_empty() {
        sched::care::hospitalize_all(world, pop, &rel, sp, sched, &hospital.stays);
    }
    // 3. who people are, from the final jobs: stats, traits, needs (stream 5), bodies (child 0),
    //    kit (child 1); then what homes hold and the cars (stream 6)
    let mut residents = traits::residents(world, pop, sched, &mut stream(seed, STREAM_TRAITS))?;
    traits::bodies(pop, sched, &mut residents, &mut stream(seed, super::STREAM_BODIES))?;
    traits::kit(world, pop, sched, &mut residents, &mut stream(seed, super::STREAM_KIT))?;
    let (supplies, mut vehicles, mut stats) =
        supplies::households(world, pop, sched, &mut residents, &mut stream(seed, STREAM_SUPPLIES), prof)?;
    stats.patient_carers = patient_carers;
    // 4. where everyone is at that minute (stream 8), visitors, cars
    let mut start_rng = stream(seed, STREAM_START);
    let start = start::place(
        world,
        pop,
        &rel,
        sched,
        sp,
        prof,
        minute,
        &mut residents,
        &mut hospital,
        &mut hosp_rng,
        &mut start_rng,
        &mut stats,
    )?;
    start::park(world, pop, sched, prof, &residents, &start, &mut vehicles, &mut stats);
    let known = start::marina_knowledge(world, pop, prof);
    stats.marina_known = {
        let mut who: Vec<u32> = known.iter().map(|x| x.0).collect();
        who.dedup();
        who.len() as u64
    };
    stats.veterans = residents.iter().filter(|r| r.veteran).count() as u64;
    stats.chronic = residents.iter().filter(|r| r.chronic).count() as u64;
    Ok(Cast {
        version: CAST_VERSION.into(),
        profile: prof.name.clone(),
        profile_hash: prof.hash(),
        scenario: *scen,
        minute,
        residents,
        supplies,
        vehicles,
        start,
        hospital,
        known,
        stats,
    })
}
