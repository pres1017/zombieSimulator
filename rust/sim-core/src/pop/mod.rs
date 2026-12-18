//! Milestone B3b.1: the people of the county before anything goes wrong.
//!
//! [`generate`] builds a typed roster ([`Population`]): residents with stable dense IDs, the
//! households they live in, explicit family, guardianship, partnership and housemate
//! relationships, and names. The B1 `Humans` columns (first, last, age, male, hh, home,
//! hh_members) are derived from the roster ([`Population::b1_columns`]); everything else lives
//! in a versioned population section keyed by person ID ([`file`]).
//!
//! Randomness: the population root stream is `[seed, 22]`. Its existing children keep their
//! identities (spawn key 0 = bodies, 1 = kit; B3b.3). This module draws the household
//! structure from the root and the names from child 2, so names and name tables can change
//! without moving anyone's age, home or relationships. Children 3 (assignment) and 4 (care)
//! belong to the weekly schedules ([`sched`], B3b.2). See `tools/phase3/rng_streams_native.tsv`.
//!
//! Household ID, building ID, kinship, trust and care are separate facts: two households can
//! share a building with no relationship between them, and kinship can cross addresses.

pub mod build;
pub mod cast;
pub mod check;
pub mod file;
pub mod names;
pub mod naming;
pub mod profile;
pub mod sched;

use std::collections::BTreeMap;

pub use names::{NameTables, Sex};
pub use profile::Profile;

use crate::error::Result;
use crate::rng::{Generator, SeedSequence};
use crate::state::generated::World;

/// Bumped whenever the same inputs would give different people.
pub const GENERATOR_VERSION: &str = "b3b.1-1";

/// Child spawn keys of the `[seed, 22]` population root.
pub const STREAM_BODIES: u64 = 0;
pub const STREAM_KIT: u64 = 1;
pub const STREAM_NAMES: u64 = 2;
pub const STREAM_ASSIGN: u64 = 3; // jobs and schools (B3b.2)
pub const STREAM_CARE: u64 = 4; // care repair order (B3b.2)

pub const ADULT_AGE: u16 = 18;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub id: u32,
    pub age: u16,
    pub sex: Sex,
    pub household: u32,
    pub home: i32,
    /// full given name(s), e.g. "María José"; never split
    pub given: String,
    /// full family name(s), e.g. "García López"; never split on the last space
    pub family: String,
    /// what people call them when it differs from `given` (namesakes, nicknames)
    pub preferred: Option<String>,
}

impl Person {
    pub fn is_minor(&self) -> bool {
        self.age < ADULT_AGE
    }

    /// How a story names them.
    pub fn display(&self) -> String {
        format!("{} {}", self.preferred.as_deref().unwrap_or(&self.given), self.family)
    }

    pub fn full_name(&self) -> String {
        format!("{} {}", self.given, self.family)
    }
}

/// What kind of home a household is (a description for review and stories; the relationships
/// are the facts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Solo,
    Partners,
    /// partners with adult children or an older parent, adult siblings, parent and adult child
    AdultFamily,
    Housemates,
    OneGuardian,
    TwoGuardians,
    /// a guardian who is not a parent of every child
    Blended,
    /// children with parents and a grandparent at home
    Multigenerational,
    /// grandparents raising grandchildren
    Grandparents,
    /// nursing-home residents: one household record each, as before
    Communal,
    /// imported from an older snapshot: membership known, relationships not
    Unknown,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Solo => "solo",
            Kind::Partners => "partners",
            Kind::AdultFamily => "adult_family",
            Kind::Housemates => "housemates",
            Kind::OneGuardian => "one_guardian",
            Kind::TwoGuardians => "two_guardians",
            Kind::Blended => "blended",
            Kind::Multigenerational => "multigenerational",
            Kind::Grandparents => "grandparents",
            Kind::Communal => "communal",
            Kind::Unknown => "unknown",
        }
    }

    pub const ALL: [Kind; 11] = [
        Kind::Solo,
        Kind::Partners,
        Kind::AdultFamily,
        Kind::Housemates,
        Kind::OneGuardian,
        Kind::TwoGuardians,
        Kind::Blended,
        Kind::Multigenerational,
        Kind::Grandparents,
        Kind::Communal,
        Kind::Unknown,
    ];

    pub fn code(self) -> i8 {
        Kind::ALL.iter().position(|&k| k == self).unwrap() as i8
    }

    pub fn from_code(c: i8) -> Option<Kind> {
        Kind::ALL.get(usize::try_from(c).ok()?).copied()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Household {
    pub id: u32,
    /// building ID; apartments are distinct households in the same building
    pub home: i32,
    pub kind: Kind,
    /// members, guardians and older generations first
    pub members: Vec<u32>,
}

impl Household {
    pub fn communal(&self) -> bool {
        self.kind == Kind::Communal
    }
}

/// How two people are related. Symmetric kinds are stored once as (low id, high id);
/// directed kinds as (from, to).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rel {
    /// symmetric: partners (married or not)
    Partner,
    /// directed: biological or adoptive parent -> child
    Parent,
    /// directed: adult responsible for a minor at creation (parents included; need not be a parent)
    Guardian,
    /// directed: grandparent -> grandchild
    Grandparent,
    /// symmetric: share both parents
    Sibling,
    /// symmetric: share one parent
    HalfSibling,
    /// symmetric: their parents are partners, no shared parent
    StepSibling,
    /// symmetric: share a home, not family
    Housemate,
    /// directed: child -> the parent they are deliberately named after
    NamedAfter,
}

impl Rel {
    pub const ALL: [Rel; 9] = [
        Rel::Partner,
        Rel::Parent,
        Rel::Guardian,
        Rel::Grandparent,
        Rel::Sibling,
        Rel::HalfSibling,
        Rel::StepSibling,
        Rel::Housemate,
        Rel::NamedAfter,
    ];

    pub fn symmetric(self) -> bool {
        matches!(self, Rel::Partner | Rel::Sibling | Rel::HalfSibling | Rel::StepSibling | Rel::Housemate)
    }

    /// Family ties (not housemates, not naming).
    pub fn kin(self) -> bool {
        !matches!(self, Rel::Housemate | Rel::NamedAfter | Rel::Guardian)
    }

    pub fn name(self) -> &'static str {
        match self {
            Rel::Partner => "partner",
            Rel::Parent => "parent",
            Rel::Guardian => "guardian",
            Rel::Grandparent => "grandparent",
            Rel::Sibling => "sibling",
            Rel::HalfSibling => "half_sibling",
            Rel::StepSibling => "step_sibling",
            Rel::Housemate => "housemate",
            Rel::NamedAfter => "named_after",
        }
    }

    pub fn code(self) -> i8 {
        Rel::ALL.iter().position(|&k| k == self).unwrap() as i8
    }

    pub fn from_code(c: i8) -> Option<Rel> {
        Rel::ALL.get(usize::try_from(c).ok()?).copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Edge {
    pub a: u32,
    pub b: u32,
    pub rel: Rel,
}

impl Edge {
    /// The stored form: symmetric kinds ordered (low, high).
    pub fn new(a: u32, b: u32, rel: Rel) -> Edge {
        if rel.symmetric() && b < a {
            Edge { a: b, b: a, rel }
        } else {
            Edge { a, b, rel }
        }
    }
}

/// Whether relationships are recorded. An older snapshot knows who lives together, not how
/// they are related; it must say so rather than guess family from a shared address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relations {
    Known,
    Unknown,
}

/// Where a population came from, for logical comparisons (no wall time, no file paths).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Provenance {
    pub generator: String,
    pub profile: String,
    pub profile_hash: String,
    pub seed: i64,
    pub name_tables: String,
    pub name_cohorts: String,
    pub overrides: Vec<String>,
    pub map_sha256: BTreeMap<String, String>,
    /// people renamed after generation (presentation edits)
    pub renamed: Vec<u32>,
}

/// Counters from generation, for the review report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GenStats {
    pub sibling_name_retries: u64,
    pub sibling_name_alternates: u64,
    pub template_fallbacks: u64,
    pub age_window_fallbacks: u64,
    pub size_moves: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Population {
    pub people: Vec<Person>,
    pub households: Vec<Household>,
    /// sorted, unique
    pub edges: Vec<Edge>,
    pub relations: Relations,
    pub provenance: Provenance,
    pub stats: GenStats,
}

impl Population {
    pub fn n(&self) -> usize {
        self.people.len()
    }

    /// All relationships that involve `p`, as (other, rel, outgoing). Linear in edges; build a
    /// [`RelIndex`] for repeated lookups.
    pub fn relations_of(&self, p: u32) -> Vec<(u32, Rel, bool)> {
        self.edges
            .iter()
            .filter_map(|e| {
                if e.a == p {
                    Some((e.b, e.rel, true))
                } else if e.b == p {
                    Some((e.a, e.rel, e.rel.symmetric()))
                } else {
                    None
                }
            })
            .collect()
    }

    /// Change a resident's name. Names are presentation: nothing else moves.
    pub fn rename(&mut self, id: u32, given: &str, family: &str, preferred: Option<&str>) {
        let p = &mut self.people[id as usize];
        p.given = given.to_string();
        p.family = family.to_string();
        p.preferred = preferred.map(str::to_string);
        if let Err(i) = self.provenance.renamed.binary_search(&id) {
            self.provenance.renamed.insert(i, id);
        }
    }

    /// The B1 `Humans` columns this roster defines: (first, last, age, male, hh, home, hh_members).
    #[allow(clippy::type_complexity)]
    pub fn b1_columns(&self) -> (Vec<String>, Vec<String>, Vec<i16>, Vec<bool>, Vec<i32>, Vec<i32>, Vec<Vec<i64>>) {
        let p = &self.people;
        (
            p.iter().map(|x| x.given.clone()).collect(),
            p.iter().map(|x| x.family.clone()).collect(),
            p.iter().map(|x| x.age as i16).collect(),
            p.iter().map(|x| x.sex == Sex::Male).collect(),
            p.iter().map(|x| x.household as i32).collect(),
            p.iter().map(|x| x.home).collect(),
            self.households.iter().map(|h| h.members.iter().map(|&m| i64::from(m)).collect()).collect(),
        )
    }

    /// A roster from B1 columns (an older snapshot). Membership and homes are kept; kinship is
    /// reported unknown, never inferred from a shared address.
    pub fn from_b1(
        first: &[String],
        last: &[String],
        age: &[i16],
        male: &[bool],
        hh: &[i32],
        home: &[i32],
        hh_members: &[Vec<i64>],
    ) -> Result<Population> {
        let n = first.len();
        if [last.len(), age.len(), male.len(), hh.len(), home.len()].iter().any(|&l| l != n) {
            crate::bail!("from_b1: column lengths differ");
        }
        let people = (0..n)
            .map(|i| {
                Ok(Person {
                    id: i as u32,
                    age: u16::try_from(age[i]).map_err(|_| crate::Error::new(format!("person {i}: age {}", age[i])))?,
                    sex: if male[i] { Sex::Male } else { Sex::Female },
                    household: u32::try_from(hh[i])
                        .map_err(|_| crate::Error::new(format!("person {i}: household {}", hh[i])))?,
                    home: home[i],
                    given: first[i].clone(),
                    family: last[i].clone(),
                    preferred: None,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let households = hh_members
            .iter()
            .enumerate()
            .map(|(h, m)| Household {
                id: h as u32,
                home: m.first().map_or(-1, |&p| home.get(p as usize).copied().unwrap_or(-1)),
                kind: Kind::Unknown,
                members: m.iter().map(|&p| p as u32).collect(),
            })
            .collect();
        Ok(Population {
            people,
            households,
            edges: vec![],
            relations: Relations::Unknown,
            provenance: Provenance { generator: "b1-import".into(), ..Default::default() },
            stats: GenStats::default(),
        })
    }
}

/// Per-person adjacency over the edges, for repeated lookups (no county-wide pair matrix).
pub struct RelIndex {
    start: Vec<usize>,
    items: Vec<(u32, Rel, bool)>,
}

impl RelIndex {
    pub fn new(pop: &Population) -> RelIndex {
        let n = pop.n();
        let mut deg = vec![0usize; n + 1];
        for e in &pop.edges {
            deg[e.a as usize] += 1;
            deg[e.b as usize] += 1;
        }
        let mut start = vec![0usize; n + 1];
        for i in 0..n {
            start[i + 1] = start[i] + deg[i];
        }
        let mut fill = start.clone();
        let mut items = vec![(0u32, Rel::Partner, false); start[n]];
        for e in &pop.edges {
            items[fill[e.a as usize]] = (e.b, e.rel, true);
            fill[e.a as usize] += 1;
            items[fill[e.b as usize]] = (e.a, e.rel, e.rel.symmetric());
            fill[e.b as usize] += 1;
        }
        RelIndex { start, items }
    }

    /// (other, rel, outgoing): outgoing is true for p -> other in a directed kind.
    pub fn of(&self, p: u32) -> &[(u32, Rel, bool)] {
        &self.items[self.start[p as usize]..self.start[p as usize + 1]]
    }

    /// How `a` relates to `b` ("parent" means a is b's parent).
    pub fn between(&self, a: u32, b: u32) -> Vec<Rel> {
        self.of(a).iter().filter(|(o, _, out)| *o == b && *out).map(|(_, r, _)| *r).collect()
    }
}

/// The population for a built world: `seed` is run.seed, `population` the requested total.
pub fn generate(
    world: &World,
    profile: &Profile,
    tables: &NameTables,
    seed: i64,
    population: i64,
) -> Result<Population> {
    if seed < 0 {
        crate::bail!("run.seed {seed} is negative");
    }
    let mut root = Generator::new(&[seed as u64, 22]);
    let (mut pop, absent) = build::households(world, profile, &mut root, population)?;
    let mut names = Generator::from_seed_seq(SeedSequence::with_spawn_key(&[seed as u64, 22], &[STREAM_NAMES], 0));
    naming::name_all(&mut pop, &absent, profile, tables, &mut names)?;
    pop.provenance = Provenance {
        generator: GENERATOR_VERSION.into(),
        profile: profile.name.clone(),
        profile_hash: profile.hash(),
        seed,
        name_tables: tables.checksum.clone(),
        name_cohorts: tables.cohorts.clone(),
        ..Default::default()
    };
    Ok(pop)
}
