//! Milestone B3b.2: what everyone does in an ordinary week before the outbreak.
//!
//! [`generate`] adds a [`Schedule`] to a generated roster: who works (about 42% of residents in
//! the Navarro profile), in which sector, at which real building and on which shift; which campus
//! each student attends; and, for every child who needs supervision, which adult is responsible
//! for them, where, in every 15-minute step of the week. These are **planned** places. Live
//! movement (B3c and later) starts from them but may diverge; nothing here moves anyone.
//!
//! Randomness: jobs and schools draw from child 3 (`assign`) of the `[seed, 22]` population root
//! and care repairs from child 4 (`care`). Names (child 2) are never read, so renaming leaves
//! every plan unchanged. Iteration is always in person, household or building ID order.
//!
//! Time: minutes of the week from Monday 00:00 (`0..WEEK`); a block may run past Sunday
//! midnight and wraps to Monday. Validation works on 15-minute steps.

pub mod care;
pub mod check;
pub mod file;
pub mod profile;
pub mod report;
pub mod school;
pub mod sites;
pub mod work;

pub use profile::SchedProfile;

use super::{Population, Rel, RelIndex, STREAM_ASSIGN, STREAM_CARE};
use crate::error::Result;
use crate::rng::{Generator, SeedSequence};
use crate::state::generated::World;

pub const SCHEDULE_VERSION: &str = "b3b.2-2";
pub const DAY: u32 = 1440;
pub const WEEK: u32 = 7 * DAY;
pub const STEP: u32 = 15;
pub const STEPS: usize = (WEEK / STEP) as usize;

/// Friday 10:00, Friday 20:00 and Saturday 10:00 (the review snapshots).
pub const SNAPSHOTS: [(&str, u32); 3] =
    [("fri_10", 4 * DAY + 600), ("fri_20", 4 * DAY + 1200), ("sat_10", 5 * DAY + 600)];

/// Legacy job IDs (zombiesim/constants.py), kept for mechanics.
pub mod legacy {
    pub const J_NONE: i8 = 0;
    pub const J_RETIRED: i8 = 1;
    pub const J_STUDENT: i8 = 2;
    pub const J_NURSE: i8 = 3;
    pub const J_DOCTOR: i8 = 4;
    pub const J_DEPUTY: i8 = 5;
    pub const J_TRUCKER: i8 = 6;
    pub const J_FARMER: i8 = 7;
    pub const J_TEACHER: i8 = 8;
    pub const J_CLERK: i8 = 9;
    pub const J_MECHANIC: i8 = 10;
    pub const J_FACTORY: i8 = 11;
    pub const J_OFFICE: i8 = 12;
    pub const J_GUNSHOP: i8 = 13;
    pub const J_PHARMACIST: i8 = 14;
    pub const J_DEPOT: i8 = 15;
    pub const J_RADIO: i8 = 16;
    pub const J_COOK: i8 = 17;
    pub const J_FIREFIGHTER: i8 = 18;
    pub const J_HOSPITAL_STAFF: i8 = 19;
    pub const J_CAREGIVER: i8 = 20;
    pub const J_WATER: i8 = 21;
}

/// Legacy building types used here (zombiesim/constants.py).
pub mod btype {
    pub const HOUSE: i8 = 0;
    pub const APARTMENT: i8 = 1;
    pub const FARMHOUSE: i8 = 2;
    pub const CABIN: i8 = 3;
    pub const GROCERY: i8 = 4;
    pub const STORE: i8 = 5;
    pub const PHARMACY: i8 = 6;
    pub const GUNSHOP: i8 = 7;
    pub const HOSPITAL: i8 = 8;
    pub const CLINIC: i8 = 9;
    pub const SCHOOL: i8 = 10;
    pub const CHURCH: i8 = 11;
    pub const OFFICE: i8 = 12;
    pub const FACTORY: i8 = 13;
    pub const DEPOT: i8 = 14;
    pub const SHERIFF: i8 = 15;
    pub const FIRE: i8 = 16;
    pub const GAS: i8 = 17;
    pub const RESTAURANT: i8 = 18;
    pub const RADIO: i8 = 19;
    pub const MOTEL: i8 = 20;
    pub const NURSING: i8 = 21;
    pub const BUNKER: i8 = 22;
    pub const DOCK: i8 = 24;
    pub const SHED: i8 = 23;
}

/// What someone's week is organised around. Preschool children are never "unemployed".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Activity {
    Preschool,
    Student,
    Worker,
    /// looking for work
    Seeking,
    /// unpaid care of children or relatives at home
    Carer,
    College,
    Retired,
    /// an adult without a scheduled job who is not seeking one (illness, disability, other)
    NotWorking,
    /// nursing-home resident
    Resident,
}

impl Activity {
    pub const ALL: [Activity; 9] = [
        Activity::Preschool,
        Activity::Student,
        Activity::Worker,
        Activity::Seeking,
        Activity::Carer,
        Activity::College,
        Activity::Retired,
        Activity::NotWorking,
        Activity::Resident,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Activity::Preschool => "preschool",
            Activity::Student => "student",
            Activity::Worker => "worker",
            Activity::Seeking => "seeking_work",
            Activity::Carer => "carer",
            Activity::College => "college",
            Activity::Retired => "retired",
            Activity::NotWorking => "not_working",
            Activity::Resident => "resident",
        }
    }
    pub fn code(self) -> i8 {
        Activity::ALL.iter().position(|&a| a == self).unwrap() as i8
    }
    pub fn from_code(c: i8) -> Option<Activity> {
        Activity::ALL.get(usize::try_from(c).ok()?).copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sector {
    Industrial,
    Retail,
    Education,
    Health,
    Agriculture,
    Public,
    Logistics,
    Other,
}

impl Sector {
    pub const ALL: [Sector; 8] = [
        Sector::Industrial,
        Sector::Retail,
        Sector::Education,
        Sector::Health,
        Sector::Agriculture,
        Sector::Public,
        Sector::Logistics,
        Sector::Other,
    ];
    pub fn idx(self) -> usize {
        self as usize
    }
    pub fn name(self) -> &'static str {
        match self {
            Sector::Industrial => "industrial",
            Sector::Retail => "retail",
            Sector::Education => "education",
            Sector::Health => "health_care",
            Sector::Agriculture => "agriculture",
            Sector::Public => "public_services",
            Sector::Logistics => "logistics_trades",
            Sector::Other => "other_services",
        }
    }
}

/// Native job roles (versioned); each maps explicitly to a legacy job ID for mechanics. Generic
/// roles map to generic legacy IDs and never to a specialist one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    FactoryWorker,
    RetailClerk,
    GunShopOwner,
    Teacher,
    SchoolStaff,
    ChildcareWorker,
    CollegeStaff,
    Doctor,
    Nurse,
    HospitalStaff,
    ClinicStaff,
    CareAide,
    HomeCareAide,
    Pharmacist,
    Farmer,
    FarmHand,
    Deputy,
    Firefighter,
    RadioStaff,
    WaterOperator,
    PublicWorks,
    DepotWorker,
    Trucker,
    Mechanic,
    Tradesperson,
    OfficeWorker,
    FoodService,
    Hospitality,
    ChurchStaff,
    Remote,
}

impl Role {
    pub const ALL: [Role; 30] = [
        Role::FactoryWorker,
        Role::RetailClerk,
        Role::GunShopOwner,
        Role::Teacher,
        Role::SchoolStaff,
        Role::ChildcareWorker,
        Role::CollegeStaff,
        Role::Doctor,
        Role::Nurse,
        Role::HospitalStaff,
        Role::ClinicStaff,
        Role::CareAide,
        Role::HomeCareAide,
        Role::Pharmacist,
        Role::Farmer,
        Role::FarmHand,
        Role::Deputy,
        Role::Firefighter,
        Role::RadioStaff,
        Role::WaterOperator,
        Role::PublicWorks,
        Role::DepotWorker,
        Role::Trucker,
        Role::Mechanic,
        Role::Tradesperson,
        Role::OfficeWorker,
        Role::FoodService,
        Role::Hospitality,
        Role::ChurchStaff,
        Role::Remote,
    ];

    pub fn code(self) -> i8 {
        Role::ALL.iter().position(|&r| r == self).unwrap() as i8
    }
    pub fn from_code(c: i8) -> Option<Role> {
        Role::ALL.get(usize::try_from(c).ok()?).copied()
    }

    pub fn name(self) -> &'static str {
        match self {
            Role::FactoryWorker => "factory_worker",
            Role::RetailClerk => "retail_clerk",
            Role::GunShopOwner => "gun_shop_owner",
            Role::Teacher => "teacher",
            Role::SchoolStaff => "school_staff",
            Role::ChildcareWorker => "childcare_worker",
            Role::CollegeStaff => "college_staff",
            Role::Doctor => "doctor",
            Role::Nurse => "nurse",
            Role::HospitalStaff => "hospital_staff",
            Role::ClinicStaff => "clinic_staff",
            Role::CareAide => "care_aide",
            Role::HomeCareAide => "home_care_aide",
            Role::Pharmacist => "pharmacist",
            Role::Farmer => "farmer",
            Role::FarmHand => "farm_hand",
            Role::Deputy => "deputy",
            Role::Firefighter => "firefighter",
            Role::RadioStaff => "radio_staff",
            Role::WaterOperator => "water_operator",
            Role::PublicWorks => "public_works",
            Role::DepotWorker => "depot_worker",
            Role::Trucker => "trucker",
            Role::Mechanic => "mechanic",
            Role::Tradesperson => "tradesperson",
            Role::OfficeWorker => "office_worker",
            Role::FoodService => "food_service",
            Role::Hospitality => "hospitality",
            Role::ChurchStaff => "church_staff",
            Role::Remote => "remote_worker",
        }
    }

    pub fn sector(self) -> Sector {
        use Role::*;
        match self {
            FactoryWorker => Sector::Industrial,
            RetailClerk | GunShopOwner => Sector::Retail,
            Teacher | SchoolStaff | ChildcareWorker | CollegeStaff => Sector::Education,
            Doctor | Nurse | HospitalStaff | ClinicStaff | CareAide | HomeCareAide | Pharmacist => Sector::Health,
            Farmer | FarmHand => Sector::Agriculture,
            Deputy | Firefighter | RadioStaff | WaterOperator | PublicWorks => Sector::Public,
            DepotWorker | Trucker | Mechanic | Tradesperson => Sector::Logistics,
            OfficeWorker | FoodService | Hospitality | ChurchStaff | Remote => Sector::Other,
        }
    }

    /// The legacy job ID (explicit mapping; generic roles get generic IDs).
    pub fn legacy_job(self) -> i8 {
        use legacy::*;
        use Role::*;
        match self {
            FactoryWorker => J_FACTORY,
            RetailClerk | Hospitality => J_CLERK,
            GunShopOwner => J_GUNSHOP,
            Teacher => J_TEACHER,
            SchoolStaff | CollegeStaff | OfficeWorker | ChurchStaff | Remote => J_OFFICE,
            ChildcareWorker | CareAide | HomeCareAide => J_CAREGIVER,
            Doctor => J_DOCTOR,
            Nurse => J_NURSE,
            HospitalStaff | ClinicStaff => J_HOSPITAL_STAFF,
            Pharmacist => J_PHARMACIST,
            Farmer | FarmHand => J_FARMER,
            Deputy => J_DEPUTY,
            Firefighter => J_FIREFIGHTER,
            RadioStaff => J_RADIO,
            WaterOperator => J_WATER,
            DepotWorker => J_DEPOT,
            Trucker => J_TRUCKER,
            Mechanic => J_MECHANIC,
            FoodService => J_COOK,
            PublicWorks | Tradesperson => J_NONE,
        }
    }

    /// Who can hold the job (age).
    pub fn ages(self) -> (u16, u16) {
        use Role::*;
        match self {
            Doctor => (28, 72),
            Pharmacist => (25, 72),
            Nurse => (21, 68),
            Teacher => (22, 68),
            Deputy => (21, 60),
            Firefighter => (19, 55),
            WaterOperator => (22, 63),
            Farmer => (18, 85),
            FactoryWorker | Tradesperson | DepotWorker | PublicWorks | FarmHand => (18, 70),
            Trucker => (21, 70),
            _ => (18, 79),
        }
    }

    /// Specialist posts filled first among eligible workers.
    pub fn specialist(self) -> bool {
        matches!(
            self,
            Role::Doctor
                | Role::Pharmacist
                | Role::Nurse
                | Role::Teacher
                | Role::Deputy
                | Role::Firefighter
                | Role::WaterOperator
        )
    }

    /// Does this job supervise children (school and childcare staff)?
    pub fn supervises(self) -> bool {
        matches!(self, Role::Teacher | Role::SchoolStaff | Role::ChildcareWorker)
    }
}

/// Where a block happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    /// the person's own home
    Home,
    /// a building (workplace, campus, childcare center, someone else's home, hospital)
    Building(i32),
    /// on the road (trucking, trades, home-care visits): no single building
    Mobile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Doing {
    Work,
    School,
    /// before- or after-school care at the campus
    ExtendedCare,
    /// a staffed childcare center
    Childcare,
    /// with a neighbor or relative (care handoff)
    Handoff,
    College,
    /// a hospital stay (an override)
    Hospital,
}

impl Doing {
    pub const ALL: [Doing; 7] = [
        Doing::Work,
        Doing::School,
        Doing::ExtendedCare,
        Doing::Childcare,
        Doing::Handoff,
        Doing::College,
        Doing::Hospital,
    ];
    pub fn code(self) -> i8 {
        Doing::ALL.iter().position(|&d| d == self).unwrap() as i8
    }
    pub fn from_code(c: i8) -> Option<Doing> {
        Doing::ALL.get(usize::try_from(c).ok()?).copied()
    }
    pub fn name(self) -> &'static str {
        match self {
            Doing::Work => "work",
            Doing::School => "school",
            Doing::ExtendedCare => "extended_care",
            Doing::Childcare => "childcare",
            Doing::Handoff => "handoff",
            Doing::College => "college",
            Doing::Hospital => "hospital",
        }
    }
}

/// Away from home for `len` minutes from week-minute `start` (may wrap past Sunday midnight).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Block {
    pub start: u16,
    pub len: u16,
    pub place: Place,
    pub doing: Doing,
}

impl Block {
    pub fn covers(&self, minute: u32) -> bool {
        let s = u32::from(self.start);
        let off = (minute + WEEK - s) % WEEK;
        off < u32::from(self.len)
    }
    /// The 15-minute steps the block occupies (start rounded down, end rounded up).
    pub fn steps(&self) -> impl Iterator<Item = usize> {
        let s = u32::from(self.start) / STEP;
        let e = (u32::from(self.start) + u32::from(self.len)).div_ceil(STEP);
        (s..e).map(|k| (k as usize) % STEPS)
    }
    /// Do the two blocks share any minute of the week?
    pub fn overlaps(&self, other: &Block) -> bool {
        self.covers(u32::from(other.start)) || other.covers(u32::from(self.start))
    }
    /// What is left of this block once every minute of `cut` is taken out (0, 1 or more pieces,
    /// in time order from this block's start).
    pub fn minus(&self, cut: &[Block]) -> Vec<Block> {
        let w = i64::from(WEEK);
        let bs = i64::from(self.start);
        let mut segs = vec![(0i64, i64::from(self.len))];
        for c in cut {
            let o = (i64::from(c.start) - bs).rem_euclid(w);
            for (a, b) in [(o, o + i64::from(c.len)), (o - w, o - w + i64::from(c.len))] {
                segs = segs
                    .into_iter()
                    .flat_map(|(x, y)| {
                        let mut out = vec![];
                        if a >= y || b <= x {
                            out.push((x, y));
                        } else {
                            if x < a {
                                out.push((x, a));
                            }
                            if b < y {
                                out.push((b, y));
                            }
                        }
                        out
                    })
                    .collect();
            }
        }
        segs.into_iter().map(|(x, y)| Block { start: ((bs + x) % w) as u16, len: (y - x) as u16, ..*self }).collect()
    }
}

/// A weekly work pattern: the same hours on each day in `days` (bit 0 = Monday).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pattern {
    pub days: u8,
    /// minute of the day
    pub start: u16,
    pub len: u16,
}

impl Pattern {
    pub const fn new(days: u8, start: u16, len: u16) -> Pattern {
        Pattern { days, start, len }
    }
    pub fn blocks(&self, place: Place, doing: Doing) -> Vec<Block> {
        (0..7u16)
            .filter(|d| self.days & (1 << d) != 0)
            .map(|d| Block { start: d * DAY as u16 + self.start, len: self.len, place, doing })
            .collect()
    }
    /// Legacy shift: 0 = 7-15, 1 = 15-23, 2 = 23-7 every day; -1 for anything else.
    pub fn legacy_shift(&self) -> i8 {
        match (self.start, self.len) {
            (420, 480) => 0,
            (900, 480) => 1,
            (1380, 480) => 2,
            _ => -1,
        }
    }
    pub fn weekdays_only(&self) -> bool {
        self.days & 0b110_0000 == 0
    }
}

/// Monday-Friday.
pub const WEEKDAYS: u8 = 0b001_1111;
/// Every day but the two consecutive days starting at `k` (0 = Monday).
pub fn days_off(k: u8) -> u8 {
    let off = (1u8 << (k % 7)) | (1u8 << ((k + 1) % 7));
    0b111_1111 & !off
}

/// A required staffing minimum: at least `need` people of `role` working at `site` for the
/// whole of `start..start+len` (minute of the day) on every day in `days` (bit 0 = Monday).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Post {
    /// the POI key the site was found by ("hospital", "gunshop", "water_plant", ...)
    pub poi: String,
    pub site: i32,
    pub role: Role,
    pub start: u16,
    pub len: u16,
    pub need: u32,
    pub days: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub role: Role,
    /// the workplace; -1 for mobile and remote work (never used as an index)
    pub site: i32,
    pub place: Place,
    pub pattern: Pattern,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub activity: Activity,
    pub job: Option<Job>,
    /// campus (main building) for students; -1 when none
    pub school: i32,
    /// every block away from home, sorted by start
    pub blocks: Vec<Block>,
}

impl Plan {
    pub fn idle(activity: Activity) -> Plan {
        Plan { activity, job: None, school: -1, blocks: vec![] }
    }

    pub fn block_at(&self, minute: u32) -> Option<&Block> {
        self.blocks.iter().find(|b| b.covers(minute))
    }

    pub fn place_at(&self, minute: u32) -> Place {
        self.block_at(minute).map_or(Place::Home, |b| b.place)
    }

    pub fn set_blocks(&mut self, mut blocks: Vec<Block>) {
        blocks.sort();
        self.blocks = blocks;
    }
    /// Has a hospital stay been planned for this person this week?
    pub fn in_hospital(&self) -> bool {
        self.blocks.iter().any(|b| b.doing == Doing::Hospital)
    }
}

/// Who is responsible for a child, where, for a stretch of the week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CareLink {
    pub child: u32,
    pub start: u16,
    pub len: u16,
    pub carer: u32,
    /// the building both are planned to be in
    pub building: i32,
    pub kind: CareKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CareKind {
    /// an adult of the household at home
    Household,
    /// school staff during class or before/after-school care
    School,
    /// childcare center staff
    Center,
    /// a neighbor or relative at their own home (agreed handoff)
    Backup,
    /// a doctor or nurse on duty while the child is a hospital patient
    Hospital,
}

impl CareKind {
    pub const ALL: [CareKind; 5] =
        [CareKind::Household, CareKind::School, CareKind::Center, CareKind::Backup, CareKind::Hospital];
    pub fn code(self) -> i8 {
        CareKind::ALL.iter().position(|&k| k == self).unwrap() as i8
    }
    pub fn from_code(c: i8) -> Option<CareKind> {
        CareKind::ALL.get(usize::try_from(c).ok()?).copied()
    }
    pub fn name(self) -> &'static str {
        match self {
            CareKind::Household => "household",
            CareKind::School => "school",
            CareKind::Center => "center",
            CareKind::Backup => "backup",
            CareKind::Hospital => "hospital",
        }
    }
}

/// A K-12 campus: one or more school buildings that form one school.
#[derive(Debug, Clone, PartialEq)]
pub struct Campus {
    /// the building students and staff are placed in (the largest of the campus)
    pub main: i32,
    pub buildings: Vec<i32>,
    pub name: String,
    /// ages served (inclusive)
    pub ages: (u16, u16),
    /// true when the map gave no grade information
    pub general: bool,
    pub seats: u32,
    pub staff_space: u32,
    pub enrolled: u32,
    /// why the campus takes no students (None when it does)
    pub excluded: Option<String>,
    /// the map drew the school only as a point: places come from a typical campus of its grades
    pub estimated: bool,
}

/// A staffed childcare center in a real building.
#[derive(Debug, Clone, PartialEq)]
pub struct Center {
    pub building: i32,
    pub seats: u32,
    pub enrolled: u32,
}

/// A student who could not be seated, and why (they get supervised care instead).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unplaced {
    pub person: u32,
    pub reason: String,
}

/// Aggregate counters from generation (for the review report and tests).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SchedStats {
    pub workers_target: u64,
    pub sector_budget: [u64; 8],
    /// jobs a sector could not place on site, moved to remote or mobile work
    pub sector_shortfall: [u64; 8],
    /// of all sectors' shortfall, the openings placed on site in this sector instead
    pub sector_redistributed: [u64; 8],
    pub essential_absent: Vec<String>,
    /// essential posts that could not be filled (POI, role, shift)
    pub essential_unmet: Vec<String>,
    pub band_fallbacks: u64,
    pub split_siblings: u64,
    pub repairs_extended: u64,
    pub repairs_center: u64,
    pub repairs_swap: u64,
    pub repairs_backup: u64,
    pub repairs_quit: u64,
    pub backfills: u64,
    pub backfill_unfilled: u64,
    pub unresolved_gaps: u64,
    /// relief workers hired after an override to bring a required post back to its minimum
    pub substitutes: u64,
    /// children moved out of a center whose staff on duty no longer covered them (overrides)
    pub center_evictions: u64,
    /// required posts below their minimum right now, in words (see `care::shortages`)
    pub shortages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Schedule {
    pub version: String,
    pub profile: String,
    pub profile_hash: String,
    pub plans: Vec<Plan>,
    /// sorted by (child, start)
    pub care: Vec<CareLink>,
    pub campuses: Vec<Campus>,
    pub centers: Vec<Center>,
    /// the water plant building chosen for B3c (operators are hired here), -1 if none
    pub water_plant: i32,
    pub unplaced: Vec<Unplaced>,
    /// hospital stays applied after generation (person, building, start, len)
    pub overrides: Vec<(u32, i32, u16, u16)>,
    /// neighbors or relatives who take a child during a gap: (child, adult)
    pub backups: Vec<(u32, u32)>,
    /// required staffing minimums (essential sites, pharmacy, gun shop, water plant)
    pub posts: Vec<Post>,
    pub stats: SchedStats,
}

impl Schedule {
    /// Give a worker a different weekly pattern at the same job (their other blocks stay).
    pub fn set_pattern(&mut self, person: u32, pattern: Pattern) {
        let plan = &mut self.plans[person as usize];
        let Some(job) = plan.job.as_mut() else { return };
        job.pattern = pattern;
        let place = job.place;
        let mut b: Vec<Block> = plan.blocks.iter().copied().filter(|b| b.doing != Doing::Work).collect();
        b.extend(pattern.blocks(place, Doing::Work));
        plan.set_blocks(b);
    }

    /// The B1 columns this schedule defines: (job, shift, work).
    pub fn b1_columns(&self, pop: &Population) -> (Vec<i8>, Vec<i8>, Vec<i32>) {
        let mut job = vec![];
        let mut shift = vec![];
        let mut work = vec![];
        for (p, plan) in pop.people.iter().zip(&self.plans) {
            match (&plan.job, plan.activity) {
                (Some(j), _) => {
                    job.push(j.role.legacy_job());
                    shift.push(j.pattern.legacy_shift());
                    work.push(j.site);
                }
                (None, Activity::Student) => {
                    job.push(legacy::J_STUDENT);
                    shift.push(-1);
                    work.push(plan.school);
                }
                (None, a) => {
                    job.push(if a == Activity::Retired || (a == Activity::Resident && p.age >= 65) {
                        legacy::J_RETIRED
                    } else {
                        legacy::J_NONE
                    });
                    shift.push(-1);
                    work.push(-1);
                }
            }
        }
        (job, shift, work)
    }
}

/// Resolve a planned place to a building (Mobile has none).
pub fn building_of(place: Place, home: i32) -> Option<i32> {
    match place {
        Place::Home => Some(home),
        Place::Building(b) => Some(b),
        Place::Mobile => None,
    }
}

/// Does a child of this age need an adult present at this minute of the week?
pub fn needs_supervision(prof: &SchedProfile, age: u16, minute: u32) -> bool {
    if age < prof.supervise_always_below {
        return true;
    }
    if age < prof.supervise_nights_below {
        let m = minute % DAY;
        return !(420..1260).contains(&m); // 21:00-07:00
    }
    false
}

/// `a.len_to(b)`: sqrt(a^2 + b^2) without `hypot`'s overflow care (coordinates are meters).
pub trait Fast {
    fn len_to(self, other: Self) -> Self;
}

impl Fast for f64 {
    #[inline]
    fn len_to(self, other: f64) -> f64 {
        (self * self + other * other).sqrt()
    }
}

impl Fast for f32 {
    #[inline]
    fn len_to(self, other: f32) -> f32 {
        (self * self + other * other).sqrt()
    }
}

pub(crate) fn stream(seed: i64, key: u64) -> Generator {
    Generator::from_seed_seq(SeedSequence::with_spawn_key(&[seed as u64, 22], &[key], 0))
}

/// The weekly plans for a generated roster. `seed` is run.seed.
pub fn generate(world: &World, pop: &Population, prof: &SchedProfile, seed: i64) -> Result<Schedule> {
    if seed < 0 {
        crate::bail!("run.seed {seed} is negative");
    }
    if pop.relations != super::Relations::Known {
        crate::bail!("schedules need known relationships (an imported B1 roster has none)");
    }
    let rel = RelIndex::new(pop);
    let mut assign = stream(seed, STREAM_ASSIGN);
    let mut care_rng = stream(seed, STREAM_CARE);
    let catalog = sites::Catalog::new(world, prof);
    let mut sched = Schedule {
        version: SCHEDULE_VERSION.into(),
        profile: prof.name.clone(),
        profile_hash: prof.hash(),
        plans: vec![],
        care: vec![],
        campuses: catalog.campuses.clone(),
        centers: catalog.centers.clone(),
        water_plant: catalog.water_plant,
        unplaced: vec![],
        overrides: vec![],
        backups: vec![],
        posts: vec![],
        stats: SchedStats::default(),
    };
    // 1. who works, studies, cares, is retired
    let workers = work::activities(pop, &rel, prof, &mut assign, &mut sched)?;
    // 2. school places (before staffing: staff follow enrollment)
    school::enroll(world, pop, prof, &mut assign, &mut sched);
    // 3. jobs: essential posts, sector budgets, sites, shifts; then who fills each opening
    work::jobs(world, pop, &rel, prof, &catalog, &workers, &mut assign, &mut sched)?;
    // 4. weekly care for every dependent, with repairs and backfills
    care::plan_all(world, pop, &rel, prof, &mut care_rng, &mut sched);
    sched.stats.shortages = care::shortages(&sched);
    Ok(sched)
}

/// Is `a` a guardian or parent of `child`?
pub fn responsible_for(rel: &RelIndex, a: u32, child: u32) -> bool {
    rel.between(a, child).iter().any(|r| matches!(r, Rel::Guardian | Rel::Parent))
}
