//! Allocation: ages, homes, household structures and relationships, drawn from the `[seed, 22]`
//! population root. Names come later, on their own stream ([`super::naming`]).
//!
//! Order of work (each step only narrows what the next may draw):
//! 1. exact single-year age budget for the requested total (largest remainder, stable ties);
//! 2. nursing-home residents from the senior budget, where the map has that POI;
//! 3. occupied homes = round(ordinary residents / mean size) residence slots, shuffled;
//! 4. household sizes from the size weights, reconciled one person at a time;
//! 5. which homes have minors and how many, reconciled to the exact minor budget;
//! 6. households built most-constrained first (homes with minors, adult families, then people
//!    living alone, who take whatever ages remain), each from the remaining age budget.

use super::names::Sex;
use super::profile::Profile;
use super::{Edge, GenStats, Household, Kind, Person, Population, Provenance, Rel, Relations, ADULT_AGE};
use crate::bail;
use crate::error::Result;
use crate::rng::Generator;
use crate::state::generated::World;

/// Largest-remainder apportionment of `total` by `weights`; ties go to the lower index.
pub fn apportion(total: u64, weights: &[f64]) -> Vec<u64> {
    let s: f64 = weights.iter().sum();
    if s <= 0.0 || weights.is_empty() {
        return vec![0; weights.len()];
    }
    let exact: Vec<f64> = weights.iter().map(|w| total as f64 * w / s).collect();
    let mut out: Vec<u64> = exact.iter().map(|x| x.floor() as u64).collect();
    let mut left = total - out.iter().sum::<u64>();
    let mut order: Vec<usize> = (0..weights.len()).collect();
    order.sort_by(|&a, &b| {
        let (ra, rb) = (exact[a] - exact[a].floor(), exact[b] - exact[b].floor());
        rb.partial_cmp(&ra).unwrap().then(a.cmp(&b))
    });
    for &i in order.iter().cycle() {
        if left == 0 {
            break;
        }
        if weights[i] > 0.0 {
            out[i] += 1;
            left -= 1;
        }
    }
    out
}

fn gauss(x: f64, mu: f64, sd: f64) -> f64 {
    let z = (x - mu) / sd;
    (-0.5 * z * z).exp()
}

/// Spacing between siblings: twins are rare, one to four years is common.
fn sibling_gap(gap: u16) -> f64 {
    match gap {
        0 => 0.04,
        1 => 0.5,
        2 => 1.0,
        3 => 1.0,
        4 => 0.75,
        5 => 0.5,
        6 => 0.35,
        g => 0.6 / f64::from(g - 4),
    }
}

/// The remaining single-year age budget.
pub struct AgePool {
    pub count: Vec<u32>,
}

impl AgePool {
    pub fn remaining(&self, lo: u16, hi: u16) -> u64 {
        let hi = (hi as usize).min(self.count.len() - 1);
        if lo as usize > hi {
            return 0;
        }
        self.count[lo as usize..=hi].iter().map(|&c| u64::from(c)).sum()
    }

    /// An age in [lo, hi], in proportion to what remains times `w(age)`.
    pub fn take(&mut self, g: &mut Generator, lo: u16, hi: u16, w: impl Fn(u16) -> f64) -> Option<u16> {
        let hi = hi.min(self.count.len() as u16 - 1);
        if lo > hi {
            return None;
        }
        let mut total = 0.0;
        let ws: Vec<f64> = (lo..=hi)
            .map(|a| {
                let x = f64::from(self.count[a as usize]) * w(a).max(0.0);
                total += x;
                x
            })
            .collect();
        if total <= 0.0 {
            return None;
        }
        let u = g.random() * total;
        let mut acc = 0.0;
        let mut pick = None;
        for (k, x) in ws.iter().enumerate() {
            if *x > 0.0 {
                pick = Some(k);
                acc += x;
                if u < acc {
                    break;
                }
            }
        }
        let a = lo + pick? as u16;
        self.count[a as usize] -= 1;
        Some(a)
    }

    /// The remaining age in [lo, hi] closest to `target` (the lower on a tie).
    pub fn take_near(&mut self, lo: u16, hi: u16, target: u16) -> Option<u16> {
        let hi = hi.min(self.count.len() as u16 - 1);
        let t = target.clamp(lo, hi.max(lo));
        for d in 0..=(hi.saturating_sub(lo)) {
            for a in [t.checked_sub(d), t.checked_add(d)].into_iter().flatten() {
                if a >= lo && a <= hi && self.count[a as usize] > 0 {
                    self.count[a as usize] -= 1;
                    return Some(a);
                }
            }
        }
        None
    }
}

/// A person while their household is being built.
#[derive(Clone, Debug)]
struct Dp {
    age: u16,
    sex: Sex,
    /// biological parents in this household (local indices) and a marker for the parent(s)
    /// who live elsewhere or are not in the county: children with equal markers share them
    p1: Option<usize>,
    p2: Option<usize>,
    absent: u8,
    offspring: bool,
}

struct Draft {
    kind: Kind,
    people: Vec<Dp>,
    /// local edges; siblings, grandparents and housemates are derived at the end
    edges: Vec<(usize, usize, Rel)>,
}

impl Draft {
    fn new(kind: Kind) -> Draft {
        Draft { kind, people: vec![], edges: vec![] }
    }
    fn add(&mut self, age: u16, sex: Sex) -> usize {
        self.people.push(Dp { age, sex, p1: None, p2: None, absent: 0, offspring: false });
        self.people.len() - 1
    }
    /// Record `c` as the child of `parents` (and of an absent parent with marker `absent`).
    /// A parent whose age gap is implausible (the age budget ran short) is left out: the
    /// template relaxes rather than break a relationship rule. Returns how many were left out.
    fn child_of(&mut self, c: usize, parents: &[usize], absent: u8) -> u64 {
        let ok: Vec<usize> = parents
            .iter()
            .copied()
            .filter(|&p| {
                crate::pop::check::PARENT_GAP.contains(&(self.people[p].age as i32 - self.people[c].age as i32))
            })
            .collect();
        let dropped = (parents.len() - ok.len()) as u64;
        let mut ps = ok.iter().copied();
        self.people[c].p1 = ps.next();
        self.people[c].p2 = ps.next();
        self.people[c].absent = if dropped > 0 && absent == 0 { 1 } else { absent };
        self.people[c].offspring = true;
        for &p in &ok {
            self.edges.push((p, c, Rel::Parent));
        }
        dropped
    }
}

/// How the homes with minors are put together.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plan {
    kind: Kind,
    /// guardians (parents, step-parent or grandparents raising)
    core: u32,
    /// a grandparent living with parents and children
    elder: u32,
    /// adult children (18-24) still at home
    young: u32,
    minors: u32,
}

impl Plan {
    fn size(&self) -> u32 {
        self.core + self.elder + self.young + self.minors
    }
}

struct B<'a> {
    g: &'a mut Generator,
    pool: AgePool,
    prof: &'a Profile,
    stats: GenStats,
    max_age: u16,
    /// females drawn so far, and the profile's expectation for the same people
    females: f64,
    expected_females: f64,
}

impl B<'_> {
    fn female_share(&self, age: u16) -> f64 {
        let f = &self.prof.female_share;
        match age {
            a if a < ADULT_AGE => f[0],
            a if a < 65 => f[1],
            a if a < 80 => f[2],
            _ => f[3],
        }
    }

    /// A sex for someone of this age with no role constraint. Roles that skew one way (most
    /// single guardians are mothers) are balanced here so the county total follows the profile.
    fn sex_for(&mut self, age: u16) -> Sex {
        let drift = (self.females - self.expected_females) / 400.0;
        let p = (self.female_share(age) - drift.clamp(-0.15, 0.15)).clamp(0.0, 1.0);
        self.expected_females += self.female_share(age);
        let f = self.g.random() < p;
        self.record(f)
    }

    /// A sex for a role with its own female share.
    fn sex_p(&mut self, female: f64, age: u16) -> Sex {
        self.expected_females += self.female_share(age);
        let f = self.g.random() < female;
        self.record(f)
    }

    fn record(&mut self, female: bool) -> Sex {
        if female {
            self.females += 1.0;
            Sex::Female
        } else {
            Sex::Male
        }
    }

    fn partner_sex(&mut self, of: Sex) -> Sex {
        self.expected_females += self.female_share(30);
        let same = self.g.random() < self.prof.same_sex_partner_share;
        self.record((of == Sex::Female) == same)
    }

    /// An age in the window by the kernel, else the nearest remaining age in [blo, bhi].
    fn age(&mut self, lo: u16, hi: u16, blo: u16, bhi: u16, target: u16, w: impl Fn(u16) -> f64) -> u16 {
        if let Some(a) = self.pool.take(self.g, lo, hi, w) {
            return a;
        }
        self.stats.age_window_fallbacks += 1;
        self.pool
            .take_near(blo, bhi, target)
            .or_else(|| self.pool.take_near(0, self.max_age, target))
            .expect("age budget exhausted: every slot is counted against it")
    }

    fn adult(&mut self, lo: u16, hi: u16, target: u16, sd: f64) -> u16 {
        let m = self.max_age;
        self.age(lo.max(ADULT_AGE), hi.min(m), ADULT_AGE, m, target, |a| gauss(f64::from(a), f64::from(target), sd))
    }

    fn any_adult(&mut self, w: impl Fn(u16) -> f64) -> u16 {
        let m = self.max_age;
        self.age(ADULT_AGE, m, ADULT_AGE, m, 40, w)
    }

    /// A partner for someone aged `a` of sex `s`, at least `min` years old.
    fn partner_age(&mut self, a: u16, s: Sex, ps: Sex, min: u16) -> u16 {
        let shift = match (s, ps) {
            (Sex::Female, Sex::Male) => 2.0,
            (Sex::Male, Sex::Female) => -2.0,
            _ => 0.0,
        };
        let mu = f64::from(a) + shift;
        let lo = min.max(ADULT_AGE).max(a.saturating_sub(15));
        let m = self.max_age;
        self.age(lo, (a + 15).min(m), ADULT_AGE, m, mu.round().max(18.0) as u16, |x| gauss(f64::from(x), mu, 4.5))
    }

    /// `k` siblings' ages in [lo, hi] (minors or young adults), spaced like real families.
    fn sibling_ages(&mut self, k: u32, lo: u16, hi: u16, existing: &[u16]) -> Vec<u16> {
        let mut ages: Vec<u16> = vec![];
        for _ in 0..k {
            let have: Vec<u16> = existing.iter().chain(ages.iter()).copied().collect();
            let a = if have.is_empty() {
                self.age(lo, hi, lo, hi, (lo + hi) / 2, |_| 1.0)
            } else {
                let h2 = have.clone();
                self.age(lo, hi, lo, hi, have[0], move |a| {
                    sibling_gap(h2.iter().map(|&b| a.abs_diff(b)).min().unwrap_or(3))
                })
            };
            ages.push(a);
        }
        ages
    }

    /// Ages for the biological parent of children aged [youngest, oldest].
    fn parent_age(&mut self, oldest: u16, youngest: u16) -> u16 {
        let lo = (oldest + 17).max(ADULT_AGE);
        let hi = youngest + 46;
        let target = oldest + 28;
        let m = self.max_age;
        self.age(lo, hi.min(m), ADULT_AGE, m, target, |a| gauss(f64::from(a), f64::from(target), 6.5))
    }

    // ------------------------------------------------------------ households with minors

    fn minor_home(&mut self, plan: Plan) -> Draft {
        let mut d = Draft::new(plan.kind);
        let kids = self.sibling_ages(plan.minors, 0, ADULT_AGE - 1, &[]);
        let young = self.sibling_ages(plan.young, ADULT_AGE, 24, &kids);
        let mut off: Vec<(u16, bool)> =
            kids.iter().map(|&a| (a, true)).chain(young.iter().map(|&a| (a, false))).collect();
        off.sort_by_key(|b| std::cmp::Reverse(b.0));
        let oldest = off.first().map_or(0, |x| x.0);
        let youngest = off.last().map_or(0, |x| x.0);
        let offs: Vec<usize> = off
            .iter()
            .map(|&(a, _)| {
                let s = self.sex_for(a.min(ADULT_AGE - 1));
                d.add(a, s)
            })
            .collect();
        let minors: Vec<usize> = offs.iter().copied().filter(|&i| d.people[i].age < ADULT_AGE).collect();
        match plan.kind {
            Kind::Grandparents => {
                let target = oldest + 55;
                let m = self.max_age;
                let ga = self.age((oldest + 34).max(ADULT_AGE), (youngest + 78).min(m), ADULT_AGE, m, target, |a| {
                    gauss(f64::from(a), f64::from(target), 8.0)
                });
                let gs = self.sex_p(0.65, ga);
                let g1 = d.add(ga, gs);
                let mut gps = vec![g1];
                if plan.core >= 2 {
                    let ps = self.partner_sex(gs);
                    let pa = self.partner_age(ga, gs, ps, oldest + 30);
                    let g2 = d.add(pa, ps);
                    d.edges.push((g1, g2, Rel::Partner));
                    gps.push(g2);
                }
                for &c in &offs {
                    self.stats.template_fallbacks += d.child_of(c, &[], 1);
                    for &gp in &gps {
                        if d.people[gp].age >= d.people[c].age + 30 {
                            d.edges.push((gp, c, Rel::Grandparent));
                        } else {
                            self.stats.template_fallbacks += 1;
                        }
                    }
                }
                for &c in &minors {
                    for &gp in &gps {
                        d.edges.push((gp, c, Rel::Guardian));
                    }
                }
            }
            _ => {
                let one = plan.core == 1;
                let a_age = self.parent_age(oldest, youngest);
                let a_sex =
                    if one { self.sex_p(self.prof.one_guardian_female_share, a_age) } else { self.sex_for(a_age) };
                let a = d.add(a_age, a_sex);
                let mut guardians = vec![a];
                let mut b = None;
                if !one {
                    let bs = self.partner_sex(a_sex);
                    let min = if plan.kind == Kind::Blended { 18 } else { oldest + 17 };
                    let ba = self.partner_age(a_age, a_sex, bs, min);
                    let bi = d.add(ba, bs);
                    d.edges.push((a, bi, Rel::Partner));
                    guardians.push(bi);
                    b = Some(bi);
                }
                let gap_ok = |d: &Draft, p: usize, c: usize| {
                    (15..=55).contains(&(d.people[p].age as i32 - d.people[c].age as i32))
                };
                if plan.kind == Kind::Blended && offs.len() >= 2 {
                    // older children from an earlier relationship of A (or of B too)
                    let split = 1 + self.g.interval(offs.len() as u64 - 2) as usize;
                    let both_prior = self.g.random() < 0.35;
                    let bi = b.unwrap();
                    for (k, &c) in offs.iter().enumerate() {
                        if k < split {
                            self.stats.template_fallbacks += d.child_of(c, &[a], 1);
                        } else if both_prior && gap_ok(&d, bi, c) {
                            self.stats.template_fallbacks += d.child_of(c, &[bi], 2);
                        } else if gap_ok(&d, bi, c) {
                            self.stats.template_fallbacks += d.child_of(c, &[a, bi], 0);
                        } else {
                            self.stats.template_fallbacks += 1;
                            self.stats.template_fallbacks += d.child_of(c, &[a], 1);
                        }
                    }
                } else {
                    let lines = if one && offs.len() >= 2 && self.g.random() < 0.25 { 2 } else { 1 };
                    for (k, &c) in offs.iter().enumerate() {
                        let line = if lines == 2 && k + 1 == offs.len() { 2 } else { 1 };
                        let mut ps = vec![a];
                        match b {
                            Some(bi) if gap_ok(&d, bi, c) => ps.push(bi),
                            Some(_) => self.stats.template_fallbacks += 1,
                            None => {}
                        }
                        let absent = if ps.len() == 2 { 0 } else { line };
                        self.stats.template_fallbacks += d.child_of(c, &ps, absent);
                    }
                }
                for &c in &minors {
                    for &gd in &guardians {
                        d.edges.push((gd, c, Rel::Guardian));
                    }
                }
                if plan.elder > 0 {
                    // A's parent lives with them
                    let target = a_age + 28;
                    let m = self.max_age;
                    let ea = self.age(a_age + 18, (a_age + 45).min(m), ADULT_AGE, m, target, |x| {
                        gauss(f64::from(x), f64::from(target), 5.0)
                    });
                    let es = self.sex_for(ea);
                    let e = d.add(ea, es);
                    if (15..=55).contains(&(ea as i32 - a_age as i32)) {
                        d.edges.push((e, a, Rel::Parent));
                    } else {
                        self.stats.template_fallbacks += 1;
                    }
                }
            }
        }
        d
    }

    // ------------------------------------------------------------ adult-only homes

    fn partners(&mut self, d: &mut Draft, lo: u16, hi: u16, target: u16, sd: f64, min_b: u16) -> (usize, usize) {
        let a_age = self.adult(lo, hi, target, sd);
        let a_sex = self.sex_for(a_age);
        let b_sex = self.partner_sex(a_sex);
        let b_age = self.partner_age(a_age, a_sex, b_sex, min_b);
        let a = d.add(a_age, a_sex);
        let b = d.add(b_age, b_sex);
        d.edges.push((a, b, Rel::Partner));
        (a, b)
    }

    fn adult_home(&mut self, size: u32) -> Draft {
        let w = if size == 2 { self.prof.pair_weights } else { self.prof.group_weights };
        let t = crate::pop::names::pick_cum(self.g, &cumsum(&w)).unwrap_or(0);
        let m = self.max_age;
        match (size, t) {
            (2, 0) => {
                let mut d = Draft::new(Kind::Partners);
                let a = self.any_adult(|_| 1.0);
                let a_sex = self.sex_for(a);
                let bs = self.partner_sex(a_sex);
                let b = self.partner_age(a, a_sex, bs, 18);
                let ai = d.add(a, a_sex);
                let bi = d.add(b, bs);
                d.edges.push((ai, bi, Rel::Partner));
                d
            }
            (2, 1) => {
                // a parent and an adult child (often the child is helping an older parent)
                let mut d = Draft::new(Kind::AdultFamily);
                let p = self.adult(45, m, 68, 14.0);
                let c = self.adult(18, p.saturating_sub(17), p.saturating_sub(29), 7.0);
                let ps = self.sex_for(p);
                let pi = d.add(p, ps);
                let cs = self.sex_for(c);
                let ci = d.add(c, cs);
                if (15..=55).contains(&(p as i32 - c as i32)) {
                    self.stats.template_fallbacks += d.child_of(ci, &[pi], 1);
                } else {
                    self.stats.template_fallbacks += 1;
                    d.kind = Kind::Housemates;
                }
                d
            }
            (_, 2) => {
                // adult siblings
                let mut d = Draft::new(Kind::AdultFamily);
                let first = self.any_adult(|a| if a < 70 { 1.0 } else { 0.5 });
                let ages =
                    self.sibling_ages(size - 1, first.saturating_sub(12).max(ADULT_AGE), (first + 12).min(m), &[first]);
                for a in std::iter::once(first).chain(ages) {
                    let s = self.sex_for(a);
                    let i = d.add(a, s);
                    self.stats.template_fallbacks += d.child_of(i, &[], 1);
                }
                d
            }
            (_, 3) => {
                let mut d = Draft::new(Kind::Housemates);
                let first = self.any_adult(|a| match a {
                    a if a < 35 => 2.5,
                    a if a < 65 => 1.0,
                    _ => 0.3,
                });
                let f = d.add(first, Sex::Female);
                d.people[f].sex = self.sex_for(first);
                for _ in 1..size {
                    let a = self.adult(first.saturating_sub(10), first + 10, first, 5.0);
                    let s = self.sex_for(a);
                    d.add(a, s);
                }
                d
            }
            (_, 0) => {
                // partners with adult children at home
                let mut d = Draft::new(Kind::AdultFamily);
                let kids = self.sibling_ages(size - 2, ADULT_AGE, 40, &[]);
                let oldest = *kids.iter().max().unwrap();
                let youngest = *kids.iter().min().unwrap();
                let a_age = self.parent_age(oldest, youngest);
                let a_sex = self.sex_for(a_age);
                let bs = self.partner_sex(a_sex);
                let b_age = self.partner_age(a_age, a_sex, bs, oldest + 17);
                let a = d.add(a_age, a_sex);
                let b = d.add(b_age, bs);
                d.edges.push((a, b, Rel::Partner));
                for k in kids {
                    let s = self.sex_for(k);
                    let c = d.add(k, s);
                    let mut ps = vec![a];
                    if (15..=55).contains(&(b_age as i32 - k as i32)) {
                        ps.push(b);
                    } else {
                        self.stats.template_fallbacks += 1;
                    }
                    let absent = if ps.len() == 2 { 0 } else { 1 };
                    self.stats.template_fallbacks += d.child_of(c, &ps, absent);
                }
                d
            }
            _ => {
                // partners with an older parent of one of them, and adult children if room
                let mut d = Draft::new(Kind::AdultFamily);
                let (a, b) = self.partners(&mut d, 38, 72, 54, 9.0, 30);
                let a_age = d.people[a].age;
                let target = a_age + 28;
                let e = self.age(a_age + 18, (a_age + 45).min(m), ADULT_AGE, m, target, |x| {
                    gauss(f64::from(x), f64::from(target), 5.0)
                });
                let es = self.sex_for(e);
                let ei = d.add(e, es);
                if (15..=55).contains(&(e as i32 - a_age as i32)) {
                    d.edges.push((ei, a, Rel::Parent));
                } else {
                    self.stats.template_fallbacks += 1;
                }
                let b_age = d.people[b].age;
                let hi = a_age.min(b_age).saturating_sub(17).max(ADULT_AGE);
                let kids = self.sibling_ages(size - 3, ADULT_AGE, hi, &[]);
                for k in kids {
                    let s = self.sex_for(k);
                    let c = d.add(k, s);
                    let ps: Vec<usize> = [a, b]
                        .into_iter()
                        .filter(|&p| (15..=55).contains(&(d.people[p].age as i32 - k as i32)))
                        .collect();
                    if ps.len() < 2 {
                        self.stats.template_fallbacks += 1;
                    }
                    let absent = if ps.len() == 2 { 0 } else { 1 };
                    self.stats.template_fallbacks += d.child_of(c, &ps, absent);
                }
                d
            }
        }
    }

    fn solo(&mut self) -> Draft {
        let mut d = Draft::new(Kind::Solo);
        let a = self.any_adult(|_| 1.0);
        let s = self.sex_for(a);
        d.add(a, s);
        d
    }

    // ------------------------------------------------------------ plans

    fn plan(&mut self, size: u32) -> Plan {
        let p = self.prof;
        let r = self.g.random();
        let mut plan = if r < p.grandparent_care_share {
            let core = if size >= 3 && self.g.random() < 0.55 { 2 } else { 1 };
            Plan { kind: Kind::Grandparents, core, elder: 0, young: 0, minors: size - core }
        } else if r < p.grandparent_care_share + p.multigen_share && size >= 3 {
            let core = if size >= 4 && self.g.random() < 0.6 { 2 } else { 1 };
            Plan { kind: Kind::Multigenerational, core, elder: 1, young: 0, minors: size - core - 1 }
        } else if r < p.grandparent_care_share + p.multigen_share + p.one_guardian_share || size == 2 {
            Plan { kind: Kind::OneGuardian, core: 1, elder: 0, young: 0, minors: size - 1 }
        } else {
            let kind = if self.g.random() < p.blended_share && size >= 4 { Kind::Blended } else { Kind::TwoGuardians };
            Plan { kind, core: 2, elder: 0, young: 0, minors: size - 2 }
        };
        if plan.minors >= 2 && self.g.random() < p.young_adult_child_share {
            plan.minors -= 1;
            plan.young += 1;
        }
        plan
    }
}

fn cumsum(w: &[f64]) -> Vec<f64> {
    let mut t = 0.0;
    w.iter()
        .map(|x| {
            t += x;
            t
        })
        .collect()
}

/// The age budget: band counts by largest remainder, then single years within each band.
pub fn age_budget(prof: &Profile, n: u64) -> Vec<u32> {
    let max = prof.max_age;
    let bands = apportion(n, &prof.age_shares);
    let edges = [(0u16, 4u16), (5, 17), (18, 64), (65, max)];
    let mut count = vec![0u32; max as usize + 1];
    for (bi, &(lo, hi)) in edges.iter().enumerate() {
        let w: Vec<f64> = (lo..=hi)
            .map(|a| match bi {
                0 | 1 => 1.0,
                2 => {
                    let t = f64::from(a - 18) / 46.0;
                    prof.adult_tilt[0] + (prof.adult_tilt[1] - prof.adult_tilt[0]) * t
                }
                _ => (-(f64::from(a) - 65.0) / prof.senior_scale).exp(),
            })
            .collect();
        for (k, c) in apportion(bands[bi], &w).into_iter().enumerate() {
            count[lo as usize + k] = c as u32;
        }
    }
    count
}

/// Build the households (no names yet). `population` is the requested resident total.
/// Also returns each person's absent-parent marker: children of one household with equal
/// nonzero markers share a parent who lives elsewhere (naming gives them a family name).
pub fn households(world: &World, prof: &Profile, g: &mut Generator, population: i64) -> Result<(Population, Vec<u8>)> {
    prof.validate()?;
    if population < 1 {
        bail!("county.population {population}: there must be at least one resident");
    }
    let n = population as u64;
    if n > u64::from(u32::MAX / 2) {
        bail!("county.population {population} is too large");
    }
    let n_b = world.n_b;
    let slots: Vec<i32> = world.residences.data.clone();
    if let Some(&bad) = slots.iter().find(|&&b| b < 0 || i64::from(b) >= n_b) {
        bail!("residence slot {bad} is not a building (the map has {n_b})");
    }
    let mut pool = AgePool { count: age_budget(prof, n) };
    let max_age = prof.max_age;
    let mut stats = GenStats::default();

    // nursing home
    let nursing = world.pois.0.iter().rev().find(|(k, _)| k == "nursing_home").map(|(_, v)| *v);
    let [nlo, nhi] = prof.nursing_ages;
    let seniors = pool.remaining(65, max_age);
    let n_nursing = match nursing {
        Some(b) if b >= 0 && b < n_b => {
            let want = u64::from(prof.nursing_residents);
            if seniors >= want && n > want {
                want
            } else {
                0
            }
        }
        _ => 0,
    } as u32;
    let mut nursing_people = vec![];
    for _ in 0..n_nursing {
        let a = pool
            .take(g, nlo, nhi, |_| 1.0)
            .or_else(|| pool.take_near(65, max_age, nlo))
            .expect("checked: enough seniors");
        nursing_people.push(a);
    }

    let n_ord = n - u64::from(n_nursing);
    let minors_total = pool.remaining(0, ADULT_AGE - 1);
    let adults_total = n_ord - minors_total;
    if n_ord > 0 && slots.is_empty() {
        bail!("no residence slots on this map for {n_ord} ordinary residents");
    }
    if n_ord > 0 && adults_total == 0 {
        bail!("{minors_total} minors and no adults: no household can be formed");
    }
    let mut h = ((n_ord as f64) / prof.mean_household).round().max(1.0) as u64;
    h = h.min(slots.len() as u64).min(adults_total).min(n_ord);
    let cap_people = h * u64::from(prof.max_household_size);
    if n_ord > cap_people {
        bail!(
            "{n_ord} ordinary residents do not fit in {} residence slots of at most {} people",
            slots.len(),
            prof.max_household_size
        );
    }
    let mut homes = slots.clone();
    g.shuffle(&mut homes);
    homes.truncate(h as usize);

    // sizes
    let counts = apportion(h, &prof.size_weights);
    let mut sizes: Vec<u32> =
        counts.iter().enumerate().flat_map(|(s, &c)| std::iter::repeat_n(s as u32 + 1, c as usize)).collect();
    g.shuffle(&mut sizes);
    let mut total: u64 = sizes.iter().map(|&s| u64::from(s)).sum();
    let mut cap = 7u32;
    while total != n_ord {
        let grow = total < n_ord;
        let ok = |s: u32, cap: u32| if grow { s < cap } else { s > 1 };
        if !sizes.iter().any(|&s| ok(s, cap)) {
            if grow && cap < prof.max_household_size {
                cap += 1;
                continue;
            }
            bail!("cannot reconcile household sizes to {n_ord} residents");
        }
        // seeded order: a few random tries, then a scan from a random start
        let mut idx = None;
        for _ in 0..8 {
            let i = g.interval(h - 1) as usize;
            if ok(sizes[i], cap) {
                idx = Some(i);
                break;
            }
        }
        let i = idx.unwrap_or_else(|| {
            let st = g.interval(h - 1) as usize;
            (0..sizes.len()).map(|k| (st + k) % sizes.len()).find(|&i| ok(sizes[i], cap)).unwrap()
        });
        if grow {
            sizes[i] += 1;
            total += 1;
        } else {
            sizes[i] -= 1;
            total -= 1;
        }
        stats.size_moves += 1;
    }

    // which homes have minors
    let capacity: u64 = sizes.iter().map(|&s| u64::from(s - 1)).sum();
    if minors_total > capacity {
        bail!("{minors_total} minors cannot each live with an adult in {h} homes of these sizes ({capacity} places)");
    }
    let mut b = B { g, pool, prof, stats, max_age, females: 0.0, expected_females: 0.0 };
    // homes with room, in a seeded order that favours larger homes for children without
    // reserving the largest (weighted random order: key ln(u) / w, ties by index)
    let mut keyed: Vec<(f64, usize)> = (0..h as usize)
        .filter(|&i| sizes[i] >= 2)
        .map(|i| {
            let w = prof.minor_size_weights[(sizes[i] as usize - 2).min(prof.minor_size_weights.len() - 1)];
            let u = b.g.random().max(f64::MIN_POSITIVE);
            (if w > 0.0 { u.ln() / w } else { f64::NEG_INFINITY }, i)
        })
        .collect();
    keyed.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then(a.1.cmp(&b.1)));
    let order: Vec<usize> = keyed.into_iter().map(|(_, i)| i).collect();
    let k_target = ((h as f64) * prof.minor_household_share).round() as usize;
    let mut plans: Vec<Option<Plan>> = vec![None; h as usize];
    let mut chosen: Vec<usize> = vec![];
    let mut next = 0usize;
    let mut s: u64 = 0;
    while chosen.len() < k_target.min(order.len()) {
        let i = order[next];
        next += 1;
        let p = b.plan(sizes[i]);
        s += u64::from(p.minors);
        plans[i] = Some(p);
        chosen.push(i);
    }
    let mut guard = 0u64;
    while s != minors_total {
        guard += 1;
        if guard > 50 * h + 1000 {
            bail!("could not place {minors_total} minors in households (stuck at {s})");
        }
        if s > minors_total {
            // relax plans before dropping a home: an older child becomes a young adult at
            // home, a second guardian or an older parent joins, then more grown children; only
            // homes down to a single minor are made adult-only (each such step removes exactly
            // one minor, so the total is met without overshooting)
            let mut changed = false;
            for &i in chosen.iter().rev() {
                let p = plans[i].as_mut().unwrap();
                if p.minors <= 1 {
                    continue;
                }
                if p.young < 3 {
                    p.young += 1;
                } else if p.core < 2 {
                    p.core += 1;
                    if p.kind == Kind::OneGuardian {
                        p.kind = Kind::TwoGuardians;
                    }
                } else if p.elder == 0 && p.kind != Kind::Grandparents {
                    p.elder = 1;
                    p.kind = Kind::Multigenerational;
                } else {
                    // more grown children (or grandchildren) still at home: always possible,
                    // so a home with several minors is never dropped
                    p.young += 1;
                }
                p.minors -= 1;
                s -= 1;
                changed = true;
                if s == minors_total {
                    break;
                }
            }
            if !changed {
                let i = chosen.pop().unwrap();
                s -= u64::from(plans[i].take().unwrap().minors);
            }
        } else if next < order.len() {
            let i = order[next];
            next += 1;
            let p = b.plan(sizes[i]);
            s += u64::from(p.minors);
            plans[i] = Some(p);
            chosen.push(i);
        } else {
            // every home with room has minors: young adults and second guardians make room
            let mut changed = false;
            for &i in &chosen {
                let p = plans[i].as_mut().unwrap();
                if p.young > 0 {
                    p.young -= 1;
                } else if p.core == 2 && p.kind != Kind::Grandparents {
                    p.core = 1;
                    p.kind = if p.elder > 0 { Kind::Multigenerational } else { Kind::OneGuardian };
                } else if p.elder > 0 {
                    p.elder = 0;
                    p.kind = Kind::OneGuardian;
                } else {
                    continue;
                }
                p.minors += 1;
                s += 1;
                changed = true;
                b.stats.template_fallbacks += 1;
                if s == minors_total {
                    break;
                }
            }
            if !changed {
                bail!("cannot fit {minors_total} minors: every home already has one adult and the rest children");
            }
        }
    }
    for (i, p) in plans.iter().enumerate() {
        if let Some(p) = p {
            debug_assert_eq!(p.size(), sizes[i]);
        }
    }

    // build, most constrained first; ids follow the shuffled home order
    let mut drafts: Vec<Option<Draft>> = (0..h as usize).map(|_| None).collect();
    for &i in &chosen {
        drafts[i] = Some(b.minor_home(plans[i].unwrap()));
    }
    let mut rest: Vec<usize> = (0..h as usize).filter(|&i| plans[i].is_none() && sizes[i] >= 2).collect();
    rest.sort_by_key(|&i| std::cmp::Reverse(sizes[i]));
    for i in rest {
        drafts[i] = Some(b.adult_home(sizes[i]));
    }
    for d in drafts.iter_mut() {
        if d.is_none() {
            *d = Some(b.solo());
        }
    }
    debug_assert_eq!(b.pool.remaining(0, max_age), 0);

    // assemble
    let mut people: Vec<Person> = Vec::with_capacity(n as usize);
    let mut households = Vec::with_capacity(h as usize + n_nursing as usize);
    let mut edges = vec![];
    let mut absent = Vec::with_capacity(n as usize);
    for (hid, d) in drafts.into_iter().enumerate() {
        let d = finish(d.unwrap());
        let base = people.len() as u32;
        for p in &d.people {
            people.push(Person {
                id: people.len() as u32,
                age: p.age,
                sex: p.sex,
                household: hid as u32,
                home: homes[hid],
                given: String::new(),
                family: String::new(),
                preferred: None,
            });
            absent.push(p.absent);
        }
        households.push(Household {
            id: hid as u32,
            home: homes[hid],
            kind: d.kind,
            members: (base..base + d.people.len() as u32).collect(),
        });
        for (a, c, r) in d.edges {
            edges.push(Edge::new(base + a as u32, base + c as u32, r));
        }
    }
    for a in nursing_people {
        let hid = households.len() as u32;
        let id = people.len() as u32;
        let sex = b.sex_for(a);
        let home = nursing.unwrap() as i32;
        people.push(Person {
            id,
            age: a,
            sex,
            household: hid,
            home,
            given: String::new(),
            family: String::new(),
            preferred: None,
        });
        absent.push(0);
        households.push(Household { id: hid, home, kind: Kind::Communal, members: vec![id] });
    }
    if people.len() as u64 != n {
        bail!("internal: built {} residents for {n}", people.len());
    }
    edges.sort();
    edges.dedup();
    let stats = b.stats;
    let pop =
        Population { people, households, edges, relations: Relations::Known, provenance: Provenance::default(), stats };
    Ok((pop, absent))
}

/// Order members oldest first and derive siblings, grandparents and housemates.
fn finish(mut d: Draft) -> Draft {
    let n = d.people.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| d.people[b].age.cmp(&d.people[a].age).then(a.cmp(&b)));
    let mut pos = vec![0usize; n];
    for (k, &i) in order.iter().enumerate() {
        pos[i] = k;
    }
    let remap = |x: Option<usize>| x.map(|i| pos[i]);
    let people: Vec<Dp> = order
        .iter()
        .map(|&i| {
            let mut p = d.people[i].clone();
            p.p1 = remap(p.p1);
            p.p2 = remap(p.p2);
            p
        })
        .collect();
    let mut edges: Vec<(usize, usize, Rel)> = d.edges.iter().map(|&(a, b, r)| (pos[a], pos[b], r)).collect();
    // siblings
    let parents = |p: &Dp| {
        let mut v: Vec<usize> = p.p1.into_iter().chain(p.p2).collect();
        v.sort();
        v
    };
    // stored (low, high): remapping by age can reverse a pair
    let partners: Vec<(usize, usize)> =
        edges.iter().filter(|e| e.2 == Rel::Partner).map(|e| (e.0.min(e.1), e.0.max(e.1))).collect();
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (&people[i], &people[j]);
            if !a.offspring || !b.offspring {
                continue;
            }
            let (pa, pb) = (parents(a), parents(b));
            let same_absent = a.absent != 0 && a.absent == b.absent;
            let shared_present = pa.iter().filter(|x| pb.contains(x)).count();
            let rel = if pa == pb && a.absent == b.absent {
                Some(Rel::Sibling)
            } else if shared_present + usize::from(same_absent) >= 1 {
                Some(Rel::HalfSibling)
            } else if pa.iter().any(|&x| pb.iter().any(|&y| partners.contains(&(x.min(y), x.max(y))))) {
                Some(Rel::StepSibling)
            } else {
                None
            };
            if let Some(r) = rel {
                edges.push((i, j, r));
            }
        }
    }
    // grandparents through a parent at home
    let par: Vec<(usize, usize)> = edges.iter().filter(|e| e.2 == Rel::Parent).map(|e| (e.0, e.1)).collect();
    for &(g, p) in &par {
        for &(p2, c) in &par {
            if p2 == p && !edges.contains(&(g, c, Rel::Grandparent)) {
                edges.push((g, c, Rel::Grandparent));
            }
        }
    }
    // housemates: people with no family path between them at home
    let mut comp: Vec<usize> = (0..n).collect();
    fn root(c: &mut [usize], x: usize) -> usize {
        let mut r = x;
        while c[r] != r {
            r = c[r];
        }
        c[x] = r;
        r
    }
    for &(a, b, r) in &edges {
        if r.kin() || r == Rel::Guardian {
            let (ra, rb) = (root(&mut comp, a), root(&mut comp, b));
            comp[ra.max(rb)] = ra.min(rb);
        }
    }
    for i in 0..n {
        for j in i + 1..n {
            if root(&mut comp, i) != root(&mut comp, j) {
                edges.push((i, j, Rel::Housemate));
            }
        }
    }
    d.people = people;
    d.edges = edges;
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apportion_is_exact_with_stable_ties() {
        assert_eq!(apportion(10, &[1.0, 1.0, 1.0]), vec![4, 3, 3]);
        assert_eq!(apportion(57_200, &[0.065, 0.188, 0.567, 0.18]), vec![3718, 10754, 32432, 10296]);
        assert_eq!(apportion(0, &[1.0, 2.0]), vec![0, 0]);
        assert_eq!(apportion(3, &[0.0, 1.0]), vec![0, 3]);
    }

    /// Partners with children from separate earlier relationships: their children are
    /// step-siblings whichever partner is older (ordering by age reverses the partner pair).
    #[test]
    fn step_siblings_survive_either_partner_age_order() {
        for (a_age, b_age) in [(38u16, 40u16), (40, 38)] {
            let mut d = Draft::new(Kind::Blended);
            let a = d.add(a_age, Sex::Female);
            let b = d.add(b_age, Sex::Male);
            d.edges.push((a, b, Rel::Partner));
            let c1 = d.add(12, Sex::Male);
            let c2 = d.add(9, Sex::Female);
            assert_eq!(d.child_of(c1, &[a], 1), 0);
            assert_eq!(d.child_of(c2, &[b], 2), 0);
            let f = finish(d);
            let (i1, i2) =
                (f.people.iter().position(|p| p.age == 12).unwrap(), f.people.iter().position(|p| p.age == 9).unwrap());
            let step: Vec<_> = f.edges.iter().filter(|e| e.2 == Rel::StepSibling).collect();
            assert_eq!(step.len(), 1, "partners {a_age}/{b_age}: {:?}", f.edges);
            assert_eq!((step[0].0, step[0].1), (i1.min(i2), i1.max(i2)));
            assert!(!f.edges.iter().any(|e| e.2 == Rel::Housemate), "{:?}", f.edges);
        }
    }

    #[test]
    fn age_budget_sums_and_bands() {
        let p = Profile::default();
        let c = age_budget(&p, 57_200);
        let s = |lo: usize, hi: usize| c[lo..=hi].iter().map(|&x| u64::from(x)).sum::<u64>();
        assert_eq!(s(0, 100), 57_200);
        assert_eq!((s(0, 4), s(5, 17), s(18, 64), s(65, 100)), (3718, 10754, 32432, 10296));
    }
}
