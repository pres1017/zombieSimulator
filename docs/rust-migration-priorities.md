# Rust migration: engineering priorities

**Status: active.** Set by Preston on 18 December 2026. This page supersedes every earlier
requirement for exact Python-to-Rust parity, including the bit-exact contracts of milestones
A through B3a and the behavioral-equivalence amendment of 17 December 2026
([engine-phase3-b3a.md](engine-phase3-b3a.md), "What the amendment changes"). It applies now
to all remaining work, PR 14 (C3) included, and to every later milestone.

Completed milestones are not rewritten. Their docs stay as the record of what was built and
under which rules. Existing fixtures, comparators and tests stay where they give real
regression coverage.

## Goal

Build a better zombie simulation engine. Python is a working prototype, a behavioral
reference and a source of design knowledge. It is not a specification.

## 1. Priority order

When priorities conflict, the higher one wins.

1. Narrative coherence and believable causality.
2. Correctness and deterministic native Rust replay.
3. Performance, scalability and memory efficiency.
4. Maintainability and extensibility.
5. Preservation of valuable Python mechanics.
6. Exact Python parity, only where trivial or independently justified.

## 2. Python parity is optional

Permitted differences: floating-point rounding and math implementations; RNG consumption
order and distribution implementations; dict, set and iteration order; tie-breaks between
equally valid outcomes; individual trajectories, decisions, deaths, infections and
relationships; event timing and order where causality holds; aggregate outcomes and survival
curves within believable bounds; data structures, algorithms and architecture; fixes to
implausible Python behavior. Do not reproduce Python quirks because they exist.

## 3. Parity-work budget

At most about 10% of a milestone's effort goes to Python discrepancies. This is a ceiling,
not a target. For each discrepancy: decide whether it shows a real correctness, design or
narrative problem; if so, fix the underlying problem; if not, note it briefly and move on.
Stop as soon as it is understood to be harmless.

Do not: chase ULP differences; reimplement NumPy, SciPy or CPython internals for parity;
reproduce Python's RNG draw sequence; change the Python reference harness only to
manufacture matches; rerun expensive scenarios only to remove harmless differences; treat a
nonidentical Python comparison as a failed milestone. Harmless existing compatibility code
may stay. No unrelated cleanup campaigns.

## 4. Native Rust determinism is mandatory

For the same supported environment, engine version, assets, config and seed:

- repeated Rust runs give identical logical outcomes;
- save/resume reproduces an uninterrupted Rust run exactly;
- outcomes do not depend on rendering, observation or camera position;
- parallel execution stays deterministic;
- identities, relationships, histories and causal events survive serialization.

Python and Rust need not produce the same worlds or histories.

## 5. Believable narratives

The engine is an emergent story generator; judge mechanics by the stories they produce.

- Characters act on information they could plausibly have, learned in a believable way.
- Family, friendship, trust, co-residence and obligation are distinct.
- Movement respects geography, time, obstacles and available transport.
- Significant outcomes have identifiable causes.
- Survivors differ meaningfully in personality, competence, priorities and risk tolerance.
- Zombies respond to plausible senses and retained memory.
- The world stays coherent when nobody is watching.

Where Python violates these, improve Rust and document consequential changes briefly.
Routine corrections need no individual approval. Escalate changes that substantially alter
the intended design.

## 6. Scalability

The aim is arbitrary real counties and larger subdivisions. Prefer spatially bounded
queries, event-driven processing where apt, cheap dormant entities, compact persistent
state, sparse relationships, data-oriented storage, no needless population-wide scans, and
architecture that leaves room for adaptive fidelity. Keep individual identity and causal
history. Do not build regional or adaptive-fidelity systems unless assigned.

## 7. Testing

| Category | Requirement |
|---|---|
| Rust deterministic replay | Mandatory |
| Rust save/resume equivalence | Mandatory |
| State invariants and integrity | Mandatory |
| Causal and behavioral correctness | Mandatory |
| Targeted regression scenarios | Mandatory |
| Performance and memory | Required for relevant changes |
| Representative narrative traces | Required for behavioral milestones |
| Statistical Python comparisons | Useful where informative |
| Exact Python state comparisons | Optional |

Prefer targeted scenarios with independently defined expectations. Example: a pursuing
zombie loses a distant target, remembers its last observed position, and reacquires it
through a legitimate sensory cue; Python's coordinates and RNG draws are irrelevant. New
work does not inherit an exact-parity requirement because a comparator exists.

## 8. Reporting

Keep reports concise. Read only the docs and sources the assignment needs; don't re-audit
accepted milestones. Run focused tests while developing and the broader suite before
submission. Summarize harmless Python differences together, without long numerical
explanations. Don't widen scope to chase parity. Stop when the work is correct, tested and
fast enough.

A milestone report covers: what was built; what was deliberately changed or improved;
correctness and determinism results; performance and memory; one behavioral example where
applicable; remaining meaningful risks. Python-match counts are not a success metric.

## Handoff block for implementation agents

Paste this into every implementation or helper-agent prompt for Rust work:

> Follow docs/rust-migration-priorities.md, which supersedes all earlier Python-parity
> requirements. Priorities: narrative coherence > correctness and deterministic Rust replay
> > performance/scalability/memory > maintainability > preserving valuable Python mechanics
> > exact Python parity (only where trivial). Parity is optional; spend at most ~10% of
> effort on Python discrepancies, fix only those that reveal real correctness, design or
> narrative problems, note the rest briefly. Mandatory: identical Rust outcomes for the same
> environment/version/assets/config/seed, exact save/resume, outcomes independent of
> rendering and observation, deterministic parallelism, identities and causal history
> surviving serialization. Test with targeted scenarios that have independently defined
> expectations. For new behavior, gate CI on independently specified Rust outcomes,
> invariants and exact native replay; keep Python comparisons diagnostic unless a specific
> contract justifies exact equality. If a legitimate Rust change breaks a legacy
> cross-engine assertion, keep its historical control and replace only the affected gate
> with a targeted regression; leave unrelated tests intact. Report concisely: built, deliberately changed, determinism results,
> perf/memory, one behavioral example, remaining risks.
