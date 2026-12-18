//! Who works, and where. The worker count is set first (`employed_share` of all residents),
//! then the sector budgets, then openings at real buildings by shift, then the people who fill
//! them.
//!
//! 1. **Activities.** Children under 5 are preschoolers, 5-17 students (plus a share of
//!    18-year-olds living with a parent or guardian). Workers are drawn among adults 18-79 by
//!    an age-shaped chance (fewer guardians of a preschooler whose partner is at home). Other
//!    adults are retired (65+, or 60+ without a job), in college (some 18-24), unpaid carers
//!    (guardians of children at home), seeking work (a share of the labor force) or not working.
//! 2. **Essential posts** are reserved first, by real POI and shift: the hospital, the nursing
//!    home, the sheriff's office, the fire station, the radio station, the depot, the main
//!    pharmacy, the gun shop and the water plant. A missing POI is reported, never invented.
//! 3. **School and childcare staff** follow enrollment: teachers and support by ratio, early
//!    and late staff for before- and after-school care, and childcare staff for the children
//!    whose adults all work (Texas ratios by age).
//! 4. **The rest of each sector budget** goes to its buildings by the square root of capacity,
//!    capped by on-site workers per shift (`onsite_share` of capacity); shifts are used before a
//!    site counts as full. A designed share of some sectors is mobile or remote. Whatever cannot
//!    be placed on site becomes mobile or remote work, is counted as the sector's shortfall, and
//!    the resident total never changes.
//! 5. **People fill openings** by distance: restricted roles (doctors, nurses, teachers,
//!    deputies...) first among eligible workers, farm residents on their own farm, then every
//!    other worker in a seeded order chooses among the remaining openings with weight
//!    openings / (km + gravity_km)^2.

use super::Fast;
use std::collections::BTreeMap;

use super::sites::{Catalog, Essential};
use super::{
    btype, days_off, Activity, Block, Doing, Job, Pattern, Place, Plan, Post, Role, SchedProfile, Schedule, Sector,
    STEPS, WEEKDAYS,
};
use crate::error::Result;
use crate::pop::build::apportion;
use crate::pop::{Population, Rel, RelIndex, ADULT_AGE};
use crate::rng::Generator;
use crate::state::generated::World;

fn age_bucket(age: u16) -> Option<usize> {
    Some(match age {
        18..=19 => 0,
        20..=24 => 1,
        25..=54 => 2,
        55..=61 => 3,
        62..=64 => 4,
        65..=69 => 5,
        70..=74 => 6,
        75..=79 => 7,
        _ => return None,
    })
}

/// Set everyone's activity; returns the workers (sorted by ID; jobs come later).
pub fn activities(
    pop: &Population,
    rel: &RelIndex,
    prof: &SchedProfile,
    g: &mut Generator,
    sched: &mut Schedule,
) -> Result<Vec<u32>> {
    let n = pop.n();
    let mut plans = Vec::with_capacity(n);
    for p in &pop.people {
        let hh = &pop.households[p.household as usize];
        let a = if hh.communal() {
            Activity::Resident
        } else if p.age < 5 {
            Activity::Preschool
        } else if p.age < ADULT_AGE {
            Activity::Student
        } else {
            Activity::NotWorking
        };
        plans.push(Plan::idle(a));
    }
    // the age-18 school exception: living with a parent or guardian
    for p in &pop.people {
        if p.age == ADULT_AGE && plans[p.id as usize].activity == Activity::NotWorking {
            let with_parent = rel.of(p.id).iter().any(|&(o, r, out)| {
                !out && matches!(r, Rel::Parent | Rel::Guardian) && pop.people[o as usize].household == p.household
            });
            if with_parent && g.random() < prof.school_at_18_share {
                plans[p.id as usize].activity = Activity::Student;
            }
        }
    }
    let guards_minor = |a: u32| {
        rel.of(a).iter().any(|&(o, r, out)| {
            out && r == Rel::Guardian && pop.people[o as usize].household == pop.people[a as usize].household
        })
    };
    let guards_preschooler = |a: u32| {
        rel.of(a).iter().any(|&(o, r, out)| {
            out && r == Rel::Guardian
                && pop.people[o as usize].age < 5
                && pop.people[o as usize].household == pop.people[a as usize].household
        })
    };
    let partner_home = |a: u32| {
        rel.of(a)
            .iter()
            .any(|&(o, r, _)| r == Rel::Partner && pop.people[o as usize].household == pop.people[a as usize].household)
    };
    // weighted sample without replacement: key = ln(u) / w, the largest W keys win
    let mut keyed: Vec<(f64, u32)> = vec![];
    for p in &pop.people {
        if plans[p.id as usize].activity != Activity::NotWorking {
            continue;
        }
        let Some(bk) = age_bucket(p.age) else { continue };
        let mut w = prof.employment_by_age[bk];
        if guards_preschooler(p.id) && partner_home(p.id) {
            w *= prof.young_child_parent_factor;
        }
        let u = g.random();
        if w > 0.0 {
            keyed.push(((1.0 - u).ln() / w, p.id));
        }
    }
    let target = (prof.employed_share * n as f64).round() as usize;
    sched.stats.workers_target = target as u64;
    if keyed.len() < target {
        crate::bail!(
            "schedule: {target} jobs requested but only {} adults can work (employed_share {})",
            keyed.len(),
            prof.employed_share
        );
    }
    keyed.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then(a.1.cmp(&b.1)));
    let mut workers: Vec<u32> = keyed[..target].iter().map(|x| x.1).collect();
    workers.sort();
    for &w in &workers {
        plans[w as usize].activity = Activity::Worker;
    }
    // everyone else
    let mut pool = vec![];
    for p in &pop.people {
        let a = &mut plans[p.id as usize].activity;
        if *a != Activity::NotWorking {
            continue;
        }
        if p.age >= 65 {
            *a = Activity::Retired;
        } else if p.age <= 24 && !guards_minor(p.id) && g.random() < prof.college_share {
            *a = Activity::College;
        } else if guards_minor(p.id) {
            *a = Activity::Carer;
        } else if p.age >= 60 {
            *a = Activity::Retired;
        } else {
            pool.push(p.id);
        }
    }
    let seekers = (prof.seeking_share * target as f64 / (1.0 - prof.seeking_share)).round() as usize;
    g.shuffle(&mut pool);
    for &p in pool.iter().take(seekers) {
        plans[p as usize].activity = Activity::Seeking;
    }
    sched.plans = plans;
    Ok(workers)
}

/// How a site's openings are scheduled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    /// 24/7: day, swing and night shifts, five days on with two rotating days off
    Shifts24,
    /// Monday-Friday day shift, then swing, then night when the day is full
    Factory,
    /// seven days, opening and closing shifts, rotating days off
    Retail7,
    Restaurant7,
    /// Monday-Friday 8-17
    Office,
    /// Monday-Saturday 6-17
    Farm,
}

const SHIFT_START: [u16; 3] = [420, 900, 1380];
const SHIFT_WEIGHT: [f64; 3] = [0.45, 0.32, 0.23];

pub const TEACHER: Pattern = Pattern::new(WEEKDAYS, 435, 525); // 7:15-16:00
pub const SCHOOL_STAFF: Pattern = Pattern::new(WEEKDAYS, 420, 510); // 7:00-15:30
pub const SCHOOL_EARLY: Pattern = Pattern::new(WEEKDAYS, 390, 510); // 6:30-15:00
pub const SCHOOL_LATE: Pattern = Pattern::new(WEEKDAYS, 570, 540); // 9:30-18:30
pub const CENTER_EARLY: Pattern = Pattern::new(WEEKDAYS, 390, 510); // 6:30-15:00
pub const CENTER_LATE: Pattern = Pattern::new(WEEKDAYS, 600, 510); // 10:00-18:30
pub const OFFICE: Pattern = Pattern::new(WEEKDAYS, 480, 540);
pub const MOBILE: Pattern = Pattern::new(WEEKDAYS, 420, 540);
pub const COLLEGE: Pattern = Pattern::new(0b000_1111, 540, 300); // Mon-Thu 9-14

/// Openings: (role, place, pattern) in the order they were created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opening {
    pub role: Role,
    pub site: i32,
    pub place: Place,
    pub pattern: Pattern,
}

/// On-site headcount per 15-minute step for each building with workers.
pub struct Occupancy {
    pub occ: BTreeMap<i32, Vec<u16>>,
}

impl Occupancy {
    pub fn fits(&self, site: i32, cap: u32, p: &Pattern) -> bool {
        let Some(o) = self.occ.get(&site) else { return cap >= 1 };
        p.blocks(Place::Building(site), Doing::Work).iter().all(|b| b.steps().all(|k| u32::from(o[k]) < cap))
    }
    pub fn add(&mut self, site: i32, p: &Pattern, delta: i32) {
        let o = self.occ.entry(site).or_insert_with(|| vec![0; STEPS]);
        for b in p.blocks(Place::Building(site), Doing::Work) {
            for k in b.steps() {
                o[k] = (i32::from(o[k]) + delta) as u16;
            }
        }
    }
}

struct Builder<'a> {
    world: &'a World,
    prof: &'a SchedProfile,
    occ: Occupancy,
    openings: Vec<Opening>,
    /// per (site, shift) how many hires, for day-off rotation
    rot: BTreeMap<(i32, u16), u32>,
    per_site: BTreeMap<i32, u32>,
}

impl Builder<'_> {
    fn onsite_cap(&self, site: i32) -> u32 {
        let t = self.world.b.r#type.data[site as usize];
        let share =
            if t == btype::SCHOOL { 0.3 } else { self.prof.onsite_share.get(t as usize).copied().unwrap_or(0.0) };
        ((share * f64::from(self.world.b.cap.data[site as usize].max(0))).floor() as u32).max(1)
    }

    fn push(&mut self, role: Role, site: i32, place: Place, pattern: Pattern) {
        if site >= 0 {
            self.occ.add(site, &pattern, 1);
            *self.per_site.entry(site).or_insert(0) += 1;
        }
        self.openings.push(Opening { role, site, place, pattern });
    }

    /// The patterns a family would offer next at this site, most wanted first.
    fn candidates(&self, site: i32, fam: Family) -> Vec<Pattern> {
        let rotate = |start: u16, len: u16| -> Vec<Pattern> {
            let h = self.rot.get(&(site, start)).copied().unwrap_or(0);
            (0..7).map(|i| Pattern::new(days_off(((h + i) % 7) as u8), start, len)).collect()
        };
        match fam {
            Family::Shifts24 => {
                // the shift furthest below its share first
                let mut order: Vec<usize> = (0..3).collect();
                let cnt = |s: usize| f64::from(self.rot.get(&(site, SHIFT_START[s])).copied().unwrap_or(0));
                order.sort_by(|&a, &b| {
                    (cnt(a) / SHIFT_WEIGHT[a]).partial_cmp(&(cnt(b) / SHIFT_WEIGHT[b])).unwrap().then(a.cmp(&b))
                });
                order.iter().flat_map(|&s| rotate(SHIFT_START[s], 480)).collect()
            }
            Family::Factory => SHIFT_START.iter().map(|&s| Pattern::new(WEEKDAYS, s, 480)).collect(),
            Family::Retail7 | Family::Restaurant7 => {
                let (a, b) = if fam == Family::Retail7 { ((360, 480), (840, 480)) } else { ((600, 360), (960, 420)) };
                let na = self.rot.get(&(site, a.0)).copied().unwrap_or(0);
                let nb = self.rot.get(&(site, b.0)).copied().unwrap_or(0);
                let (first, second) = if na <= nb { (a, b) } else { (b, a) };
                rotate(first.0, first.1).into_iter().chain(rotate(second.0, second.1)).collect()
            }
            Family::Office => vec![OFFICE],
            Family::Farm => vec![Pattern::new(0b011_1111, 360, 660)],
        }
    }

    /// Hire one worker at `site` if a shift has room under `cap`.
    fn hire(&mut self, role: Role, site: i32, fam: Family, cap: u32) -> bool {
        for p in self.candidates(site, fam) {
            // round-the-clock sites staff the swing and night shifts lighter than the day
            let cap = match (fam, SHIFT_START.iter().position(|&s| s == p.start)) {
                (Family::Shifts24, Some(s)) => {
                    ((f64::from(cap) * SHIFT_WEIGHT[s] / SHIFT_WEIGHT[0]).floor() as u32).max(1)
                }
                _ => cap,
            };
            if self.occ.fits(site, cap, &p) {
                *self.rot.entry((site, p.start)).or_insert(0) += 1;
                self.push(role, site, Place::Building(site), p);
                return true;
            }
        }
        false
    }

    /// Hire until at least `need` are on this shift every day of `days` (essential posts:
    /// ignore the on-site cap). Returns the hires made.
    fn cover(&mut self, role: Role, site: i32, start: u16, len: u16, need: u32, days: u8) -> u32 {
        let mut on = [0u32; 7];
        for o in self.openings.iter().filter(|o| o.site == site && o.role == role && o.pattern.start == start) {
            for (d, x) in on.iter_mut().enumerate() {
                if o.pattern.days & (1 << d) != 0 {
                    *x += 1;
                }
            }
        }
        let mut hired = 0;
        let short = |on: &[u32; 7]| (0..7).any(|d| days & (1 << d) != 0 && on[d] < need);
        while short(&on) {
            // the rotation whose days off fall where coverage is highest
            let p = if days == 0b111_1111 {
                let k = (0..7u8)
                    .max_by_key(|&k| {
                        let off = !days_off(k) & 0b111_1111;
                        let worst = (0..7).filter(|d| off & (1 << d) != 0).map(|d| on[d]).min().unwrap();
                        (worst, std::cmp::Reverse(k))
                    })
                    .unwrap();
                Pattern::new(days_off(k), start, len)
            } else {
                Pattern::new(days, start, len)
            };
            for (d, x) in on.iter_mut().enumerate() {
                if p.days & (1 << d) != 0 {
                    *x += 1;
                }
            }
            *self.rot.entry((site, start)).or_insert(0) += 1;
            self.push(role, site, Place::Building(site), p);
            hired += 1;
        }
        hired
    }
}

fn site_family(t: i8) -> Option<(Sector, Family)> {
    Some(match t {
        btype::FACTORY => (Sector::Industrial, Family::Factory),
        btype::GROCERY | btype::STORE | btype::GUNSHOP | btype::GAS | btype::PHARMACY => {
            (Sector::Retail, Family::Retail7)
        }
        btype::HOSPITAL | btype::NURSING => (Sector::Health, Family::Shifts24),
        btype::CLINIC => (Sector::Health, Family::Office),
        btype::FARMHOUSE => (Sector::Agriculture, Family::Farm),
        btype::SHERIFF | btype::FIRE | btype::RADIO => (Sector::Public, Family::Shifts24),
        btype::DEPOT => (Sector::Logistics, Family::Shifts24),
        btype::OFFICE | btype::CHURCH => (Sector::Other, Family::Office),
        btype::RESTAURANT => (Sector::Other, Family::Restaurant7),
        btype::MOTEL => (Sector::Other, Family::Retail7),
        _ => return None,
    })
}

/// The role of the k-th generic hire at a site of this type.
fn site_role(t: i8, k: u32) -> Role {
    let mix = |w: &[(Role, u32)]| {
        let total: u32 = w.iter().map(|x| x.1).sum();
        let mut r = k % total;
        for &(role, n) in w {
            if r < n {
                return role;
            }
            r -= n;
        }
        w[0].0
    };
    match t {
        btype::FACTORY => Role::FactoryWorker,
        btype::GROCERY | btype::STORE | btype::GUNSHOP | btype::GAS | btype::PHARMACY => Role::RetailClerk,
        btype::HOSPITAL => mix(&[(Role::Nurse, 4), (Role::HospitalStaff, 5), (Role::Doctor, 1)]),
        btype::NURSING => mix(&[(Role::CareAide, 4), (Role::Nurse, 1)]),
        btype::CLINIC => mix(&[(Role::ClinicStaff, 2), (Role::Nurse, 2), (Role::Doctor, 1)]),
        btype::FARMHOUSE => Role::FarmHand,
        btype::SHERIFF => Role::Deputy,
        btype::FIRE => Role::Firefighter,
        btype::RADIO => Role::RadioStaff,
        btype::DEPOT => Role::DepotWorker,
        btype::OFFICE => Role::OfficeWorker,
        btype::CHURCH => Role::ChurchStaff,
        btype::RESTAURANT => Role::FoodService,
        btype::MOTEL => Role::Hospitality,
        _ => Role::OfficeWorker,
    }
}

/// Mobile or remote openings for a sector (by design or as overflow).
fn sink_role(s: Sector, k: u64) -> (Role, Place) {
    match s {
        Sector::Health => (Role::HomeCareAide, Place::Mobile),
        Sector::Public => (Role::PublicWorks, Place::Mobile),
        Sector::Logistics => (if k % 5 < 2 { Role::Trucker } else { Role::Tradesperson }, Place::Mobile),
        _ => (Role::Remote, Place::Home),
    }
}

/// Essential minimum on-site staffing per shift (day, swing, night), every day.
/// (role, on site per shift: day, swing, night)
type Posts = &'static [(Role, [u32; 3])];

const ESSENTIAL: [(&str, Posts); 6] = [
    ("hospital", &[(Role::Doctor, [4, 2, 1]), (Role::Nurse, [14, 10, 8]), (Role::HospitalStaff, [12, 8, 5])]),
    ("nursing_home", &[(Role::Nurse, [1, 1, 1]), (Role::CareAide, [6, 4, 3])]),
    ("sheriff", &[(Role::Deputy, [6, 4, 3])]),
    ("fire_station", &[(Role::Firefighter, [4, 4, 4])]),
    ("radio_station", &[(Role::RadioStaff, [2, 1, 1])]),
    ("depot", &[(Role::DepotWorker, [8, 4, 2])]),
];

fn post(poi: &str, site: i32, role: Role, start: u16, len: u16, need: u32) -> Post {
    Post { poi: poi.to_string(), site, role, start, len, need, days: 0b111_1111 }
}

/// Side of the squares workers are binned in when filling specialist posts.
const CELL_M: f32 = 1500.0;

fn gravity(prof: &SchedProfile, d_m: f64) -> f64 {
    let k = d_m / 1000.0 + prof.gravity_km;
    1.0 / (k * k)
}

#[allow(clippy::too_many_arguments)]
pub fn jobs(
    world: &World,
    pop: &Population,
    rel: &RelIndex,
    prof: &SchedProfile,
    cat: &Catalog,
    workers: &[u32],
    g: &mut Generator,
    sched: &mut Schedule,
) -> Result<()> {
    let _ = rel;
    let b = &world.b;
    let total = workers.len() as u64;
    let mut budget = apportion(total, &prof.sector_shares);
    let mut bd = Builder {
        world,
        prof,
        occ: Occupancy { occ: BTreeMap::new() },
        openings: vec![],
        rot: BTreeMap::new(),
        per_site: BTreeMap::new(),
    };
    let mut essentials: Vec<Essential> = vec![];
    // ---- essential posts
    for (poi, posts) in ESSENTIAL {
        let Some(&site) = cat.pois.get(poi) else {
            sched.stats.essential_absent.push(poi.to_string());
            continue;
        };
        essentials.push(Essential { poi, building: site });
        for &(role, per_shift) in posts {
            for (s, &need) in per_shift.iter().enumerate() {
                if need > 0 {
                    bd.cover(role, site, SHIFT_START[s], 480, need, 0b111_1111);
                    sched.posts.push(post(poi, site, role, SHIFT_START[s], 480, need));
                }
            }
        }
    }
    for (poi, role) in [("main_pharmacy", Role::Pharmacist), ("gunshop", Role::GunShopOwner)] {
        match cat.pois.get(poi) {
            Some(&site) => {
                essentials.push(Essential { poi, building: site });
                let shifts: &[u16] = if role == Role::Pharmacist { &[360, 840] } else { &[540] };
                for &start in shifts {
                    bd.cover(role, site, start, 480, 1, 0b111_1111);
                    sched.posts.push(post(poi, site, role, start, 480, 1));
                }
            }
            None => sched.stats.essential_absent.push(poi.to_string()),
        }
    }
    if cat.water_plant >= 0 {
        let n = prof.water_operators;
        for k in 0..n {
            let s = (k % 3) as usize;
            let h = bd.rot.get(&(cat.water_plant, SHIFT_START[s])).copied().unwrap_or(0);
            // spread days off so each shift keeps someone on every day
            let p = Pattern::new(days_off(((h * 3) % 7) as u8), SHIFT_START[s], 480);
            *bd.rot.entry((cat.water_plant, SHIFT_START[s])).or_insert(0) += 1;
            bd.push(Role::WaterOperator, cat.water_plant, Place::Building(cat.water_plant), p);
        }
        // the plant needs an operator on every shift, every day (6 operators cover it)
        for &start in &SHIFT_START {
            sched.posts.push(post("water_plant", cat.water_plant, Role::WaterOperator, start, 480, 1));
        }
    } else {
        sched.stats.essential_absent.push("water_plant".into());
    }
    // ---- school and childcare staff
    for cp in &sched.campuses {
        let e = cp.enrolled;
        if e == 0 {
            continue;
        }
        let space = cp.staff_space;
        let t = e.div_ceil(prof.class_size).max((f64::from(e) / prof.teacher_ratio).ceil() as u32).min(space.max(1));
        let mut room = space.saturating_sub(t);
        let mut take = |want: u32| {
            let x = want.min(room);
            room -= x;
            x
        };
        let early =
            take(((f64::from(e) * prof.before_care_share) / f64::from(prof.extended_ratio)).ceil().max(1.0) as u32);
        let late =
            take(((f64::from(e) * prof.after_care_share) / f64::from(prof.extended_ratio)).ceil().max(1.0) as u32);
        let support = take((f64::from(e) / prof.support_ratio).ceil() as u32);
        let main = cp.main;
        for (n, role, pat) in [
            (t, Role::Teacher, TEACHER),
            (early, Role::SchoolStaff, SCHOOL_EARLY),
            (late, Role::SchoolStaff, SCHOOL_LATE),
            (support, Role::SchoolStaff, SCHOOL_STAFF),
        ] {
            for _ in 0..n {
                bd.push(role, main, Place::Building(main), pat);
            }
        }
    }
    let center_est = center_estimate(world, pop, prof, sched);
    for (c, units) in center_est.iter().enumerate() {
        if *units == 0 {
            continue;
        }
        let r = units.div_ceil(1000) + 1; // one spare
        let site = sched.centers[c].building;
        for _ in 0..r {
            bd.push(Role::ChildcareWorker, site, Place::Building(site), CENTER_EARLY);
            bd.push(Role::ChildcareWorker, site, Place::Building(site), CENTER_LATE);
        }
    }
    // ---- sector budgets: essentials and staff count first; excess comes out of other services
    let mut used = [0u64; 8];
    for o in &bd.openings {
        used[o.role.sector().idx()] += 1;
    }
    for s in 0..8 {
        if used[s] > budget[s] {
            let extra = used[s] - budget[s];
            budget[s] = used[s];
            budget[Sector::Other.idx()] = budget[Sector::Other.idx()].saturating_sub(extra);
        }
    }
    sched.stats.sector_budget.copy_from_slice(&budget);
    // ---- the rest by site
    let excluded: std::collections::BTreeSet<i32> = sched
        .campuses
        .iter()
        .flat_map(|c| c.buildings.iter().copied())
        .chain(std::iter::once(cat.water_plant))
        .chain(sched.centers.iter().map(|c| c.building))
        .collect();
    let n_b = world.n_b as i32;
    let occupied: std::collections::BTreeSet<i32> = pop.households.iter().map(|h| h.home).collect();
    let mut sites: Vec<Vec<SiteEntry>> = vec![vec![]; 8];
    if !cat.colleges.is_empty() {
        for &c in &cat.colleges {
            sites[Sector::Education.idx()].push((
                c,
                Family::Office,
                f64::from(b.cap.data[c as usize].max(1)).sqrt(),
                bd.onsite_cap(c),
            ));
        }
    }
    for i in 0..n_b {
        let t = b.r#type.data[i as usize];
        if excluded.contains(&i) {
            continue;
        }
        if let Some((s, fam)) = site_family(t) {
            let mut w = f64::from(b.cap.data[i as usize].max(1)).sqrt();
            if t == btype::FARMHOUSE && occupied.contains(&i) {
                w *= 3.0;
            }
            sites[s.idx()].push((i, fam, w, bd.onsite_cap(i)));
        }
    }
    let mut full: Vec<Vec<bool>> = sites.iter().map(|v| vec![false; v.len()]).collect();
    let mut mobile = [0u64; 8];
    let mut short = [0u64; 8];
    for sector in Sector::ALL {
        let si = sector.idx();
        let mut left = budget[si] - used[si];
        mobile[si] = ((prof.mobile_shares[si] * budget[si] as f64).round() as u64).min(left);
        left -= mobile[si];
        left = place(&mut bd, sector, &sites[si], &mut full[si], left);
        // medical and dental practices in office buildings once the hospital, clinics and
        // nursing home are full
        if sector == Sector::Health && left > 0 {
            let offices: Vec<SiteEntry> = sites[Sector::Other.idx()]
                .iter()
                .copied()
                .filter(|e| b.r#type.data[e.0 as usize] == btype::OFFICE)
                .map(|(i, f, w, cap)| (i, f, w, (cap / 4).max(1)))
                .collect();
            let mut f = vec![false; offices.len()];
            left = place_as(&mut bd, &offices, &mut f, left, Some(Role::ClinicStaff));
        }
        // education overflow: bus drivers and itinerant staff, about one per 50 students
        if sector == Sector::Education && left > 0 {
            let students: u64 = sched.campuses.iter().map(|c| u64::from(c.enrolled)).sum();
            let n = left.min(students / 50);
            for _ in 0..n {
                bd.push(Role::SchoolStaff, -1, Place::Mobile, MOBILE);
            }
            left -= n;
        }
        short[si] = left;
    }
    sched.stats.sector_shortfall = short;
    // sectors with mobile work keep their own shortfall as mobile work (home care, crews,
    // trades); the others offer it to sectors with room on site
    let has_sink = |s: Sector| matches!(s, Sector::Health | Sector::Public | Sector::Logistics);
    let mut kept = [0u64; 8];
    for sector in Sector::ALL {
        if has_sink(sector) {
            kept[sector.idx()] = short[sector.idx()];
            short[sector.idx()] = 0;
        }
    }
    // what a sector could not place goes to sectors with room on site, then to mobile or
    // remote work of its own sector
    let mut pool: u64 = short.iter().sum();
    for sector in [Sector::Other, Sector::Retail, Sector::Industrial, Sector::Health, Sector::Logistics, Sector::Public]
    {
        if pool == 0 {
            break;
        }
        let si = sector.idx();
        // a sector grows by at most a quarter of its own budget
        let room = budget[si] / 4;
        let offer = pool.min(room);
        let rest = place(&mut bd, sector, &sites[si], &mut full[si], offer);
        sched.stats.sector_redistributed[si] += offer - rest;
        pool -= offer - rest;
    }
    // the remaining shortfall stays mobile or remote within the sectors that had it, in order
    let mut placed_back = short.iter().sum::<u64>() - pool;
    for sector in Sector::ALL {
        let si = sector.idx();
        let take = placed_back.min(short[si]);
        placed_back -= take;
        let overflow = short[si] - take + kept[si];
        for k in 0..mobile[si] + overflow {
            let (role, place) = if k < mobile[si] { sink_role(sector, k) } else { overflow_role(sector, k) };
            let pat = if place == Place::Home { OFFICE } else { MOBILE };
            bd.push(role, -1, place, pat);
        }
    }
    let openings = bd.openings;
    debug_assert_eq!(openings.len() as u64, total);
    fill(world, pop, prof, workers, openings, g, sched);
    // college classes
    for p in &pop.people {
        if sched.plans[p.id as usize].activity == Activity::College {
            let (hx, hy) = (f64::from(b.x.data[p.home as usize]), f64::from(b.y.data[p.home as usize]));
            let near = cat
                .colleges
                .iter()
                .map(|&c| ((f64::from(b.x.data[c as usize]) - hx).len_to(f64::from(b.y.data[c as usize]) - hy), c))
                .filter(|x| x.0 <= prof.school_reach_m)
                .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
            if let Some((_, c)) = near {
                sched.plans[p.id as usize].set_blocks(COLLEGE.blocks(Place::Building(c), Doing::College));
            }
        }
    }
    Ok(())
}

type SiteEntry = (i32, Family, f64, u32);

/// Place up to `amount` openings at a sector's sites by weight, until every site is full.
/// Returns what could not be placed.
fn place(bd: &mut Builder, sector: Sector, sites: &[SiteEntry], full: &mut [bool], left: u64) -> u64 {
    place_as(bd, sites, full, left, (sector == Sector::Education).then_some(Role::CollegeStaff))
}

/// [`place`] with a fixed role (None: by building type).
fn place_as(bd: &mut Builder, sites: &[SiteEntry], full: &mut [bool], mut left: u64, fixed: Option<Role>) -> u64 {
    let mut rounds = 0;
    while left > 0 && full.iter().any(|f| !f) {
        rounds += 1;
        let open: Vec<usize> = (0..sites.len()).filter(|&i| !full[i]).collect();
        let want = apportion(left, &open.iter().map(|&i| sites[i].2).collect::<Vec<_>>());
        let mut hired_any = false;
        for (k, &i) in open.iter().enumerate() {
            let (site, fam, _, cap) = sites[i];
            for _ in 0..want[k] {
                let t = bd.world.b.r#type.data[site as usize];
                let role = fixed.unwrap_or_else(|| site_role(t, bd.per_site.get(&site).copied().unwrap_or(0)));
                if bd.hire(role, site, fam, cap) {
                    left -= 1;
                    hired_any = true;
                } else {
                    full[i] = true;
                    break;
                }
            }
        }
        if !hired_any || rounds > 64 {
            break;
        }
    }
    left
}

/// Overflow from a sector without enough room on site: its own mobile kind where one exists,
/// else remote work.
fn overflow_role(s: Sector, k: u64) -> (Role, Place) {
    match s {
        Sector::Health | Sector::Public | Sector::Logistics => sink_role(s, k),
        _ => (Role::Remote, Place::Home),
    }
}

/// Childcare need before shifts are known: preschoolers whose household adults all work.
/// Returns care units (thousandths of a staff member) per center.
fn center_estimate(world: &World, pop: &Population, prof: &SchedProfile, sched: &Schedule) -> Vec<u32> {
    let b = &world.b;
    let mut units = vec![0u32; sched.centers.len()];
    let mut seats: Vec<u32> = sched.centers.iter().map(|c| c.seats).collect();
    for hh in pop.households.iter().filter(|h| !h.communal()) {
        let adults: Vec<u32> =
            hh.members.iter().copied().filter(|&m| pop.people[m as usize].age >= ADULT_AGE).collect();
        if adults.iter().any(|&a| sched.plans[a as usize].activity != Activity::Worker) {
            continue;
        }
        let (hx, hy) = (f64::from(b.x.data[hh.home as usize]), f64::from(b.y.data[hh.home as usize]));
        for &m in &hh.members {
            let age = pop.people[m as usize].age;
            if age >= 5 {
                continue;
            }
            let near = (0..sched.centers.len())
                .filter(|&c| seats[c] > 0)
                .map(|c| {
                    let s = sched.centers[c].building as usize;
                    ((f64::from(b.x.data[s]) - hx).len_to(f64::from(b.y.data[s]) - hy), c)
                })
                .filter(|x| x.0 <= prof.center_reach_m)
                .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
            if let Some((_, c)) = near {
                seats[c] -= 1;
                units[c] += care_units(prof, age);
            }
        }
    }
    units
}

/// Staff needed for one child of this age, in thousandths of an adult.
pub fn care_units(prof: &SchedProfile, age: u16) -> u32 {
    1000u32.div_ceil(prof.care_ratio[usize::from(age.min(4))])
}

/// Match workers to openings: restricted roles first, farm residents on their own farm, then
/// everyone else by distance.
fn fill(
    world: &World,
    pop: &Population,
    prof: &SchedProfile,
    workers: &[u32],
    openings: Vec<Opening>,
    g: &mut Generator,
    sched: &mut Schedule,
) {
    let b = &world.b;
    let home_xy: Vec<(f32, f32)> = workers
        .iter()
        .map(|&w| {
            let h = pop.people[w as usize].home as usize;
            (b.x.data[h], b.y.data[h])
        })
        .collect();
    let site_xy = |s: i32| (b.x.data[s as usize], b.y.data[s as usize]);
    let mut taken = vec![false; workers.len()];
    let mut assigned: Vec<Option<Opening>> = vec![None; workers.len()];
    let restricted = |r: Role| r.specialist();
    let age = |i: usize| pop.people[workers[i] as usize].age;
    let ok = |i: usize, r: Role| {
        let (lo, hi) = r.ages();
        (lo..=hi).contains(&age(i))
    };
    // 1. restricted roles, narrowest age range first
    let mut rest: Vec<Opening> = vec![];
    let mut strict: Vec<Opening> = openings.iter().copied().filter(|o| restricted(o.role)).collect();
    strict.sort_by_key(|o| {
        let (lo, hi) = o.role.ages();
        (hi - lo, o.role, o.site)
    });
    // workers binned by home in CELL_M squares: an opening picks a cell by
    // (untaken workers) x gravity from the cell center, then an eligible worker in it uniformly
    let mut cells: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    for (i, xy) in home_xy.iter().enumerate() {
        if !taken[i] {
            cells.entry(((xy.0 / CELL_M) as i32, (xy.1 / CELL_M) as i32)).or_default().push(i);
        }
    }
    let mut cells: Vec<((f64, f64), Vec<usize>)> = cells
        .into_iter()
        .map(|((cx, cy), v)| {
            (((f64::from(cx) + 0.5) * f64::from(CELL_M), (f64::from(cy) + 0.5) * f64::from(CELL_M)), v)
        })
        .collect();
    let mut cw = vec![0.0f64; cells.len()];
    for o in strict {
        let (sx, sy) = if o.site >= 0 {
            let (x, y) = site_xy(o.site);
            (f64::from(x), f64::from(y))
        } else {
            (0.0, 0.0)
        };
        for (k, (c, v)) in cells.iter().enumerate() {
            cw[k] = if v.is_empty() {
                0.0
            } else if o.site < 0 {
                v.len() as f64
            } else {
                v.len() as f64 * gravity(prof, (c.0 - sx).len_to(c.1 - sy))
            };
        }
        let mut pick = None;
        loop {
            let sum: f64 = cw.iter().sum();
            if sum <= 0.0 {
                break;
            }
            let mut r = g.random() * sum;
            let mut k = 0;
            for (j, &x) in cw.iter().enumerate() {
                if x > 0.0 {
                    k = j;
                    if r < x {
                        break;
                    }
                    r -= x;
                }
            }
            let elig: Vec<usize> = (0..cells[k].1.len()).filter(|&j| ok(cells[k].1[j], o.role)).collect();
            if elig.is_empty() {
                cw[k] = 0.0;
                continue;
            }
            let j = elig[g.interval(elig.len() as u64 - 1) as usize];
            pick = Some(cells[k].1.remove(j));
            break;
        }
        match pick {
            Some(i) => {
                taken[i] = true;
                assigned[i] = Some(o);
            }
            None => rest.push(o),
        }
    }
    // 2. farm openings: residents of that farm first
    let mut by_home: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    for (i, &wk) in workers.iter().enumerate() {
        by_home.entry(pop.people[wk as usize].home).or_default().push(i);
    }
    for o in openings.iter().copied().filter(|o| !restricted(o.role)) {
        if o.role == Role::FarmHand {
            if let Some(i) =
                by_home.get(&o.site).and_then(|v| v.iter().copied().find(|&i| !taken[i] && ok(i, Role::Farmer)))
            {
                taken[i] = true;
                assigned[i] = Some(Opening { role: Role::Farmer, ..o });
                continue;
            }
        }
        rest.push(o);
    }
    // 3. everyone else chooses among the remaining openings, grouped by (site, role)
    let mut groups: BTreeMap<(i32, Role, Place), Vec<Opening>> = BTreeMap::new();
    for o in rest {
        groups.entry((o.site, o.role, o.place)).or_default().push(o);
    }
    struct Group {
        role: Role,
        ops: Vec<Opening>,
        x: f64,
        y: f64,
        mobile: bool,
        ages: (u16, u16),
    }
    let mut gs: Vec<Group> = groups
        .into_iter()
        .map(|((site, role, _), ops)| {
            let (x, y) = if site >= 0 { site_xy(site) } else { (0.0, 0.0) };
            Group { role, ops, x: f64::from(x), y: f64::from(y), mobile: site < 0, ages: role.ages() }
        })
        .collect();
    let mobile_w = gravity(prof, prof.mobile_km * 1000.0);
    let mut order: Vec<usize> = (0..workers.len()).filter(|&i| !taken[i]).collect();
    g.shuffle(&mut order);
    let mut gw = vec![0.0f64; gs.len()];
    for i in order {
        let a = age(i);
        let (hx, hy) = (f64::from(home_xy[i].0), f64::from(home_xy[i].1));
        let mut sum = 0.0;
        for (k, gr) in gs.iter().enumerate() {
            gw[k] = if gr.ages.0 <= a && a <= gr.ages.1 {
                let gv = if gr.mobile { mobile_w } else { gravity(prof, (gr.x - hx).len_to(gr.y - hy)) };
                gr.ops.len() as f64 * gv
            } else {
                0.0
            };
            sum += gw[k];
        }
        let k = if sum > 0.0 {
            let mut r = g.random() * sum;
            let mut pick = 0;
            for (k, &x) in gw.iter().enumerate().take(gs.len()) {
                if x > 0.0 {
                    pick = k;
                    if r < x {
                        break;
                    }
                    r -= x;
                }
            }
            Some(pick)
        } else {
            None
        };
        match k {
            Some(k) => {
                let o = gs[k].ops.pop().unwrap();
                if gs[k].ops.is_empty() {
                    gs.remove(k);
                    gw.remove(k);
                }
                assigned[i] = Some(o);
            }
            None => {
                // nobody left this worker can do: remote work, the opening stays unfilled
                sched.stats.essential_unmet.push(format!("worker {} had no eligible opening", workers[i]));
                assigned[i] = Some(Opening { role: Role::Remote, site: -1, place: Place::Home, pattern: OFFICE });
            }
        }
        taken[i] = true;
    }
    for gr in &gs {
        sched.stats.essential_unmet.push(format!(
            "{} opening(s) for {} at {} left unfilled",
            gr.ops.len(),
            gr.role.name(),
            gr.ops[0].site
        ));
    }
    for (i, &wk) in workers.iter().enumerate() {
        let o = assigned[i].unwrap();
        let plan = &mut sched.plans[wk as usize];
        plan.job = Some(Job { role: o.role, site: o.site, place: o.place, pattern: o.pattern });
        plan.set_blocks(work_blocks(&o.pattern, o.place));
    }
}

pub fn work_blocks(p: &Pattern, place: Place) -> Vec<Block> {
    p.blocks(place, Doing::Work)
}
