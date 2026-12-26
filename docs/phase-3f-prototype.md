# Phase 3F: the county as a place (experimental prototype)

An experiment between Phase 3E and Phase 4: the same Rust runs, watched as detailed pixel art from the whole county down to one street. **All four parts are done (26 December 2026).** The answer in short: [keep it, and what to change](#keep-change-discard). One thing is still to come: the last build measured on the phone.

| | |
|---|---|
| 1 · The look and the zoom ([PR 38](https://github.com/pres1017/zombieSimulator/pull/38), merged) | One convincing town and neighborhood tied to the county view, day and night, touching and following a survivor |
| 2 · Interiors ([PR 40](https://github.com/pres1017/zombieSimulator/pull/40), merged) | The engine's own rooms in every building, following somebody from room to street to room, and seven staged scenes |
| 3 · The outbreak in the environment ([PR 41](https://github.com/pres1017/zombieSimulator/pull/41)) | Lasting traces of what happened in a place, and its way from ordinary life through collapse to recovery |
| Between them, in PR 41 | [Four looks from close by](phase-3f-close-look.md), of which Preston chose D, and [fights one can watch](phase-3f-combat.md), which he accepted |
| 4 · Performance (PR 41) | [Measurements, limits, and what to keep](#part-4-performance) |

Nothing here replaces the 3E app: the prototype is an app of its own (`zomSim look`, version 0.3.N) and installs beside it.

## What the outbreak leaves behind

**A place keeps what happened to it.** Blood, broken glass, trodden ground, cars left with a door open, roadblocks and yards nobody mows come from events of the run at that place and stay after the undead have moved on. Two runs with the same people and streets look alike on the first evening and are told apart at a glance three weeks later.

![The hospital corner and a church on day 21 of a contained and of a severe outbreak](phase-3f/same-place.jpg)

East Navarro, seed 1, day 21, nothing staged; only the light was set to 17:00. The church was a shelter in both runs. In the severe one 328 people died in and around it. In the contained one it was scrubbed, and the stains show where. The cars in the street are those that people came in and never drove home; they stand where the prototype parks a building's vehicles, which is not a traffic jam that the engine recorded.

![A roadblock that was overrun, an emptied store and the hospital with its roof off](phase-3f/marks.jpg)

**Menu, "What was left behind".** Buttons for the places of your run where most happened, and one staged street in two endings, seen from one place: an ordinary evening, the first night, the flight, the collapse, weeks later; and the same street when its people held it. The arrows on the card go from one moment to the next, so the comparison takes seconds. The card says that it is staged.

![The staged street: an ordinary evening, lost, and held](phase-3f/street.jpg)

### What is an event, what is guessed, what is staged

| One sees | Because the run says | Made up for the eye |
|---|---|---|
| Blood on ground and floors, darker with age | Somebody was bitten, scratched or killed there, or died of the infection there; in which room. A siege, a break-in, an overrun roadblock or a lost shelter alone leaves none | Shape, size, direction |
| Trails and footprints that lead away | Somebody dead got up there; out of a building, once nobody undead is left in it | Which way they lead |
| Dark spatter, casings | In a fight there, on that floor, undead were put down (no spatter if none was); shots were fired, and how many. Whoever is shot from a window, or from far off as they come closer, leaves nothing: the log names the one who shot, not where they fell | Exact spots |
| Glass, trodden ground, a wall dirtied by many hands | The building was broken into, or a crowd stood at it, and how many | Which window |
| Cars across the lane, a door open, bags beside them | People left that car there; a wreck was a crash | Door, luggage |
| Barriers and cones, thrown over, the ground trodden | A roadblock stood there, and was overrun | Its exact line across the road |
| Sandbags | The Guard stood there | |
| Carts, groceries and paper before a shop | It was emptied or raided | Where they lie |
| A sign and cones; dropped suitcases, paper, trodden ground | A shelter was opened there; it fell | Where they lie |
| Weeds and a gray house | All who lived there are dead or gone, nobody is in it, and since when | How fast it grows: 16 days until it is as wild as it gets |
| Chimney smoke | The engine says that people there keep a stove, and somebody is home | |
| Pale stains, bodies gone, trash bags, a few panes missing | People came home, went back to work, or crews or the Guard cleared the town, after it happened | That they scrubbed and took the dead away: **an inference**, the engine does not record it |
| Blood that has faded | A storm crossed the county since | How much one storm takes |
| Red dots from far away, and the list of the places where most happened | One for each who died, where they died, once and whatever the cause: also of thirst, hunger, an illness or a wound gone bad. Such a death leaves a dot but no blood. Whoever got out of the county is not among them. After the first 6,000 deaths only every fourth gets a dot; the list counts them all | |
| **A house on fire, a burnt house** | **Nothing: in the staged street alone.** The engine has no fire | All of it |

Time alone does nothing. A county in which nothing happened shows no mark after a hundred days, and that is a test. The other tests: every mark has an event near it, marks are the same after closing and opening a run, whoever was taken away stays away, whatever happens there afterwards, a fight that put nobody down leaves no blood of the undead, blood and casings are only where the run tells of an injury, a death or shots, whoever is shot from a window leaves nothing in the house, a fight indoors is seen on its own floor alone, a scrubbed place keeps a stain, a yard goes wild only when the last of its people is gone, as many are counted as died and each once (at the end of the three 21-day runs of East Navarro 3,734, 3,519 and 228, the same as the engine says), and a staged street gives the run back untouched. The test of the yards came from a mistake: the engine's log tells twice of whoever dies of a bite, and one overgrown yard in twelve still had somebody of the family alive.

### What it costs

Measured on a desktop at the end of 21 severe days in East Navarro (14,934 marks). **Not yet measured on the phone.**

| | |
|---|---|
| Working out one frame | 0.07 to 0.72 ms with the marks, 0.07 to 0.25 ms without, by place and zoom; most from far away, where whole towns are in view. Within a street 0.02 to 0.08 ms more |
| Memory | 1.9 MB; about 0.3 MB in the contained run, measured earlier. It grows with what happens, not with time |
| Drawn at once | At most 3,200 marks on the ground and on floors: this one is firm. On the way to it, marks outdoors aim at 2,600 and long grass and leaves at 3,000, and those two can be passed by a few. 1,500 weeds, 420 puffs of smoke, 400 of each kind of thing. Farther out some of each place are left out, always the same ones |
| A town seen for the first time | Spread over frames, about 250 pieces of work in one, also within a dense block (one event is never split, so the last one can take it to about 261); the longest took 11 ms (at first it was one of 156 ms). It goes on by itself while the run is paused and the camera stands |
| Saves and results | Unchanged: marks are read from the log that is there anyway. Same digests as before |

**For the phone audit in part four:** open a dense hospital late in a severe run while the run is paused, do not touch the camera, and write down how long the view takes until nothing in it changes, the longest frame, and memory.

**Who is taken away, and when.** Each body carries the moment of its death. It goes with the first clearing of that place after that moment and never comes back; whoever dies there later lies there until the next clearing. The same rule holds in the street, inside a building with its roof on, and in open rooms, and it gives the same answer after a run is closed and opened again.

### For Phase 3G: what the marks show that the engine does not have

- **No fire,** so none is shown outside the staged street.
- **Bodies are not taken away by anybody.** The prototype clears them where life has gone on. Burial, or their being left, would be a story of its own.
- **Whoever is shot from a window has no place.** The log says who fired and from which building, not where the undead fell, so nothing is drawn. The same goes for those shot as they come across open ground. Of a lookout's long shots the log does give the spot; those are not drawn yet.
- **Damage has no degree.** A building is broken into or not, and repaired at once. Doors, fences and single windows are not known.
- **Cars left on the road do not block it,** and the street before a full shelter fills without anybody being held up.
- **Things people carry** are known as supplies and never dropped, so the luggage is invented.
- **No ordinary day before the outbreak** in a run. Only the staged street has one.

## Interiors

**Every building opens.** Touch one and come close, or follow somebody who goes in, and the roof comes off. The rooms are the ones the engine already reckons with (`sim_core::tick::rooms`), and everybody is drawn in the room the engine has them in. Pictures: East Navarro, severe, seed 6096. In the first the run stands at day 1, 11:35, and the light was set by hand to show evening and day; nothing else is staged. The three pictures below were taken before the infection rule (PR 39) came into this branch. The same seed goes another way since, so films 14 to 16 show other people: a family of six fleeing one house for another (seed 1), and the hospital being overrun on the first night (seed 7).

![A house, apartments, a grocery store and a pharmacy with their roofs off, and who is in which room](phase-3f/interiors.jpg)

**Following Tonia Burt, 38, an orderly at the hospital in Kerens.** She runs out of a kitchen with the undead in the house, down the street and into another, where she falls in with another family. One film goes from her room out to the whole county and back, with her still chosen.

![Five moments of a woman fleeing from one house to another](phase-3f/follow-indoors.jpg)

**The hospital, day 1, 11:15.** Upstairs people hold ward B while 15 of the undead are in the supply room below. The card tells who is where, who hides, and behind which doors. Buttons on the left change floors.

![The upper floor of the hospital, with the rooms and people on the card](phase-3f/hospital.jpg)

**Explore interiors,** in the menu during a run, leads to a building under attack right now, to a few of every sort, and to seven staged scenes:

![Four of the staged scenes](phase-3f/staged.jpg)

| Scene | What it shows |
|---|---|
| Behind the bedroom door | A family shuts itself in with the undead in the house |
| Through the kitchen window | Somebody is caught alone, another gets away |
| Out by the other door | Leaving by the back while they come in at the front |
| A hospital, room by room | Room after room is lost, and its dead get up |
| In the next room | Hiding while they search the house, and being missed |
| Out into the street | They have to leave, are seen, and bring the undead back to their own door |
| One door for all | Many people, one way out |

They play in buildings of the run's own county, with a cast made up for them, under a label that says so for as long as they last. The run stands still meanwhile and is untouched.

### Large buildings

The engine gives a floor of a hospital five or six rooms, whatever its size. In the hospital of Corsicana, 17,000 m² a floor, the "emergency room" is 4,500 m². It was drawn as that: one hall, with a row of beds along the wall. The same was true of schools, factories, stores, offices, warehouses, churches and of houses with very large outlines: more than 10,000 rooms of 110 m² or more in Navarro.

![A hospital, a school, the sheriff's department and a grocery store, before and now](phase-3f/halls.jpg)

*All of Navarro, hard-won, seed 1, look D; the hour of the light is set by hand, nothing else is staged.*

- **Divided.** A room as large as a hall is drawn as what such a department is: cubicles, wards, patient rooms and operating theaters, offices, classrooms, cells, motel rooms along aisles, with low walls and ways through. A gym has a court. For the engine, and on the cards, it all stays that one room.
- **Furnished to the end.** Shops, stockrooms, factories and halls fill with shelves and machines in even rows instead of a few at one end. On the few floors above 15,000 m² things stand wider apart, or a phone would have to hold too many at once.
- **Lit where people are.** One person hiding made the engine, and the picture, put out every light in the hospital. No light shows outside then, as before; inside there is one where people work on.
- **An unnoticed zombie keeps its distance.** The engine settles encounters by building and floor. So staff can go on working for hours in the room that one of the undead is in: in the run above 56 people did between 03:05 and 05:05. In a hall it is now drawn as far from them as there is room. Whoever knows of it, and flees, fights, hides or freezes, has it before them as before.
- Checked by tests: every kind of large building, of two shapes, has no bare hall, and one can walk from the entrance or stairs to the places in it; an unnoticed one is over 6 m away, one that is known of is close. It is the picture's alone, and the digest of a run is unchanged.

| On a desktop, all of Navarro, 89 buildings of all kinds one after another | Before (look D) | Now |
|---|---|---|
| Planning the hospital, and the largest building of the county (177,000 m²) | 82 and 255 ms | 75 and 270 ms |
| Making the mesh, the hospital and the largest at most | 1 and 1 ms | 9 and 18 ms |
| Memory after two rounds, and at most | 914 and 937 MiB | 956 and 967 MiB |

**Waits for 3G:** that staff notice, warn each other and get away from a zombie in the same room; that a wall or a door in between makes a difference; rooms of a believable size in the engine itself.

### Why so many of the undead crawl

Preston saw almost only crawlers. The picture is right. In the first two days 20 to 50% of the undead in Navarro crawl, and in the hospital at one point 37 of 45. Whoever could not walk in life rises crawling: that is 45% of the hospital's patients, everybody of 88 and older and up to half of those from 75 on. So does one in five who was mauled, and legs and torsos wrecked in fights add more over time. Crawlers also last longer, since the ones who walk are put down first.

In a trial, bedridden and old people mostly rose walking, and shot legs still crippled. In six runs of Navarro the share of crawlers after twelve hours fell from 46% to 15%, and after a day from 41% to 24%, without a clear change in how many people were alive a day later. In four runs of East Navarro the later days differed in both directions. **It changes what happens in a run, so it was Preston's decision: it waits for 3G.** Then the severities have to be measured again.

### What is known and what is made up

| From the engine | Worked out from the building, always the same | Only for looks |
|---|---|---|
| Which rooms there are, on which floor, and which lie side by side | How the rooms fill the outline, where doors, windows and stairs are | Furniture, wallpaper, floors, goods |
| Who is in which room, what they do, who hides behind a shut door | Which door leads where | Where in the room somebody stands or sits, and the way they take through it |
| The dead and where they lie, by room | | Which entrance was broken: the engine only knows that one was |
| How strong the walls and doors still are, boarded windows, empty shelves, power | | Furniture pushed against a door |

A room has a stable identity: building, floor and number. So has a door: the two rooms it joins, or a room and the outside. The same building has the same plan in every run and on every device. A plan is made when a building is opened, from the map alone. **Opening one creates no goods, changes no exits, draws no random numbers of the run and sends nothing back.** A test opens hundreds of buildings and plays staged scenes during a run, and the run ends with the same digest as one nobody watched.

### What it costs

On a desktop with a software renderer (`--rooms=4`, `proto/scripts/tools/rooms.gd`). The times to plan are upper bounds, since the drawing kept all four processors busy.

| | |
|---|---|
| Planning a house | 0.4 to 2 ms, once |
| Planning the largest (a school, a factory, the hospital) | 12 to 64 ms while drawing; 8 ms with the processor to itself |
| Making the walls and furniture to draw | under 1.1 ms, when opened, turned or changed |
| Preparing a frame in play, a house open or the same place closed | 1.7 ms and 1.7 ms |
| The same with the hospital open | 3.2 ms (closer view of more people, not only the rooms) |
| Kept of a plan | 2 to 80 KiB, a school or factory up to 640 KiB. At most six are kept |
| Memory after opening 60 buildings of all types four times over | 564, 565, 565, 565 MiB: nothing piles up |
| All 6,316 buildings of East Navarro planned at once | at most 72 MiB and 6 s. Not needed: only the open one is |

The 45 MiB between the first building (520 MiB) and the end of the first round are mostly squares of town, up to their fixed limit, since the test travels all over the county.

**On the phone** (app 0.3.96, before large buildings were filled): 60 frames a second in a house, in the hospital and while 26 houses were opened one after another, planning a house 1.5 ms at most, memory 816 to 851 MiB in all of Navarro and 826 back in the street. The slowest of the 26 took 0.6 s until everything was there, without a dropped frame. "Measure drawing" under Developer ends with these.

### Less memory for the town as well

The review of PR 38 suspected that squares of town pile up when one travels fast. They did. The app asked for squares and never took a wish back, so it built and kept places long out of view. Now it says each frame which squares it lacks, and only those are made (`--pan=1`, a flight low over six towns, twice; the same desktop):

| | Before | After |
|---|---|---|
| East Navarro: until the view is whole | 28 to 38 s | at most 0.6 s |
| East Navarro: memory at most | 866 MiB | 516 MiB |
| All of Navarro: until the view is whole | | at most 0.9 s |
| All of Navarro: memory at most | 1,607 MiB | 790 MiB |

### Also mended

- Everybody leaned backward when they walked, ran or worked. They lean forward now.
- Lamps no longer bleach people who stand under them.
- The clock goes on minute by minute between two ticks, with the movement it belongs to, instead of jumping by five. Only the display: the engine's step is as it was. News, counts and cards wait until the picture has come as far, also when it is stopped halfway: whoever runs to a house is "on the way" until they are in it. A card opened in the middle of a step leaves out what is still to be seen.
- **Boards go up as they are nailed on.** Three windows in four were drawn boarded, and doors with bars, as soon as somebody had hammered for five minutes. And a wardrobe stood against the door of whoever hid the moment the undead were in the house. Now one window after another is covered as the engine counts the work, boards come off as the place is beaten down, and nothing stands before a door unless somebody did that work. The engine itself is not hasty: in East Navarro (severe, seed 6096) 1 house of 3,084 lived in had any work done by 04:00 of the first night, 58 by noon, 258 two days in. Boarding all of a house takes one person about four hours.

### For Phase 3G: what the rooms show that the engine does not have

Written down, not built. **The main finding: rooms do not decide anything yet.** The engine settles who meets whom by building and floor, and only then, as the last thing in a tick, puts everybody into a room that suits what they are doing. So a wall between two people is true in the picture and in the record of where somebody died, but it saved nobody. A door that makes a difference is the first thing 3G could give to these pictures. Until then the picture fills the gaps with something plausible, which can be wrong in detail.

| What one sees | What the engine has | What it would need |
|---|---|---|
| Somebody crosses a room in seconds and then stands for minutes | A place is a room, a step is five minutes | Short ordered actions while something urgent happens |
| Undead in the room with somebody they do not attack | Chances per tick and floor, not distances | Distance and sight within a room |
| Someone leaves by the front, past the undead there | A building has no exits; one is chosen by the picture, the safer one when there is one | Exits with a state, and a choice among them |
| Undead come in by a door that looks whole | One strength for the whole building, no word on where it gave way | Strength by entrance, and which one broke |
| A shut door that opens the next moment | Hiding belongs to the person, not to the door | Doors that are open, shut, barred or broken |
| No crush at a door | Any number go through at once | Room for so many at a time |
| Nobody holds a door or a hallway for others | Fights are reckoned by floor | Fights by room, and who stands between whom |
| Boards and barricades without a place, or wood and nails to make them of | Fortifying is one number for the building, and takes only time | Barricades as things, at a door or a window, out of something |
| Everybody is in the main room in a run's first moment | Rooms are given out at the end of the first tick | Rooms from the start |

The seams for it are there. The picture asks for a building's rooms, doors and who is where in one place (`plan.rs`, `indoors.rs`), so positions or door states from the engine can replace the made-up ones without a change to the drawing.

## What it looks like

All pictures are the prototype at work: East Navarro, hard-won, seed 1, at the hour on the clock. Nothing in them is staged. They were taken on Linux with a software renderer, in the size of a Pixel 7a or a desktop window (`godot/proto/tools/shoot.sh DIR` takes them again).

**Day 4, the pharmacy in Kerens.** The undead at the doors, the bodies, the broken front of the sheriff's office and the boarded windows are all what the run holds at that moment.

![Undead and bodies outside the pharmacy and the sheriff's office](phase-3f/pharmacy-day-4.jpg)

**One zoom, county to street.** From above with north up, the camera leans over and turns as it comes nearer.

![Six pictures from the whole county to the storefronts](phase-3f/zoom.jpg)

**Dusk and night.** Windows and street lamps are lit where the run has power and somebody at home.

![The county, the neighborhood and the storefronts at dusk and at night](phase-3f/dusk-night.jpg)

![The neighborhood at dusk on a wide screen](phase-3f/neighborhood-dusk.jpg)

![The neighborhood by day on a wide screen](phase-3f/neighborhood-day.jpg)

**Following Alvaro Moreno, 33**, walking into Kerens with his parents, at 12 times real time.

![Three moments of a man walking with his family beside a road](phase-3f/follow.jpg)

## After the first look on the phone

The first build (0.3.48) was judged on a Pixel 7a on 2026-12-24. What was wrong, and what was done (left before, right after; the same run, place and minute):

**Buildings stood in the road and in each other.** They were drawn where the map has them, and the map's outlines (made into rectangles) overlap. In East Navarro 308 pairs overlapped and 270 buildings reached into a road or its sidewalk. Now a building gives way by losing a strip or by moving a little, and none overlaps or stands in a road any more; a test holds that. About 490 of 6,316 lost more than a twentieth of their size, and about 50 moved by more than 8 m. That is only in the picture: the run still has them where the map does. In all of Navarro, about 3 pairs among 31,873 buildings still overlap.

![Church, store and hospital before and after](phase-3f/before-after-buildings.jpg)

**The undead went through walls and all stood alike.** They keep clear of walls now and walk around buildings. They had 8 pictures; then 34, in 11 manners: three gaits, four ways to stand about, four at a wall. Each keeps its own.

![A crowd around a house before and after](phase-3f/before-after-undead.jpg)

**Everyone stood still and then shot to the next place, like a swarm.** A tick is five minutes, in which someone can walk 400 m, and all of them set out at the tick and arrived with it. The first answer was a walking pace with the middle of long ways left out, fading out and in. The fading was worse than speed, so the refinement below replaced it.

## The refinement (2026-12-24, evening)

After the look was approved in principle, with a list of what to mend before the next step.

**Movement without fading.** Everyone who is out of doors goes all of their way in sight, as fast as the pace demands: at 60× an ordinary walk looks like a run, at Fastest they streak past. Each sets out in their own time and slows for nothing until the next tick has them go on. People keep to roads and go around every wall, through yards if they must; the undead head more or less straight for what they are after, around walls but over streets, yards and fields. They fade only at a door, at a car, or when they come from more than 700 m away (2,100 m at Fastest). People walk to the car they board and get out of it where it stands. Whoever falls gets there first, and whoever gets up does so where they fell. A test follows everybody in the middle of Kerens over 60 ticks at six paces: nobody in a wall, no jump, nobody gone from open ground.

**Speed one can see.** Steps go with the ground covered, so nobody slides. There are pictures for running, for the undead lurching after somebody, for reeling, fighting and cowering: 74 in all. Cars speed up, brake and lean into corners. One faint picture trails close behind whoever crosses the screen faster than 900 pixels a second; it goes by what is seen, so nobody has one beside a camera that keeps up with them, and whoever is followed never does. (There were three, from a third of that speed on. They read as more people.) The camera keeps up with whoever it follows, and with a car all the way.

![The same crowd at one minute a second, with three trails each and without](phase-3f/fastest.jpg)

**No more four-armed corpses.** The lying and crawling pictures had reaching arms drawn on top of hanging ones. All of them were drawn again with two, and the program that draws them now stops if a limb would be cut off by the frame. Checked at full size: man, woman and child, eight sides each.

**Parking lots.** One piece of code (`parking.rs`) now says what is paved before a building, where the marked places are, and where vehicles stand. It goes out from the front wall only as far as the ground is this building's own, and ends before the sidewalk, at whatever angle the road runs. Only whole places with room to turn in are marked. In East Navarro that makes 10,874 places and 1,788 drives. Tested for all of them: no paving in a road or under another building (a drive's end lies up to 1.5 m under the road's own surface, where nobody sees it), no car in a wall. Of 4,152 vehicles 6 still overlap another.

![A store's lot between two streets, and houses with their drives](phase-3f/lots.jpg)

**Things in things.** Bodies and people keep off marked places, drives and lanes. Poles, lamps and hydrants keep out of crossing roads, drives and walls, and wires run only between poles that are there. Fences leave drives and walks open. Trees keep off everything paved. School buses, ambulances, fire engines and playgrounds stand only where all of them fits.

**Behind buildings.** A soft window opens in roofs, walls and treetops before whoever is followed, and moves with them. Everyone else behind something shows through it faintly, only from close by. The mark over whoever is chosen sits just above their head, child or adult, upright or crawling. With rooms (above), a building that whoever is followed enters is opened instead.

![One of the undead followed behind a house, seen through a window in its roof](phase-3f/behind-walls.jpg)

**People and undead.** The undead are paler and grayer, in dull, torn and dirty clothes, and lean, drag and lurch. The living stand upright in clearer colors, run when they flee and cower when they hide.

**Night and captions.** The moon lights roofs, heads and shoulders a little; streets without power stay much darker than lit ones. The news stands on dark glass that is as wide as the words.

**Lights tell the truth.** Windows, signs and porch lights are lit only where there is power (or a generator) and somebody up who does not hide. They are dark where people hide, where a group keeps its home dark, and where all are asleep, as the engine reckons what the undead can see. A street lamp goes with the power of the nearest building; those more than 60 m from any used to burn on through a power cut. Shops with power leave a light on, which the engine does not count.

What the undead see in the engine: people out of doors within 35 m by day and 12 m by night (less for the careful), and by night lit homes within 250 m and floodlights within 900 m. Buildings do not block their view of people, and street lamps do not help it.

**Roads out of the county.** The map is a rectangle about the county, and I-45 and the other ways out ended at the county's line, in a field. They are now drawn on to the edge of the map (`beyond.rs`). Only drawn: the run does not know of them, and who drives out is gone at the line.

### Films

`godot/proto/tools/film.sh DIR` makes twenty MP4s from the running app and a manifest with seed, ticks, pace and commit. On GitHub the workflow `films` makes them when `godot/proto/films-wanted.txt` changes, or by hand once the workflow is on the default branch. Every frame is 1/30 s of play after the last, however long it took to draw, and no frame is made up between two. So they show the app's true timing at 30 frames a second, and say nothing about how fast the app is. "Fastest" in them is 45 ticks a second, which is what the phone reached. The five films of speeds show one crowd of the undead from the same moment, 3 s before it sets out. In the film of vehicles a line says where the camera changes cars. Films 14 to 17 are of interiors; 17 is of the staged scenes and says so throughout. Film 18 is the staged street, lost and held. Films 19 and 20 show the hospital's street from one place at five in the afternoon of nine days, in a severe and in a contained run; the manifest lists the cuts.

## Trying it

**Phone.** Install `zomsim-look-0.3.N.apk` from the newest `godot` run on this branch. New simulation, East Navarro.

**Desktop.** With Godot 4.6.3 and Rust: `godot/tools/build.sh lib`, then `godot --path godot res://proto/town.tscn`.

| | |
|---|---|
| Drag, pinch or wheel | Move and zoom |
| Tap | Open whoever or whatever is there. Follow is on their card. A building tapped from close by opens, with buttons for its floors |
| The day and hour | The counts, and Save |
| Below, left | Find someone, news |
| Below, middle | Slower, play or pause, faster: 4×, 12×, 1 min/s, 5 min/s, 30 min/s, fastest |
| Below, right | A quarter turn, to see what a house hides; back to the whole county |
| ··· then What was left behind | The worst-hit places of your run, and one staged street, lost and held |
| ··· then Explore interiors | Buildings to look into, and the staged scenes |
| ··· then Developer | Frame times, Measure drawing, the size of the pixels |

## What is real and what is made up for the eye

| From the run | From the map, always the same | Only for looks |
|---|---|---|
| Everyone out of doors, what they do, bodies where they fell, who turned into whom | Where each building stands, its size and what it is (OpenStreetMap), roads, lake | Faces, hair and clothes: drawn from age, sex and job, and kept after turning |
| Cars, who drives them and whether they were left | | Walls, roofs, porches, fences, trees, fields, water towers, school buses, ambulances by the hospital |
| Power, homes with people in them, breached and boarded buildings, undead at doors, what happened where ([above](#what-is-an-event-what-is-guessed-what-is-staged)) | | Steps between one tick and the next, when somebody sets out, and small movements of those who stay |
| | | A building's exact outline, where the map's would stand in a road or in another building |

Nothing of it goes back to the engine. A run watched from the street, touched and followed ends with the same digest as one nobody looked at (`rust/sim-host/tests/proto.rs`, and the app's own checks, which also pass for the prototype).

## How it works

- **Low, flat geometry and hard pixels.** Buildings, streets and cars are a few boxes each, seen by a camera without perspective and drawn into a small picture (a third of the phone's pixels each way) that is shown enlarged. People and trees are flat pictures facing the camera. That gives pixel art that can be zoomed and turned without drawing each building by hand.
- **Squares.** Rust builds the county in squares off the main thread: 256 m ones with everything, 1 km ones with less for the town view.
- **Light.** One small picture from above holds every lamp and lit window; each surface looks its light up there. So a hundred lamps cost what one does. Shadows are the same shapes laid flat on the ground.
- **Original art.** `godot/proto/art/*.py` draws every surface, window, sign, plant and person. The reference boards are not in the repository or the app. The font is Barlow Condensed (OFL).

`rust/sim-host/src/proto` is the engine's side, `rust/sim-godot/src/proto.rs` the binding, `godot/proto` the rest. Of the 3E app only the seams changed: `main.gd` makes its parts through functions the prototype overrides.

## Measured

**On a desktop: 4 cores, no graphics card.** The frame times say nothing about a phone, since the processor does the drawing. What carries over is the work beside it. Window 1080 × 2400, medium pixels.

| | 3E app, East Navarro | Prototype, East Navarro | Prototype, all of Navarro |
|---|---|---|---|
| Preparing a frame, mean at the worst zoom | 0.6 ms | 4.4 ms | 7.6 ms |
| Draw calls at most | 150 | 299 | 290 |
| Memory at most | 394 MiB | 702 MiB | **1,049 MiB** |
| Ticks a second at Fastest | 51 to 62 | 60 to 64 | 4 to 12 |
| A square of town, built off the main thread | | 3 to 6 ms, 13 to 34 ms at worst | |

East Navarro was measured on day 4, all of Navarro from its first evening. The simulation runs as fast under the prototype as under the 3E app.

**On a phone: Pixel 7a, build 0.3.48**, East Navarro, catastrophic, seed 7587, by "Measure drawing" (2026-12-24):

| | |
|---|---|
| Frames a second, all 12 stages from street to county | 60 (mean 16.7 ms; 99 of 100 frames under 24.5 ms in the worst stage; longest single frame 144 ms) |
| Preparing a frame | 1.3 to 5.3 ms |
| Draw calls at most | 118 |
| Memory at most | 597 MiB, of it 112 MiB graphics |
| Ready to play | 0.6 s |
| Ticks a second at Fastest | 42 to 52 |
| Heat | no throttling |

The changes since then have been measured on a desktop only (a street in Kerens, the engine's part of a frame, before and after the refinement):

| | Before | After |
|---|---|---|
| Moving all in view, 4× to 5 min/s | 0.16 to 0.20 ms | 0.10 to 0.13 ms |
| The same at 30 min/s and at Fastest | 0.23 and 0.25 ms | 0.19 and 0.40 ms |
| Longest single frame of it | 1.9 ms | 2.2 ms (4.8 ms at 30 min/s) |
| Taking in a tick | 0.21 to 0.27 ms | 0.03 to 0.06 ms |
| A square of town, built off the main thread | 1.5 ms | 3.5 to 5 ms |

The faint figures behind walls are one more draw call from close by.

**All of Navarro on the same phone, build 0.3.60**, catastrophic, seed 4298, day 2 to 3 (2026-12-24):

| | |
|---|---|
| Frames a second, all 12 stages | 60 (99 of 100 frames under 30.5 ms in the worst stage; longest single frame 150 ms) |
| Preparing a frame | 3.2 to 7.7 ms, 18.5 ms for 1 in 100 at worst |
| Memory at most | 942 MiB |
| Ready to play | 3.6 s |
| Ticks a second at Fastest | about 2 (440 to 700 ms each), 10 minutes a second |
| Heat | light, no throttling seen |

**All of Navarro again, build 0.3.96**, look D with interiors, severe, seed 1457, day 1 to 2 (2026-12-25):

| | |
|---|---|
| Frames a second, all 12 stages and 5 with interiors | 60 (99 of 100 frames under 22.3 ms in the worst stage, under 47.2 ms in the worst ten seconds of play; longest single frame 148 ms) |
| Preparing a frame | 2.5 to 7.3 ms, 21 ms for 1 in 100 at worst |
| Memory at most | 941 MiB, of it 224 to 251 MiB graphics; 678 to 851 MiB while measuring |
| Ready to play | 4.2 s |
| A tick | 420 to 540 ms, 801 ms at most: about 2 a second |
| Saving | 0.7 s, once 3.6 s (on its own thread) |
| Heat | light (status 1), no throttling seen; battery 23 to 17% |

The peak is that of 0.3.60, although a desktop needs half as much since then. The long save is explained in [part 4](#saves). Where the peak comes from on the phone, and what the filled large buildings and the fights cost there, the next report will tell: **neither has been measured on the phone.**

**Against the goals, as of then** (now: [part 4](#against-the-goals))

| | |
|---|---|
| 30 frames a second, better 60 | **Met on the phone: 60** in East Navarro and in all of Navarro |
| Under 1 GB | **Met on the phone** for East Navarro (597 MiB). **Met there for all of Navarro too** (942 and 941 MiB), with little to spare; a desktop with a software renderer took 1,049 MiB |
| Ready in under 15 s | **Met on the phone** (0.6 s, all of Navarro 3.6 to 4.2 s) |
| At least 10× real time | Met: every pace but the new 4×, which is there for watching a street |

## What I would judge it by, and what is missing

- **Works:** the storefronts at dusk, the town from above, the water tower and the pharmacy as landmarks from every distance, a crowd at a door.
- **A tick is five minutes.** Between two ticks people walk a route that is made up. At 12× that takes up to 25 seconds; at Fastest it is far quicker than anyone runs, and many ticks pass within one way. Street-level watching would gain most from finer movement in the engine.
- **Only one building is open at a time,** and one floor of it. Whoever goes upstairs takes the view along when followed.
- **Streets are emptier than on the boards.** The map's lots are far apart, and few people are out.
- **People are small** at neighborhood zoom, about 20 pixels. Undead differ by stance, step, pallor and blood, best seen from the street.
- **Houses are too large and too plain.** Half of them cover more than 260 m² on the map, sheds and barns included, so they look like halls, with long blank walls and roofs. Extra wings, porches and roof shapes would help; so would guessing which outlines are really two buildings.
- **Crowds in the open are spread evenly.** They have no knots, no front and no stragglers, since a tick only says that they are about there.
- **In the woods, trees cover whoever is under them.** Those who are followed are seen, the others only faintly from close by.
- **Where a building has more vehicles than places,** they stand in the lanes of the road before it, also on both sides.
- **A car at rest in a lane** can have somebody walk through it, since ways go around walls and not around cars.
- **Shops can face away from the main road,** and some have no room for a lot at all.
- **Field edges are stepped,** and single plowed squares lie among houses.
- **No ordinary day to watch before the outbreak.** The run begins on its first evening, as in 3E.

## Part 4: performance

Measured on 26 December 2026 with the whole prototype: look D, interiors, marks and fights. **All of it on a desktop with 4 cores and no graphics card.** Its frame times say nothing about a phone and are left out. What carries over is memory, draw calls, and, about 1.6 times as long on the Pixel, the engine's ticks. Memory is higher here, since the drawing is done by the processor too: the run that the phone measured last (all of Navarro, severe, seed 1457, from tick 282) took 941 MiB there and takes 1,170 MiB here, 230 more. **Where the phone is estimated below, that is what is taken off.**

### Two leaks of a kind, found and closed

Nothing piled up without end, but the app held on to memory it had finished with:

- **Opening a saved run.** While a run of all of Navarro is read back it takes 499 MiB for a moment, and 224 MiB once it is open. The system's allocator kept the difference to the end. Nobody had measured a *reopened* large run before; from day 4 on it came to **1,427 MiB** here, far above the limit.
- **Making a view of the town** takes much more than what is left of it on the graphics card.

Both are handed back now: once a run is open, and one second after a view is whole, on the thread that makes the views (6 to 16 ms, no save, result or picture changes). The same workload here ends at **1,051 MiB instead of 1,427, and never passes 1,209**. For the phone that would be about 980 MiB at most and 820 at the end (estimated). Whether it gains as much is not known: its allocator is another one, and is asked in its own way.

### Runs: contained, at the peak, recovering

Before and now: without and with the two fixes. Frames were measured before them, one run at a time. Seed 1, reopened from a save, then: ten ticks of fights from close by, every zoom at rest and at Fastest, a house, the hospital, 25 roofs one after another.

| | Living, undead | A tick, engine alone | Preparing a frame, worst zoom and street | Draw calls at most | Memory at most, before and now | At the end, before and now |
|---|---|---|---|---|---|---|
| East Navarro, contained, day 9 | 8,128, 10 | 13 ms | 5.6 and 1.1 ms | 298 | 770, **728 MiB** | 769, 715 MiB |
| East Navarro, severe, day 4 | 7,020, 863 | 16 ms | 6.7 and 2.0 ms | 301 | 820, **753 MiB** | 820, 754 MiB |
| East Navarro, severe, day 21 | 4,577, 1,856 | 15 ms | 9.8 and 1.6 ms | 300 | 887, **786 MiB** | 887, 787 MiB |
| East Navarro, hard-won, day 26, recovering | 4,788, 10 | 12 ms | 10.1 and 1.3 ms | 300 | 883, **779 MiB** | 883, 754 MiB |
| All of Navarro, severe, day 4 | 43,992, 1,923 | 244 ms | 14.8 and 2.5 ms | 287 | 1,427, **1,209 MiB** | 1,427, 1,051 MiB |

A run's own part is small: 42 to 70 MiB for East Navarro, at most 351 MiB for all of Navarro, and it grows by 5 MiB from day 3 to day 45. At its peak an outbreak costs about twice as much per tick as on the first evening in East Navarro, and three and a half times as much in all of Navarro. After the first days it no longer gets dearer, and recovery costs less than the peak.

### How many people

| People | A tick, engine alone, once the outbreak is under way | A tick on the phone | A day at Fastest on the phone | Memory of the engine | Of the app, at most |
|---|---|---|---|---|---|
| 5,000 (synthetic) | 8 to 9 ms | about 12 to 15 ms, estimated | about 4 s, estimated | 42 MiB | 709 MiB |
| 8,922 (East Navarro) | 13 to 18 ms | 19 to 24 ms, measured | 6 to 7 s | 70 MiB | 753 MiB |
| 10,000 (Little Tallis) | 18 to 22 ms | about 28 to 36 ms, estimated | 8 to 10 s, estimated | 66 MiB | not measured |
| 25,000 (synthetic, Little Tallis) | 54 to 70 ms | about 86 to 112 ms, estimated | 25 to 32 s, estimated | 124 MiB | 893 MiB |
| 25,000 (synthetic, Navarro) | 63 to 90 ms | about 102 to 143 ms, estimated | 29 to 41 s, estimated | 220 MiB | 1,110 MiB |
| 57,200 (all of Navarro) | 171 to 253 ms | 420 to 540 ms, measured | 2 to 2½ min | 351 MiB | 1,209 MiB |

- **Real:** East Navarro and all of Navarro, on their own maps with their own number of people.
- **Synthetic:** the others. 5,000 and 25,000 on the invented map of Little Tallis (made for 10,000), and 25,000 in Navarro, so that every household has more room than in truth. They show what a number of people costs, not what such a county is like.
- **Not tested:** more than 57,200 people, and a real county of 15,000 to 40,000.
- **Phone, estimated** from the two sizes measured there: a tick takes 1.6 times what it takes here.

### A fight from close by, played and not played

The tick's fight with the most blows, at 30 pixels to the meter and a minute a second, ten ticks in turn with and without.

| | Most in one fight | Preparing a frame, played and not | Draw calls | Whole frame here, played and not |
|---|---|---|---|---|
| East Navarro, day 4 | 9 | 0.66 and 0.55 ms (99 of 100 under 0.8 and 0.7) | 59 and 59 | 28 and 28 ms |
| 25,000 people, day 4 | 28 | 1.62 and 1.31 ms (99 of 100 under 2.0 and 1.6) | 86 and 82 | 40 and 39 ms |
| All of Navarro, day 4 | 20 | 3.21 and 2.42 ms (99 of 100 under 3.6 and 2.6) | 70 and 78 | 38 and 39 ms |

A fight is a matter of the engine's county-wide list of them, not of the picture: draw calls and frame times are the same with and without. In all of Navarro the list is long, hence 0.8 ms. It could be shortened to those in view if it ever matters.

### In and out of buildings

Twenty-five roofs one after another while the run plays at Fastest: the slowest took 0.7 s to open, working out a plan at most 4 ms and its mesh 6 ms, and in a run without the fixes, where nothing is handed back in between, memory grew by at most 4 MiB from the first to the last (East Navarro, day 4), and by none in all of Navarro. The closing animation is most of the 0.7 s. The largest buildings are in [the table above](#large-buildings).

### Watched and not watched

The same digest at 400 ticks whether nobody looks, the camera flies about, buildings are opened or fights are played, and for a run killed and resumed (`8800dbdf…`, `godot/tools/check.sh`, on every push). Playback is in no save.

### Saves

Saving all of Navarro takes 0.5 s on its first day and up to 1.1 s on day 3 here (with three other runs at work), on the run's own thread, and 28 MiB more for that time. The one save of 3.6 s on the phone is that, on a slower processor and storage: the picture goes on, but the run waits. East Navarro: 0.1 to 0.2 s.

### Against the goals

| | |
|---|---|
| 30 frames a second, better 60 | **Met on the phone** up to build 0.3.96: 60 in East Navarro and in all of Navarro, with interiors. Fights and the filled large buildings came later and **have not been measured there** |
| Under 1 GB | **Met on the phone** for East Navarro (597 MiB) and for the first two days of all of Navarro (941 MiB). **Not certain for all of Navarro later on:** on day 4 to 5 the desktop takes more (1,209 MiB for a moment, 1,051 at the end), and the phone about 980 for a moment, estimated. 25,000 people on Navarro's map: 1,110 here, about 880 on the phone, estimated |
| Ready in under 15 s | **Met**: 0.6 s, all of Navarro 3.6 to 4.2 s on the phone |
| At least 10× real time | **Met by far:** East Navarro about 45 ticks a second on the phone, or 3 to 4 simulated hours a second, a day in 6 to 7 s. All of Navarro about 2, or 10 minutes a second, a day in 2 to 2½ minutes |
| Heat | Light in all three reports from the phone (status 0 to 1), each of a few minutes. **A long session has not been measured** |

### What is asked of the phone

One run of **"Measure drawing"** (··· then Developer) with the last build, in all of Navarro, severe, from day 1 or later. It now also measures fights from close by, tells memory by what it is for (the run and the pictures, Godot, graphics, the code), what was handed back, and the peak while opening. It takes about three minutes, and the result is on the clipboard.

### To do it again

`godot --path godot res://proto/town.tscn -- --bench=FILE --county=navarro --severity=severe --seed=1 --at=300`, or `--open=FOLDER --save=NUMBER` for a run made with `zsim run`, and `--people=N` for a number of people that the county does not have. The engine alone: `zsim run DIR --new --config configs/navarro.yaml --severity severe --set run.seed=1 --ticks 1152 --every 288 --daily FILE`.

## Keep, change, discard

**Keep.** The whole prototype as the way to watch a run, and with it look D, the squares of town made off the main thread, one open building at a time, marks read from the log, and fights played from what the engine records. Nothing of it touches a run.

**Change before or during 3G.**
- What the undead notice, choose and remember, and what a shot does: [decided](phase-3g-proposals.md), and first in 3G.
- 3G adds state to people and undead. A tick of all of Navarro already takes half a second on the phone, so what is new has to be asked of those near something happening, not of everybody.
- True outlines of buildings instead of rectangles (median 1.4 times too large): an engine change, since walls count.

**Change in Phase 4.**
- **Offer the phone counties of up to about 25,000 people.** There, by these estimates, a day passes in under a minute and memory stays under 1 GB with some to spare. All of Navarro runs, but it is slow and has next to none to spare.
- For all of Navarro: only the squares near the view, and the fights in it, instead of lists of the whole county each frame (preparing a frame from mid-height takes 15 ms here at worst, and is what would cost the phone its 60 frames first).
- Buildings with more variety, and an ordinary day before the outbreak.

**Discard.** Looks A to C and "Finer" as choices for players. They stay in the menu until 3G is over, for comparison. The staged fire street as anything but a demonstration: the engine has no fire.

**What Phase 4 can use as it is:** following somebody from the county to their room and back, the worst-hit places, marks that can be asked what happened, and the slow paces at which a single fight can be told.
