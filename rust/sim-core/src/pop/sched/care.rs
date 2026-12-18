//! Weekly care: a responsible adult, at the same planned place, for every step a child needs one.
//!
//! A child needs an adult present when younger than `supervise_always_below` (12) at any time,
//! and when younger than `supervise_nights_below` (16) between 21:00 and 07:00. Older teens are
//! not counted as carers: only adults are.
//!
//! Who counts, in order: school staff during class and before/after-school care; childcare
//! center staff; a neighbor or relative during an agreed handoff; otherwise an adult of the
//! household who is planned to be at home (a remote worker at home counts for school-age
//! children, not for preschoolers during work hours). The previous step's carer is kept when
//! still present, so links read as stretches.
//!
//! Gaps are repaired household by household in a seeded order, then re-checked:
//! 1. before/after-school care at the child's campus (when staff have room);
//! 2. a childcare center place for a preschooler (Texas ratios by age);
//! 3. a shift swap with a coworker at the same site and role whose own home stays covered;
//! 4. a handoff to a nearby adult in another household who is home at those times;
//! 5. one worker of the household stops working (unpaid carer) and the job is backfilled by a
//!    jobseeker or non-working adult whose own home stays covered.
//!
//! Every dependent is checked again after all repairs ([`links`]); what is left is counted as
//! unresolved (zero on the bundled maps).
//!
//! Only gaps while the child is at home (or in a handoff) go through the ladder: a gap at school,
//! at a center or in hospital is a staffing problem, not something a family arrangement can fix,
//! so it is reported rather than papered over with a second, overlapping block. A child in
//! hospital is looked after by the doctors and nurses on duty there.
//!
//! A hospital stay ([`hospitalize`]) takes precedence over the patient's plan: work blocks that
//! touch it are dropped (the job's pattern is kept), other blocks are cut around it. Patients
//! are never moved to another shift or hired as relief. Afterwards every required post
//! ([`super::Post`]) is reconciled: a post that fell below its minimum gets a relief worker from
//! people without a job whose own household stays covered, and what cannot be filled is listed in
//! `stats.shortages`.

use super::Fast;
use std::collections::{BTreeMap, BTreeSet};

use super::work::{care_units, work_blocks};
use super::{
    building_of, needs_supervision, Activity, Block, CareKind, CareLink, Doing, Job, Pattern, Place, Plan, Role,
    SchedProfile, Schedule, DAY, STEP, STEPS, WEEK, WEEKDAYS,
};
use crate::pop::{Population, RelIndex, ADULT_AGE};
use crate::rng::Generator;
use crate::state::generated::World;

/// Before-school care opens at 6:30, after-school care and childcare centers close at 18:30;
/// a child's block runs only over the hours their household needs.
pub const CARE_OPEN: u16 = 390;
pub const CARE_CLOSE: u16 = 1110;

const MOBILE: i32 = -2;
const BACKUP_CELL: f64 = 2000.0;

type Grid = Vec<(i32, Option<Doing>)>;

/// A person's planned (building, doing) for every step of the week.
fn grid(plan: &super::Plan, home: i32) -> Grid {
    let mut g = vec![(home, None); STEPS];
    for b in &plan.blocks {
        let v = (building_of(b.place, home).unwrap_or(MOBILE), Some(b.doing));
        for k in b.steps() {
            g[k] = v;
        }
    }
    g
}

/// What a planned place resolves to: (building or MOBILE, what they are doing there).
fn at(plan: &super::Plan, home: i32, minute: u32) -> (i32, Option<Doing>) {
    match plan.block_at(minute) {
        Some(b) => (building_of(b.place, home).unwrap_or(MOBILE), Some(b.doing)),
        None => (home, None),
    }
}

/// The one rule for an adult looking after a child of `age` at their own home: at home and
/// free, or working remotely at home when the child is 5 or older. Used for household carers,
/// for choosing a backup and for checking a handoff, so the three never disagree.
fn free_at_home(home: i32, here: (i32, Option<Doing>), age: u16) -> bool {
    here.0 == home && (here.1.is_none() || (here.1 == Some(Doing::Work) && age >= 5))
}

/// Can this person take a job with `pattern` at `place` without clashing with anything else in
/// their plan? Hospital patients never can (they are not moved or hired this week).
fn fits(plan: &Plan, pattern: &Pattern, place: Place) -> bool {
    if plan.in_hospital() {
        return false;
    }
    let others: Vec<&Block> = plan.blocks.iter().filter(|b| b.doing != Doing::Work).collect();
    pattern.blocks(place, Doing::Work).iter().all(|w| others.iter().all(|o| !w.overlaps(o)))
}

/// Add blocks to a plan; minutes already planned keep their block (the new ones are cut).
fn add_blocks(plan: &mut Plan, new: Vec<Block>) {
    let mut b = plan.blocks.clone();
    for n in new {
        b.extend(n.minus(&plan.blocks));
    }
    plan.set_blocks(b);
}

pub struct Ctx<'a> {
    pub world: &'a World,
    pub pop: &'a Population,
    pub rel: &'a RelIndex,
    pub prof: &'a SchedProfile,
    /// supervising staff present per building and step
    staff: BTreeMap<i32, Vec<Vec<u32>>>,
    /// doctors and nurses on duty per building and step (carers for child patients)
    medical: BTreeMap<i32, Vec<Vec<u32>>>,
    /// before- and after-school capacity and use per campus building
    ext: BTreeMap<i32, [u32; 4]>,
    /// per center: building, and care units in use at each step (capacity is the staff on
    /// duty at that step x 1000, from `staff`)
    centers: Vec<(i32, Vec<u32>, Vec<u32>)>,
    coworkers: BTreeMap<(i32, super::Role), Vec<u32>>,
    backup_used: BTreeSet<u32>,
    backup_of: BTreeMap<u32, u32>,
    /// adults (21+, not communal) who could take a child, by home cell
    adults: BTreeMap<(i32, i32), Vec<u32>>,
}

impl<'a> Ctx<'a> {
    pub fn new(world: &'a World, pop: &'a Population, rel: &'a RelIndex, prof: &'a SchedProfile, s: &Schedule) -> Self {
        let mut c = Ctx {
            world,
            pop,
            rel,
            prof,
            staff: BTreeMap::new(),
            medical: BTreeMap::new(),
            ext: BTreeMap::new(),
            centers: vec![],
            coworkers: BTreeMap::new(),
            backup_used: s.backups.iter().map(|x| x.1).collect(),
            backup_of: s.backups.iter().copied().collect(),
            adults: BTreeMap::new(),
        };
        for p in &pop.people {
            if p.age >= 21 && !pop.households[p.household as usize].communal() {
                let b = p.home as usize;
                let (x, y) = (f64::from(world.b.x.data[b]), f64::from(world.b.y.data[b]));
                c.adults.entry(((x / BACKUP_CELL) as i32, (y / BACKUP_CELL) as i32)).or_default().push(p.id);
            }
        }
        c.index(s);
        c
    }

    /// (Re)build the staff, capacity and coworker indexes from the plans.
    fn index(&mut self, s: &Schedule) {
        self.staff.clear();
        self.medical.clear();
        self.ext.clear();
        self.coworkers.clear();
        let mut early: BTreeMap<i32, u32> = BTreeMap::new();
        let mut late: BTreeMap<i32, u32> = BTreeMap::new();
        for (id, plan) in s.plans.iter().enumerate() {
            let Some(job) = &plan.job else { continue };
            self.coworkers.entry((job.site, job.role)).or_default().push(id as u32);
            if job.site >= 0 && matches!(job.role, Role::Doctor | Role::Nurse) {
                let v = self.medical.entry(job.site).or_insert_with(|| vec![vec![]; STEPS]);
                for b in plan.blocks.iter().filter(|b| b.doing == Doing::Work) {
                    for k in b.steps() {
                        v[k].push(id as u32);
                    }
                }
            }
            if !job.role.supervises() || job.site < 0 {
                continue;
            }
            let v = self.staff.entry(job.site).or_insert_with(|| vec![vec![]; STEPS]);
            for b in plan.blocks.iter().filter(|b| b.doing == Doing::Work) {
                for k in b.steps() {
                    v[k].push(id as u32);
                }
            }
            let present = !plan.blocks.iter().any(|b| b.doing == Doing::Hospital);
            if !present {
                continue;
            }
            if job.role == super::Role::ChildcareWorker {
                // center capacity is counted per step from the staff on duty
            } else if job.pattern == super::work::SCHOOL_EARLY {
                *early.entry(job.site).or_insert(0) += 1;
            } else if job.pattern == super::work::SCHOOL_LATE {
                *late.entry(job.site).or_insert(0) += 1;
            }
        }
        for c in &s.campuses {
            let e = early.get(&c.main).copied().unwrap_or(0) * self.prof.extended_ratio;
            let l = late.get(&c.main).copied().unwrap_or(0) * self.prof.extended_ratio;
            self.ext.insert(c.main, [e, 0, l, 0]);
        }
        for p in &s.plans {
            // count each child once for before-school care and once for after-school care
            // (a block cut around a hospital stay is still one place)
            let mut seen = [false; 2];
            for b in p.blocks.iter().filter(|b| b.doing == Doing::ExtendedCare) {
                if let Place::Building(site) = b.place {
                    let after = usize::from(u32::from(b.start) % DAY >= 465);
                    if !seen[after] {
                        seen[after] = true;
                        self.ext.get_mut(&site).unwrap()[1 + 2 * after] += 1;
                    }
                }
            }
        }
        // (building, units in use, units the staff on duty can take) per step
        self.centers = s
            .centers
            .iter()
            .map(|c| {
                (
                    c.building,
                    vec![0; STEPS],
                    (0..STEPS).map(|k| self.staff_at(c.building, k).len() as u32 * 1000).collect(),
                )
            })
            .collect();
        for (id, p) in s.plans.iter().enumerate() {
            let u = care_units(self.prof, self.pop.people[id].age);
            for b in p.blocks.iter().filter(|b| b.doing == Doing::Childcare) {
                if let Place::Building(site) = b.place {
                    let k = self.centers.iter().position(|c| c.0 == site).unwrap();
                    for st in b.steps() {
                        self.centers[k].1[st] += u;
                    }
                }
            }
        }
    }

    /// Care units center `k` can take at a step: the childcare staff on duty then x 1000.
    fn center_cap(&self, k: usize, step: usize) -> u32 {
        self.centers[k].2[step]
    }

    /// Would `u` more care units over these blocks keep center `k` within ratio at every step?
    fn center_fits(&self, k: usize, blocks: &[Block], u: u32) -> bool {
        blocks.iter().all(|b| b.steps().all(|st| self.centers[k].1[st] + u <= self.center_cap(k, st)))
    }

    /// Children who must leave a center because the staff on duty no longer cover them (after a
    /// staff member's hospital stay): the most recently listed child first, until every step is
    /// within ratio. Their childcare blocks are removed; returns their households to re-plan.
    fn evict_over_ratio(&mut self, s: &mut Schedule) -> BTreeSet<u32> {
        let mut out = BTreeSet::new();
        for k in 0..self.centers.len() {
            let site = self.centers[k].0;
            loop {
                let over: Vec<usize> =
                    (0..STEPS).filter(|&st| self.centers[k].1[st] > self.center_cap(k, st)).collect();
                if over.is_empty() {
                    break;
                }
                let child = (0..s.plans.len()).rev().find(|&id| {
                    s.plans[id].blocks.iter().any(|b| {
                        b.doing == Doing::Childcare
                            && b.place == Place::Building(site)
                            && b.steps().any(|st| over.contains(&st))
                    })
                });
                let Some(c) = child else { break };
                let u = care_units(self.prof, self.pop.people[c].age);
                let plan = &mut s.plans[c];
                for b in plan.blocks.iter().filter(|b| b.doing == Doing::Childcare) {
                    for st in b.steps() {
                        self.centers[k].1[st] -= u;
                    }
                }
                let rest: Vec<Block> = plan.blocks.iter().copied().filter(|b| b.doing != Doing::Childcare).collect();
                plan.set_blocks(rest);
                s.centers[k].enrolled -= 1;
                s.stats.center_evictions += 1;
                out.insert(self.pop.people[c].household);
            }
        }
        out
    }

    fn staff_at(&self, site: i32, step: usize) -> &[u32] {
        self.staff.get(&site).map_or(&[], |v| &v[step])
    }

    fn medical_at(&self, site: i32, step: usize) -> &[u32] {
        self.medical.get(&site).map_or(&[], |v| &v[step])
    }

    /// For each dependent of household `h`: the carer at each step (None when there is none),
    /// and whether the child needs one then.
    #[allow(clippy::type_complexity)]
    pub fn household_care(&self, s: &Schedule, h: u32) -> Vec<(u32, Vec<Option<(u32, i32, CareKind)>>, Vec<bool>)> {
        self.care_grid(s, h).into_iter().map(|(c, carers, need, _)| (c, carers, need)).collect()
    }

    /// [`Self::household_care`], plus for each step whether the child is at home or in a
    /// handoff then (a gap the family ladder can work on).
    #[allow(clippy::type_complexity)]
    fn care_grid(&self, s: &Schedule, h: u32) -> Vec<(u32, Vec<Option<(u32, i32, CareKind)>>, Vec<bool>, Vec<bool>)> {
        let pop = self.pop;
        let hh = &pop.households[h as usize];
        let deps = self.dependents(h);
        if deps.is_empty() {
            return vec![];
        }
        let grids: Vec<Grid> = hh.members.iter().map(|&m| grid(&s.plans[m as usize], hh.home)).collect();
        let mut out = vec![];
        for &c in &deps {
            let ci = hh.members.iter().position(|&m| m == c).unwrap();
            let age = pop.people[c as usize].age;
            // adults who could look after the child, guardians first
            let mut order: Vec<usize> = (0..hh.members.len())
                .filter(|&i| i != ci && pop.people[hh.members[i] as usize].age >= ADULT_AGE)
                .collect();
            order.sort_by_key(|&i| (!super::responsible_for(self.rel, hh.members[i], c), hh.members[i]));
            let mut carers = vec![None; STEPS];
            let mut need = vec![false; STEPS];
            let mut home = vec![false; STEPS];
            let mut prev: Option<u32> = None;
            for k in 0..STEPS {
                if !needs_supervision(self.prof, age, k as u32 * STEP) {
                    prev = None;
                    continue;
                }
                need[k] = true;
                let (cb, cd) = grids[ci][k];
                home[k] = matches!(cd, None | Some(Doing::Handoff));
                let got = match cd {
                    Some(Doing::School | Doing::ExtendedCare | Doing::Childcare) => {
                        let st = self.staff_at(cb, k);
                        if st.is_empty() {
                            None
                        } else {
                            let who = prev.filter(|x| st.contains(x)).unwrap_or(st[c as usize % st.len()]);
                            let kind = if cd == Some(Doing::Childcare) { CareKind::Center } else { CareKind::School };
                            Some((who, cb, kind))
                        }
                    }
                    Some(Doing::Handoff) => self.backup_of.get(&c).and_then(|&b| {
                        let bp = &pop.people[b as usize];
                        let here = at(&s.plans[b as usize], bp.home, k as u32 * STEP);
                        (bp.home == cb && free_at_home(bp.home, here, age)).then_some((b, cb, CareKind::Backup))
                    }),
                    Some(Doing::Hospital) => {
                        let st = self.medical_at(cb, k);
                        if st.is_empty() {
                            None
                        } else {
                            let who = prev.filter(|x| st.contains(x)).unwrap_or(st[c as usize % st.len()]);
                            Some((who, cb, CareKind::Hospital))
                        }
                    }
                    Some(_) => None,
                    None => {
                        let ok = |i: usize| free_at_home(cb, grids[i][k], age);
                        let keep = prev
                            .and_then(|x| hh.members.iter().position(|&m| m == x))
                            .filter(|&i| i != ci && order.contains(&i) && ok(i));
                        keep.or_else(|| order.iter().copied().find(|&i| ok(i)))
                            .map(|i| (hh.members[i], cb, CareKind::Household))
                    }
                };
                prev = got.map(|g| g.0);
                carers[k] = got;
            }
            out.push((c, carers, need, home));
        }
        out
    }

    fn dependents(&self, h: u32) -> Vec<u32> {
        self.pop.households[h as usize]
            .members
            .iter()
            .copied()
            .filter(|&m| self.pop.people[m as usize].age < self.prof.supervise_nights_below)
            .collect()
    }

    /// Every (child, step) of household `h` without a responsible adult.
    pub fn gaps(&self, s: &Schedule, h: u32) -> Vec<(u32, usize)> {
        let mut out = vec![];
        for (c, carers, need) in self.household_care(s, h) {
            for k in 0..STEPS {
                if need[k] && carers[k].is_none() {
                    out.push((c, k));
                }
            }
        }
        out
    }

    fn home_xy(&self, h: u32) -> (f64, f64) {
        let b = self.pop.households[h as usize].home as usize;
        (f64::from(self.world.b.x.data[b]), f64::from(self.world.b.y.data[b]))
    }

    fn bxy(&self, b: i32) -> (f64, f64) {
        (f64::from(self.world.b.x.data[b as usize]), f64::from(self.world.b.y.data[b as usize]))
    }

    /// Rungs 1 and 2: before/after-school care and childcare centers.
    fn institutional(&mut self, s: &mut Schedule, gaps: &[(u32, usize)]) -> bool {
        let mut changed = false;
        let children: BTreeSet<u32> = gaps.iter().map(|g| g.0).collect();
        for c in children {
            let steps: Vec<usize> = gaps.iter().filter(|g| g.0 == c).map(|g| g.1).collect();
            // the earliest and latest weekday gap minutes inside [lo, hi)
            let window = |lo: u32, hi: u32| -> Option<(u16, u16)> {
                let inside: Vec<u32> = steps
                    .iter()
                    .map(|&k| k as u32 * STEP)
                    .filter(|m| m / DAY < 5 && (lo..hi).contains(&(m % DAY)))
                    .map(|m| m % DAY)
                    .collect();
                let a = *inside.iter().min()?;
                let b = *inside.iter().max()? + STEP;
                Some((a as u16, b as u16))
            };
            let plan = &s.plans[c as usize];
            let age = self.pop.people[c as usize].age;
            if plan.school >= 0 {
                let site = plan.school;
                let mut add = vec![];
                let e = self.ext.get_mut(&site).unwrap();
                let has_before =
                    plan.blocks.iter().any(|b| b.doing == Doing::ExtendedCare && (b.start as u32 % DAY) < 465);
                let has_after =
                    plan.blocks.iter().any(|b| b.doing == Doing::ExtendedCare && (b.start as u32 % DAY) >= 915);
                if let Some((a, _)) = window(u32::from(CARE_OPEN), 465).filter(|_| !has_before && e[1] < e[0]) {
                    e[1] += 1;
                    add.extend(Pattern::new(WEEKDAYS, a, 465 - a).blocks(Place::Building(site), Doing::ExtendedCare));
                    s.stats.repairs_extended += 1;
                }
                if let Some((_, b)) = window(915, u32::from(CARE_CLOSE)).filter(|_| !has_after && e[3] < e[2]) {
                    e[3] += 1;
                    add.extend(Pattern::new(WEEKDAYS, 915, b - 915).blocks(Place::Building(site), Doing::ExtendedCare));
                    s.stats.repairs_extended += 1;
                }
                if !add.is_empty() {
                    add_blocks(&mut s.plans[c as usize], add);
                    changed = true;
                }
            } else if let Some((ca, cb)) = window(u32::from(CARE_OPEN), u32::from(CARE_CLOSE))
                .filter(|_| age < 5 && !plan.blocks.iter().any(|b| b.doing == Doing::Childcare))
            {
                let (hx, hy) = self.home_xy(self.pop.people[c as usize].household);
                let u = care_units(self.prof, age);
                // the blocks this child would have (minutes already planned keep their block)
                let add: Vec<Block> = Pattern::new(WEEKDAYS, ca, cb - ca)
                    .blocks(Place::Home, Doing::Childcare)
                    .into_iter()
                    .flat_map(|b| b.minus(&plan.blocks))
                    .collect();
                let mut by_distance: Vec<(f64, usize)> = (0..self.centers.len())
                    .filter(|&k| s.centers[k].enrolled < s.centers[k].seats)
                    .map(|k| {
                        let (x, y) = self.bxy(self.centers[k].0);
                        ((x - hx).len_to(y - hy), k)
                    })
                    .filter(|x| x.0 <= self.prof.center_reach_m)
                    .collect();
                by_distance.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
                let near = by_distance.into_iter().find(|&(_, k)| self.center_fits(k, &add, u));
                if let Some((_, k)) = near {
                    s.centers[k].enrolled += 1;
                    let site = self.centers[k].0;
                    let add: Vec<Block> =
                        add.into_iter().map(|b| Block { place: Place::Building(site), ..b }).collect();
                    for b in &add {
                        for st in b.steps() {
                            self.centers[k].1[st] += u;
                        }
                    }
                    add_blocks(&mut s.plans[c as usize], add);
                    s.stats.repairs_center += 1;
                    changed = true;
                }
            }
        }
        changed
    }

    fn gap_free(&self, s: &Schedule, h: u32) -> bool {
        self.dependents(h).is_empty() || self.gaps(s, h).is_empty()
    }

    /// The gaps a family arrangement can fix: the child is at home or in a handoff then.
    fn fixable(&self, s: &Schedule, h: u32) -> Vec<(u32, usize)> {
        let mut out = vec![];
        for (c, carers, need, home) in self.care_grid(s, h) {
            for k in 0..STEPS {
                if need[k] && home[k] && carers[k].is_none() {
                    out.push((c, k));
                }
            }
        }
        out
    }

    /// Gaps left in household `h` that the ladder works on (counted like [`Self::fixable`]).
    fn open(&self, s: &Schedule, h: u32) -> usize {
        self.fixable(s, h).len()
    }

    /// Rung 3: swap shifts with a coworker at the same site and role. Every probe restores the
    /// exact plans it changed; patients and anyone the new pattern would clash with are skipped.
    fn swap(&mut self, s: &mut Schedule, h: u32, gaps: &[(u32, usize)]) -> bool {
        let members = self.pop.households[h as usize].members.clone();
        let gap_steps: BTreeSet<usize> = gaps.iter().map(|g| g.1).collect();
        // (gaps left, adult, coworker)
        let mut best: Option<(usize, u32, u32)> = None;
        for &a in &members {
            let Some(job) = s.plans[a as usize].job.clone() else { continue };
            // a backup's free hours are promised to a neighbor's child: never move their shift
            if job.role.supervises()
                || job.site < 0
                || s.plans[a as usize].in_hospital()
                || self.backup_used.contains(&a)
            {
                continue;
            }
            let overlap = s.plans[a as usize]
                .blocks
                .iter()
                .filter(|b| b.doing == Doing::Work)
                .any(|b| b.steps().any(|k| gap_steps.contains(&k)));
            if !overlap {
                continue;
            }
            let mut by_pattern: BTreeMap<Pattern, Vec<u32>> = BTreeMap::new();
            for &c in self.coworkers.get(&(job.site, job.role)).map_or(&[][..], |v| &v[..]) {
                let cp = &s.plans[c as usize];
                if let Some(cj) = &cp.job {
                    if cj.pattern != job.pattern && !members.contains(&c) && !self.backup_used.contains(&c) {
                        by_pattern.entry(cj.pattern).or_default().push(c);
                    }
                }
            }
            let a_plan = s.plans[a as usize].clone();
            for (pc, cands) in by_pattern {
                if !fits(&a_plan, &pc, job.place) {
                    continue;
                }
                s.set_pattern(a, pc);
                let n = self.open(s, h);
                s.plans[a as usize] = a_plan.clone();
                if n >= gaps.len() || best.is_some_and(|b| n >= b.0) {
                    continue;
                }
                let mut tried = 0;
                for &c in &cands {
                    if tried == 40 {
                        break;
                    }
                    if !fits(&s.plans[c as usize], &job.pattern, job.place) {
                        continue;
                    }
                    tried += 1;
                    let c_plan = s.plans[c as usize].clone();
                    s.set_pattern(c, job.pattern);
                    let ok = self.gap_free(s, self.pop.people[c as usize].household);
                    s.plans[c as usize] = c_plan;
                    if ok {
                        best = Some((n, a, c));
                        break;
                    }
                }
            }
            if best.is_some_and(|b| b.0 == 0) {
                break;
            }
        }
        if let Some((_, a, c)) = best {
            let pa = s.plans[a as usize].job.as_ref().unwrap().pattern;
            let pc = s.plans[c as usize].job.as_ref().unwrap().pattern;
            s.set_pattern(a, pc);
            s.set_pattern(c, pa);
            s.stats.repairs_swap += 1;
            return true;
        }
        false
    }

    /// Rung 4: a neighbor or relative in another household takes the child during the gaps.
    /// The backup must pass the same rule a handoff is checked with ([`free_at_home`]) for each
    /// child's own age, and the handoff is kept only if it leaves fewer gaps.
    fn backup(&mut self, s: &mut Schedule, h: u32, gaps: &[(u32, usize)]) -> bool {
        let pop = self.pop;
        let (hx, hy) = self.home_xy(h);
        // one backup per child: a new one takes over any earlier handoff times too
        let mut need: BTreeMap<u32, BTreeSet<usize>> = BTreeMap::new();
        for &(c, k) in gaps {
            need.entry(c).or_default().insert(k);
        }
        for (&c, ks) in need.iter_mut() {
            for b in s.plans[c as usize].blocks.iter().filter(|b| b.doing == Doing::Handoff) {
                ks.extend(b.steps());
            }
        }
        // the rule depends on age only through "under 5": check each step once, with the
        // strictest age of the children who need it
        let mut young: BTreeSet<usize> = BTreeSet::new();
        let mut old: BTreeSet<usize> = BTreeSet::new();
        for (&c, ks) in &need {
            if pop.people[c as usize].age < 5 {
                young.extend(ks)
            } else {
                old.extend(ks)
            }
        }
        let old: Vec<usize> = old.difference(&young).copied().collect();
        let mut best: Option<(u8, f64, u32)> = None;
        let reach = self.prof.backup_reach_m;
        let (c0, c1) = (((hx - reach) / BACKUP_CELL) as i32, ((hx + reach) / BACKUP_CELL) as i32);
        let (r0, r1) = (((hy - reach) / BACKUP_CELL) as i32, ((hy + reach) / BACKUP_CELL) as i32);
        for cx in c0..=c1 {
            for cy in r0..=r1 {
                let Some(list) = self.adults.get(&(cx, cy)) else { continue };
                for &pid in list {
                    let p = &pop.people[pid as usize];
                    if p.household == h || self.backup_used.contains(&p.id) {
                        continue;
                    }
                    let (x, y) = self.bxy(p.home);
                    let d = (x - hx).len_to(y - hy);
                    if d > reach {
                        continue;
                    }
                    let plan = &s.plans[p.id as usize];
                    let rank = match plan.activity {
                        Activity::Retired => 0,
                        Activity::Carer | Activity::NotWorking | Activity::Seeking => 1,
                        _ => 2,
                    };
                    if best.is_some_and(|b| (rank, d, p.id) >= (b.0, b.1, b.2)) {
                        continue;
                    }
                    let ok = |k: usize, age: u16| free_at_home(p.home, at(plan, p.home, k as u32 * STEP), age);
                    let home = young.iter().all(|&k| ok(k, 0)) && old.iter().all(|&k| ok(k, 5)) && !plan.in_hospital();
                    if home {
                        best = Some((rank, d, p.id));
                    }
                }
            }
        }
        let Some((_, _, b)) = best else { return false };
        let bhome = pop.people[b as usize].home;
        let before_n = gaps.len();
        let saved: Vec<(u32, Plan, Option<u32>)> =
            need.keys().map(|&c| (c, s.plans[c as usize].clone(), self.backup_of.get(&c).copied())).collect();
        for (&c, ks) in &need {
            let ks: Vec<usize> = ks.iter().copied().collect();
            let mut add = vec![];
            let mut i = 0;
            while i < ks.len() {
                let mut j = i;
                while j + 1 < ks.len() && ks[j + 1] == ks[j] + 1 {
                    j += 1;
                }
                add.push(Block {
                    start: (ks[i] as u32 * STEP) as u16,
                    len: ((j - i + 1) as u32 * STEP) as u16,
                    place: Place::Building(bhome),
                    doing: Doing::Handoff,
                });
                i = j + 1;
            }
            let plan = &mut s.plans[c as usize];
            let rest: Vec<Block> = plan.blocks.iter().copied().filter(|b| b.doing != Doing::Handoff).collect();
            plan.set_blocks(rest);
            add_blocks(plan, add);
            self.backup_of.insert(c, b);
        }
        if self.open(s, h) >= before_n {
            // no progress: put every child's plan and backup back exactly as they were
            for (c, plan, old) in saved {
                s.plans[c as usize] = plan;
                match old {
                    Some(o) => self.backup_of.insert(c, o),
                    None => self.backup_of.remove(&c),
                };
            }
            return false;
        }
        for (c, _, old) in saved {
            s.backups.retain(|x| x.0 != c);
            if let Some(old) = old {
                if old != b && !s.backups.iter().any(|x| x.1 == old) {
                    self.backup_used.remove(&old);
                }
            }
            s.backups.push((c, b));
        }
        self.backup_used.insert(b);
        s.stats.repairs_backup += 1;
        true
    }

    /// Rung 5: a worker of the household stops working; their job is backfilled.
    fn quit(&mut self, s: &mut Schedule, h: u32, gaps: &[(u32, usize)]) -> bool {
        let pop = self.pop;
        let steps: BTreeSet<usize> = gaps.iter().map(|g| g.1).collect();
        let members = pop.households[h as usize].members.clone();
        let who = members
            .iter()
            .copied()
            .filter(|&a| s.plans[a as usize].job.as_ref().is_some_and(|j| !j.role.supervises()))
            .map(|a| {
                let n = s.plans[a as usize]
                    .blocks
                    .iter()
                    .filter(|b| b.doing == Doing::Work)
                    .flat_map(|b| b.steps())
                    .filter(|k| steps.contains(k))
                    .count();
                (n, a)
            })
            .filter(|x| x.0 > 0)
            .max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        let Some((_, a)) = who else { return false };
        let job = s.plans[a as usize].job.take().unwrap();
        let plan = &mut s.plans[a as usize];
        plan.activity = Activity::Carer;
        let rest: Vec<Block> = plan.blocks.iter().copied().filter(|b| b.doing != Doing::Work).collect();
        plan.set_blocks(rest);
        if let Some(v) = self.coworkers.get_mut(&(job.site, job.role)) {
            v.retain(|&x| x != a);
        }
        s.stats.repairs_quit += 1;
        self.backfill(s, job, h);
        true
    }

    fn backfill(&mut self, s: &mut Schedule, job: Job, h: u32) {
        let pop = self.pop;
        let (lo, hi) = job.role.ages();
        let site_xy = (job.site >= 0).then(|| self.bxy(job.site));
        let mut cands: Vec<(u8, u64, u32)> = pop
            .people
            .iter()
            .filter(|p| {
                p.household != h
                    && (lo..=hi).contains(&p.age)
                    && p.age <= 64
                    && !self.backup_used.contains(&p.id)
                    && fits(&s.plans[p.id as usize], &job.pattern, job.place)
            })
            .filter_map(|p| {
                let rank = match s.plans[p.id as usize].activity {
                    Activity::Seeking => 0,
                    Activity::NotWorking => 1,
                    _ => return None,
                };
                let d = site_xy.map_or(0.0, |(x, y)| {
                    let (px, py) = self.bxy(p.home);
                    (px - x).len_to(py - y)
                });
                Some((rank, d as u64, p.id))
            })
            .collect();
        cands.sort();
        for (_, _, p) in cands.into_iter().take(300) {
            let before = s.plans[p as usize].clone();
            let plan = &mut s.plans[p as usize];
            plan.activity = Activity::Worker;
            let mut b = plan.blocks.clone();
            b.extend(work_blocks(&job.pattern, job.place));
            plan.set_blocks(b);
            plan.job = Some(job.clone());
            if self.gap_free(s, pop.people[p as usize].household) {
                self.coworkers.entry((job.site, job.role)).or_default().push(p);
                s.stats.backfills += 1;
                return;
            }
            s.plans[p as usize] = before;
        }
        s.stats.backfill_unfilled += 1;
    }

    /// Repair one household until it has no gaps or the ladder is exhausted.
    pub fn repair(&mut self, s: &mut Schedule, h: u32) {
        for _ in 0..12 {
            let g = self.fixable(s, h);
            if g.is_empty() {
                return;
            }
            if self.institutional(s, &g) {
                continue;
            }
            if self.swap(s, h, &g) {
                continue;
            }
            if self.backup(s, h, &g) {
                continue;
            }
            if self.quit(s, h, &g) {
                continue;
            }
            return;
        }
    }
}

/// Plan care for every household with dependents, then record the care links.
pub fn plan_all(
    world: &World,
    pop: &Population,
    rel: &RelIndex,
    prof: &SchedProfile,
    g: &mut Generator,
    s: &mut Schedule,
) {
    let mut ctx = Ctx::new(world, pop, rel, prof, s);
    let mut order: Vec<u32> = pop
        .households
        .iter()
        .filter(|h| {
            !h.communal() && h.members.iter().any(|&m| pop.people[m as usize].age < prof.supervise_nights_below)
        })
        .map(|h| h.id)
        .collect();
    g.shuffle(&mut order);
    for h in order {
        ctx.repair(s, h);
    }
    s.backups.sort();
    links(&ctx, s);
}

/// Record the care links (and count what is still uncovered).
pub fn links(ctx: &Ctx, s: &mut Schedule) {
    let mut out = vec![];
    let mut gaps = 0u64;
    for hh in ctx.pop.households.iter().filter(|h| !h.communal()) {
        for (c, carers, need) in ctx.household_care(s, hh.id) {
            let mut cur: Option<CareLink> = None;
            for k in 0..STEPS {
                if need[k] && carers[k].is_none() {
                    gaps += 1;
                }
                match (carers[k], cur.as_mut()) {
                    (Some((who, b, kind)), Some(l)) if l.carer == who && l.building == b && l.kind == kind => {
                        l.len += STEP as u16;
                    }
                    (got, _) => {
                        if let Some(l) = cur.take() {
                            out.push(l);
                        }
                        cur = got.map(|(who, b, kind)| CareLink {
                            child: c,
                            start: (k as u32 * STEP) as u16,
                            len: STEP as u16,
                            carer: who,
                            building: b,
                            kind,
                        });
                    }
                }
            }
            if let Some(l) = cur.take() {
                out.push(l);
            }
        }
    }
    out.sort();
    s.care = out;
    s.stats.unresolved_gaps = gaps;
}

/// Re-plan care for these households after a change (a new shift, a job change): the same
/// repair ladder, then every link is rebuilt.
pub fn replan(
    world: &World,
    pop: &Population,
    rel: &RelIndex,
    prof: &SchedProfile,
    s: &mut Schedule,
    households: &[u32],
) {
    let mut ctx = Ctx::new(world, pop, rel, prof, s);
    let mut affected: BTreeSet<u32> = households.iter().copied().collect();
    affected.extend(ctx.evict_over_ratio(s));
    for h in affected {
        ctx.repair(s, h);
    }
    s.backups.sort();
    links(&ctx, s);
}

/// A hospital stay for `person` from week-minute `start` for `len` minutes (it may run past
/// Sunday midnight into Monday). The stay takes precedence: work blocks that touch it are
/// dropped (the job keeps its pattern), any other block is cut around it. The person's household,
/// every child who relied on them and every child they were a backup for are re-planned with the
/// same ladder; then required posts are reconciled ([`reconcile`]) and all links rebuilt.
#[allow(clippy::too_many_arguments)]
pub fn hospitalize(
    world: &World,
    pop: &Population,
    rel: &RelIndex,
    prof: &SchedProfile,
    s: &mut Schedule,
    person: u32,
    hospital: i32,
    start: u16,
    len: u16,
) {
    hospitalize_all(world, pop, rel, prof, s, &[(person, hospital, start, len)]);
}

/// Several hospital stays `(person, hospital, start, len)` applied together: each stay is applied
/// as in [`hospitalize`], then the affected households are re-planned, the posts reconciled and
/// the links rebuilt once. One stay gives exactly what [`hospitalize`] gives.
pub fn hospitalize_all(
    world: &World,
    pop: &Population,
    rel: &RelIndex,
    prof: &SchedProfile,
    s: &mut Schedule,
    stays: &[(u32, i32, u16, u16)],
) {
    let mut affected: BTreeSet<u32> = BTreeSet::new();
    let patients: BTreeSet<u32> = stays.iter().map(|x| x.0).collect();
    for &(person, hospital, start, len) in stays {
        // validation works on 15-minute steps: the stay is widened to whole steps
        let s0 = start / STEP as u16 * STEP as u16;
        let len = ((u32::from(start) + u32::from(len)).div_ceil(STEP) * STEP - u32::from(s0)).min(WEEK) as u16;
        let start = s0;
        let stay = Block { start, len, place: Place::Building(hospital), doing: Doing::Hospital };
        let plan = &mut s.plans[person as usize];
        let mut bl: Vec<Block> = vec![];
        for b in &plan.blocks {
            if !b.overlaps(&stay) {
                bl.push(*b);
            } else if b.doing != Doing::Work {
                bl.extend(b.minus(&[stay]));
            }
        }
        bl.push(stay);
        plan.set_blocks(bl);
        s.overrides.push((person, hospital, start, len));
        affected.insert(pop.people[person as usize].household);
        for l in s.care.iter().filter(|l| l.carer == person) {
            affected.insert(pop.people[l.child as usize].household);
        }
        // a backup who is now in hospital can no longer take the child
        for &(c, b) in &s.backups {
            if b == person {
                affected.insert(pop.people[c as usize].household);
            }
        }
    }
    let mut ctx = Ctx::new(world, pop, rel, prof, s);
    for &(c, b) in s.backups.clone().iter() {
        if patients.contains(&b) {
            let plan = &mut s.plans[c as usize];
            let rest: Vec<Block> = plan.blocks.iter().copied().filter(|x| x.doing != Doing::Handoff).collect();
            plan.set_blocks(rest);
            ctx.backup_of.remove(&c);
        }
    }
    s.backups.retain(|x| !patients.contains(&x.1));
    ctx.backup_used = s.backups.iter().map(|x| x.1).collect();
    // a childcare worker in hospital can leave a center over ratio: those children move
    affected.extend(ctx.evict_over_ratio(s));
    for h in affected {
        ctx.repair(s, h);
    }
    s.backups.sort();
    reconcile(&mut ctx, s);
    ctx.index(s);
    links(&ctx, s);
}

const DAY_NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// For every required post and day: how many of its role work at its site through the whole
/// shift (the fewest on site at any step of it).
fn post_coverage(s: &Schedule) -> Vec<[u32; 7]> {
    let mut by: BTreeMap<(i32, Role), Vec<u32>> = BTreeMap::new();
    for (id, p) in s.plans.iter().enumerate() {
        if let Some(j) = &p.job {
            by.entry((j.site, j.role)).or_default().push(id as u32);
        }
    }
    s.posts
        .iter()
        .map(|post| {
            // people of the role on site, per step of the week
            let mut on = vec![0u32; STEPS];
            for &x in by.get(&(post.site, post.role)).map_or(&[][..], |v| &v[..]) {
                for b in s.plans[x as usize].blocks.iter() {
                    if b.doing == Doing::Work && b.place == Place::Building(post.site) {
                        for k in b.steps() {
                            on[k] += 1;
                        }
                    }
                }
            }
            let mut out = [0u32; 7];
            for (d, o) in out.iter_mut().enumerate() {
                if post.days & (1 << d) != 0 {
                    let m0 = d as u32 * DAY + u32::from(post.start);
                    let steps =
                        Block { start: m0 as u16, len: post.len, place: Place::Home, doing: Doing::Work }.steps();
                    *o = steps.map(|k| on[k]).min().unwrap_or(0);
                }
            }
            out
        })
        .collect()
}

/// Every required post that is below its minimum on some day, in words (empty when every
/// post is covered). Stored in `stats.shortages` and re-checked by the integrity checks.
pub fn shortages(s: &Schedule) -> Vec<String> {
    let mut out = vec![];
    for (post, cov) in s.posts.iter().zip(post_coverage(s)) {
        for d in 0..7 {
            if post.days & (1 << d) != 0 && cov[d] < post.need {
                let (h, m) = (post.start / 60, post.start % 60);
                out.push(format!(
                    "{} ({}) {} {} {h:02}:{m:02}+{}h: {} of {}",
                    post.poi,
                    post.site,
                    post.role.name(),
                    DAY_NAMES[d],
                    post.len / 60,
                    cov[d],
                    post.need
                ));
            }
        }
    }
    out
}

/// Hire one relief worker for `pattern` at a post: people without a job (jobseekers first,
/// then others not working, then retired), not in hospital, not anyone's backup, whose own
/// household stays covered; nearest first.
fn relief(ctx: &mut Ctx, s: &mut Schedule, post: &super::Post, pattern: Pattern) -> bool {
    let pop = ctx.pop;
    let (lo, hi) = post.role.ages();
    let (sx, sy) = ctx.bxy(post.site);
    let place = Place::Building(post.site);
    let mut cands: Vec<(u8, u64, u32)> = pop
        .people
        .iter()
        .filter(|p| {
            (lo..=hi).contains(&p.age)
                && !pop.households[p.household as usize].communal()
                && !ctx.backup_used.contains(&p.id)
                && fits(&s.plans[p.id as usize], &pattern, place)
        })
        .filter_map(|p| {
            let rank = match s.plans[p.id as usize].activity {
                Activity::Seeking => 0,
                Activity::NotWorking => 1,
                Activity::Retired => 2,
                _ => return None,
            };
            let (px, py) = ctx.bxy(p.home);
            Some((rank, (px - sx).len_to(py - sy) as u64, p.id))
        })
        .collect();
    cands.sort();
    for (_, _, p) in cands.into_iter().take(300) {
        let before = s.plans[p as usize].clone();
        let plan = &mut s.plans[p as usize];
        plan.activity = Activity::Worker;
        let mut b = plan.blocks.clone();
        b.extend(work_blocks(&pattern, place));
        plan.set_blocks(b);
        plan.job = Some(Job { role: post.role, site: post.site, place, pattern });
        if ctx.gap_free(s, pop.people[p as usize].household) {
            ctx.coworkers.entry((post.site, post.role)).or_default().push(p);
            s.stats.substitutes += 1;
            return true;
        }
        s.plans[p as usize] = before;
    }
    false
}

/// Bring required posts back to their minimum after an override: for each post short on some
/// days, relief for all those shifts if one person can take them, otherwise day by day. What
/// cannot be filled stays in `stats.shortages`.
fn reconcile(ctx: &mut Ctx, s: &mut Schedule) {
    let cov = post_coverage(s);
    for (i, c) in cov.iter().enumerate() {
        let post = s.posts[i].clone();
        let mut short = [0u32; 7];
        for d in 0..7 {
            if post.days & (1 << d) != 0 {
                short[d] = post.need.saturating_sub(c[d]);
            }
        }
        loop {
            let days = (0..7).filter(|&d| short[d] > 0).fold(0u8, |m, d| m | (1 << d));
            if days == 0 || !relief(ctx, s, &post, Pattern::new(days, post.start, post.len)) {
                break;
            }
            for x in short.iter_mut() {
                *x = x.saturating_sub(1);
            }
        }
        for (d, left) in short.iter_mut().enumerate() {
            while *left > 0 && relief(ctx, s, &post, Pattern::new(1 << d, post.start, post.len)) {
                *left -= 1;
            }
        }
    }
    s.stats.shortages = shortages(s);
}
