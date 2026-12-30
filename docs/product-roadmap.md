# zomSim · Product roadmap

Updated 30 December 2026 · Current focus · Phase 5, Audiovisual identity and atmosphere: [5A, verifying the neighborhood slice](phase-5a.md) · Closed · [Phase 4](phase-4-retrospective.md), with its [repairs](phase-4-repairs.md) and [last assignment](phase-4-final.md) merged on 30 December ([PR 48](https://github.com/pres1017/zombieSimulator/pull/48)), and [Phase 3](phase-3-retrospective.md).

**A player should be able to follow one family through an outbreak and explain what happened to their town.** A contained emergency, a community living with permanent losses and a struggle for survival are all worthwhile outcomes. Sometimes the most compelling ending to a zombie apocalypse is that the community survived it, and now has to live with what happened.

## How to use this plan

Use [the milestone workflow](../AGENTS.md) for iterative PRs, review handoffs and Preston’s decision points. At kickoff, copy the relevant row below into the implementation prompt, together with the handoff block in [Rust migration priorities](rust-migration-priorities.md). At review, record one observed example, any decision it changes and the next checkpoint. Keep proposed work here until it earns a place in a milestone brief. Track individual defects separately in the bug backlog.

| Checkpoint | Question for review | Evidence to bring back |
|---|---|---|
| **3B · Population** | Who depends on whom before anything goes wrong? | Inspect a few households chosen before the outbreak. Check guardians, names, ages, school, work and care as each becomes available. Distinguish family ties from a shared address. |
| **3C · Live behavior** | Can we explain a choice from what the person knew and could reach? | Once movement, danger and social decisions interact, follow a separated household through a day and night. Check a search for a displaced child, a refusal and an act of help where they occur. Flag impossible knowledge. |
| **3D · History and saves** | Can we reconstruct what happened without spoiling the outcome? | Trace one incident across save and resume. Verify who was there, when the outcome became known and whether the same person reappears. Compare uninterrupted and resumed Rust runs. |
| **3E · Android app in Godot** | Can the phone preserve the story across interruptions? | Built: map, cards, saves, pause and restart, checked on a desktop. Still open: [the test on a phone](engine-phase3-e.md#the-phone-test). |
| **3F · Visual world and mobile performance** | Can I follow a family from county to room and back without losing my bearings? | Show a continuous trip on the phone, revisit the block after events and measure the cost. Include combat playback in the final benchmark. |
| **3F.5 · Combat visualization** | Can I tell who fired, who swung and how the encounter ended with the cards hidden? | Show a brief encounter and a sustained fight at slow and accelerated speeds. Compare the footage with the Rust events. |
| **3G · Behavioral realism and physical interactions** | Does the encounter still make sense when watched closely? | Trace a pursuit through a bottleneck and a household evacuation. Compare the event sequence, visible motion, cost and resumed result. |
| **4 · Narrative and observation** | Can I explain what happened to this family and their town? | Start a preset or custom run, then observe with totals and settings hidden. Ask who separated, why, what remains unknown and whether the town is recovering. |
| **4D · Narrative coherence and observation** | Can I follow a separation and its consequences without opening engine logs? | Compare footage, the household timeline and the event record. Explain who knew what, how they learned it and which choices were visible. |
| **5 · Audiovisual identity** | Can I sense a change before reading a report? | Compare the same street during ordinary life, danger and partial recovery, by day and night, with sound on and off. |
| **6 · Customization and replayability** | Do choices create different pressures while leaving room for surprises? | Replay a preset across seeds, then change one setting on a shared seed. Ask what the player expected and what actually happened. |
| **7 · Scaling and platforms** | What county and session length can each device sustain? | Report sustained speed, heat, battery, memory and save reliability by device and population. |
| **8 · Alpha and release** | Can new players discover and retell a story without coaching? | Bring external playtest accounts, narrative and balance audits, device failures and a release recommendation. |

## Remaining work in Phase 3

### 3F · Visual prototype and mobile performance

[PR #41](https://github.com/pres1017/zombieSimulator/pull/41) held the rest of the phase: the environment, the close-up experiment, 3F.5 and part 4. Preston gave the word to merge it on 26 December 2026, once the wall fix and part 4 were in.

1. **Look and zoom** ([PR #38](https://github.com/pres1017/zombieSimulator/pull/38)). Keep the detailed pixel art, night lighting, selection and tracking as the baseline. Check continuity from county to storefront at different speeds.
2. **Interiors.** Follow one person through a doorway, reveal the roof, identify who is separated by which door, then zoom back out with selection intact. Test connected rooms in small and large homes, a business and a hospital or similar complex building. Give rooms and exits stable identities. Separate simulation facts from decorative placement. Label staged encounters and record missing engine support.
3. **The outbreak in the environment.** Revisit one block during ordinary activity, flight, collapse and recovery. Build up persistent evidence such as abandoned vehicles, broken entrances, blood, belongings and barricades where events support it. Show renewed activity alongside old damage. Distinguish an artistic inference from a recorded event. Never imply a fire or collision solely because the outbreak is severe.

**Close-up experiment · Preston chooses the treatment.** After the environment review, compare the current view, coarser pixels alone, restrained model and lighting changes alone, and both together. Preserve middle and far views and sharp UI. Show matched stills and motion for a followed survivor, an interior and a night scene. Check diagonal movement, rotation, zoom transitions and whether people, undead and injuries remain distinguishable. Keep the alternatives reversible and report the cost. Wait for Preston’s choice before committing to a look or producing substantial combat assets. The four are built and compared in [phase-3f-close-look.md](phase-3f-close-look.md). **Preston chose both together (D), 25 December 2026.**

**3F.5 · Combat visualization**, before part 4. Work through event capture, shooting, melee, timing and verification in iterations. Bring the footage below to Preston for player experience review before the final performance audit. Built and filmed in [phase-3f-combat.md](phase-3f-combat.md); Preston's first view (26 December 2026) led to a third pass, which **he accepted the same day.**

**Part 4 · Mobile performance and prototype decision.** Deliver a playable APK, captures, repeatable workloads and a report in `docs/phase-3f-prototype.md`. Compare contained, peak and recovering runs. Include a dense fight at close zoom with combat effects enabled and disabled. Test roughly 5k, 10k, 25k and full Navarro where feasible. Identify synthetic loads and untested sizes. Recommend what to keep, change or discard before 3G and what Phase 4 can use. [Done](phase-3f-prototype.md#part-4-performance), but for a report from the phone.

For each increment, compare the same Pixel 7a route and workload with the previous build. Record peak memory, frame times and stalls, tick cost and simulated time per real minute. Repeat entry and exit across buildings to detect retained resources. Aim for sustained 30 fps or better, preferably 60, and under 1 GB total app memory. Report sustained heat and slowdown where measurable. Smooth rendering alone says little about how fast the outbreak advances.

Opening a roof, moving the camera or following a person must leave the outcome unchanged. Compare watched and unwatched Rust runs. Keep gameplay randomness independent of rendering. Use small experiments to expose missing behavior and keep production changes to movement, combat and timing in 3G.

### 3F.5 · Combat visualization

Give short fights a readable beginning and end. In a longer fight, let the player follow the same survivor through successive exchanges. Shooting and basic melee are the minimum for this milestone.

- **Shooting.** Face the threat, raise the weapon, flash briefly at the muzzle and recoil. Let a flash briefly light nearby surfaces at night. A miss should leave the target unhurt.
- **Melee.** Show a wind-up, swing and recovery. Show a lunge, stagger, fall or rescue only when the simulation supports it. Add reloads, grabs and other details as the available events and performance allow.
- **Evidence.** Capture a bounded, temporary sequence as Rust resolves each exchange. Preserve participant IDs, action order, weapon category and outcome where known. Let the renderer choose the spacing. When only a group or floor is known, show the struggle without inventing a target or drawing a shot through a wall. Keep room-level targeting, combat rules and simulation timing in 3G.
- **Playback.** At 4× and 12×, show individual actions. A brief clash can finish in seconds. At 60×, condense the exchange. At 300× and above, prioritize decisive cues and the aftermath. Preserve cause and effect through pause, speed changes and camera moves. Keep cards, casualties and lasting marks in step with the action.
- **Review.** Capture a quick exchange and a fight spanning multiple ticks from real runs, including gunfire and melee. Show the same encounters at slow and fast speeds with cards hidden. Check an indoor example and a night scene. Compare with the recorded outcomes, verify identical watched, unwatched and resumed Rust results, and report frame time and memory in a crowd. Keep playback data out of saves.

### 3G · Behavioral realism and physical interactions

[Report](phase-3g.md). All four parts are built: what the undead perceive and remember, grabs and weapons at arm's length, doors and crowds, and what people do with one of the undead in the room. [The retrospective](phase-3-retrospective.md) looks back on all of Phase 3: what was put right at its end, and what is left for Phase 4.

- **People.** Let those in a room notice one of the undead in it, and not work on beside it. Let injury, exhaustion, hesitation and nearby disturbances affect flight and pursuit. Check whether families wait, help, separate or attempt rescue based on what they know and can reach.
- **From watching the fights.** Being held, guns at arm's length, what a shot does to those around, and whom the undead go for: [four proposals](phase-3g-proposals.md) with what is expected of each and how to test it. **Preston, 26 December 2026:** begin with perception, choice of target, memory and gunfire, and reproduce film 41 as the benchmark before grappling, weapons at arm's length, obstacles, crowds and what survivors decide. The bitten stay targets until they die or rise. Measure how each change moves the severities over several seeds. Phase 3 ends with a retrospective and the easy wins, before Phase 4.
- **Undead.** Settle who rises walking and who crawls: today the bedridden and the very old always crawl (Preston deferred this to 3G, 25 December 2026). Stagger reactions to noise and other distractions. Watch stragglers, crowd compression at doors, movement around obstacles and hordes splitting and rejoining.
- **Physical consequences.** Connect doors, windows, barricades, vehicles, collisions and blocked exits to actual routes and evacuation choices. Trace infection, collapse and reanimation in order. Prioritize interactions that change a decision or outcome.
- **Timing.** Test short, ordered actions during combat and emergencies within the current coarse simulation steps. Keep quiet actors cheap to update. Compare cost and believable action sequences before changing the global tick rate. Preserve deterministic ordering, save/resume and identical outcomes off camera.

**Configurable outbreak rules.** Build on the transmission settings requested in [PR #39](https://github.com/pres1017/zombieSimulator/pull/39). Default to 100% for bites and 0% for scratches (25% until 30 December 2026). Apply the configured chances to both survivable and fatal wounds. Crushing only reanimates someone already infected. Never reroll a prior scratch. Test 0% and 100% overrides across strains.

Resolve presets, strain variation and explicit player choices before the first tick. Player overrides win. Keep durability, variant availability and per-variant frequencies configurable independently of transmission, societal response and graphics. Save the seed, engine version and complete resolved settings with a schema version. Verify that loading a save preserves the rules even if preset defaults change.

At review, replay one incident at normal speed, accelerated and across a save. Explain the cause of each consequential action from the record. Carry unresolved presentation issues into Phase 4.

## From observation to release

### Phase 4 · Narrative and observation

[4A](phase-4a.md) covers people and families. [4B](phase-4b.md) covers watching, bookmarks, alerts and historical navigation. 4C covers setup, an ordinary morning, outbreak origins, aftermath and the closing report. Finish 4C before the separate 4D playtest follow-up.

Connect individual histories, relationships, motivations, injuries, infection, last known locations and reunions into a household timeline. Revisit the Dawsons from 3E. Show the moment people parted and the evidence for their choices. Link household events to service failures, evacuations, collapse and recovery in a community history. Give players a cinematic observer with manual control, bookmarks for people and places, configurable alerts, timelines, comparisons and summaries. Keep live accounts free of future knowledge.

#### New simulation

- Start with location and a severity preset (Contained, Hard-won, Severe or Catastrophic). Explain the likely pressures while leaving the outcome open. Allow a quick start with defaults.
- Under **Customize infection**, expose bite chance, scratch chance, zombie durability and a master switch for variants. When enabled, let players choose each variant and its frequency. Show the remainder as standard zombies. Reject negative shares or totals over 100%. With variants off, all zombies are standard. Mark edited presets as Custom and offer a reset.
- Generate a fresh random seed for every new run, including runs using a saved preset. Keep the seed field collapsed under **Advanced options** unless opened. Allow an explicit seed for comparisons and show the actual seed in run details for copying. Resuming a save keeps its seed.

At review, start twice with the same preset and check that seeds differ. Replay a saved configuration and seed on the same engine version, then change one rule and verify it in the event record.

#### 4C · Knowledge and reporting

Keep the current setup and ending work focused. Count initial cases once, distinguish intentions from completed journeys and show only events supported by the record at the displayed time. Check that correcting invalid setup values restores Start. Preserve the mystery of Surprise Me until the agreed reveal.

Separate regret after leaving someone behind from guilt or grief triggered by learning their fate. An unseen death alone cannot tell a survivor what happened. Test a survivor who never hears the news and one who learns later, including a save between separation and discovery.

#### 4D · Narrative coherence and observation

Close Phase 4 with one bounded pass over the playtest findings, with up to three Astra reviews including cumulative verification. Advance when ready. Keep the existing pace choices and historical view of today's town.

- **Shared histories.** Show a shared event once per combined timeline. Use the destination known at departure and record later changes separately. Match movement descriptions to actual journeys. Show how separated people exchanged news when the evidence exists. Leave an unknown channel unspecified.
- **Children and danger.** Trace who chose to move, who followed and who was able to help. Preserve believable independent flight and sibling care. Investigate apparent child leadership of capable adults and apparent indifference to nearby threats against perception and group records before changing behavior.
- **Camera.** Frame both sides of a rescue or attack when possible. Widen as a family splits, hold through the decisive action and its immediate aftermath, and move on from unchanged danger. Check indoor transitions and accelerated playback. Keep observer choices independent of simulation outcomes.

Use the [4B playtest revision](https://github.com/pres1017/zombieSimulator/commit/4044412) as a reference. Revisit Kristine, Leslie and Grady (East Navarro, Severe, seed 7), the Burns evacuation (Little Tallis, Severe, seed 1) and Daniel Powers’ failed return and reanimation. If the engine changes the stories, use comparable incidents and document the new seeds. Preserve the freedom to abandon someone, wait for them or survive by chance.

Bring short timestamped clips with revision and speed, matching event traces and timeline examples. Verify watched versus unwatched outcomes and uninterrupted versus resumed runs. Finish with a Phase 4 retrospective on common defects and easy wins. Flag significant gameplay, pacing or design choices for Preston.

### Phase 5 · Audiovisual identity and atmosphere

**A lost survival horror game from 2001, powered by a modern simulation.** Contemporary counties, seen through an aging municipal emergency management system. The visual world of Phase 3F is the starting point and no longer the target: earlier presentation decisions may be reconsidered where they stand in the way. Nothing proprietary is copied.

| Milestone | What it settles | Done when |
|---|---|---|
| **5A · Vertical slice** ([report](phase-5a.md)) | The direction itself, on one neighborhood: ordinary day, uneasy night, outbreak, abandonment, recovery, someone going in and out, Watch and a dossier in both orientations, first sounds | Preston has judged it. **Nothing below begins before that.** |
| **5B · Environment** | Regional architecture, clutter, interiors, light and weather for the whole county | The same street reads differently in ordinary life, danger, abandonment and recovery, by day and by night |
| **5C · Characters** | Models, clothing, motion, injuries and undead across all residents | Who is who, how they are and what they do can be read from the street view without a card |
| **5D · Interface** | WATCH, PEOPLE, MAP and LOG, portrait first, with every existing function kept | One hand reaches everything; at least three quarters of Watch is the world |
| **5E · Sound and music** | Spatial sound tied to events, silence, an adaptive score that never tells what is coming | A change is felt before it is read, and everything heard also has something to see |
| **5F · Integration** | Performance, accessibility, reduced gore, consistency | Phase 7 inherits measurements from the Pixel 7a |

#### What to check in each milestone

A viewer should be able to follow a person through danger, death and reanimation and explain what happened without opening the log. [PR #51](https://github.com/pres1017/zombieSimulator/pull/51) reused film numbers. The original set features Lorena and Kerry. The [updated fights at dc4c71d](https://github.com/pres1017/zombieSimulator/actions/runs/52809186367) feature Bernie, Dorothy, Laurie and Joan. Use the same scenes or equivalent saved runs to verify changes.

- **5A · Verify the slice.** Preston likes the direction. Keep medium pixels as the starting point, sodium-lit nights and the dark green portrait console. Check sound behind opaque panels in both orientations and compare Jane’s drive in film 96 with the timing of her captions. Keep any change to Watch timing for Preston’s decision. Compare the same Pixel 7a crowd scene in both looks before closing the [remaining review items](https://github.com/pres1017/zombieSimulator/pull/51#issuecomment-8211755028).
- **5B · Show how places change.** Give schools, hospitals, churches and farms distinct interiors. In film 91 at 00:37–00:49, compare the crowded school corridor and empty classrooms with actual room assignments. Fix visual overlap within occupied spaces. Ask Preston before changing shelter behavior. Show interrupted routines through abandoned belongings, vehicles and local lighting where supported by events. Compare the same block through flight, abandonment and recovery.
- **5C · Characters.** Start with the dedicated combat animation checkpoint below. Then distinguish variants by silhouette and gait. Follow Lorena through the transition from body to brute in the original film 97 around 00:58, including with reduced gore.
- **5D · Keep Watch consistent with the story.** Compare the selected person, portrait, action, clock and log against the event trace. In updated film 98, check why Laurie’s card says “Coming to a door” while she is being overwhelmed. Show the current struggle and keep travel intent separate. In original film 99 at 00:24–00:33, investigate why Kerry’s displayed death time precedes the visible attack. In original film 97, retain Lorena’s death record while identifying the reanimated figure. Give the followed person’s death or turning priority over unrelated news. Preserve urgent warnings and keep county news in Log.
- **5E · Let sound follow events.** Test directional shots, impacts and distinct undead voices in Watch and replay. Check what remains audible behind covered panels. Give silence room and use original music that responds to known local conditions without revealing unseen threats.
- **5F · Verify the whole experience.** Replay the school arrival, solo shelter search, group fight and turning on the Pixel 7a. Compare matched scenes and settings across looks. Record frame spikes, peak memory and thermal behavior. Check accessibility, save/resume and identical simulation outcomes with different cameras or sound disabled.

#### 5C · Combat animation checkpoint

Keep this work in 5C. Use the updated fights at 10 simulated seconds per second as the baseline. Preserve the event trace, outcomes and save compatibility. A viewer should be able to tell who has hold of whom, who breaks free and why someone falls, even with the status card hidden.

| Scene | What to check in motion |
|---|---|
| Joan, film 99, 00:20–00:28 | Keep resistance visible during long holds. Show shifting weight, bracing and pushing between blows. Maintain contact through turns and show the steps or release that explain a change of position. |
| Dorothy, film 97, 00:16–00:24 | Keep the victim distinguishable as the crowd closes. Give nearby attackers room to grapple and let others reach around them without stacking bodies or striking from a distance. |
| Laurie, film 98, 00:24–00:28 | Stagger reaching, grabbing, kneeling and feeding within the recorded action. Let each attacker respond to the victim’s fall in their own time. |
| Bernie, film 92, 00:28–00:32 | Make the rescue and recovery legible. Show the grip breaking, Bernie bracing against the floor and his weight shifting back onto his feet. |

Compare before and after at the same speed and framing. Include a crowded interior and an outdoor struggle on the Pixel 7a. Check the busiest sequence for frame spikes before expanding variant animations.

#### Standing rules for all six

- **Atmosphere is local and comes from the state of the place** (normality, unease, panic, collapse, desolation, recovery). There is no global stage. Recovered places keep their evidence.
- **Looking changes nothing.** Outcomes stay independent of picture, sound and camera; saves stay compatible; no substantial new mechanics without asking Preston.
- **Portrait is the primary orientation**, landscape is fully supported, and the Pixel 7a is the reference device.
- **Facts stay legible.** Worn screens and static never hide a fact, a control or a warning. Every sound has a visual equivalent. Less blood stays an option.
- Visible reactions and family behavior are in [issue 49](https://github.com/pres1017/zombieSimulator/issues/49), minor polish in [issue 45](https://github.com/pres1017/zombieSimulator/issues/45).

### Phase 6 · Customization and replayability

Expand Phase 4 setup with named presets that players can save, export and import. Share the seed separately for exact replay on a compatible engine. Explain incompatible versions and warn about costly combinations while allowing valid extreme scenarios.

- **Infection and behavior.** Explore incubation and reanimation windows, immunity, reanimation after any death, movement, senses, decay and delayed variant emergence.
- **Starting conditions.** Vary the number, location and regional spread of initial cases, their infection stage, start time and public awareness.
- **Societal response.** Let players vary preparedness, emergency response, military intervention and infrastructure resilience independently of infection rules. Police and sheriff's deputies answer calls in the first hours of an outbreak (decided by Preston on December 28, 2026, as part of this phase); today the few on shift man roadblocks and help only survivors who reach them by radio. Measure severity before and after.
- **Observation.** Let players save who to follow, update frequency and camera behavior separately from simulation settings.

Compare one shared seed under two response policies with identical infection settings. Check that changing observation preferences alone leaves outcomes unchanged.

### Phase 7 · Scaling and platforms

Profile longer simulations and larger counties. Adapt rendering detail to device capacity while preserving simulation outcomes. Test memory, battery, thermals, interruptions and large saves. Keep reliable foreground pause and resume as the baseline. Evaluate background play and catch-up separately. Assess desktop controls, larger workloads and Steam feasibility using the same Rust engine.

Investigate Godot cleanup warnings across repeated sessions. Address leaks or instability affecting normal play before release. Track capture-only warnings separately.

#### Before external alpha testing

Run an unplugged endurance test, check memory across repeated sessions and measure report opening time. Triage deferred [family behavior](https://github.com/pres1017/zombieSimulator/issues/49) and [polish](https://github.com/pres1017/zombieSimulator/issues/45). Include strangers, coworkers, responders, groups and lone survivors in narrative testing.

### Phase 8 · Alpha and release

Run external playtests, audit narratives across severity settings and tune balance. Check onboarding, accessibility, crash recovery and stability across Android devices. Use those findings to decide Android release readiness and whether to proceed with desktop and Steam.

Ask a new player to follow a household through separation and describe what happened, what each survivor knows and what remains uncertain without consulting logs. Repeat on a phone in daylight and darkness.

### Post-release ideas

Revisit full historical scene reconstruction, instant replay of the last significant event, advanced child psychology, deeper emotional models, extensive interior decoration, bespoke animations for every interaction and elaborate cinematic choreography. Keep existing county playback, native deterministic replay and save/resume in scope.

### Current engineering decisions

[Rust migration priorities](rust-migration-priorities.md) (18 Dec 2026) govern all remaining Rust work and supersede earlier parity rules. In short: narrative coherence first, then correctness and deterministic native replay, then performance and scalability. Python is a reference, not a specification; exact Python parity is optional and capped at about 10% of a milestone's effort. Rust may produce different people, events and endings from Python on the same seed. Keep deterministic native replay and exact native save/resume. The [Phase 3 routing contract](engine-phase3.md) records milestone A's exact comparisons; the [story roadmap](story-roadmap.md) covers existing narrative work.

**Godot 4 replaces the planned Flutter frontend** (23 Dec 2026, provisional until the phone test). The engine stays independent of it: everything an app needs is in `rust/sim-host`, and only `rust/sim-godot` knows Godot. Keep the provisional 3E phone limit of about 15,000 residents under review. Full Navarro is a prototype stress test until sustained simulation speed and memory support a higher limit.

## Future focus · How an outbreak feels

Let setup choices affect the simulation. Derive tone from what happens in each neighborhood. A town can recover while a nearby district collapses. A fresh outbreak can interrupt a recovery.

| What the player should notice | Visual evidence | Story evidence |
|---|---|---|
| Immediate danger | Movement on a previously safe road, a breach, people changing direction | A familiar route becomes unsafe and someone changes plans |
| Ability to respond | Power, staffed facilities, activity at a shelter or a recorded sweep | Who is still working, who received treatment and where help failed to arrive |
| Lasting loss | A damaged home beside a reoccupied one | Distinguish confirmed deaths, evacuations and missing people. Show who is missing from a routine. |
| Direction over time | Compare the same block at the same hour across days | Show verified returns, repeated departures and setbacks after an all-clear |

Use motion, occupancy and persistent changes alongside lighting. Tie every cue to observed state. An empty house alone cannot establish a death. An official all-clear can be followed by another attack.

### Cross-phase playtest priorities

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
| 24 Dec 2026 · 3F, PR #38 | Pixel 7a reports at 60 fps reached 597 MiB in East Navarro (0.3.48) and 942 MiB in full Navarro (0.3.60). Full Navarro advanced about two ticks per second at Fastest. | Repeat with rooms and environmental effects. Check memory after leaving interiors and distinguish rendering speed from simulation speed. |
| 24 Dec 2026 · 3F, interiors (PR #40, merged) | Every building opens to the engine's own rooms. Desktop only: memory stays level after 240 openings, and fast travel over full Navarro peaks at 790 MiB instead of 1,607. [What rooms show that the engine lacks](phase-3f-prototype.md#for-phase-3g-what-the-rooms-show-that-the-engine-does-not-have) is written down for 3G. | Same Pixel 7a route with "Measure drawing", now with interiors. |
| 25 Dec 2026 · 3F, environment (awaiting review) | Places keep the marks of recorded events. The same church on day 21 is scrubbed in a contained run and strewn with blood and left cars in a severe one. Desktop only: 1.9 MB and at most 0.5 ms a frame. [Event, inference or staged](phase-3f-prototype.md#what-is-an-event-what-is-guessed-what-is-staged) is told for each kind. | Same Pixel 7a route late in a severe run. Ask whether a stranger can tell what happened in a street. |
| 25 Dec 2026 · 3F, close-up experiment (Preston chose D) | Four looks, switched in the app at the same place and moment. [Pictures, costs and what gets harder to read](phase-3f-close-look.md). Desktop only: the refined looks need about 25 MiB more; larger pixels draw a quarter as many at the closest. | D on the Pixel 7a: 60 fps, 941 MiB in full Navarro. Judge readability at night and in crowds with the combat footage. |
| 25 Dec 2026 · 3F, large buildings | Preston found the hospital barren and feared the same of similar buildings. It was so in every kind. Rooms as large as halls are now [divided and furnished](phase-3f-prototype.md#large-buildings), with a test for all kinds. | 3G: people who notice what is in the room with them. |
| 25 Dec 2026 · 3F, crawling undead (Preston: wait for 3G) | 20 to 50% of the undead crawl in the first two days, most of those in the hospital. [Why, and what a change would do](phase-3f-prototype.md#why-so-many-of-the-undead-crawl). | 3G: decide who rises walking, then measure the severities again. |
| 26 Dec 2026 · 3F.5, Preston's view of the footage | Guns fired while held was the playback's invention and is gone; zombies that ignore a shooter are so in the engine, and why is traced. [What was changed](phase-3f-combat.md#after-prestons-review-of-the-footage-26-december-2026). D with pixels an eighth smaller is a switch to compare. | Accepted on 26 Dec: "the combat footage looks a lot better, now what's hurting my immersion is the zombie behavior". So 3G starts there. |
| 26 Dec 2026 · 3F, part 4 and the end of the phase | Reopening a large run kept hundreds of MiB it had finished with: 1,427 MiB before, 1,051 now, on a desktop. Fights cost 0.1 to 0.8 ms a frame. A county of up to about 25,000 suits the phone; all of Navarro runs, slowly and near the limit. [Measurements, and what to keep](phase-3f-prototype.md#part-4-performance). Merged on Preston's word without another review. | "Measure drawing" on the Pixel 7a with fights and the filled buildings; a long session for heat. |
| 26 Dec 2026 · 3G, parts 1 and 2 (awaiting review) | Film 41 carried on from the same save: 12 to 21 undead stood idle beside the shooting, now none does. Severe has about the same dead by day 7 and somewhat fewer later, but an outbreak can now go out by itself. A grab now holds: first the hands, then the teeth, and others can pull the undead off. [Rules, before and after, limits](phase-3g.md). | How an outbreak starts. Severities again once the fights are settled. |
| 26 Dec 2026 · 3G, all parts, after Astra's first review | Nobody is followed or fought through a house. **Preston chose** several cases at the start of an outbreak, and a somewhat slower Severe in Little Tallis: a strain slow enough for the old pace dies out in most runs. [Figures](phase-3g.md#the-severities-with-all-of-it). | The retrospective. "Measure drawing" on the Pixel 7a. |
| 27 Dec 2026 · 4B, eight people nobody picked | Five of eight households are whole or safe on day 6, two are dead to the last, one is torn apart. Going to work read like a parting on ordinary days; no longer. Pixel 7a, all of Navarro (0.3.192): 60 fps, at most 959 MiB. [What is new](phase-4b.md). | "Measure drawing" with the camera and long histories. The camera slows for new danger and then goes faster, with three other ways in the settings (Preston, 27 December). Going through the past stays as built: today's town with the faces of then (his choice, 27 December). |
| 30 Dec 2026 · 5A, the vertical slice (verification in progress) | Preston likes the direction. The Pixel 7a run on app 0.3.309 covered Look D in severe East Navarro, seed 367150, with closest detail held back. Worst sampled p95 was 18.95 ms and peak memory was 962 MiB. [Before and after, compromises, costs](phase-5a.md). | Matched crowd comparison in both looks, panel audio checks and Jane’s caption timing. Confirm pixel size, darkness and sound sources with Preston. |
