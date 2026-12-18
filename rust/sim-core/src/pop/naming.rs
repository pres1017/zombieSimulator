//! Names for a built roster, drawn on the names stream (child 2 of `[seed, 22]`).
//!
//! Family names follow the relationships: partners keep, share or join names; children inherit
//! one or two family names from the parents they live with (or from a parent who lives
//! elsewhere); siblings with the same parents share one result; housemates are unrelated
//! draws. Given names fit the birth decade, sex and the household's naming tradition, and are
//! never accidentally repeated inside a home: a bounded retry, then a deterministic alternate.
//! Deliberate namesakes are recorded (`Rel::NamedAfter`) and carry a preferred name.
//!
//! Nothing here changes an age, a home or a relationship other than adding `NamedAfter`.

use std::collections::BTreeMap;

use super::names::{normalize, pick_cum, NameTables, Sex, HISPANIC, N_TRAD};
use super::profile::Profile;
use super::{Edge, Kind, Population, Rel, RelIndex};
use crate::error::Result;
use crate::rng::Generator;

const RETRIES: u32 = 8;

#[derive(Clone, Default)]
struct Fam {
    trad: usize,
    /// family-name parts in inheritance order ("García", "López"); display joins them
    parts: Vec<String>,
    /// joined with a hyphen (a name taken on marriage) instead of a space
    hyphen: bool,
}

impl Fam {
    fn display(&self) -> String {
        self.parts.join(if self.hyphen { "-" } else { " " })
    }
}

fn draw_trad(g: &mut Generator, shares: &[f64; N_TRAD]) -> usize {
    let mut t = 0.0;
    let c: Vec<f64> = shares
        .iter()
        .map(|x| {
            t += x;
            t
        })
        .collect();
    pick_cum(g, &c).unwrap_or(0)
}

fn fresh(g: &mut Generator, tables: &NameTables, trad: usize) -> Vec<String> {
    let base = tables.draw_surname(g, trad);
    vec![tables.spell(g, &base, trad)]
}

pub fn name_all(
    pop: &mut Population,
    absent: &[u8],
    prof: &Profile,
    tables: &NameTables,
    g: &mut Generator,
) -> Result<()> {
    let idx = RelIndex::new(pop);
    let mut new_edges = vec![];
    for hi in 0..pop.households.len() {
        let members = pop.households[hi].members.clone();
        let kind = pop.households[hi].kind;
        let pos = |p: u32| members.iter().position(|&m| m == p);
        let mut fam: Vec<Option<Fam>> = vec![None; members.len()];
        let mut by_parents: BTreeMap<(Vec<usize>, u8), Fam> = BTreeMap::new();
        let mut sib_group: Option<Fam> = None;
        let home_trad = draw_trad(g, &prof.naming_shares);
        for (k, &m) in members.iter().enumerate() {
            let rel = idx.of(m);
            let mut parents: Vec<usize> = rel
                .iter()
                .filter(|(_, r, out)| *r == Rel::Parent && !*out)
                .filter_map(|(o, _, _)| pos(*o))
                .filter(|&j| fam[j].is_some())
                .collect();
            parents.sort();
            let grands: Vec<usize> = rel
                .iter()
                .filter(|(_, r, out)| *r == Rel::Grandparent && !*out)
                .filter_map(|(o, _, _)| pos(*o))
                .filter(|&j| fam[j].is_some())
                .collect();
            let partner: Option<usize> = rel
                .iter()
                .filter(|(_, r, _)| *r == Rel::Partner)
                .filter_map(|(o, _, _)| pos(*o))
                .find(|&j| fam[j].is_some());
            let sibling_named =
                rel.iter().any(|(o, r, _)| *r == Rel::Sibling && pos(*o).is_some_and(|j| fam[j].is_some()));
            let a = absent[m as usize];
            let f = if !parents.is_empty() {
                let key = (parents.clone(), a);
                if let Some(f) = by_parents.get(&key) {
                    f.clone()
                } else {
                    let f = child_name(g, tables, pop, &members, &fam, &parents, a);
                    by_parents.insert(key, f.clone());
                    f
                }
            } else if !grands.is_empty() && kind == Kind::Grandparents {
                let key = (vec![usize::MAX], a);
                if let Some(f) = by_parents.get(&key) {
                    f.clone()
                } else {
                    let gp = fam[grands[0]].clone().unwrap();
                    let f = if g.random() < 0.55 {
                        Fam { trad: gp.trad, parts: vec![gp.parts[0].clone()], hyphen: false }
                    } else {
                        Fam { trad: gp.trad, parts: fresh(g, tables, gp.trad), hyphen: false }
                    };
                    by_parents.insert(key, f.clone());
                    f
                }
            } else if sibling_named && sib_group.is_some() {
                let s = sib_group.clone().unwrap();
                if g.random() < 0.85 {
                    s
                } else {
                    Fam { trad: s.trad, parts: fresh(g, tables, s.trad), hyphen: false }
                }
            } else if let Some(pj) = partner {
                let pf = fam[pj].clone().unwrap();
                let trad =
                    if g.random() < prof.mixed_partner_share { draw_trad(g, &prof.naming_shares) } else { pf.trad };
                let own = Fam { trad, parts: fresh(g, tables, trad), hyphen: false };
                let (sa, sb) = (pop.people[members[pj] as usize].sex, pop.people[m as usize].sex);
                let hisp = trad == HISPANIC || pf.trad == HISPANIC;
                let (p_keep, p_join) = if hisp { (0.45, 0.10) } else { (0.18, 0.07) };
                let r = g.random();
                // who takes the other's name when they share: in opposite-sex couples usually
                // the woman; in same-sex couples either
                let b_takes = match (sa, sb) {
                    (Sex::Male, Sex::Female) => g.random() < 0.95,
                    (Sex::Female, Sex::Male) => g.random() < 0.05,
                    _ => g.random() < 0.5,
                };
                if r < p_keep {
                    own
                } else if r < p_keep + p_join {
                    let (taker, giver) = if b_takes { (own.clone(), pf.clone()) } else { (pf.clone(), own.clone()) };
                    let joined = Fam {
                        trad: taker.trad,
                        parts: vec![taker.parts[0].clone(), giver.parts[0].clone()],
                        hyphen: true,
                    };
                    if b_takes {
                        joined
                    } else {
                        fam[pj] = Some(joined);
                        own
                    }
                } else if b_takes {
                    Fam { trad, parts: pf.parts.clone(), hyphen: pf.hyphen }
                } else {
                    fam[pj] = Some(Fam { trad: pf.trad, parts: own.parts.clone(), hyphen: false });
                    own
                }
            } else {
                let trad = if k == 0 { home_trad } else { draw_trad(g, &prof.naming_shares) };
                Fam { trad, parts: fresh(g, tables, trad), hyphen: false }
            };
            if kind == Kind::AdultFamily && parents.is_empty() && partner.is_none() && sib_group.is_none() {
                sib_group = Some(f.clone());
            }
            fam[k] = Some(f);
        }

        // given names, oldest first
        let mut taken: Vec<String> = vec![];
        for (k, &m) in members.iter().enumerate() {
            let p = &pop.people[m as usize];
            let (sex, age) = (p.sex, p.age);
            let f = fam[k].clone().unwrap();
            let birth = prof.reference_year - i32::from(age);
            let same_sex_parent = idx
                .of(m)
                .iter()
                .filter(|(o, r, out)| *r == Rel::Parent && !*out && pop.people[*o as usize].sex == sex)
                .map(|(o, _, _)| *o)
                .filter(|o| pos(*o).is_some_and(|j| j < k))
                .min();
            let namesake_p = if sex == Sex::Male { 0.05 } else { 0.01 };
            let mut chosen: Option<(String, Option<String>)> = None;
            if let Some(par) = same_sex_parent {
                let pg = pop.people[par as usize].given.clone();
                let already = members[..k]
                    .iter()
                    .any(|&o| o != par && normalize(&pop.people[o as usize].given) == normalize(&pg));
                if g.random() < namesake_p && !already {
                    let pref = tables
                        .nickname(&pg)
                        .map(str::to_string)
                        .or_else(|| (sex == Sex::Male).then(|| "Junior".to_string()));
                    if let Some(pref) = pref {
                        new_edges.push(Edge::new(m, par, Rel::NamedAfter));
                        chosen = Some((pg, Some(pref)));
                    }
                }
            }
            let (given, preferred) = match chosen {
                Some(c) => c,
                None => {
                    let mut i = tables.draw_given_idx(g, sex, birth, f.trad);
                    let mut name = given_form(g, tables, sex, f.trad, i);
                    let mut tries = 0;
                    while taken.contains(&normalize(&name)) && tries < RETRIES {
                        pop.stats.sibling_name_retries += 1;
                        i = tables.draw_given_idx(g, sex, birth, f.trad);
                        name = given_form(g, tables, sex, f.trad, i);
                        tries += 1;
                    }
                    if taken.contains(&normalize(&name)) {
                        pop.stats.sibling_name_alternates += 1;
                        let start = i;
                        loop {
                            i = tables.next_given_idx(sex, birth, f.trad, i);
                            name = tables.given_name(sex, i).to_string();
                            if !taken.contains(&normalize(&name)) || i == start {
                                break;
                            }
                        }
                    }
                    (name, None)
                }
            };
            taken.push(normalize(&given));
            let p = &mut pop.people[m as usize];
            p.given = given;
            p.family = f.display();
            p.preferred = preferred;
        }
    }
    if !new_edges.is_empty() {
        pop.edges.extend(new_edges);
        pop.edges.sort();
        pop.edges.dedup();
    }
    Ok(())
}

/// The given name at index `i`, perhaps as a compound or with its accents for this tradition.
fn given_form(g: &mut Generator, tables: &NameTables, sex: Sex, trad: usize, i: usize) -> String {
    let base = tables.given_name(sex, i);
    let name = match tables.compounds(trad, sex, base) {
        Some(list) if g.random() < 0.3 => {
            let c: Vec<f64> = list
                .iter()
                .scan(0.0, |t, (_, w)| {
                    *t += w;
                    Some(*t)
                })
                .collect();
            list[pick_cum(g, &c).unwrap_or(0)].0.clone()
        }
        _ => base.to_string(),
    };
    tables.spell(g, &name, trad)
}

/// The family name a child takes from the parents at home (`parents`, local indices) and,
/// with marker `a`, a parent who lives elsewhere.
#[allow(clippy::too_many_arguments)]
fn child_name(
    g: &mut Generator,
    tables: &NameTables,
    pop: &Population,
    members: &[u32],
    fam: &[Option<Fam>],
    parents: &[usize],
    a: u8,
) -> Fam {
    // a name joined on marriage is not passed on whole: with both parents at home the
    // child's line is the partner's name it was joined to, otherwise the parent's birth name
    let two = parents.len() == 2;
    let pf: Vec<Fam> = parents
        .iter()
        .map(|&j| {
            let f = fam[j].clone().unwrap();
            if f.hyphen {
                Fam { trad: f.trad, parts: vec![f.parts[usize::from(two)].clone()], hyphen: false }
            } else {
                f
            }
        })
        .collect();
    let trad = pf[(g.interval(pf.len() as u64 - 1)) as usize].trad;
    if pf.len() == 2 {
        if pf[0].parts == pf[1].parts {
            return Fam { trad, parts: pf[0].parts.clone(), hyphen: pf[0].hyphen };
        }
        let sexes: Vec<Sex> = parents.iter().map(|&j| pop.people[members[j] as usize].sex).collect();
        // first: the father's line in opposite-sex couples (custom, not a rule), else either
        let first = match (sexes[0], sexes[1]) {
            (Sex::Male, Sex::Female) => usize::from(g.random() >= 0.8),
            (Sex::Female, Sex::Male) => usize::from(g.random() < 0.8),
            _ => g.interval(1) as usize,
        };
        let hisp = pf.iter().any(|f| f.trad == HISPANIC);
        if hisp && g.random() < 0.4 {
            return Fam {
                trad,
                parts: vec![pf[first].parts[0].clone(), pf[1 - first].parts[0].clone()],
                hyphen: false,
            };
        }
        return Fam { trad, parts: pf[first].parts.clone(), hyphen: pf[first].hyphen };
    }
    let p = &pf[0];
    if a == 0 || g.random() < 0.6 {
        Fam { trad, parts: p.parts.clone(), hyphen: p.hyphen }
    } else {
        Fam { trad, parts: fresh(g, tables, trad), hyphen: false }
    }
}
