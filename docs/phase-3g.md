# Phase 3G: believable behavior

One pull request (#42), in parts, in the order [Preston set](phase-3g-proposals.md): (1) what the undead sense, whom they go for, what they remember and what a shot does; (2) grabs and weapons at arm's length; (3) obstacles, exits and crowds; (4) what survivors decide. Then the severities are tuned, and Phase 3 ends with a retrospective.

**State, 26 December 2026: all four parts are built, and the severities are tuned and [measured again](#the-severities-with-all-of-it). Astra has passed them. [The retrospective](phase-3-retrospective.md) closes Phase 3 and holds the last repairs, with the severities measured on the engine as it is now. [A clean-up of the picture](phase-3-cleanup.md) followed.**

## Part 1: the undead sense, choose, remember

### Film 41 again

Film 41 is the benchmark: East Navarro, Severe, seed 1, 22:25 on the first evening. In the old engine person 8718 shoots at one of the undead while some twenty more stand 30 m away and do nothing. The save from just before the shot is kept in `godot/proto/benchmark/`, and the new engine carries it on from there. What those within 70 m of the shooter do, tick by tick ([before](phase-3f/undead-41.txt), [after](phase-3g/undead-41-after.txt)):

| Step | Before | After |
|---|---|---|
| 317 | 18 idle, 1 drifts, 2 at a wall | 19 after somebody, 2 at a wall |
| 318, the first shots are heard | 21 idle, 1 drifts | 20 after somebody, 1 on its way to a noise, 2 at a wall |
| 319 | 15 idle, 3 drift, 2 after somebody, 2 others | 21 after somebody, 3 at a wall |
| 320 | 14 idle, 3 drift, 3 after somebody, 2 others | 4 after somebody, 2 on their way |
| 321 | 12 idle, 6 drift, 5 after somebody, 1 other | 6 after somebody, 1 on its way, 1 at a wall |

"After" is the engine with all four parts. None stands idle in any step. Those 19 stood still because the bitten people at their feet were all they saw, and the bitten did not count. Now they do: the crowd goes after persons 8707, 8710 and 8711 as they run, which takes it out of the 70 m by step 320.

**Who turns to the shots.** The run goes another way from the first step on, so 8718 does not fire. Person 5217 does, twice in step 318, at undead 54, and in step 321 both 5217 and 2651, eight rounds at undead 50 and 0 (who fires at which is taken from the record of the fight). Three more rounds went at people: both are sentries, and in the dark 2651 took person 5629 for one of the undead in step 318, and 5217 took person 4005 for one in step 321. The run's log tells of it, and the trace says so now under BESIDES. They stand at the windows of house 3744.

- **Within 70 m, step 318:** 20 of 23 are after somebody close by and go on. Undead 0, at the wall of the house 32 m from the shot, turns to it. It has done its walking for that tick and is due 107 s after it began, so it sets off in the next, goes 2 m and stands at the wall of the house again, because that is where the shot came from. The other two do not turn.
- **Within 70 m, step 321:** none of eight turns. Six are after somebody.
- **Within 300 m** in both steps, 21 of 77 turn. One moves in the same tick, 109 m. The other 20 had done their walking, and all of them move in the next: those already on their way turn as they go (14 to 63 m), and besides undead 0, those who stood at a wall set off 107 to 148 s after the tick began and get 40 to 114 m, four of them to the house itself.

The list with every one of them is at the end of the [trace](phase-3g/undead-41-after.txt). That idle ones turn within the tick, each after a moment of its own, is shown by a scene in `tests/mind.rs`.

Films, on the finished engine: `57-benchmark-shot-at-night` (the view of film 41), `58-benchmark-the-crowd` (from farther off, with the crowd in it) and `59-benchmark-who-heard-the-shots` (follows the one that film 54 followed).

### The rules

- **Whom.** The nearest of the living it notices, bitten or not, until they die or rise. It keeps to that one until another is at two thirds of the distance or less. The same rule holds in the street, in a fight and after a fight. Outdoors, whoever has a house between them and it is out of its sight: it does not start after them, does not keep them for its own, and nobody strikes or shoots through the house. That is asked of each two of them, never of a group: a friend in plain view gives nobody away.
- **Hands full.** One of the undead takes on three people at most in a five-minute tick, and nobody new while it has hold of somebody still alive.
- **The wounded.** Whoever is bitten or scratched is done fighting for that tick, but can still be gone for.
- **Losing somebody.** It goes to where it last saw them and 40 m further the way it was going, without knowing where they are now, looks about there for 15 to 30 minutes, and only then stands idle. Somebody who goes in at a door in sight is followed to that door. Whoever flees a house is followed out of it.
- **A sudden noise** (shot, scream, breach) is weighed by how loud and how near it is against what the undead is about. One after somebody turns only for a shot at less than half their distance, and then by chance.
- **When.** Those within 300 m of a shot turn in the same tick, each after a delay of its own that grows with the distance (6 s on average close by, about 18 s at 100 m). They have the rest of the tick to get there. Before, nobody could react until the next tick.
- **A steady noise** (an engine, a generator) is looked into once in six hours. It does not hold those who have been there.

Settings: none are new, and none are for the player yet. The numbers are constants in `sim-core/src/tick/mind.rs`.

### Faults found on the way

- **One undead fought 25 people in five minutes** as they left a shop one after another. That is where "hands full" comes from.
- **Following somebody who follows a third.** People could tow one another in a chain and be drawn along twice. Everybody now follows whoever leads.
- **A car left running caught the county's undead.** With the first version of these rules, 835 of 1,015 circled one street on day 15 and hardly any stood at a wall. They heard the engine again each time they had finished looking about. Fixed, with a test. It had also made the outbreak look much milder than it is.
- **Three in a car for two.** A leader could set out with more people than the car has seats, and those on their way to a car did not count as taking one. Now whoever has more people than seats thinks again.
- **In the picture:** a fighter who drove off pulled the undead 400 m with them; a shot from a window came before the fight it ended; somebody was drawn in two places; one of the crippled jumped up for a moment.

### What it does to the severities

Eight seeds each, medians with the lowest and highest. Settings unchanged.

| | Before 3G | Part 1 |
|---|---|---|
| Severe, East Navarro: dead, day 1 | 186 (57 to 231) | 49 (8 to 179) |
| Severe, East Navarro: dead, day 7 | 1,539 (639 to 2,328) | 1,605 (75 to 1,984) |
| Severe, East Navarro: dead, day 55 | 6,615 (5,916 to 7,824) | 5,702 (96 to 7,700) |
| the same, of runs that took hold | 6,615 (5,916 to 7,824) | 5,836 (5,074 to 7,700) |
| went out by itself | 0 of 8 | 1 of 8 |
| Severe, Little Tallis: dead, day 1 | 263 (141 to 512) | 50 (7 to 127) |
| Severe, Little Tallis: dead, day 7 | 2,129 (1,544 to 3,697) | 349 (7 to 2,496) |
| Severe, Little Tallis: dead, day 55 | 8,309 (7,473 to 9,409) | 3,340 (7 to 7,393) |
| the same, of runs that took hold | 8,309 (7,473 to 9,409) | 6,834 (6,304 to 7,393) |
| went out by itself | 0 of 8 | 4 of 8 |
| Hard-won, East Navarro: dead, day 1 | 145 (77 to 243) | 68 (8 to 256) |
| Hard-won, East Navarro: dead, day 7 | 1,444 (1,319 to 2,126) | 1,287 (106 to 2,032) |
| Hard-won, East Navarro: dead, day 36 | 3,499 (2,891 to 4,485) | 2,963 (120 to 3,610) |
| the same, of runs that took hold | 3,499 (2,891 to 4,485) | 3,240 (2,518 to 3,610) |
| went out by itself | 0 of 8 | 2 of 8 |
| Hard-won, Little Tallis: dead, day 1 | 170 (86 to 396) | 91 (7 to 203) |
| Hard-won, Little Tallis: dead, day 7 | 2,028 (989 to 2,739) | 767 (7 to 2,902) |
| Hard-won, Little Tallis: dead, day 36 | 3,445 (1,223 to 5,329) | 1,224 (11 to 4,174) |
| the same, of runs that took hold | 3,445 (1,223 to 5,329) | 3,448 (996 to 4,174) |
| went out by itself | 0 of 8 | 3 of 8 |

- **The first day is quieter.** The old first day owed much to single undead who bit many people within minutes.
- **Runs that take hold catch up.** In East Navarro Severe is level by day 7, then a little behind (12% fewer dead at the end), with more undead on their feet. Little Tallis ends 18% lower. Hard-won ends about where it was.
- **An outbreak can now go out by itself.** In 10 of the 32 runs it was over within days, with 7 to 377 dead. Everything starts from one man in an ambulance. If staff put him down within the hour and the few he bit are met by people with guns, that is the end of it. It never happened in the 32 runs before.
- **A stronger strain does not mend that.** At 0.8 and 1.0 instead of 0.5, over the same eight seeds and 15 days, the runs that take hold end up about where they were, and at 0.8 two still go out.

So the settings stay as they are for now. Parts 2 to 4 will change the fights again, and tuning comes after them. How an outbreak starts is a question for Preston, at the end.

### Checked

- `sim-core/tests/mind.rs`, fourteen scenes with a known answer: the nearest of two; a bitten person nearest; when it turns from one to another; a shot among idle undead and among a crowd at a house; losing somebody; walls, for sight, for a chase and for a fight; out of a house; an engine left running; one at a door with many leaving, and then with them in the street; and all of it saved half way and resumed, which ends the same as never stopped.
- The state has three new fields for each of the undead (`z_off`, `z_seen`, `z_hunt`). `ENGINE_REV` is 6. Runs saved by engine 5 open and go on, but not to the same end as before.
- Watching changes nothing: a run watched through more than 20 fights and one nobody looked at end in the same state.
- The undead stage is no longer compared with the Python engine, whose rules it has left behind. Its 28 scenes (`tests/test_phase3_c3.py`) now check what each scene is about, and that a run saved half way ends the same.
- Whole-run speed is unchanged: 13 to 19 ms a tick in East Navarro (16 to 20 before) with four runs at once on a desktop. Not measured on the phone.

### Limits

- A tick is still five minutes. Within it, only the start of a reaction is timed.
- Somebody who covers several hundred meters in the tick of a shot is shown firing from far off (8 of 201 shots looked at).
- Films 41 to 56 were chosen for the runs of engine 5. The same seeds now go another way, so making them again shows other moments. They are to be chosen anew once the fights have settled.

## Part 2: grabs, and guns at arm's length

Before, a lunge that landed was a bite in the same moment. Preston saw people fire rifles while they were being held. Now a grab is a state of the fight:

- **First the hands, then the teeth.** One of the undead that gets through has hold of somebody. The bite comes in the next round of the fight, if they have not got loose.
- **Getting loose** depends on strength, health and how many hold on. Of those held by one, 74% are hurt in the end; by two, 87%; by three, 98%. The strong fare better (63%) than the weak (91%).
- **Grabs land more often than bites did** (by 1.35), because about one in four held gets away unhurt. Somebody alone is as likely to be hurt as before; company is what makes the difference.
- **Help counts.** Somebody next to them pulls or strikes the undead off instead of fighting for themselves. With three beside them, only 32% of those held by one are hurt.
- **No aimed shot while held.** Whoever is held struggles, or puts a handgun against its body. Others do not shoot at one that has hold of somebody while anything else is standing.
- **Close in, long guns are clumsy.** A rifle hits 78% of the time in the open and 54% with one of the undead pressing in.

The film of a fight shows all of it from the record: the grab, the struggle, who pulls, and when the hold ends.

Checked by `sim-core/tests/grabs.rs` (the order of hands and teeth, getting loose, a gun at arm's length), by `tests/blows.rs` (the record agrees with what became of everybody) and by `sim-host/tests/fights.rs` (the picture agrees with the record).

### In the picture, found by the tests

- Blows on the same one of the undead now come in the engine's order. A struggle could be shown after the blow that followed it.
- Somebody late for a fight no longer dashes there at up to 2,000 m/s when ticks are quick.
- Not shown yet: a fight outside a house that follows one inside it in the same tick, between the same people and undead. It is in the record.

## Part 3: doors, walls and crowds

Before, one of the undead anywhere about a house was in everybody's way as they left it, and the undead walked straight through buildings. Now a house has sides, wherever the county has the outlines of its buildings (East Navarro and all of Navarro do; Little Tallis has none and keeps the old rule):

- **Doors.** One in the middle of the front, one at the back, and in a large building one at either end as well.
- **People take the clearest door.** Whoever knows the house leaves by the door with the fewest undead at it. A stranger takes the front unless it is much worse there. Only the undead at that door get at them. With five undead at the front of a house, ten of ten leave by the back without a fight; with some at every door, most have to fight.
- **A crowd goes around.** A wall has room for two or three of them for each meter. The rest go around the corner, and now and then one feels its way along. So a small group leaves the back door free, and a large one closes the house in.
- **The undead walk around buildings** in their way, and none stops inside one.

Checked by `sim-core/tests/exits.rs`: which door, a crowd of more than a hundred at one house, and a house in the way.

Limits: nobody is slowed or crushed by a crowd in a doorway. The record says that a house was broken into but not at which door. When people decide whether to leave, they still go by how many are at the house in all, not by which door is free.

## Part 4: people in the same room

Preston saw orderlies at work beside one of the undead crawling on the floor.

- **Nobody sits by.** With one of the undead on their floor, "stay" and "do as the others do" are hardly wanted anymore, and everybody there decides again at once: run, hide, freeze or fight. In a test over the first hours of an outbreak, one in seven moments of people in that position is still spent like that (58 of 430). Before, it was half.
- **Hiding ends once they are found.** This came out while choosing what to film. Six people hid in a house in Kerens while two of the undead mauled them for more than four hours, and nobody struck back, left or died. Three faults together:
  - Whoever hid went on hiding after they had been found. Now hiding, freezing and shutting themselves away count for next to nothing once one of the undead has got at somebody in the room, and so do plans such as going to a doctor. Everybody of 13 and older can fight for it.
  - **Whoever chose to fight indoors without ammunition was sent back to sitting before the fight began.** The rule was meant for people who shoot from a window. Only the boldest ever used their fists or an axe indoors.
  - Being torn up again and again did not kill. Now each further wound may be the last, more likely the worse somebody is hurt.
- **Who crawls.** Most of those who were bedridden, very old or frail now rise walking; a quarter crawl. Before, all of them did. Those who are badly mauled crawl as before.

Checked by `sim-core/tests/people.rs`, which also has households that are found in hiding, and people already badly hurt.

Films: `60-last-stand` (three people in a house against eight of the undead, with a bat, a knife and bare hands), `62-held-in-the-street` (three people against three of the undead in the street by day: two are held, and one is pulled free) and `63-three-against-two` (in a house, with a bat and a knife). Their moments were chosen again in the retrospective, because the run goes another way since then.

**A household that runs for it** (`64-run-for-it`, and the same at 4 times, the slowest pace the app has, in `65-run-for-it-slowly`): the house of `60-last-stand` a quarter of an hour earlier: seven people have eight of the undead in it, and four of them run for it in one tick. `sim-host/tests/fights.rs` plays such an escape four times: with nobody looking, with the house open and drawn frame by frame at 4 and at 30 times life, and closed and opened again in the tick before and the tick of the escape. All four end in the same state.

## After Astra's first review

Two faults in part 1, both shown by a new test before they were mended:

- **Following through a house.** One after somebody was told where they were for as long as they were near, houses or not. A hidden person was kept before others in plain view, and held it back from a shot. Fights and shots in the street only went by distance. Now all of these need a line that no house is in, and whether it still has somebody is settled before it hears or sees anything else in the tick.
- **A second helping.** One that had had its fill at a door could begin again with the same people in the street in the same five minutes. The street now asks the same question as the door.

Also found: at five minutes a second, somebody who was slow out of a door could vanish in the middle of the street. And in one fight of twelve against twelve, a quarter of the blows are shown before the two are at arm's length (one in thirteen in smaller fights). That was so before and stays for now.

## After Astra's second review

**A house still did not count for groups.** People who stand together fight together, and one of the undead was let in when any one of them was in plain view. From there on it could go for all of them, shooters all fired from the distance of the nearest, and helpers and pursuit did not ask either. With Astra's scene (one behind a house 16 m off, a friend in the open 25 m off) it went for the one behind the house.

- **Each two are asked for themselves.** Before the fight it is worked out who has which of the undead in plain view and how far off. Shots from afar, shots and blows close by, grabs, helping hands, who saw a bite and whom the undead follow afterwards all go by that. Up close it is also no farther than 60 m, as far as people come to one another's help. One that has nobody it can get at does nothing. Whoever of a group has none of the undead in view is not in that fight and has a turn of their own.
- **With stealth off** the undead went for the nearest, wall or no wall, and dropped whoever they were after. Both settings now use the same rule.
- **Some houses were overlooked.** To save time only the eight buildings nearest to the middle of a line were asked, and none whose corner is more than 40 m from its middle was looked for. In a dense street, or along a hospital, one could see and shoot through what was left out. Now every building that the line can touch is asked.

The last came out of a new test (`nobody_in_a_town_is_got_at_through_a_house`). It plays 1,000 ticks of East Navarro and measures for each blow and shot outdoors, by the outlines and not by the engine's own rule, whether a house stands between the two. **Of about 4,200 on the engine before, 46 went through a house. Of about 3,500 now, none**, and none of 23,300 in six towns (seeds 1 to 6). Not counted is one of the undead that is inside a house and meets those who run out of it.

A run of another version of the engine showed one more way: of the undead at a wall, some get at whoever steps out of the door in it, also past a shed or a neighbor's house between them. They have to have a line too now. In a house with a shed at each corner and three of the undead behind each, 9 of 10 were fought at the door before, none now (`nobody_at_a_door_is_got_at_past_a_shed`). It is rare: none of the six towns differs in its first 1,000 ticks.

The group scenes in `tests/mind.rs` go through a whole tick, with stealth on and off and with the friend bitten or not, and fail on the engine before.

Also put right: one that was walking when it turned to a shot was handed to the playback with a time from before the tick. The engine was not affected.

A limit that stays: one of the undead looks at the six nearest people it could notice. If a house hides all six, it does not notice a seventh in that tick.

## Zombies that zip past others

Preston, 26 December, of films 57 to 63: some of the undead have "almost superhuman speed compared to some nearby zombies and living people". The engine moves them ordinary distances (up to about 60 m in five minutes in the benchmark scene). **The playback made them fast**, in three ways (and a fourth, below):

- Whoever was expected at a fight waited, and then covered the whole way at the most that is allowed, 35 m/s on the screen when five minutes take 25 s. The fight also began early in the five minutes. Now they set out as early as they need to at their own pace, and the fight comes late in the tick (it ends at 94% of it, before at 70%).
- One that went from one victim to the next in a fight was given three quarters of a second, for up to 48 m. Now it leaves when it is done with the first, and the others wait up to six seconds for it.
- Whoever still had far to go after a fight had to be there by the next tick. Now they may still be on the way then.

A fourth came to light in the retrospective. **Whoever came to a fight out of view was forgotten there and begun anew where they had set out**, so a camera on their way saw them run by again, up to three times in one tick and with less time for it each time (65 m/s for one family). In the first 750 ticks of the filmed run it happens in 7 of the ticks that were looked at from such a place. Now they come by once (film 66, and `nobody_comes_to_a_fight_twice`: 37 who come from afar, each seen by a camera with all of it in view and one at its edge, and by one that stays on their way and one that leaves and comes back; each pair has them at the same place in every picture).

| On the screen, at 12 times life | Before | Now |
|---|---|---|
| Undead in fights outdoors (209): their fastest half second, median | 17.9 m/s | 8.1 m/s |
| the same, over 20 m/s | 47% | 10% |
| People in them (253), median | 35.0 m/s | 19.0 m/s |
| the same, over 20 m/s | 85% | 41% |

People are still quick at this pace. They flee 100 to 350 m in five minutes, which pass in 25 s, and part of that is the fight. At the slowest pace of the app, 4 times life, those near the benchmark's shooter go 1 to 8 m/s. `sim-host/tests/fights.rs` holds the limits (`nobody_races_to_a_fight`, which fails on the old playback; nobody is counted who was out of view for that half second, and none was), and `examples/paces.rs` measures any place. None of this changes what happens in the engine.

## How an outbreak starts, and how strong it is

**The start.** With one man in an ambulance a county can now be lucky, and Severe should not end on day two. So Hard-won and Severe begin with **eight** bitten people and Catastrophic with **twelve**: the man in the ambulance and grown-ups at home in different households, who think nothing of a bite they got earlier that day. Contained begins with **six**, so that it lasts longer than an evening. The number is a setting, `infection.first_cases`. With four, one trial in four still died out by luck. **Preston chose this start on 26 December**, over one man left to chance and one man who always gets going.

**The strain.** People who fight back once they are found are a much harder match. With the strains of engine 5, all of eight Severe runs in East Navarro were over within 15 days, with 14 to 132 dead. The strains are stronger now (`strain.virulence`):

| | East Navarro and Navarro | Little Tallis |
|---|---|---|
| Contained | 0.5 (was -1.5) | 0 (was -2) |
| Hard-won | 2.5 (was 0.5) | 2 (was -0.4) |
| Severe | 2.5 (was 0.5) | 2.25 (was -0.25); 2.5 until Preston's choice |
| Catastrophic | 4 (was 2) | 4 (was 1) |

## The severities with all of it

Eight seeds each, medians with the lowest and highest. "Part 1" kept the old strains and the one man in the ambulance; "all of 3G" has the new ones, with 2.5 for Severe in Little Tallis (what it is now is at the end of this chapter).

| | Before 3G | Part 1 | All of 3G |
|---|---|---|---|
| Severe, East Navarro: dead, day 1 | 186 (57 to 231) | 49 (8 to 179) | 144 (80 to 277) |
| Severe, East Navarro: dead, day 7 | 1,539 (639 to 2,328) | 1,605 (75 to 1,984) | 1,631 (1,163 to 2,274) |
| Severe, East Navarro: dead, day 54 | 6,571 (5,887 to 7,797) | 5,622 (96 to 7,650) | 6,413 (4,647 to 8,136) |
| the same, of runs that took hold | 6,571 (5,887 to 7,797) | 5,781 (5,018 to 7,650) | 6,413 (4,647 to 8,136) |
| went out by itself | 0 of 8 | 1 of 8 | 0 of 8 |
| Severe, Little Tallis: dead, day 1 | 263 (141 to 512) | 50 (7 to 127) | 407 (148 to 962) |
| Severe, Little Tallis: dead, day 7 | 2,129 (1,544 to 3,697) | 349 (7 to 2,496) | 4,023 (3,107 to 5,368) |
| Severe, Little Tallis: dead, day 54 | 8,284 (7,441 to 9,408) | 3,321 (7 to 7,348) | 8,853 (7,325 to 9,090) |
| the same, of runs that took hold | 8,284 (7,441 to 9,408) | 6,765 (6,265 to 7,348) | 8,853 (7,325 to 9,090) |
| went out by itself | 0 of 8 | 4 of 8 | 0 of 8 |
| Hard-won, East Navarro: dead, day 1 | 145 (77 to 243) | 68 (8 to 256) | 109 (39 to 229) |
| Hard-won, East Navarro: dead, day 7 | 1,444 (1,319 to 2,126) | 1,287 (106 to 2,032) | 1,569 (189 to 1,938) |
| Hard-won, East Navarro: dead, day 35 | 3,493 (2,885 to 4,485) | 2,960 (120 to 3,608) | 2,861 (301 to 3,913) |
| the same, of runs that took hold | 3,493 (2,885 to 4,485) | 3,235 (2,517 to 3,608) | 2,915 (1,191 to 3,913) |
| went out by itself | 0 of 8 | 2 of 8 | 1 of 8 |
| Hard-won, Little Tallis: dead, day 1 | 170 (86 to 396) | 91 (7 to 203) | 201 (38 to 418) |
| Hard-won, Little Tallis: dead, day 7 | 2,028 (989 to 2,739) | 767 (7 to 2,902) | 3,191 (41 to 3,829) |
| Hard-won, Little Tallis: dead, day 35 | 3,444 (1,223 to 5,329) | 1,224 (11 to 4,174) | 3,910 (42 to 5,122) |
| the same, of runs that took hold | 3,444 (1,223 to 5,329) | 3,448 (996 to 4,174) | 4,254 (1,305 to 5,122) |
| went out by itself | 0 of 8 | 3 of 8 | 1 of 8 |

"Went out by itself": never 100 undead at once, and fewer than 400 dead.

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

- **Severe is severe again.** All 16 runs take hold and none ends. In Little Tallis it is worse than before 3G; East Navarro is level with it.
- **Hard-won takes hold in 14 of 16 and is recovered from in all 16.** In the other two the people of the county win early: 42 and 301 dead. That is a story too, so it was left in.
- **Contained is a bad week.** Every run is over within two weeks. With one man in an ambulance most were over by the first evening, hence the six.
- **Catastrophic** leaves next to nobody after five weeks. Two seeds each, to see that it lives up to its name.
- All of Navarro County was not played with the new strains.

**After the first review** the same seeds were played again, 28 runs, not all of them as long and only four seeds where it says so. The tables above were not redone.

| Dead, median (lowest to highest) | Seeds | Day 1 | Day 7 | Last day played |
|---|---|---|---|---|
| Severe, East Navarro | 8 | 95 (67 to 240) | 1,499 (973 to 2,084) | day 14: 2,235 (1,971 to 2,615) |
| Severe, Little Tallis | 4 | 516 (441 to 700) | 4,077 (3,755 to 4,533) | day 14: 4,904 (4,459 to 5,576) |
| Hard-won, East Navarro | 4 | 137 (73 to 188) | 1,372 (984 to 1,776) | day 35: 2,563 (1,986 to 3,156) |
| Hard-won, Little Tallis | 4 | 140 (45 to 261) | 1,615 (364 to 3,187) | day 35: 2,584 (666 to 4,415) |
| Contained, East Navarro | 4 | 36 (20 to 41) | 64 (41 to 106) | day 19: 66 (43 to 114) |
| Contained, Little Tallis | 4 | 28 (21 to 41) | 41 (26 to 57) | day 19: 43 (26 to 60) |

All 12 Severe runs take hold, all 8 Hard-won runs are recovered from, all 8 Contained ones end. A house in the way helps people in East Navarro, where the outlines of the houses are known: in six of eight seeds fewer die in the first two weeks of Severe. Little Tallis has no outlines, so there it changes nothing that could be told from chance.

**After the second review**, with 2.25 for Severe in Little Tallis, the same seeds again (32 runs; those of East Navarro once more after the sheds, which changed nothing before the third day of any):

| Dead, median (lowest to highest) | Seeds | Day 1 | Day 7 | Last day played |
|---|---|---|---|---|
| Severe, East Navarro | 8 | 113 (50 to 275) | 1,471 (1,106 to 1,961) | day 14: 2,265 (1,735 to 2,876) |
| Severe, Little Tallis | 8 | 286 (108 to 780) | 3,371 (2,274 to 5,494) | day 14: 4,687 (3,551 to 7,194) |
| Hard-won, East Navarro | 4 | 143 (44 to 223) | 1,552 (1,238 to 1,874) | day 35: 3,061 (2,466 to 3,405) |
| Hard-won, Little Tallis | 4 | 178 (45 to 373) | 1,857 (100 to 3,480) | day 35: 2,434 (103 to 4,530) |
| Contained, East Navarro | 4 | 33 (20 to 52) | 55 (47 to 145) | day 19: 57 (47 to 151) |
| Contained, Little Tallis | 4 | 29 (19 to 41) | 41 (22 to 83) | day 19: 43 (22 to 83) |

All 16 Severe runs take hold, all 8 Hard-won runs are recovered from (one in Little Tallis goes out early, with 103 dead), and all 8 Contained ones end. That each two are asked for themselves now, and that no house is overlooked, moves no level by more than its seeds differ.

**Severe in Little Tallis, slower.** With 2.5 it killed about twice as many in the first week as before 3G. A strain weak enough to give those 2,100 back is one that often dies out, so there is no slow and sure one. Fifteen days, on the corrected engine:

| Strain | Seeds | Dead by day 7 | Dead by day 14 | Died out |
|---|---|---|---|---|
| 1.5 | 8 | 256 (81 to 3,407) | 261 (82 to 4,644) | 6 |
| 2 | 8 | 2,944 (319 to 4,292) | 3,894 (346 to 6,113) | 2 |
| **2.25** | 8 | **3,115 (1,932 to 5,518)** | **4,007 (3,366 to 7,107)** | **0** |
| 2.5 | 4 | 4,077 (3,755 to 4,533) | 4,904 (4,459 to 5,576) | 0 |

**Preston chose 2.25.** Four of its seeds were played to day 55: 7,005 dead (6,289 to 7,522), 925 to 1,815 still well, 2,457 to 3,399 undead, and none ends.

## Speed

Severe, seed 1, release builds, one run at a time on a quiet computer with 4 cores (the last two side by side):

| | Before 3G | All of 3G | Memory at most |
|---|---|---|---|
| East Navarro, first 4 days | 21.7 ms a tick | 15.6 ms | 79 and 77 MiB |
| Little Tallis, first 4 days | 22.6 ms | 16.2 ms | 66 and 63 MiB |
| All of Navarro, first 17 hours | 118.6 ms | 99.0 ms | 311 and 300 MiB |
| East Navarro, first 14 days | 17.1 ms | 13.5 ms | 92 and 90 MiB |

The new rules cost time, and a quicker hash for the engine's tables saves more than that. After the first review the first two take 12.7 and 16.0 ms (two runs of each, 84 and 66 MiB). After the second they take 11.3 and 12.3 ms (79 and 62 MiB), the latter with the slower Severe; the engine before took 13.8 ms in East Navarro on the same day. The runs are not alike: at the end of the first the old engine has 841 undead and the new one 367, in Little Tallis 393 and 1,269. **Not measured on the phone.**
