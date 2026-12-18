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

use super::Fast;
use std::collections::{BTreeMap, BTreeSet};

use super::work::{care_units, work_blocks};
use super::{
    building_of, needs_supervision, Activity, Block, CareKind, CareLink, Doing, Job, Pattern, Place, SchedProfile,
    Schedule, DAY, STEP, STEPS, WEEKDAYS,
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

pub struct Ctx<'a> {
    pub world: &'a World,
    pub pop: &'a Population,
    pub rel: &'a RelIndex,
    pub prof: &'a SchedProfile,
    /// supervising staff present per building and step
    staff: BTreeMap<i32, Vec<Vec<u32>>>,
    /// before- and after-school capacity and use per campus building
    ext: BTreeMap<i32, [u32; 4]>,
    /// center units capacity, used, seats used
    centers: Vec<(i32, u32, u32)>,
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
        self.ext.clear();
        self.coworkers.clear();
        let mut early: BTreeMap<i32, u32> = BTreeMap::new();
        let mut late: BTreeMap<i32, u32> = BTreeMap::new();
        let mut center_staff: BTreeMap<i32, u32> = BTreeMap::new();
        for (id, plan) in s.plans.iter().enumerate() {
            let Some(job) = &plan.job else { continue };
            self.coworkers.entry((job.site, job.role)).or_default().push(id as u32);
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
                if job.pattern == super::work::CENTER_EARLY {
                    *center_staff.entry(job.site).or_insert(0) += 1;
                }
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
            if p.blocks.iter().any(|b| b.doing == Doing::ExtendedCare) {
                for b in p.blocks.iter().filter(|b| b.doing == Doing::ExtendedCare) {
                    if let Place::Building(site) = b.place {
                        let e = self.ext.get_mut(&site).unwrap();
                        // count each child once (Monday's block): before school or after
                        if b.start < DAY as u16 {
                            e[if u32::from(b.start) < 465 { 1 } else { 3 }] += 1;
                        }
                    }
                }
            }
        }
        self.centers = s
            .centers
            .iter()
            .map(|c| (c.building, center_staff.get(&c.building).copied().unwrap_or(0) * 1000, 0))
            .collect();
        for (id, p) in s.plans.iter().enumerate() {
            if let Some(b) = p.blocks.iter().find(|b| b.doing == Doing::Childcare) {
                if let Place::Building(site) = b.place {
                    let k = self.centers.iter().position(|c| c.0 == site).unwrap();
                    self.centers[k].2 += care_units(self.prof, self.pop.people[id].age);
                }
            }
        }
    }

    fn staff_at(&self, site: i32, step: usize) -> &[u32] {
        self.staff.get(&site).map_or(&[], |v| &v[step])
    }

    /// For each dependent of household `h`: the carer at each step (None when there is none),
    /// and whether the child needs one then.
    #[allow(clippy::type_complexity)]
    pub fn household_care(&self, s: &Schedule, h: u32) -> Vec<(u32, Vec<Option<(u32, i32, CareKind)>>, Vec<bool>)> {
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
            let mut prev: Option<u32> = None;
            for k in 0..STEPS {
                if !needs_supervision(self.prof, age, k as u32 * STEP) {
                    prev = None;
                    continue;
                }
                need[k] = true;
                let (cb, cd) = grids[ci][k];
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
                        let (bb, bd) = at(&s.plans[b as usize], bp.home, k as u32 * STEP);
                        (bb == cb && bd.is_none()).then_some((b, cb, CareKind::Backup))
                    }),
                    Some(_) => None,
                    None => {
                        let ok = |i: usize| {
                            let (ab, ad) = grids[i][k];
                            ab == cb && (ad.is_none() || (ad == Some(Doing::Work) && age >= 5))
                        };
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
            out.push((c, carers, need));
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
                    let plan = &mut s.plans[c as usize];
                    let mut b = plan.blocks.clone();
                    b.extend(add);
                    plan.set_blocks(b);
                    changed = true;
                }
            } else if let Some((ca, cb)) = window(u32::from(CARE_OPEN), u32::from(CARE_CLOSE))
                .filter(|_| age < 5 && !plan.blocks.iter().any(|b| b.doing == Doing::Childcare))
            {
                let (hx, hy) = self.home_xy(self.pop.people[c as usize].household);
                let u = care_units(self.prof, age);
                let near = (0..self.centers.len())
                    .filter(|&k| {
                        let (_, cap, used) = self.centers[k];
                        used + u <= cap && s.centers[k].enrolled < s.centers[k].seats
                    })
                    .map(|k| {
                        let (x, y) = self.bxy(self.centers[k].0);
                        ((x - hx).len_to(y - hy), k)
                    })
                    .filter(|x| x.0 <= self.prof.center_reach_m)
                    .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
                if let Some((_, k)) = near {
                    self.centers[k].2 += u;
                    s.centers[k].enrolled += 1;
                    let site = self.centers[k].0;
                    let plan = &mut s.plans[c as usize];
                    let mut b = plan.blocks.clone();
                    b.extend(Pattern::new(WEEKDAYS, ca, cb - ca).blocks(Place::Building(site), Doing::Childcare));
                    plan.set_blocks(b);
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

    /// Rung 3: swap shifts with a coworker at the same site and role.
    fn swap(&mut self, s: &mut Schedule, h: u32, gaps: &[(u32, usize)]) -> bool {
        let members = self.pop.households[h as usize].members.clone();
        let gap_steps: BTreeSet<usize> = gaps.iter().map(|g| g.1).collect();
        // (gaps left, adult, coworker)
        let mut best: Option<(usize, u32, u32)> = None;
        for &a in &members {
            let Some(job) = s.plans[a as usize].job.clone() else { continue };
            if job.role.supervises() || job.site < 0 {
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
                if let Some(cj) = &s.plans[c as usize].job {
                    if cj.pattern != job.pattern && !members.contains(&c) && !self.backup_used.contains(&c) {
                        by_pattern.entry(cj.pattern).or_default().push(c);
                    }
                }
            }
            for (pc, cands) in by_pattern {
                s.set_pattern(a, pc);
                let n = self.gaps(s, h).len();
                s.set_pattern(a, job.pattern);
                if n >= gaps.len() || best.is_some_and(|b| n >= b.0) {
                    continue;
                }
                for &c in cands.iter().take(40) {
                    s.set_pattern(c, job.pattern);
                    let ok = self.gap_free(s, self.pop.people[c as usize].household);
                    s.set_pattern(c, pc);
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
        let steps: BTreeSet<usize> = need.values().flatten().copied().collect();
        let preschool = gaps.iter().any(|g| pop.people[g.0 as usize].age < 5);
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
                    let home = steps.iter().all(|&k| {
                        let (b, dd) = at(plan, p.home, k as u32 * STEP);
                        b == p.home && (dd.is_none() || (!preschool && dd == Some(Doing::Work)))
                    });
                    if home {
                        best = Some((rank, d, p.id));
                    }
                }
            }
        }
        let Some((_, _, b)) = best else { return false };
        let bhome = pop.people[b as usize].home;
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
            let mut bl: Vec<Block> = plan.blocks.iter().copied().filter(|b| b.doing != Doing::Handoff).collect();
            bl.extend(add);
            plan.set_blocks(bl);
            if let Some(old) = self.backup_of.insert(c, b) {
                s.backups.retain(|x| x.0 != c);
                if !s.backups.iter().any(|x| x.1 == old) {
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
                p.household != h && (lo..=hi).contains(&p.age) && p.age <= 64 && !self.backup_used.contains(&p.id)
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
            let g = self.gaps(s, h);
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
    for &h in households {
        ctx.repair(s, h);
    }
    s.backups.sort();
    links(&ctx, s);
}

/// A hospital stay for `person` from week-minute `start` for `len` minutes. Blocks that overlap
/// the stay are dropped (their places are not kept); the person's household and every child who
/// relied on them are re-planned with the same repair ladder, then all links are rebuilt.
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
    // validation works on 15-minute steps: the stay is widened to whole steps
    let s0 = start / STEP as u16 * STEP as u16;
    let len = ((u32::from(start) + u32::from(len)).div_ceil(STEP) * STEP - u32::from(s0)) as u16;
    let start = s0;
    let stay = Block { start, len, place: Place::Building(hospital), doing: Doing::Hospital };
    let overlaps = |b: &Block| b.steps().any(|k| stay.steps().any(|j| j == k));
    let plan = &mut s.plans[person as usize];
    let mut bl: Vec<Block> = plan.blocks.iter().copied().filter(|b| !overlaps(b)).collect();
    bl.push(stay);
    plan.set_blocks(bl);
    s.overrides.push((person, hospital, start, len));
    let mut affected: BTreeSet<u32> = BTreeSet::new();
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
    let mut ctx = Ctx::new(world, pop, rel, prof, s);
    for &(c, b) in s.backups.clone().iter() {
        if b == person {
            let plan = &mut s.plans[c as usize];
            let rest: Vec<Block> = plan.blocks.iter().copied().filter(|x| x.doing != Doing::Handoff).collect();
            plan.set_blocks(rest);
            ctx.backup_of.remove(&c);
        }
    }
    s.backups.retain(|x| x.1 != person);
    for h in affected {
        ctx.repair(s, h);
    }
    s.backups.sort();
    links(&ctx, s);
}
