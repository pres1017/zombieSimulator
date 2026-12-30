# How bad an outbreak is, and how a county comes back

24 December 2026, with [new settings and numbers of 26 December](#after-phase-3g-engine-6), after the undead and the people in their way learned to behave differently. Everything above that section describes engines 4 and 5. Small county (Little Tallis, 10,000 people) and East Navarro (8,922).

**Hard-won is now a surge and then a comeback, and Severe leaves few people.** Over eight seeds in each county, every Hard-won run ended with the undead gone and people back at work, and no Severe run ended at all. Preston's own run (East Navarro, Severe, seed 6096) has 612 people living on day 55, where it had 4,672 on day 53.

## What was wrong

Preston's East Navarro run on Severe (seed 6096) had 4,672 people living on day 53 and 296 undead. Two things held it there:

- **Everybody became a veteran by the calendar.** `encounter.seasoned_k` cut each person's risk of a bite by the days since they had heard of the outbreak, down to about a quarter, whether or not they had ever met one of the dead.
- **The name said little about the strain.** Each trait of a strain strayed so far from the chosen severity that a Severe seed could have a mild strain. His had a bite at two thirds of the usual strength.

Hard-won did not do what it says either. It was a mild outbreak that died out by itself.

## What was built

**Experience comes from encounters** (`tick/encounter.rs`). Living through contact with the dead counts once, and contact within an hour of the last is the same encounter. The first few teach the most: after 15 encounters someone is bitten 2.5 times less often in the same situation, and never more than 4 times less. A child is as safe as the most practised grown-up beside them. Experience counts only for someone awake who knows the dead are there.

**Outbreaks have names in the engine** (`init/severity.rs`, `zsim run --severity NAME`, and the app's menu, which now says what to expect):

| Name | What the player is told | Strain, East Navarro and Navarro | Strain, Little Tallis |
|---|---|---|---|
| Contained | A bad week, put down before it spreads. | −1.5 | −2 |
| Hard-won | It takes much of the county before the Guard comes in. Then those who are left take it back. | 0.5, with help from outside | −0.4 (−0.5 until engine 5), with help from outside |
| Severe | No help comes. Most are lost, and the dead keep the county. | 0.5 | −0.25 |
| Catastrophic | The county falls within weeks. | 2 | 1 |

A strain still has a character of its own, but it strays a third as far from its name. Little Tallis needs milder strains because most of its people live in one town, where the same undead do far more harm.

**The comeback** (`tick/comeback.rs`). Survivors alone clear hardly anything, so a surge followed by a recovery needed something new. In Hard-won the rest of the state holds. Ten days after the alert (`recovery.guard_day`) the Guard comes in by the evacuation road and takes the county back one town at a time, streets first, then house by house. Survivors in the towns it holds go out with it: grown-ups who are fit and steady, and who carry a gun or have lived through an encounter. The more of them there are, the faster it goes. If the state outside starts to fall apart, the Guard is called away. A county of more than 10,000 people gets a bigger Guard, which can clear several towns in a morning.

**Life afterwards.** Two rules from the recovery work assumed most people had survived. Shops were never supplied again in a county that had lost over a third of its people, so no town reopened. Supplies from outside now have a floor after the all-clear. Towns the Guard holds reopen after two quiet days, not eight.

**In the history:** `guard_in`, `sweep` (one for each town: what was put down there, and how many of its people went out), `town_retaken`, `guard_out`.

**A fault found on the way.** A family minding a neighbour's child drove out of the county and left the two-year-old asleep in the house: each of them counted on the others to stay. They now take the child along.

Every number is a setting (`encounter.lived_*`, `recovery.guard_*`, `recovery.relief_level`, `strain.trait_noise`). The engine revision is 4 (5 since the infection rule below).

## Results

Living, dead and undead at the end, with seeds 1 to 7 and 6096 for the middle two and seeds 1 and 2 for the others. The rest left the county.

| | Undead at most | Dead | Living | Undead at the end |
|---|---|---|---|---|
| East Navarro, Contained, day 25 | 13 to 29 | 63 to 107 | 8,230 to 8,297 | 0 |
| East Navarro, Hard-won, day 36 to 45 | 855 to 2,709, day 15 to 18 | 3,052 to 5,440 | 2,999 to 5,231 | 0 |
| East Navarro, Severe, day 55 | 2,130 to 4,026 | 6,785 to 8,047 | 157 to 848 | 2,130 to 4,012 |
| East Navarro, Catastrophic, day 40 | 5,825 to 5,892 | 8,290 to 8,301 | 3 to 12 | 5,819 to 5,889 |
| Little Tallis, Contained, day 25 | 20 to 49 | 90 to 258 | 8,742 to 8,939 | 0 |
| Little Tallis, Hard-won, day 36 to 45 | 301 to 1,953, day 5 to 12 | 1,318 to 5,704 | 3,367 to 7,854 | 0 |
| Little Tallis, Severe, day 55 | 1,177 to 3,435 | 5,745 to 8,757 | 177 to 2,304 | 1,142 to 2,836 |
| Little Tallis, Catastrophic, day 40 | 5,573 to 5,782 | 9,031 to 9,071 | 5 to 12 | 5,573 to 5,782 |

**Hard-won.** The Guard arrives on the morning of day 11. The all-clear comes between days 26 and 30 in East Navarro and days 15 and 20 in Little Tallis, and the last towns open two days later. In the 16 runs, 95 to 1,819 people went back to their jobs by the end. Little Tallis seed 2 is the mildest: 1,318 dead, and never more than 301 undead.

**Severe.** It is the slow loss of a county: about half the people of East Navarro are still there on day 20, and most of the rest are lost by day 45. Little Tallis seed 3 is the outlier, with 2,304 living on day 55 and falling.

**All of Navarro County** (57,200 people, Hard-won, seed 1) was run once. The first try stalled: a Guard meant for 10,000 people took one hamlet a day while Corsicana fell. That is why it now grows with the county. Replayed from day 10 with that change, the undead peak at 6,962 on day 13, Corsicana is clear on day 15 and the all-clear comes on day 26. 22,349 people are living on day 32 and 30,769 are dead, over half the county. By then 730 have gone back to work.

## After the infection rule (engine 5)

**Since engine 18 (30 December 2026) a scratch gives nobody anything, teeth are eight in ten, and whoever an ordinary one of the undead puts out is fed on before they die: [phase-5a.md](phase-5a.md), with the numbers.** What follows is as it was before.

The table above is engine 4. Preston's rule of 24 December: **a bite in combat always infects, a scratch one time in four, and the ordinary undead fight with teeth and nails.** Before, the strain moved both odds (99% and 50% in the ordinary one), and 75% of those killed outright rose, whatever had killed them, with the strain moving that too.

- **The odds are settings:** `infection.bite_infect_prob` (1.0) and `infection.scratch_carries` (0.25), the same for a wound that is survived and one that kills. No strain moves them; the `infectious` trait is still drawn, so a seed's other traits are as they were, but it does nothing in Rust. A run saved before engine 5 goes on with 1.0 and 0.25, not with what its strain had made of them.
- Whoever the undead kill outright was bitten or scratched to death, by the same odds of teeth over nails as anyone they get hold of, and rises by the same rule. The `death` line says which (`how`).
- **A brute's crushing carries nothing and rolls nothing.** Whoever it kills gets up again if they were infected already, by a bite or by a scratch that took, and otherwise stays dead. In the 24 runs below, 226 people were crushed: the 63 who were infected rose, and the other 163, 15 of them scratched without its taking, did not. `infection.reanimate_prob` decides nothing in a run any more.

The same 40 runs, lowest to highest with the median in brackets. They were played before the rule for brutes, when 75% of the crushed still rose; that was 505 of the 78,000 or so killed outright, and Hard-won is played again below:

| | Dead, engine 4 | Dead, engine 5 | Living, engine 4 | Living, engine 5 |
|---|---|---|---|---|
| East Navarro, Contained | 63 to 107 | 228 to 252 | 8,230 to 8,297 | 8,066 to 8,125 |
| East Navarro, Hard-won | 3,052 to 5,440 (3,997) | 2,687 to 4,335 (3,261) | 2,999 to 5,231 (4,334) | 4,156 to 5,744 (5,006) |
| East Navarro, Severe | 6,785 to 8,047 (7,230) | 5,911 to 7,529 (6,606) | 157 to 848 (599) | 407 to 1,327 (1,072) |
| East Navarro, Catastrophic | 8,290 to 8,301 | 8,307 to 8,371 | 3 to 12 | 1 to 6 |
| Little Tallis, Contained | 90 to 258 | 10 to 42 | 8,742 to 8,939 | 8,726 to 9,232 |
| Little Tallis, Hard-won | 1,318 to 5,704 (2,316) | 814 to 4,665 (1,696) | 3,367 to 7,854 (6,518) | 4,484 to 8,525 (7,234) |
| Little Tallis, Severe | 5,745 to 8,757 (8,288) | 7,791 to 9,018 (8,516) | 177 to 2,304 (396) | 36 to 774 (243) |
| Little Tallis, Catastrophic | 9,031 to 9,071 | 8,955 to 9,061 | 5 to 12 | 16 to 24 |

Every Contained and Hard-won run still ends with no undead, and no Severe or Catastrophic run ends at all. It is milder where the outbreak spreads person to person, but not everywhere: people held by three or more at once are nearly always bitten (96% of those killed outright), so nearly all of them now rise where a quarter used to stay down.

**Hard-won in Little Tallis goes from −0.5 to −0.4.** It had become too mild for its name: half its runs lost under 1,400 of 10,000 people, and in one the outbreak died out before the Guard came. Hard-won again, with the rule for brutes, eight seeds each:

| | Undead at most | Dead | Living at the end | All-clear |
|---|---|---|---|---|
| East Navarro, 0.5 (unchanged) | 903 to 1,887 | 2,891 to 4,485 (3,535) | 3,750 to 5,385 | day 25 to 28 |
| Little Tallis, −0.5 | 151 to 1,618 | 814 to 4,665 (1,696) | 4,484 to 8,525 | day 7 to 18 |
| Little Tallis, −0.4 (now) | 252 to 1,916 | 1,224 to 5,329 (3,446) | 3,725 to 7,653 | day 13 to 19 |

All 24 recover: no undead and nobody infected at the end, the all-clear given, and every town retaken wherever the Guard was needed. The other presets are as they were.

**One household** (Hard-won, Little Tallis at −0.4, seed 2). The Hoovers of Ashford are at a farm south of Kemper on day 3 when a brute gets in. At 12:30 it crushes Shelley, 56, then her son Drew, 25, and ten minutes after her Chase, 65, outside. None of the three had been touched before, and they stay down. Mary, 19, is bitten in the kitchen by another of the undead, and ten minutes later the brute kills her too. She gets up within the hour.

## After Phase 3G (engine 6)

People who are found by the undead now fight or run instead of hiding on, which makes them a much harder match, and the undead sense, choose and hold on ([Phase 3G](phase-3g.md)). With the old strains every Severe run in East Navarro died out within 15 days. So the strains are stronger, and every outbreak begins with several bitten people instead of one man in an ambulance:

| Name | People bitten at the start | Strain, East Navarro and Navarro | Strain, Little Tallis |
|---|---|---|---|
| Contained | 6 | 0.5 | 0 |
| Hard-won | 8 | 2.5, with help from outside | 2, with help from outside |
| Severe | 8 | 2.5 | 2.25 |
| Catastrophic | 12 | 4 | 4 |

| | Seeds | Undead at most | Dead | Living | Undead at the end |
|---|---|---|---|---|---|
| East Navarro, Contained, day 14 | 8 | 6 to 32 (21) | 26 to 106 (58) | 8,127 to 8,363 (8,313) | 0 |
| East Navarro, Hard-won, day 36 | 8 | 67 to 2,103 (1,663) | 301 to 3,913 (2,861) | 4,321 to 8,210 (5,435) | 0 |
| East Navarro, Severe, day 55 | 8 | 1,868 to 5,338 (3,238) | 4,647 to 8,136 (6,413) | 67 to 2,118 (1,140) | 1,866 to 5,338 (3,238) |
| East Navarro, Catastrophic, day 40 | 2 | 6,351 to 7,435 | 8,244 to 8,383 | 3 to 5 | 6,351 to 7,435 |
| Little Tallis, Contained, day 15 | 8 | 3 to 44 (8) | 21 to 334 (33) | 8,670 to 9,007 (8,851) | 0 |
| Little Tallis, Hard-won, day 36 | 8 | 14 to 2,798 (2,243) | 42 to 5,122 (3,910) | 4,005 to 8,829 (5,096) | 0 |
| Little Tallis, Severe, day 55 | 8 | 3,532 to 6,542 (4,535) | 7,325 to 9,090 (8,853) | 0 to 1,417 (114) | 3,530 to 6,542 (4,535) |
| Little Tallis, Catastrophic, day 40 | 2 | 7,423 to 8,023 | 8,919 to 9,156 | 5 to 10 | 7,423 to 8,023 |

The rows for Little Tallis, Severe were played with a strain of 2.5. Preston chose the slower 2.25 on 26 December: 3,115 dead by day 7 instead of about 4,000, and 6,289 to 7,522 by day 55 (four seeds), none ending ([figures](phase-3g.md#the-severities-with-all-of-it)). Contained and Hard-won were checked again after Astra's first review and still end as they should.

Lowest to highest, with the median in brackets. Every Contained and Hard-won run ends with no undead, and no Severe or Catastrophic run ends at all. In two of the 16 Hard-won runs the people of the county win before it takes hold.

### After engine 18

Since 30 December 2026 scratches carry nothing, and whoever the undead put down is fed on and rises ([Phase 5A](phase-5a.md#after-his-third-look-30-december-morning-fights-and-who-rises)). Hard-won again, eight seeds each to day 36, lowest to highest with the median in brackets:

| | Undead at most | Dead | Living | Undead at the end |
|---|---|---|---|---|
| East Navarro | 1,063 to 2,705 (1,813) | 1,908 to 5,530 (3,238) | 2,815 to 6,447 (5,120) | 0 in seven; 192 in one, and falling every day |
| Little Tallis | 27 to 3,689 (2,796) | 184 to 7,132 (4,861) | 1,624 to 8,799 (4,030) | 0 in seven; 3,150 in one |

It is harder than it was, and the last of the undead are gone between days 9 and 36. **One county of the 16 is lost** (Little Tallis, seed 6): infected people who got away carry it to other counties, the state is strained before day 11, and the Guard does not come. With engine 17 that same seed is won on day 23. Contained and Catastrophic were not played again.

**Engine 7** (27 December 2026) keeps people from trying the same errand again with the undead at the door. The dead by day 7 stay within what differs from seed to seed, a little higher in all four pairs measured ([table](phase-4a.md#what-changed-in-the-simulation)). Engine 8 changes only from how far off a group can have seen its leader die (80 m, 100 before); nothing was measured again for it.

## Correctness and determinism

- A Hard-won run (Little Tallis, seed 1) killed without warning on the evening of day 11, the day the Guard came in, and resumed from its last save ends day 24 in exactly the state of one never interrupted.
- New tests: experience (5), named outbreaks (2), the comeback (6, including stopping and resuming half way), and the family that took the child along.
- Two older tests were made more exact. "Nobody small is left alone" no longer counts a child who has been bitten or is in a building with the dead. The app's reopening test looks for anything that happened before the stop, because the hospital's first event no longer fits on its card.
- The state has three new optional fields. Older saves open.
- The full Rust suite, clippy, the Python-side checks and the app's checks (desktop and Android emulator) pass.

## Speed and memory

East Navarro, seed 6096, 12 days, nothing else running, same strain in both:

| | Before | After |
|---|---|---|
| Milliseconds a tick, day 3 / 7 / 12 | 29.3 / 24.5 / 23.9 | 29.2 / 27.0 / 25.1 |
| Undead by day 12 | 432 | 1,373 |
| Peak memory | 87 MiB | 88 MiB |

There are three times as many undead for almost the same time. Navarro took 230 to 435 ms a tick, with a peak of 462 MiB. The phone has not been measured with this.

## One household

Hard-won, Little Tallis, seed 1: `zsim history DIR person 241`.

**Maryann Gilbert-Anderson, 44, of Ashford**, her husband John and their five children leave home on the morning of day 1. She puts down three of the undead on the way, and Mikhail McGuire takes the family in at a farm north-east of town. At 06:00 on day 9 she and John go out with a clearing party. While they are gone the undead get into the farm. At 08:30 their daughter Erika phones: her brother Aleksey is dead. Five minutes later so is Erika. That afternoon Maryann puts down Mary Crook, one of the party, as she turns, and within the hour John has turned too. The party is out for 35 hours and puts down 17. Maryann gets back to the farm on day 10 and finds out about Erika, Margaret, Jace and Cherie.

She breaks down the next morning and stays at the farm until day 16, when an infected wound sends her to town. By then the Guard and the people who joined it have cleared Ashford, and she gets there without trouble. Two groups take her in. She goes home on day 24, alone, and back to her job at the sheriff's office on day 28.

## Risks and limits

- **An older save carries on under the new rules.** Its people keep what they have lived through, estimated from the contact on record, but lose the calendar's protection, so an old run gets deadlier from there. It does not get the Guard.
- **The same seed plays out differently than before.**
- **Volunteers are counted, not moved.** They add to what a patrol gets done, but nobody in particular goes out and nobody is hurt doing it. A player who follows one of them will not see it.
- **The strains were set by hand for two counties.** Navarro as a whole uses East Navarro's, and only Hard-won has been played there, once. A new county would need a look.
- Whether someone freezes, and how fast they fight, still go by minutes of contact, as before.
