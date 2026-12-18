# Phase 3, Milestone B3b.1: residents, households and names in Rust

The Rust engine now builds the people of the county before anything goes wrong: who lives where, with whom, how they are related, who is responsible for each child, and what everyone is called. It needs no Python and no snapshot. Under the behavioral-equivalence amendment it does **not** reproduce the Python generator's residents. It is judged on internal consistency, plausible households and names, determinism and speed.

Out of scope here and left for later stages: jobs, schools and care schedules (B3b.2); traits, bodies, kit, vehicles and starting positions (B3b.3); live behavior, stories and rendering.

## What is built

`zsim population --config C [--set k=v]... [-o FILE] [--describe K]` runs the B3a world stages, then `pop::generate`, then the integrity checks. It prints hashes, an aggregate summary, timings and peak RSS as JSON. `-o` writes a population file and `--describe K` adds K sample households.

| Piece | Where |
|---|---|
| Typed roster: `Person`, `Household`, `Edge { a, b, rel }`, `Relations::{Known, Unknown}` | `rust/sim-core/src/pop/mod.rs` |
| Profile (named `navarro`, every weight overridable under `population:`) | `pop/profile.rs` |
| Ages, homes, sizes, household templates, relationships | `pop/build.rs` |
| Names (traditions, family names, given names, sibling guard, namesakes) | `pop/naming.rs`, `pop/names.rs` |
| Integrity checks | `pop/check.rs` |
| Population file, logical hashes, summary, household descriptions | `pop/file.rs` |
| Name tables (embedded, about 750 KB) and their build script | `rust/sim-core/assets/names/`, `tools/phase3/names/build_name_tables.py` |
| Review sweep (maps × seeds → `summary.md`) | `tools/phase3/population_seeds.py` |
| Stream reservations | `tools/phase3/rng_streams_native.tsv` |

### Compatibility

- The B1 `Humans` columns are derived from the roster (`Population::b1_columns`): `first`, `last` (UTF-8), `age` (i16), `male`, `hh`, `home` (i32) and `hh_members`. Nothing in `generated.rs` or the B1/B2/B3a fixtures changed, and `zsim init` stage files are unchanged.
- Native data lives outside the frozen schema in the population file (`zsim-population` v1): `population.v1.person.*` (preferred names), `population.v1.household.*` (kind, home) and `population.v1.edge.*` (relationships), keyed by person ID.
- `Population::from_b1` imports an older snapshot and keeps membership and homes. It marks relationships **unknown**. It never infers kinship from a shared address, and a test holds it to that.
- Household IDs follow the shuffled residence order, as before. Person IDs are dense, household by household, oldest first. Nursing residents come last, one household record each.

### Randomness

- The population root stays `[seed, 22]`. Its children keep their identities: spawn key 0 is bodies and 1 is kit (B3b.3). This stage adds key 2 for names and reserves 3 (assignment) and 4 (care) for B3b.2. No spawn is inserted before an existing child.
- The household structure draws only from the root. Names draw only from child 2. Renaming a resident or replacing the name tables therefore changes only names and their provenance. The tests check this by structure hash and by comparing every age, sex, household, home and relationship.
- Provenance records the generator version (`b3b.1-1`), the profile name and hash, the seed, the name-table checksum, the cohort status, the overrides and the map file hashes. The `run` block holds the timings and is never part of a comparison.

## How households are made

1. **Exact age budget.** Band counts (0-4, 5-17, 18-64, 65+) are set by largest remainder, then single years within each band: flat for children, a gentle tilt toward younger working ages, and a survival curve after 65.
2. **Nursing home.** 80 residents come from the 72-96 budget when the map has the POI and enough seniors. East Navarro has none, so none are invented.
3. **Homes.** `round(ordinary / 2.8)` residence slots are taken from a shuffled copy. Apartments are separate households in one building with no implied relationship. Unused slots stay empty.
4. **Sizes** come from the 24/25/20/17/8/4/2% weights by largest remainder and are reconciled one person at a time in a seeded order. Short maps grow homes up to `max_household_size`. Impossible scenarios fail with counts and a reason.
5. **Homes with minors.** About 38% of homes, chosen in a seeded order that favours larger homes without reserving the largest. Each gets a plan: one guardian, two guardians, blended, multigenerational or grandparents raising. Some also get a young adult child. Plans are adjusted until the minors exactly fill the minor budget.
6. **Building.** The most constrained homes are built first, then adult families (partners, a parent and an adult child, adult siblings, partners with an older parent, housemates). Solos come last and take whatever ages remain, so the budget is used exactly. Children's ages are drawn first with realistic spacing, then parents fit plausible gaps, then partners and grandparents. If the budget cannot supply a plausible age, the template relaxes, for example a guardian without a parent link. It never breaks a relationship rule (`template_fallbacks` counts these: about 20 per county).

### Relationships

Stored once each: `Partner`, `Sibling`, `HalfSibling`, `StepSibling` and `Housemate` as (low, high) pairs; `Parent`, `Guardian`, `Grandparent` and `NamedAfter` as directed edges. Guardianship is separate from parentage: a step-parent or a grandparent is a guardian without being a parent. `RelIndex` gives per-person lookups without a county-wide pair matrix. Kinship may cross addresses (a fixture covers a mother and her adult son in different homes). Generation does not create cross-household kin yet, because no consumer reads it.

Household, building, kinship, trust and care are separate facts. For later consumers: `Social.base_trust` currently treats a shared household as family. Its native port should read `RelIndex`, where housemates are not kin. Rescue, separation, grief and loyalty can follow `Parent`, `Guardian`, `Partner` and `Grandparent`. The `NamedAfter` edge and `preferred` names keep namesakes apart in stories.

### Names

- **Sources** (pinned by SHA-256 in `assets/names/manifest.json`): 2020 Census first names by sex and by race and Hispanic origin, and 2020 Census last names by race and Hispanic origin. Texas SSA births by decade are **pending** (see Concerns). The tables hold 2,600 given names per sex and 9,000 surnames. A reviewed supplement (`supplement.tsv`) restores display forms the Census strips (O'Neal, De la Garza, McDonald, DeShawn), optional accents (García, Nguyễn), compound given names (María José, José Luis) and nicknames for namesakes.
- **Naming traditions** weight which names a household draws, using the six Census groups and Navarro QuickFacts shares. A household draws one, and a partner may differ (15%). The tradition is not stored on a person and nothing else reads it. Names never set occupation, skills, behavior or survival.
- **Family names** follow relationships. Partners share, keep or join names (keeping is more common in Hispanic naming). Children inherit one name, or two in Spanish order. Children of a parent who lives elsewhere may carry that parent's name. A name joined on marriage is not passed on whole. Housemates are independent draws. Display names keep Unicode and spaces and are never split on the last space. `normalize` is used only for collision checks.
- **Sibling guard.** A given name equal (normalised) to another household member's name is redrawn up to 8 times, then replaced by a deterministic alternate from the table. Deliberate namesakes (about 5% of sons, 1% of daughters with a same-sex parent at home) carry a preferred name ("Will", "Junior").

## Results

Release build, this branch, `python tools/phase3/population_seeds.py --out DIR`. Generation time excludes the map load (about 0.13 s for Navarro). Peak RSS is for the whole process, map included.

| Map | Seed | Residents | Homes | Sizes 1-7 | Median age | Female | Homes with minors | 1-guardian (female) | Full name shared | In-home dup | Violations | Gen ms | Peak MiB |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| small | 1 | 10,000 | 3,543 | 850/886/710/601/283/142/71 | 36.0 | 0.507 | 0.380 | 429 (0.70) | 0.038 | 0 | 0 | 29 | 14 |
| East Navarro | 1 | 8,922 | 3,186 | 764/797/637/542/255/127/64 | 36.0 | 0.508 | 0.380 | 409 (0.76) | 0.035 | 0 | 0 | 25 | 17 |
| Navarro | 1 | 57,200 | 20,400 | 4896/5100/4080/3468/1632/816/408 | 36.0 | 0.507 | 0.380 | 2,620 (0.75) | 0.107 | 0 | 0 | 112 | 62 |

Navarro, seeds 1, 2, 3, 4, 5, 6, 7, 8, 11 and 42 (mean [min, max]): median age 36.0; female share 0.507; homes with minors 0.380; one-guardian homes 2,594 [2,548, 2,620], 74% led by women [73, 75]; full-name sharing 10.8% [10.6, 11.2]; 0 within-home name collisions; 169 sibling-name retries [153, 190]; 0 violations; generation 145 ms [139, 151] on the review container (the pre-fix head measures the same there: 143-153 ms; the earlier 109 ms was a faster machine); peak RSS 62 MiB. Seeds 19, 73 and 211 are held out for the final B3b review.

For comparison, the Python audit found 82.4% of residents sharing a full name, three Noah Patels in one home, a male first adult in every household, and an 18% single-parent share.

Age bands and household sizes are identical across seeds by construction: the budgets are exact and only the people drawn into them vary. The median age (36.0) sits just under the 36.7 diagnostic.

Seed 1 Navarro relationship counts: 10,613 partner, 35,906 parent, 23,982 guardian, 2,103 grandparent, 18,959 sibling, 1,227 half-sibling, 254 step-sibling, 4,684 housemate and 423 namesake links. The median parent gap is 31 years (range 15-55) and the median partner gap 3 years. 6,927 homes hold more than one surname, 2,840 residents have a non-ASCII name and 449 have a compound given name.

## Tests

`cargo test --release` (CI's rust job) runs:

- `sim-core/tests/population.rs` (14 tests):
  - the small county passes every check and meets the exact age budget, female and one-guardian shares, the minor-home share, zero in-home name collisions, every household kind and correct nursing households;
  - every minor has an adult guardian at home, and every parent gap is plausible;
  - in-process determinism and seed sensitivity; an exact file round trip with Unicode names;
  - renaming and table replacement move only names;
  - the sibling guard under a deliberately degenerate table (retries and alternates fire, no collisions);
  - two unrelated households in one building; a cross-address family;
  - negative controls: invalid household reference, double membership, orphaned minor, parent cycle, implausible gap, self link, misplaced housemates, unordered symmetric edge, minor guardian;
  - a B1 import reports unknown relationships;
  - review regression: a plan with more minors than the county has is relaxed (young adult at home, second guardian, older parent) instead of dropped, so four and eight residents in one home with every minor home a grandparents plan always place everyone with the exact age bands, valid guardians and repeatable output (40 seeds each);
  - impossible scenarios fail with reasons; profile overrides apply and unknown settings fail; East Navarro invents no nursing home.
- `sim-core` unit tests: step-siblings survive either partner age order (review regression: the partner pair is canonicalised after members are ordered by age); apportionment, the age budget, name normalisation, and that the bundled tables match the manifest checksums.
- `sim-cli/tests/population.rs`: two fresh `zsim population` processes produce identical logical output and identical files apart from the run block. A different seed differs.

## Review fixes (PR 8)

1. **Step-sibling lookup.** Members are ordered oldest first, which can turn the partner pair (A, B) into (high, low). The lookup searched for (low, high) and silently dropped step-sibling links when the younger partner came first. Pairs are now canonicalised after remapping. Navarro seed 1 step-sibling links rose from 116 to 254; no other relationship count changed.
2. **Infeasible minor plan.** Reconciliation skipped grandparents plans and then dropped the last home outright, so a feasible county could fail. Plans are now relaxed in a fixed order (young adult at home, second guardian, older parent at home, then more grown children or grandchildren at home, which is always possible), and a home becomes adult-only only when it is down to a single minor, so each drop removes exactly one minor and never overshoots.

Both regressions fail on the pre-fix code.

## Deliberate design decisions

- **No Python parity.** Rust draws different people from the same seed. The B1/B2/B3a fixtures and their contracts are untouched.
- **Exact budgets over sampled totals.** Ages, sizes and minors are apportioned exactly and households are fitted to them. Totals are therefore stable across seeds, and seeds vary only who is who.
- **Role-skewed sexes are balanced.** Most single guardians are women (75% by profile), so unconstrained draws lean the other way to keep the county near the profile's female share. Partners are opposite-sex with 2% same-sex couples, and no template assumes the first adult is male.
- **Relaxing over violating.** When the age budget cannot give a plausible parent, the guardian keeps the child without a parent link.
- **Traditions are sampling weights only**, discarded after naming.

## Concerns

1. **Given names are not yet matched to birth decades.** ssa.gov refuses scripted downloads from the workspace, so `cohorts` is `pending` and every decade uses the 2020 Census frequencies of living people (a 2-year-old Bernadette, a 73-year-old Courtney). With TX.TXT from `namesbystate.zip`, run `build_name_tables.py --ssa-tx TX.TXT`. The engine code does not change.
2. The Census tables carry no accents or apostrophes. The supplement restores the common ones, but rarer names stay in plain capitals-derived form (Munoz unless listed).
3. Weights for household kinds, partner naming and namesakes are proposed game weights, not county data. They are all in the profile.
4. Full-name sharing (about 11% county-wide) is driven by common pairs such as Maria Garcia and James Smith. Birth-decade tables should lower it a little.
