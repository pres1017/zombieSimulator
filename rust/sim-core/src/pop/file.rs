//! The population file (ZSFX, schema `zsim-population` v1), logical hashes and the review summary.
//!
//! The file carries the B1-compatible `Humans` columns under `sim.H.*` (first, last, age, male,
//! hh, home, hh_members: the frozen B1 types) and the native data in a versioned section keyed
//! by person ID under `population.v1.*`. The header holds the logical provenance (generator,
//! profile, seed, name-table checksum, overrides, map hashes) and the hashes; timings and paths
//! go only in the separate `run` object, which comparisons ignore.

use std::collections::{BTreeMap, HashMap};

use serde_json::{json, Map, Value};

use super::{Edge, GenStats, Household, Kind, Person, Population, Provenance, Rel, Relations, Sex, ADULT_AGE};
use crate::error::Result;
use crate::fixture::{self, Fixture};
use crate::state::codec::{Codec, Cols, Out, Source};
use crate::{bail, Error};

pub const SCHEMA: &str = "zsim-population";
pub const VERSION: i64 = 1;

fn push_str(h: &mut Vec<u8>, s: &str) {
    h.extend_from_slice(&(s.len() as u32).to_le_bytes());
    h.extend_from_slice(s.as_bytes());
}

/// Hash of everything except names: ages, sexes, homes, households and relationships.
pub fn structure_hash(pop: &Population) -> String {
    let mut h = vec![u8::from(pop.relations == Relations::Known)];
    for p in &pop.people {
        h.extend_from_slice(&p.age.to_le_bytes());
        h.push(p.sex.idx() as u8);
        h.extend_from_slice(&p.household.to_le_bytes());
        h.extend_from_slice(&p.home.to_le_bytes());
    }
    for hh in &pop.households {
        h.extend_from_slice(&hh.home.to_le_bytes());
        h.push(hh.kind.code() as u8);
        h.extend_from_slice(&(hh.members.len() as u32).to_le_bytes());
        for m in &hh.members {
            h.extend_from_slice(&m.to_le_bytes());
        }
    }
    for e in pop.edges.iter().filter(|e| e.rel != Rel::NamedAfter) {
        h.extend_from_slice(&e.a.to_le_bytes());
        h.extend_from_slice(&e.b.to_le_bytes());
        h.push(e.rel.code() as u8);
    }
    crate::sha256::hex(&h)
}

/// Hash of the names (and deliberate namesakes) only.
pub fn names_hash(pop: &Population) -> String {
    let mut h = vec![];
    for p in &pop.people {
        push_str(&mut h, &p.given);
        push_str(&mut h, &p.family);
        push_str(&mut h, p.preferred.as_deref().unwrap_or("\u{0}"));
    }
    for e in pop.edges.iter().filter(|e| e.rel == Rel::NamedAfter) {
        h.extend_from_slice(&e.a.to_le_bytes());
        h.extend_from_slice(&e.b.to_le_bytes());
    }
    crate::sha256::hex(&h)
}

fn provenance_json(p: &Provenance) -> Value {
    json!({
        "generator": p.generator,
        "profile": p.profile,
        "profile_hash": p.profile_hash,
        "seed": p.seed,
        "name_tables": p.name_tables,
        "name_cohorts": p.name_cohorts,
        "overrides": p.overrides,
        "map_sha256": p.map_sha256,
        "renamed": p.renamed,
    })
}

/// The logical header: what two runs of the same inputs must agree on.
pub fn logical_header(pop: &Population) -> Map<String, Value> {
    let mut h = Map::new();
    h.insert("schema".into(), SCHEMA.into());
    h.insert("version".into(), VERSION.into());
    h.insert("residents".into(), pop.people.len().into());
    h.insert("households".into(), pop.households.len().into());
    h.insert("relationships".into(), (if pop.relations == Relations::Known { "known" } else { "unknown" }).into());
    h.insert("provenance".into(), provenance_json(&pop.provenance));
    h.insert("structure_sha256".into(), structure_hash(pop).into());
    h.insert("names_sha256".into(), names_hash(pop).into());
    h
}

/// Encode the population; `run` (timings, paths) is stored apart from the logical header.
pub fn encode(pop: &Population, run: Option<Value>) -> Vec<u8> {
    encode_with(pop, None, run)
}

/// Encode the population with its weekly schedule (B3b.2), when there is one.
pub fn encode_with(pop: &Population, sched: Option<&super::sched::Schedule>, run: Option<Value>) -> Vec<u8> {
    encode_full(pop, sched, None, run)
}

/// Encode the population with its weekly schedule (B3b.2) and starting cast (B3b.3), when there
/// are. A cast needs its schedule (the hospital stays are written into it).
pub fn encode_full(
    pop: &Population,
    sched: Option<&super::sched::Schedule>,
    cast: Option<&super::cast::Cast>,
    run: Option<Value>,
) -> Vec<u8> {
    encode_extended(pop, sched, cast, run, vec![], Out::default())
}

/// [`encode_full`] with more header entries and columns (a later stage's own, e.g. the B3c
/// start companion's `start.v1.*`).
pub fn encode_extended(
    pop: &Population,
    sched: Option<&super::sched::Schedule>,
    cast: Option<&super::cast::Cast>,
    run: Option<Value>,
    extra_header: Vec<(String, Value)>,
    mut out: Out,
) -> Vec<u8> {
    let (first, last, age, male, hh, home, members) = pop.b1_columns();
    String::encode(&refs(&first), &mut out, "sim.H.first");
    String::encode(&refs(&last), &mut out, "sim.H.last");
    out.put("sim.H.age".into(), age);
    out.put("sim.H.male".into(), male);
    out.put("sim.H.hh".into(), hh);
    out.put("sim.H.home".into(), home);
    <Vec<Vec<i64>>>::encode(&[&members], &mut out, "sim.H.hh_members");
    let pre: Vec<String> = pop.people.iter().map(|p| p.preferred.clone().unwrap_or_default()).collect();
    String::encode(&refs(&pre), &mut out, "population.v1.person.preferred");
    out.put(
        "population.v1.person.has_preferred".into(),
        pop.people.iter().map(|p| p.preferred.is_some()).collect::<Vec<bool>>(),
    );
    out.put("population.v1.household.kind".into(), pop.households.iter().map(|h| h.kind.code()).collect::<Vec<i8>>());
    out.put("population.v1.household.home".into(), pop.households.iter().map(|h| h.home).collect::<Vec<i32>>());
    out.put("population.v1.edge.a".into(), pop.edges.iter().map(|e| e.a as i32).collect::<Vec<i32>>());
    out.put("population.v1.edge.b".into(), pop.edges.iter().map(|e| e.b as i32).collect::<Vec<i32>>());
    out.put("population.v1.edge.rel".into(), pop.edges.iter().map(|e| e.rel.code()).collect::<Vec<i8>>());
    let mut h = logical_header(pop);
    h.insert("rel_codes".into(), Rel::ALL.iter().map(|r| Value::from(r.name())).collect::<Vec<_>>().into());
    h.insert("kind_codes".into(), Kind::ALL.iter().map(|k| Value::from(k.name())).collect::<Vec<_>>().into());
    h.insert("stats".into(), stats_json(&pop.stats));
    if let Some(sc) = sched {
        super::sched::file::put(&mut out, pop, sc);
        h.insert("schedule".into(), super::sched::file::header(sc));
    }
    if let (Some(c), Some(_)) = (cast, sched) {
        super::cast::file::put(&mut out, c);
        h.insert("cast".into(), super::cast::file::header(c));
    }
    if let Some(r) = run {
        h.insert("run".into(), r);
    }
    for (k, v) in extra_header {
        h.insert(k, v);
    }
    let mut arrays = BTreeMap::new();
    for (name, col) in &out.cols {
        arrays.insert(name.as_str(), col.as_array());
    }
    fixture::encode(&h, &arrays)
}

fn stats_json(s: &GenStats) -> Value {
    json!({
        "sibling_name_retries": s.sibling_name_retries,
        "sibling_name_alternates": s.sibling_name_alternates,
        "template_fallbacks": s.template_fallbacks,
        "age_window_fallbacks": s.age_window_fallbacks,
        "size_moves": s.size_moves,
    })
}

/// Read a population file back (exactly what [`encode`] wrote).
pub fn decode(bytes: Vec<u8>) -> Result<Population> {
    Ok(decode_with(bytes)?.0)
}

/// Read a population file and its schedule, if it has one.
pub fn decode_with(bytes: Vec<u8>) -> Result<(Population, Option<super::sched::Schedule>)> {
    let (p, s, _) = decode_full(bytes)?;
    Ok((p, s))
}

/// Read a population file with its schedule and starting cast, if it has them.
#[allow(clippy::type_complexity)]
pub fn decode_full(bytes: Vec<u8>) -> Result<(Population, Option<super::sched::Schedule>, Option<super::cast::Cast>)> {
    let fx = Fixture::parse(bytes)?;
    decode_from(&fx.header, &fx)
}

/// [`decode_full`] from a header and wherever its columns are.
#[allow(clippy::type_complexity)]
pub fn decode_from(
    header: &Value,
    src: &dyn Source,
) -> Result<(Population, Option<super::sched::Schedule>, Option<super::cast::Cast>)> {
    if header.get("schema").and_then(Value::as_str) != Some(SCHEMA) {
        bail!("not a {SCHEMA} file");
    }
    if header.get("version").and_then(Value::as_i64) != Some(VERSION) {
        bail!("{SCHEMA}: unsupported version");
    }
    let n = header.get("residents").and_then(Value::as_u64).ok_or_else(|| Error::new("no residents count"))? as usize;
    let nh =
        header.get("households").and_then(Value::as_u64).ok_or_else(|| Error::new("no households count"))? as usize;
    let mut c = Cols::new(src);
    let first = String::decode(&mut c, "sim.H.first", n)?;
    let last = String::decode(&mut c, "sim.H.last", n)?;
    let age: Vec<i16> = c.take("sim.H.age", Some(n))?;
    let male: Vec<bool> = c.take("sim.H.male", Some(n))?;
    let hh: Vec<i32> = c.take("sim.H.hh", Some(n))?;
    let home: Vec<i32> = c.take("sim.H.home", Some(n))?;
    let members = <Vec<Vec<i64>>>::decode(&mut c, "sim.H.hh_members", 1)?.pop().unwrap();
    let mut pop = Population::from_b1(&first, &last, &age, &male, &hh, &home, &members)?;
    if members.len() != nh {
        bail!("{nh} households in the header, {} in the file", members.len());
    }
    let pre = String::decode(&mut c, "population.v1.person.preferred", n)?;
    let has: Vec<bool> = c.take("population.v1.person.has_preferred", Some(n))?;
    for (p, (s, h)) in pop.people.iter_mut().zip(pre.into_iter().zip(has)) {
        p.preferred = h.then_some(s);
    }
    let kind: Vec<i8> = c.take("population.v1.household.kind", Some(nh))?;
    let hhome: Vec<i32> = c.take("population.v1.household.home", Some(nh))?;
    for (h, (k, hm)) in pop.households.iter_mut().zip(kind.into_iter().zip(hhome)) {
        h.kind = Kind::from_code(k).ok_or_else(|| Error::new(format!("household kind {k}")))?;
        h.home = hm;
    }
    let ea: Vec<i32> = c.take("population.v1.edge.a", None)?;
    let eb: Vec<i32> = c.take("population.v1.edge.b", Some(ea.len()))?;
    let er: Vec<i8> = c.take("population.v1.edge.rel", Some(ea.len()))?;
    pop.edges = ea
        .iter()
        .zip(&eb)
        .zip(&er)
        .map(|((&a, &b), &r)| {
            Ok(Edge {
                a: a as u32,
                b: b as u32,
                rel: Rel::from_code(r).ok_or_else(|| Error::new(format!("relationship code {r}")))?,
            })
        })
        .collect::<Result<_>>()?;
    pop.relations = match header.get("relationships").and_then(Value::as_str) {
        Some("known") => Relations::Known,
        _ => Relations::Unknown,
    };
    let pv = header.get("provenance").cloned().unwrap_or(Value::Null);
    let s = |k: &str| pv.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    pop.provenance = Provenance {
        generator: s("generator"),
        profile: s("profile"),
        profile_hash: s("profile_hash"),
        seed: pv.get("seed").and_then(Value::as_i64).unwrap_or(0),
        name_tables: s("name_tables"),
        name_cohorts: s("name_cohorts"),
        overrides: pv
            .get("overrides")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default(),
        map_sha256: pv
            .get("map_sha256")
            .and_then(Value::as_object)
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string())).collect())
            .unwrap_or_default(),
        renamed: pv
            .get("renamed")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x.as_u64().map(|x| x as u32)).collect())
            .unwrap_or_default(),
    };
    let st = header.get("stats").cloned().unwrap_or(Value::Null);
    let u = |k: &str| st.get(k).and_then(Value::as_u64).unwrap_or(0);
    pop.stats = GenStats {
        sibling_name_retries: u("sibling_name_retries"),
        sibling_name_alternates: u("sibling_name_alternates"),
        template_fallbacks: u("template_fallbacks"),
        age_window_fallbacks: u("age_window_fallbacks"),
        size_moves: u("size_moves"),
    };
    let sched = match header.get("schedule") {
        Some(head) => Some(super::sched::file::get(&mut c, head, n)?),
        None => None,
    };
    let cast = match header.get("cast") {
        Some(head) => Some(super::cast::file::get(&mut c, head, n)?),
        None => None,
    };
    Ok((pop, sched, cast))
}

fn refs(v: &[String]) -> Vec<&String> {
    v.iter().collect()
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0
    }
}

fn r3(x: f64) -> Value {
    json!((x * 1000.0).round() / 1000.0)
}

/// Aggregate statistics for review (no resident lists).
pub fn summary(pop: &Population) -> Value {
    let n = pop.people.len() as f64;
    let ages: Vec<f64> = pop.people.iter().map(|p| f64::from(p.age)).collect();
    let band = |lo: u16, hi: u16| pop.people.iter().filter(|p| p.age >= lo && p.age <= hi).count();
    let female = pop.people.iter().filter(|p| p.sex == Sex::Female).count();
    let ordinary: Vec<&Household> = pop.households.iter().filter(|h| !h.communal()).collect();
    let mut sizes = BTreeMap::new();
    for h in &ordinary {
        *sizes.entry(h.members.len().to_string()).or_insert(0u64) += 1;
    }
    let mut kinds = BTreeMap::new();
    for h in &pop.households {
        *kinds.entry(h.kind.name()).or_insert(0u64) += 1;
    }
    let minors_in = |h: &Household| h.members.iter().any(|&m| pop.people[m as usize].age < ADULT_AGE);
    let with_minors = ordinary.iter().filter(|h| minors_in(h)).count();
    // guardians per minor-home
    let mut guardians_of: HashMap<u32, Vec<u32>> = HashMap::new();
    for e in pop.edges.iter().filter(|e| e.rel == Rel::Guardian) {
        let g = guardians_of.entry(pop.people[e.b as usize].household).or_default();
        if !g.contains(&e.a) {
            g.push(e.a);
        }
    }
    let one_guardian: Vec<u32> =
        guardians_of.iter().filter(|(_, g)| g.len() == 1).map(|(_, g)| g[0]).collect::<Vec<_>>();
    let one_guardian_female = one_guardian.iter().filter(|&&g| pop.people[g as usize].sex == Sex::Female).count();
    // names
    let mut full: HashMap<String, u32> = HashMap::new();
    for p in &pop.people {
        *full.entry(super::names::normalize(&p.full_name())).or_insert(0) += 1;
    }
    let shared = pop.people.iter().filter(|p| full[&super::names::normalize(&p.full_name())] > 1).count();
    let mut within = 0usize;
    let mut within_sib = 0usize;
    let namesakes: Vec<(u32, u32)> =
        pop.edges.iter().filter(|e| e.rel == Rel::NamedAfter).map(|e| (e.a, e.b)).collect();
    let sib: Vec<(u32, u32)> = pop
        .edges
        .iter()
        .filter(|e| matches!(e.rel, Rel::Sibling | Rel::HalfSibling | Rel::StepSibling))
        .map(|e| (e.a, e.b))
        .collect();
    for h in &pop.households {
        let m = &h.members;
        for i in 0..m.len() {
            for j in i + 1..m.len() {
                let (a, b) = (&pop.people[m[i] as usize], &pop.people[m[j] as usize]);
                if super::names::normalize(&a.given) == super::names::normalize(&b.given)
                    && !namesakes.contains(&(a.id, b.id))
                    && !namesakes.contains(&(b.id, a.id))
                {
                    within += 1;
                    if sib.contains(&(a.id.min(b.id), a.id.max(b.id))) {
                        within_sib += 1;
                    }
                }
            }
        }
    }
    let mixed_surname = ordinary
        .iter()
        .filter(|h| {
            let f = &pop.people[h.members[0] as usize].family;
            h.members.iter().any(|&m| &pop.people[m as usize].family != f)
        })
        .count();
    let distinct =
        |f: &dyn Fn(&Person) -> String| pop.people.iter().map(f).collect::<std::collections::HashSet<_>>().len();
    let non_ascii = pop.people.iter().filter(|p| !p.full_name().is_ascii()).count();
    let compound_given = pop.people.iter().filter(|p| p.given.contains(' ')).count();
    let two_family = pop.people.iter().filter(|p| p.family.contains(' ') || p.family.contains('-')).count();
    let mut rel_counts = BTreeMap::new();
    for e in &pop.edges {
        *rel_counts.entry(e.rel.name()).or_insert(0u64) += 1;
    }
    let gaps = |r: Rel| -> Vec<f64> {
        pop.edges
            .iter()
            .filter(|e| e.rel == r)
            .map(|e| f64::from(pop.people[e.a as usize].age) - f64::from(pop.people[e.b as usize].age))
            .collect()
    };
    let parent_gaps = gaps(Rel::Parent);
    let partner_gaps: Vec<f64> = gaps(Rel::Partner).into_iter().map(f64::abs).collect();
    let ord_people: usize = ordinary.iter().map(|h| h.members.len()).sum();
    json!({
        "residents": pop.people.len(),
        "households": pop.households.len(),
        "ordinary_households": ordinary.len(),
        "communal_residents": pop.households.len() - ordinary.len(),
        "mean_household_size": r3(ord_people as f64 / ordinary.len().max(1) as f64),
        "household_sizes": sizes,
        "kinds": kinds,
        "age_bands": {"0-4": band(0, 4), "5-17": band(5, 17), "18-64": band(18, 64), "65+": band(65, 200)},
        "median_age": median(ages.clone()),
        "female_share": r3(female as f64 / n),
        "homes_with_minors_share": r3(with_minors as f64 / ordinary.len().max(1) as f64),
        "adult_only_homes": ordinary.len() - with_minors,
        "one_guardian_homes": one_guardian.len(),
        "one_guardian_female_share": r3(one_guardian_female as f64 / one_guardian.len().max(1) as f64),
        "relationships": rel_counts,
        "parent_gap_median": median(parent_gaps.clone()),
        "parent_gap_range": [parent_gaps.iter().cloned().fold(f64::INFINITY, f64::min), parent_gaps.iter().cloned().fold(f64::NEG_INFINITY, f64::max)],
        "partner_gap_median": median(partner_gaps),
        "names": {
            "full_name_shared_share": r3(shared as f64 / n),
            "within_home_collisions": within,
            "within_home_sibling_collisions": within_sib,
            "namesakes": namesakes.len(),
            "distinct_given": distinct(&|p| p.given.clone()),
            "distinct_family": distinct(&|p| p.family.clone()),
            "non_ascii_names": non_ascii,
            "compound_given": compound_given,
            "two_part_family": two_family,
            "mixed_surname_homes": mixed_surname,
        },
        "generation": stats_json(&pop.stats),
    })
}

/// One household, readable: who lives there and how they are related.
pub fn describe(pop: &Population, h: u32) -> String {
    let hh = &pop.households[h as usize];
    let mut s = format!("Household {} ({}, building {}):\n", hh.id, hh.kind.name(), hh.home);
    let idx = super::RelIndex::new(pop);
    for &m in &hh.members {
        let p = &pop.people[m as usize];
        let sex = if p.sex == Sex::Female { "F" } else { "M" };
        let pref = p.preferred.as_ref().map(|x| format!(" (\"{x}\")")).unwrap_or_default();
        let mut rels: Vec<String> = vec![];
        for &(o, r, out) in idx.of(m) {
            let who = pop.people[o as usize].given.clone();
            let label = match (r, out) {
                (Rel::Parent, true) => format!("parent of {who}"),
                (Rel::Parent, false) => format!("child of {who}"),
                (Rel::Guardian, true) => continue,
                (Rel::Guardian, false) => {
                    if idx.between(o, m).contains(&Rel::Parent) {
                        continue;
                    }
                    format!("cared for by {who}")
                }
                (Rel::Grandparent, true) => format!("grandparent of {who}"),
                (Rel::Grandparent, false) => format!("grandchild of {who}"),
                (Rel::NamedAfter, true) => format!("named after {who}"),
                (Rel::NamedAfter, false) => continue,
                (r, _) => format!("{} of {who}", r.name().replace('_', " ")),
            };
            if pop.people[o as usize].household != hh.id {
                rels.push(format!("{label} (lives elsewhere)"));
            } else {
                rels.push(label);
            }
        }
        s.push_str(&format!(
            "  {} {}{pref}, {} {sex}: {}\n",
            p.given,
            p.family,
            p.age,
            if rels.is_empty() { "-".into() } else { rels.join("; ") }
        ));
    }
    s
}
