//! Integrity checks for a roster: membership, homes and relationships. Every generated
//! population must pass; tests corrupt one to prove each check fires.

use std::collections::BTreeSet;

use super::{Kind, Population, Rel, Relations, ADULT_AGE};
use crate::state::generated::World;

/// Plausible biological parent-child age gap.
pub const PARENT_GAP: std::ops::RangeInclusive<i32> = 15..=55;
pub const GRANDPARENT_MIN_GAP: i32 = 30;

/// Every violation found, in words (empty when the roster is sound).
pub fn violations(pop: &Population, world: Option<&World>) -> Vec<String> {
    let mut v = vec![];
    let n = pop.people.len();
    let nh = pop.households.len();
    for (i, p) in pop.people.iter().enumerate() {
        if p.id as usize != i {
            v.push(format!("person {i} has id {}", p.id));
        }
        if p.household as usize >= nh {
            v.push(format!("person {i}: household {} does not exist", p.household));
        }
    }
    let mut seen = vec![0u32; n];
    for (h, hh) in pop.households.iter().enumerate() {
        if hh.id as usize != h {
            v.push(format!("household {h} has id {}", hh.id));
        }
        if hh.members.is_empty() {
            v.push(format!("household {h} has no members"));
        }
        for &m in &hh.members {
            if m as usize >= n {
                v.push(format!("household {h}: member {m} does not exist"));
                continue;
            }
            seen[m as usize] += 1;
            let p = &pop.people[m as usize];
            if p.household as usize != h {
                v.push(format!("household {h} lists person {m}, whose household is {}", p.household));
            }
            if p.home != hh.home {
                v.push(format!("person {m} lives in {} but household {h} is at {}", p.home, hh.home));
            }
        }
        if pop.relations == Relations::Known
            && !hh.members.iter().any(|&m| pop.people.get(m as usize).is_some_and(|p| p.age >= ADULT_AGE))
        {
            v.push(format!("household {h} has no adult"));
        }
    }
    for (i, &c) in seen.iter().enumerate() {
        if c != 1 {
            v.push(format!("person {i} is listed in {c} households"));
        }
    }
    if let Some(w) = world {
        let res: BTreeSet<i32> = w.residences.data.iter().copied().collect();
        let nursing = w.pois.0.iter().rev().find(|(k, _)| k == "nursing_home").map(|(_, b)| *b as i32);
        for hh in &pop.households {
            if hh.home < 0 || i64::from(hh.home) >= w.n_b {
                v.push(format!("household {}: home {} is not a building", hh.id, hh.home));
            } else if hh.kind == Kind::Communal {
                if Some(hh.home) != nursing {
                    v.push(format!("communal household {} is not at the nursing home", hh.id));
                }
            } else if hh.kind != Kind::Unknown && !res.contains(&hh.home) {
                v.push(format!("household {}: building {} is not a residence", hh.id, hh.home));
            }
        }
    }
    match pop.relations {
        Relations::Unknown => {
            if !pop.edges.is_empty() {
                v.push("relationships are marked unknown but edges are present".into());
            }
        }
        Relations::Known => relations(pop, &mut v),
    }
    v
}

fn relations(pop: &Population, v: &mut Vec<String>) {
    let n = pop.people.len() as u32;
    let age = |p: u32| i32::from(pop.people[p as usize].age);
    let hh = |p: u32| pop.people[p as usize].household;
    let mut partners = vec![0u8; n as usize];
    let mut n_parents = vec![0u8; n as usize];
    let mut guarded = vec![false; n as usize];
    let mut children: Vec<Vec<u32>> = vec![vec![]; n as usize];
    for w in pop.edges.windows(2) {
        if w[0] >= w[1] {
            v.push(format!("edges are not sorted and unique at {:?}", w[1]));
        }
    }
    for e in &pop.edges {
        if e.a >= n || e.b >= n {
            v.push(format!("{} edge {}->{} names someone who does not exist", e.rel.name(), e.a, e.b));
            continue;
        }
        if e.a == e.b {
            v.push(format!("person {} has a {} link to themself", e.a, e.rel.name()));
            continue;
        }
        if e.rel.symmetric() && e.a > e.b {
            v.push(format!("{} edge ({}, {}) is not stored low-high", e.rel.name(), e.a, e.b));
        }
        match e.rel {
            Rel::Partner => {
                if age(e.a) < 18 || age(e.b) < 18 {
                    v.push(format!("partners {} and {} are not both adults", e.a, e.b));
                }
                partners[e.a as usize] += 1;
                partners[e.b as usize] += 1;
            }
            Rel::Parent => {
                let gap = age(e.a) - age(e.b);
                if !PARENT_GAP.contains(&gap) {
                    v.push(format!("parent {} is {gap} years older than child {}", e.a, e.b));
                }
                n_parents[e.b as usize] += 1;
                children[e.a as usize].push(e.b);
            }
            Rel::Guardian => {
                if age(e.a) < 18 {
                    v.push(format!("guardian {} is a minor", e.a));
                }
                if age(e.b) >= 18 {
                    v.push(format!("{} has a guardian but is an adult", e.b));
                }
                if hh(e.a) == hh(e.b) {
                    guarded[e.b as usize] = true;
                }
            }
            Rel::Grandparent => {
                if age(e.a) - age(e.b) < GRANDPARENT_MIN_GAP {
                    v.push(format!("grandparent {} is only {} years older than {}", e.a, age(e.a) - age(e.b), e.b));
                }
            }
            Rel::Housemate => {
                if hh(e.a) != hh(e.b) {
                    v.push(format!("housemates {} and {} do not share a household", e.a, e.b));
                }
            }
            Rel::NamedAfter => {
                if !pop.edges.binary_search(&super::Edge { a: e.b, b: e.a, rel: Rel::Parent }).is_ok() {
                    v.push(format!("{} is named after {}, who is not their parent", e.a, e.b));
                }
            }
            Rel::Sibling | Rel::HalfSibling | Rel::StepSibling => {}
        }
    }
    for i in 0..n as usize {
        if partners[i] > 1 {
            v.push(format!("person {i} has {} partners", partners[i]));
        }
        if n_parents[i] > 2 {
            v.push(format!("person {i} has {} parents", n_parents[i]));
        }
        if pop.people[i].age < ADULT_AGE && !guarded[i] {
            v.push(format!("minor {i} has no adult responsible for them at home"));
        }
    }
    // parent links must not loop (checked separately from ages, which a bad import may lack)
    let mut state = vec![0u8; n as usize];
    for s in 0..n as usize {
        if state[s] != 0 {
            continue;
        }
        let mut stack = vec![(s, 0usize)];
        state[s] = 1;
        while let Some(&mut (u, ref mut k)) = stack.last_mut() {
            if *k < children[u].len() {
                let c = children[u][*k] as usize;
                *k += 1;
                match state[c] {
                    0 => {
                        state[c] = 1;
                        stack.push((c, 0));
                    }
                    1 => {
                        v.push(format!("parent links form a cycle through {c}"));
                        return;
                    }
                    _ => {}
                }
            } else {
                state[u] = 2;
                stack.pop();
            }
        }
    }
}
