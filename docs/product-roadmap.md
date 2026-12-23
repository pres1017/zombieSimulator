# zomSim · Product roadmap

Updated 23 December 2026 · Current focus · Phase 3, milestone E ([the Godot app and its Android build](engine-phase3-e.md)) · Next design review · E, with a first test on a Pixel 7a, before Phase 4 starts

**A player should be able to follow one family through an outbreak and explain what happened to their town.** A contained emergency, a community living with permanent losses and a struggle for survival are all worthwhile outcomes. Sometimes the most compelling ending to a zombie apocalypse is that the community survived it, and now has to live with what happened.

## How to use this plan

At kickoff, copy the relevant row below into the implementation prompt, together with the handoff block in [Rust migration priorities](rust-migration-priorities.md). At review, record one observed example, any decision it changes and the next checkpoint. Keep proposed work here until it earns a place in a milestone brief. Track individual defects separately in the bug backlog.

| Checkpoint | Question for review | Evidence to bring back |
|---|---|---|
| **3B · Population** | Who depends on whom before anything goes wrong? | Inspect a few households chosen before the outbreak. Check guardians, names, ages, school, work and care as each becomes available. Distinguish family ties from a shared address. |
| **3C · Live behavior** | Can we explain a choice from what the person knew and could reach? | Once movement, danger and social decisions interact, follow a separated household through a day and night. Check a search for a displaced child, a refusal and an act of help where they occur. Flag impossible knowledge. |
| **3D · History and saves** | Can we reconstruct what happened without spoiling the outcome? | Trace one incident across save and resume. Verify who was there, when the outcome became known and whether the same person reappears. Compare uninterrupted and resumed Rust runs. |
| **3E · Android app in Godot** | Can the phone preserve the story across interruptions? | Built: map, cards, saves, pause and restart, checked on a desktop. Still open: [the test on a phone](engine-phase3-e.md#the-phone-test). |
| **4 · Narrative presentation and playtesting** | Can a player recognize the direction of the outbreak without opening a chart? | Revisit one street and household by day and night. Hide settings and totals. Ask what changed, who is missing and what made the player think things were improving or worsening. |
| **After the first playable build** | Which moments do players remember or misunderstand? | Revisit earlier code using mobile observations. Prioritize the smallest change that addresses a specific missed event or misleading cue. |

### Current engineering decisions

[Rust migration priorities](rust-migration-priorities.md) (18 Dec 2026) govern all remaining Rust work and supersede earlier parity rules. In short: narrative coherence first, then correctness and deterministic native replay, then performance and scalability. Python is a reference, not a specification; exact Python parity is optional and capped at about 10% of a milestone's effort. Rust may produce different people, events and endings from Python on the same seed. Keep deterministic native replay and exact native save/resume. The [Phase 3 routing contract](engine-phase3.md) records milestone A's exact comparisons; the [story roadmap](story-roadmap.md) covers existing narrative work.

**Godot 4 replaces the planned Flutter frontend** (23 Dec 2026, provisional until the phone test). The engine stays independent of it: everything an app needs is in `rust/sim-host`, and only `rust/sim-godot` knows Godot. Phones get counties of up to about 15,000 people until ticks are cheaper.

## Future focus · How an outbreak feels

Let setup choices affect the simulation. Derive tone from what happens in each neighborhood. A town can recover while a nearby district collapses. A fresh outbreak can interrupt a recovery.

| What the player should notice | Visual evidence | Story evidence |
|---|---|---|
| Immediate danger | Movement on a previously safe road, a breach, people changing direction | A familiar route becomes unsafe and someone changes plans |
| Ability to respond | Power, staffed facilities, activity at a shelter or a recorded sweep | Who is still working, who received treatment and where help failed to arrive |
| Lasting loss | A damaged home beside a reoccupied one | Distinguish confirmed deaths, evacuations and missing people. Show who is missing from a routine. |
| Direction over time | Compare the same block at the same hour across days | Show verified returns, repeated departures and setbacks after an all-clear |

Use motion, occupancy and persistent changes alongside lighting. Tie every cue to observed state. An empty house alone cannot establish a death. An official all-clear can be followed by another attack.

### Proposed work in priority order

1. **Make recovery visible in the story.** Connect announcements, sweeps, treatment and stand-downs in a county thread. Preserve later reversals. Give the resolution of a search enough prominence to correct an earlier impression.
2. **Make individual stories trustworthy.** Tell a death once, distinguish attempted and completed actions, and withhold future outcomes in live views. Use “overdue” until a fate is known. Keep a child's outcome connected to the people looking for them.
3. **Build a visual comparison on one block.** Show the same location before disruption, during danger and after intervention. Test daylight and darkness. Expand only after a player can identify the change and cite a visible reason.
4. **Explore pre-run controls.** Start with infection severity and regional spread. Explain likely pressures in plain language and allow surprises. Test whether two runs with similar losses can feel meaningfully different.
5. **Evaluate phone sessions.** If background simulation proves impractical, test active play with reliable pause and resume. Decide on elapsed-time catch-up separately after measuring cost and asking whether players want to miss events.

## Cases to revisit

The Little Tallis audit at [da41a4e](https://github.com/pres1017/zombieSimulator/commit/da41a4eacefe2ef5b1bed787ead60827507cd8ee) covered nine Python runs with 3,000 residents, two seeds and ten days each. These are examples for review, not target death rates. Vary `strain.virulence` and `outside.presence` independently. Find analogous Rust cases as systems become available.

- **B and C · Recovery or stalemate.** Nine local deaths separated the endpoints. B had 257 more residents at home at the same hour. Can the player identify the response that occurred? Verify individual returns before narrating them.
- **F · A lit catastrophe.** At Day 9, 21:00, 85% of buildings had power and 1,009 undead were loose. Can a player recognize danger while the lights work?
- **G · The Gomez door.** Shirley admitted two people whom Roy later protected. Can a reader connect those choices and follow Karen's fate without duplicate deaths or invented motives?
- **B · Douglas returns.** A scouting headline implied permanent disappearance. Douglas later helped search for Kyle. Does a reader see that payoff?

## Review log

| Date and stage | Evidence and decision | Revisit |
|---|---|---|
| 17 Dec 2026 · Python audit | Similar losses produced different recoveries. Track danger, capacity, loss and direction separately. Defer presentation changes during the port. | 3C household read-through, 3D history review, Phase 4 blind visual test |
| 23 Dec 2026 · 3E, one family followed in the app | The Dawsons' story can be read and agrees with the record. Missing: an ordinary day before the outbreak, reasons for decisions, the moment a family is parted, and one thread for a household. [Details](engine-phase3-e.md#one-family-followed) | Start of Phase 4 |
| Next review · B3b | Pending household examples from the native generator | Record the PR, finding and any follow-up here |

