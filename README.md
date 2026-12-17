# zombiesim

A headless simulation of a zombie outbreak in one county, from a single bite,
over 100 days, that produces stories nobody scripted. Built from the
*Navarro County Zombie Outbreak Sim Plan*.

The core writes a log; a story miner and a map viewer only read it.

See the [product roadmap](docs/product-roadmap.md) for design priorities and review checkpoints across the Rust port and mobile playtesting.

```
                 config + seed
                       |
   +-------------------v--------------------+
   |  core (one tick, five fixed steps)      |
   |  1 world   2 sound   3 undead 4 living   |
   |  5 encounters / bites / needs / social  |
   +-------------------+--------------------+
                       | events.jsonl.gz, lives.jsonl.gz, frames/
           +-----------+-----------+
           v                       v
      story miner              map viewer
```

## Quick start

```powershell
uv venv .venv --python 3.12
uv pip install --python .venv -e . matplotlib pytest
.venv\Scripts\python -m zombiesim run --seed 1            # full 100 days
.venv\Scripts\python -m zombiesim run --seed 1 --days 10  # shorter
.venv\Scripts\python -m zombiesim run -c configs\small.yaml # small test county, ~7 min
.venv\Scripts\python -m zombiesim run -c configs\navarro.yaml --seed 1  # the real Navarro County
.venv\Scripts\python -m zombiesim run -c configs\navarro_east.yaml --seed 2  # a real corner of it, ~5 min
.venv\Scripts\python -m zombiesim mine runs\seed_0001      # lives worth watching
.venv\Scripts\python -m zombiesim mine runs\seed_0001 --person 1234   # one life, in full
.venv\Scripts\python -m zombiesim direct runs\seed_0001 --stories 3   # casts tied together, told in chapters
.venv\Scripts\python -m zombiesim run -c configs\navarro.yaml --checkpoint-every 5 -o runs\a
.venv\Scripts\python -m zombiesim resume runs\a\checkpoints\day_020.pkl.gz -o runs\a_branch --do kill:1234
.venv\Scripts\python -m zombiesim sweep -c configs\small.yaml --seeds 40 --workers 4   # the spread of outcomes
.venv\Scripts\python -m zombiesim run --seed 1 -s strain.virulence=2      # the worst kind of undead
.venv\Scripts\python -m zombiesim run --seed 1 -s specials.enabled=false  # no special infected
.venv\Scripts\python -m zombiesim map runs\seed_0001 --day 3   # debug PNG
```

Any config value can be overridden: `-s zombies.shamble_mps=0.5 -s county.population=30000`.

## The county

**The real Navarro County.** `configs/navarro.yaml` loads `maps/navarro`, a
map built once from OpenStreetMap: Corsicana's actual street grid and every
mapped building outline (about 31,000), I-45 and the state highways,
Richland-Chambers Reservoir, Navarro Mills Lake and the towns (Kerens, Rice,
Blooming Grove, Dawson, Frost and the rest). Runs load the saved map in a few
seconds; nothing is downloaded or rebuilt per run. Rebuild it (or build another
county) with:

```powershell
.venv\Scripts\python -m zombiesim build-map --county "Navarro County" --state Texas --seat Corsicana --population 57200 --out maps/navarro
```

The raw downloads are cached in `maps/<county>/osm/` (not committed). What the
map doesn't say is filled in and listed in `maps/navarro/build_report.md`:
what each untagged building is used for (from land use, size and setting),
floors, capacity, barricade strength, what's stored inside, farm wells and
generators, prepper bunkers, extra rural homesteads where the map has too few
homes for the population, and stand-ins for places the map lacks (there is no
gun shop or radio station tagged in Corsicana, so a downtown store and office
play them; the biggest warehouse by I-45 plays the food depot). Creeks are
wadeable and stay off the water mask; rivers and lakes block. A river drawn as a
line marks only the 50 m cells it runs through, and a cell holding a mapped building
counts as bank (maps built before this drew them two or three cells wide, through
houses: rebuild with the cached download to narrow them). Lakes are drawn at full
pool, so a 50 m lake cell holding a mapped building is shore, with a strip of cells back
to the land when the house stands further out on a point the grid can't see (339 cells
on Richland-Chambers Reservoir; before, about 90 lakeside homes stood in the water). The emergency
broadcast sends people north on I-45.

**Terrain.** `build-map` also fetches the ground's height from AWS Terrain Tiles (open
data, zoom 12, about 32 m a pixel; about 100 small tiles for Navarro, cached in
`maps/<county>/terrain/`, not committed) and saves an elevation grid with the water grid's
50 m cells (`elev_dm` in `world.npz`, decimetres), plus the projection in `world.json` so
later tools can place things. Navarro runs from 67 m (the river bottoms) to 214 m.
`--no-terrain` skips it, and a map builds without it when offline. `crop-map` cuts it with
the water. The viewer draws it as hill shading (the **Terrain** toggle, with how much the
rise and fall is exaggerated, 4x to start). The simulation doesn't use it yet.

Map data (c) OpenStreetMap contributors, available under the Open Database
License (ODbL): https://www.openstreetmap.org/copyright. The viewer shows
this credit on maps built from OpenStreetMap.

**Tallis County (synthetic).** `county.source: synthetic` generates **Tallis County, Texas**, a fictional
county shaped like Navarro: ~52 km square, 57,200 people, a county seat
(Ashford) on I-45, a creek just north of downtown with a handful of bridges,
three small towns on state highways, four crossroads hamlets, a grid of
county roads with ~5,000 farms strung along them, a reservoir with an
island ~600 m offshore, and stock ponds. Hand-placed-style POIs are
generated, not hand-placed: a hospital, sheriff's office, a gun shop with a
bunker (generator on a timer), a wholesale food depot beside the
interstate (fenced, floodlights), pharmacies, a radio station, a marina,
the island cabin, and a handful of prepper bunkers on farms.

**Small test county.** `configs/small.yaml` is a 24 km, 10,000-person
version for iterating fast (about 7 minutes for 100 days). The generator
scales its distances to the map size. Dynamics don't transfer exactly, so
confirm changes on the full county.

**East Navarro (test county).** `configs/navarro_east.yaml` loads
`maps/navarro_east`, a 28 x 28 km corner cut from the real Navarro map:
Kerens (the seat here), Mildred, Eureka, Navarro, Powell and the north end of
Richland-Chambers Reservoir, about 8,900 people in 3,500 homes. It is real
geography at a sixth of the size: 100 days take about 5 minutes with frames
(about 35 for full Navarro), so use it to try a change and watch it in the
viewer. Every road cut by the edge of the box becomes a way out, named for its
direction ("the state highway east"), and Kerens has no hospital, sheriff, fire
station, pharmacy or gun shop of its own on the map, so buildings in town play
them (listed in `maps/navarro_east/build_report.md`). Outcomes run a little
gentler than the full county, because the town at the start is small and a
way out is never far. On 12 seeds the median is 9.1% living
(middle half 7.7-30.0%), the undead die out in 3, and about 2,150 people get out
(10.5%, 7.7-49.2%, 4 and 1,700 before hunger could split groups).
So confirm a tuning change on Navarro. Cut another corner, or re-cut this one
after rebuilding Navarro, with:

```powershell
.venv\Scripts\python -m zombiesim crop-map --map maps/navarro --box 48000,16000,76000,44000 --name "East Navarro" --seat Kerens --out maps/navarro_east
```

The box is in metres in the source map's coordinates (x0,y0,x1,y1, with y
running north). Population is set from the homes kept (2.55 people a home),
and the report gives the number to put in the config.

`county.world_seed` fixes the map; `run.seed` varies the people and the
outbreak. So sweeps run many stories in the same place.

`county.source: map` with `county.map: <dir>` loads any map saved by
`build-map`.

## How it works

**Sound is the whole game** (`sound.py`, `zombies.py`). Every tick, emitters
(engines, gunshots, dogs, screams, generators, talking leaking from
buildings, a combine, an air horn, tin cans on a string) are stamped onto a
100 m grid; each cell remembers its loudest source. Zombies walk toward what
they hear, remember it with fading interest, chase people they can see at
short range (35 m by day, 12 m at night), go toward lights at night only if
they hear nothing, stand still in silence, and fall in with neighbors that
are moving (Vicsek-style flocking), which is what makes a quiet crowd drift
as one mass.

**Crowds moan.** Every crowd of 20+ moans from its center; range and
loudness grow with its size (about 400 m for 100 of the undead, up to 2 km).
Moans live in their own field and are the lowest-priority sound: a zombie
only follows one when it hears nothing else and sees no light, a moan target
carries low interest so any real sound takes over, and a zombie ignores its
own crowd's moan (out to half its range) so a big crowd can still wander off
together. Each place hears the biggest crowd in earshot, so stragglers and
small crowds drift into big ones: that is how hordes grow. The living hear
a horde coming, and it frightens them. A crowd moans only while it has reason to:
each of the undead counts by how lately it had a sign of the living (saw or chased
someone, heard a real sound, smelled someone through a wall, pressed on an occupied
house), fading over `zombies.hope_days` (1 day). A crowd that has burned through a
town goes quiet and stops pulling in more of the undead, and its members grow
restless: past a day with nothing, most start to wander off and keep going
(`zombies.restless_*`, up to four times the usual urge), while a third never do and stand where the last of the
living were. The urge goes out of them as they rot: wandering scales with their condition
squared (`zombies.wander_rot`), so weeks in, the long-risen mostly stand where they stopped
until something draws them. The undead don't drown: in deep water (lake, ponds) they walk the bottom at under a third of
their pace. A shot that hits but misses the head, or a swing that finds a knee, can cripple one:
it crawls at a fifth of its pace, falls behind any crowd on the move, and grabs less often. At a
building they have heard noise from, they press; above the walls' holding
capacity the barricade breaks and they pour in, floor by floor.

**Character comes from a few numbers** (`humans.py`, `population.py`).
Everyone has nerve, fitness, and skills (firearm, melee, medical, driving,
farming, mechanic, leadership, survival), plus traits (compassion,
sociability, trust learning rate, independence, violence, attachment to
home). Jobs shape them: deputies, nurses, truckers, farmers, the gun shop
owner. Everyone also has a body weight (by age and sex, from Texas
averages) and a strength (sex, growth, fitness, size, age, work).

**Walking routes.** On foot, people step onto the nearest road (down the
driveway or farm track), follow it, and step off by where they're going. Out in
the country they keep to the roads unless the road is more than
`humans.country_road_detour` (1.6) times as long as cutting across, or the hop
is under `humans.country_short_m` (400 m). Running from the undead, or slipping
away to the farms by someone who knows sound draws them, goes straight across
the fields.

**Walls** (`walls.py`). Each building's footprint (its oriented rectangle from
the map) is a wall, as far as a 5-minute tick can honor one: a walker covers
135-400 m between ticks, so walls don't steer every step, but nobody outdoors
comes to rest on a roof. The undead pressing on a house stand around its walls on
the side they came from, the undead wandering out of a breached house come out
through a wall, and anyone stopped outdoors inside a footprint (other than the
one they're trying to get into) is moved to its nearest wall. Being trapped is
decided by buildings, not geometry: the walls hold or they break, there are
floors to climb, and someone may hold the door.

**Carrying** (`humans.carry`). What a person can carry on foot all day is
body weight x (0.10 + 0.025 x strength), less when hurt, at most 45 kg: a fit
90 kg man about 25 kg, a 75 kg woman about 16, an old woman about 10, a child
2-3. Food weighs 1 kg a person-day as it comes off a shelf and water 3 kg;
guns and rounds count too. Scavenging, errands, trades, clearing parties and
raids take only what fits on the backs that went, plus the car, pickup or
semi they came in if it is parked outside (250 / 600 / 3,000 kg). A full
load costs a quarter of a walker's pace; more than that slows them further.

**Utility AI** (`ai.py`). Each decision builds a short list of options from
the situation, scores each as base x stat fit x situation, drops the ones
whose nerve requirement is above the person's *effective* nerve (fear eats
nerve), and picks with weighted randomness (`score ** (1/T)`). The log
records the list, the scores, what fear cut, and the pick. Options include:
stay, fortify, reunite with family, evacuate, flee, fight, hide, freeze,
scavenge, seek medical help, seek a safe place heard about, go rural, help
others out, seek company, forage/fish, harvest (loud), lure the undead away
with noise, go to the bunker, off-road out of a jam, abandon the car, man a
roadblock, answer a radio call for help, and, once bitten and once they
know what a bite means, isolate / hide it / confess. Someone frozen with the
undead on their floor for two ticks snaps out of it, whatever their nerve: out
the door if the way looks clear (nothing pressing on the building, few of the
undead nearby), otherwise into a room to hide. People sitting tight or following
their leader are not pushed out.

**A plan, and a memory of where the undead were** (`ai.py`, `mind:` in the config).
Without these, every re-think started from a blank slate: someone driven out of a
house by the undead was clear of them five minutes later, chose the same errand
again, walked back into the same undead, ran, and so on every few minutes, for
hours. Now:

- Their last considered choice (and where it was taking them) is their *plan*.
  Running, fighting, freezing or hiding from the undead on top of them interrupts
  the plan without replacing it; once they are clear, the plan is what they weigh
  everything else against, headed for the same place.
- A plan made in the last 3 hours (`plan_hold_hours`) is kept unless something
  else scores 1.6 times as much (`keep_ratio`); an older one is open to second
  thoughts, so the slow drift towards leaving town still happens. Going straight
  back to a plan they gave up in the last 3 hours (`return_hours`) takes the same
  margin. Hiding from a siege with none of the undead inside yet counts as a plan.
- Driven off by the undead, they remember the spot. For 2 hours (`scare_hours`,
  doubled each time it happens at the same spot, up to 8) they avoid the doors
  right where the undead were and the place they were headed if it is close to
  them; and while they are within 250 m of where they ran from, in a place with
  none of the undead inside (a broken door included), they *lie low*: going back
  out is worth an eighth as much, and staying put to wait them out is a choice in
  itself, food or no food. Their plan waits too and is picked up after. Real
  hunger or thirst, or a young child of theirs out there, still gets them moving,
  less eagerly each time they are driven back. People on an errand for others
  wait the same way before setting out again.
- They don't head straight back to the place they just left on purpose, unless
  it is home or their group's base. This stops the ping-pong between two places
  that each look better from the other.
- A follower whose leader is getting everyone out keeps with the leader instead
  of running off alone. Someone who has started to hide or run doesn't lock up
  again for two hours.

`zombiesim mine --person N` folds any remaining quick back-and-forth into one
line ("Goes back and forth (flee / stay), 5 times, until 18:20"). It and the director also
fold repeats: the same run for water, the same patient's dressings, the same daily grudge
become one line with how many more and until when ("...the first of 103 treatments for 40
people through day 38"). With
`mind.enabled=false` decisions are made exactly as before, byte for byte.

**Not knowing what they are** (`know.py`, `know:` in the config). Understanding
used to be a switch: half an hour after the emergency alert the whole county knew
a bite turns you, and soon after that everyone aimed for the head. Now each person
has a level of their own:

| Level | What they think | What they do |
|---|---|---|
| 0 | nothing has happened | carry on |
| 1 | something is wrong: sick people, a riot, a man gone mad and biting | go up to one to help, talk it down or hold it down (`approach`); much less inclined to run, hide, freeze, or sit tight with one in the room; don't know a bite is fatal |
| 2 | they are dangerous, and the bitten turn | keep away, run, lock the door |
| 3 | the rules: only the head stops them | shoot and strike for the head |

They learn it:

- **by seeing it**: someone dying and getting up again (2); living through a fight
  with one (2; a second time, or putting one down, 3)
- **from each other**: talk with whoever is in the same building, a step at a time
  (`talk_p`); family on the phone (`phone_p`)
- **from the broadcast** on a TV or radio with power (`broadcast_p`): for the first
  18 hours after the alert (`confirm_hours`) it says only "violent disturbances,
  stay indoors"; then that the sick are dangerous and a bite spreads it (2); after
  36 hours (`head_broadcast_hours`), to aim for the head (3, taken in by a few)

Everything heard is believed less by the independent-minded. Two more things make
the first days deadly:

- **Turned loved ones.** Someone who sees a husband, wife, child or parent who
  turned in the last two days (`loved_days`), within 60 m or on the same floor,
  may go to them (`went_to_turned`; `loved_p` times attachment, times 1.6 for
  those who don't know they're dangerous, 0.4 for those who know a bite turns you
  and 0.1 for those who know the rules: once people know, it is a thing of the
  first days, and of the most attached). Up close to one of the undead to hold on to
  it or hold it down, each of its lunges lands at least 40% of the time
  (`restrain_bite`).
- **The frail** (70 and over, or fitness under 3) are twice as easy to get hold
  of (`frail_mult`).

East Navarro, 12 seeds, 12 days, against the same build without it: deaths on day
0 2,447 -> 2,829 and on day 1 2,661 -> 2,989. The frail are 22% of the population
but 28% of day-0 deaths, falling to 23% from day 2. Median alive 86.3% -> 80.8%.
The extra undead of the first days carry on as a bigger horde, so later days are
deadlier too, about as much. By the end of day 0, 86% are at level 1; by the end
of day 2, 64% know the rules; by day 6, 96%. With `know.enabled=false` a run is
exactly as before, byte for byte.

What a level means in practice: seeing someone die and get up teaches it only half
the time (`saw_turn_p`; otherwise it was a sick man gone wild). Fighting them teaches
you they are dangerous, and even where to hit them, but not what a bite does: that
takes being told, the broadcast, or seeing it.

**Only a bite** (`know.py`, `shrug_p` and on). Bitten before they know what a bite
means, 85% tell themselves it's only a bite (`shrugs_off`). They want it seen to at a
clinic or the hospital, or they go home to their family. When the fever comes, 60% of
the way to turning (`fever_at`), they lie down wherever they are (`fever`), and the
family member who loves them most sits with them (`sat_with`), on the same floor, when
they turn. Someone who does know, seeing the fever, recognises it (`recognised_bite`);
if they come to understand it themselves (`realises_bite`), the older story takes over:
hide it, confess it, or ask to be shut away.

**Watching the bitten** (`watch_turn:`, `Sim._watching_turn`). Someone seen bitten (another
person in the fight saw the teeth go in) or who told the others, when they die of it, with
someone right there (the same floor, or within 20 m outside) who is awake, able, 13 or over,
and knows a bite turns you: 75% of the time, if one of them knows the rules (40% if they
only know a bite turns you), they are ready and put it down as it rises
(`put_down_turning`). Only 60% of that when everyone watching is family. A bite nobody saw,
hidden, still turns among them. As word spreads this cuts the chain of a household
turning one by one.

**Refuges** (`refuge.py`, `refuge:` in the config). Two hours after the alert the
broadcast names places to go: the hospital, for the hurt, and up to three shelters
(a school or church), each where the most people within 3 km aren't near one yet.
Word spreads by broadcast, by people in the same building, and by phone. Who goes:

- more often: the trusting, the frail, families with children, people alone, and the
  hurt (to the hospital, along with those who think a bite is only a bite)
- less often: the independent-minded, those who know the rules, people with a full
  larder, and anyone with the undead in the street

Once there they wait, as told (`reached_refuge`). A place with two of the undead
inside has fallen (`refuge_fell`, with how and who turned); a day later the toll is
counted (`refuge_toll`). One that holds stops being on the air after 48 hours
(`refuge_closed`) and is left a building full of strangers.

East Navarro, 12 seeds, 12 days, with both against the build before them:

| | Before | Now |
|---|---|---|
| Deaths, day 0 | 2,829 | 3,529 |
| Deaths, day 1 | 2,989 | 5,544 |
| Deaths, days 0-1, share of all | 27% | 34% |
| Frail share of deaths, days 0-1 / day 4+ | 28% / 23% | 29% / 23% |
| Median alive at day 12 | 80.8% | 78.1% |

About 1,900 bites a sweep (of 18,700) are shrugged off; 1,200 people lie down with
the fever and 250 have someone sitting with them. About 1,000 people a run reach a
refuge. Seven runs out of twelve lose one, always to someone turning inside: 4 to 143
dead of the 6 to 283 who were there. The rest hold to the end of the broadcast,
typically with about 130 inside.

On the whole county (Navarro, 57,200 people, 100 days, two seeds, with and without
knowledge and refuges): deaths on days 2-6 were 3 to 7 times higher (the outbreak
takes a couple of days to build there), and alive at day 7 fell from 51,553 to
40,211 and from 56,109 to 50,616. At day 100: 703 against 1,252 alive on one seed,
4,718 against 4,942 on the other, where fewer starved later. Three shelters for
the whole county is too few: Corsicana's drew under 90 people. With
`refuge.enabled=false` (and `know.enabled=false`, which hidden bites are part of) a
run is exactly as before.

**Shelter quality** (`sim.shelter_quality`, `shelter:` in the config). Not every building is somewhere to
wait out the undead. Each gets a quality from 0 to 1: homes, the sheriff's office and the gun shop 1; public
buildings about 0.8; shops with glass fronts 0.65; a gas station 0.5. Outbuildings (a third of the
buildings on the map) go by size: a garden shed, carport or greenhouse 0.1, a garage 0.3, a barn 0.45 to
0.55. Running for cover or getting in off the street, a poor shelter counts as up to 800 m further away,
less the closer the undead are; anything under 0.2 only with the undead right there. Sitting in one with none
of the undead at it, staying put is worth less, and moving to somewhere clearly better within 1.5 km is a
choice. East Navarro, 10 seeds, 12 days: bites in outbuildings 817 -> 521 (in the smallest, 68 -> 18),
break-ins at them 786 -> 649; survival within the noise between runs. With `shelter.enabled=false` a run
is as before.

**Rooms** (`rooms.py`, `interiors:` in the config). Every floor is laid out in rooms
from the building's type, storeys and, for a home, how many live there: a house has a
living room, a kitchen, bedrooms by the size of the family and a bathroom (a farm adds
a mudroom); an apartment block has flats off a hallway; a school classrooms, a gym and
a cafeteria; a hospital an emergency room, a waiting room and wards; a church a nave,
a fellowship hall and a vestry; stores a sales floor, a stockroom and a restroom. The
living are placed by what they are doing:

- shut away, by others or by choice, or hiding: the smallest room that locks
- down with a fever: a bedroom (their own, at home), with whoever sits with them
- asleep: their bed; a family away from home shares one room
- fighting, freezing, or going up to one of the undead: where the undead are
- a crowd at a refuge: the biggest room
- at work: the rooms people work in; at home and awake: the kitchen at mealtimes,
  otherwise the living room, and children to bed after eight

The undead come in by the front (the hall, the sales floor) or get up where the person
died, and every 15 minutes go after the room with the most people in it.

This is phase 1 of interiors (`docs/story-roadmap.md`): rooms you can see. Nothing is
decided by them: a fight is still the whole floor, and no dice are thrown (rooms are
picked by a fixed hash of who and where), so a run with rooms on has the same
outcome as with them off. What changes is what is recorded: frames carry each
person's and each of the undead's room, and `bitten`, `turned`, `fever`, `sat_with`,
`isolate` and `locked_away` say which room (`"room": "back bedroom"`), so the story
reads "Sits with Terry Howard in apartment 1F" or "Harold Moore locks Kenneth Kim in
the bathroom". The cost is about 8% on run time (8 days of East Navarro, 56 s against
52 s, the same 7,799 alive at the end). With
`interiors.enabled=false` the frames and the log are exactly as before.

**Children stay with their own** (`Sim._guardians`, every hour). A child under 13
with a parent or other grown-up of the household in the same building or car is in
that grown-up's group; one with nobody of their own there is taken in by the group
sheltering around them (`took_in`, `child`), so they share its food, and children
under 13 are fed first from what is in the building. Parents with a child somewhere
else go to the child rather than the family's meeting place, nobody 13 or older
leaves the county with a child of theirs missing, and children never walk out on a
group, a raid or an argument on their own.

**Nobody can see the infection timer.** A bite draws a hidden timer
(lognormal, median ~3 h). On the first night nobody knows what a bite means;
people learn it by watching someone turn, or from the alert hours later.
Deputies at bridge roadblocks look for bites and sometimes find them.

**People change.** Nerve rises with threats survived and falls with trauma;
skills rise with use. Trust is directed and per pair, 0-10, moved by events
and scaled by each person's own learning rate. Trust numbers persist after
the other person is gone.

**Groups, knowledge, radio** (`social.py`). Households form family groups;
someone with high nerve and compassion can lead strangers out of a building.
Places become known by visiting, by talk among people sharing a building, by
two-way radio between family members apart, and by enclave broadcasts.
Settled crowds of unrelated people become enclaves with a leader, a gate
rule (skill threshold that tightens as food runs low and loosens only once
it is well clear, and not within days of tightening), noise discipline once
the leader understands sound, and raids on places members have talked
about. Homeowners decide whether to take in a stranger at the door.
Enclaves form only in buildings that can hold a crowd (a church, a school,
a store, a farm; not a house or a shed) and only with 10 days of food a head
(`social.enclave_buildings`, `social.enclave_min_food_days`). An enclave
short of food sends someone to trade with another enclave (ammunition,
medicine, clean water or a skill, for food) before it raids (under
`social.trade_food_days_threshold` days of food a head); the other
leader trades, says no, or robs them at the gate. It raids only when food
is short (under `social.raid_food_days_threshold`, 14 days a head; the
shorter, the likelier, and the less the party argues), and not again for
`social.raid_gap_days` after one sets out.

**Hordes have names** (`hordes.py`). Every three hours the undead outdoors are
counted on a 250 m grid; a crowd of 60+ that holds together for six hours
becomes horde N, and keeps its id from count to count by who is in it. The
log follows each one: formed, split, merged, grew, moved (and what drew
it: the sound, the building, and the person who made the noise), laid siege
to a building with people inside, thinned out. Bites, deaths by the undead and
breaches carry the horde id and the corpse's former identity (`zp`), so a
story can say "bitten by what had been Jack Ward, in the horde Dale's
gunshots drew".

**Looking before you knock** (`Sim._look_ahead`). Walking to a door, people
look at it as they come up (from 300 m by day, 120 m at night,
`humans.look_ahead_m_*`): three or more of the undead milling within 60 m of it,
not only ones at the door or inside, turn them back to look for somewhere else,
and they don't head back for it for 12 hours (`turned_from_door`). So nobody
walks up through a crowd to argue at the gate.

**Errands, debts and bonds** (`intents.py`). Every six hours, a building
where water, food or someone's insulin is about to run out sends its most
able person to fetch it, and every errand ends: back with it, back with
nothing, gave up, bitten, died. Thirsty people walk to a pond, creek or well
once the taps fail; people sheltering together share what they carry. Being
taken in, found, led out, treated or let in at a gate puts you in someone's
debt; turning away or leaving behind someone who dies within a day brings
guilt; trust of 7+ one way and 6+ back between strangers becomes a bond, and
a bonded partner's death is grief. Together these decide who risks
themselves for whom: a leader under threat waits for the slowest follower or
leaves them behind, and when the undead break in, the person most bound to the
others may hold the door while they get out.

**Strain, talk, fights and couples** (`mood.py`, `mood:` in the config). Everyone
aware of the outbreak carries a strain, 0-10, that drifts toward a target set by
hunger, thirst, wounds, fear and a hidden bite, steadied by nerve and by family or
a partner under the same roof, and pushed up by shocks that fade over days: a death
in the family, a close friend or a partner lost, the undead coming through the wall.
Every three hours, people sharing a building talk. Mostly it's small talk, which
builds a little trust. Some pairs just get on better than others, which decides
how fast that goes. Long talks build more trust and ease the strain; enough of them
and two people bond. A kind person talks someone near the edge back from it. A
strained, violent person who doesn't trust the other slights them, and a slight can
be answered with fists: both are hurt, the room turns on whoever started it, and the
shouting carries outside to the undead. Rarely, from someone violent and at the end of
their rope, a gun comes out. Two unattached adults who have come to trust each
other become a couple, and part when the trust is gone; losing a partner is the
worst shock there is. A couple stays together (`mood.together`): taken in or let in at a
gate, a partner there with them comes in too, and a couple who still end up in
different groups come back together, the one who leads staying put (`with_partner`). Past a breaking point, set higher the more nerve they have,
someone can snap. They may have a screaming fit that draws the undead, walk out alone,
shut down for half a day, eat three days of the group's stores in a night, or go for
the person they trust least. Only the moments worth a story are logged: `brawl`,
`breakdown`, `talked_down`, `together`, `breakup`, and grief for a partner.

**Smaller things that make stories.** Dogs warn the people inside before
the undead reach the door (and their barking draws them). Radios run on
batteries once the power fails; a radio partner who stops answering is
logged. A car out of gas is refilled from one abandoned up the road; people
no door will open for spend the night locked in an abandoned car. On a map
with a marina and no island (Navarro), a houseboat anchored out on the
reservoir is inferred, and people near the lake know of it. When the cordon
lifts, word spreads and people walk out of the county.

**After the outbreak** (`recovery.py`, `recovery.*`). Once a day the state looks at
the county: once the alert has been out five days, the rest of Texas is holding,
hardly anyone carries a bite and the undead walking free are down to a handful
(`free_dead_min`, or a sliver of the living) for three days running, it calls the
all-clear (`all_clear`). The cordon lifts, gates open, and every day after that the
Guard sweeps the streets and the houses the undead are shut in (`sweep`), relief trucks
restock shops faster and feed shelters too, antibiotics reach infected wounds, fear
eases, enclaves stand down one by one (`stand_down`) and people go home rather than
leave. A county the undead still hold never gets one; no new enclaves form after it.

**The authorities** (`sim.py`). The authorities issue an alert
(evacuate by I-45 north) hours after the 911 calls start; the sheriff puts
roadblocks on the bridges; the state seals the county line six hours later
for three weeks; phones overload. Traffic (`traffic.py`) is a queue per road
segment, so one crash on the interstate backs up thousands of idling,
audible cars.

**Crossing the county line** (`evacuation.py`). A bitten person who gets
out keeps the same countdown. A turn outside leaves no body or undead in the
county. During the first three hours, companions from the same car or walking
party each have a 25% chance of being bitten if someone turns. Later turns
happen at the evacuation center. Each outside turn has a 45% chance of a
report six hours later. A report shuts that route for 12 hours, triggers 24
hours of screening elsewhere and can send a recently evacuated healthy party
back on foot. Returnees keep their identities and can leave again. Tune these
gameplay assumptions under `evacuation` in `defaults.yaml`. With
`-s evacuation.consequences=false` only the original outside timers run.

For every census, `living` (uninfected here), `infected` (still alive here),
`dead` (local deaths) and `escaped` (currently outside) add up to the starting
population. Active undead are counted separately. The outside total splits into
`escaped_healthy`, `escaped_infected` and `turned_outside`. `counters.escaped`
counts every crossing out, including repeat departures, so subtract `returned`
to get the current outside total.

**The rest of Texas, the power and the water** (`utilities.py`). Statewide
stress ranges from 0 to 1. It follows the county's own
losses, the best evidence of what this strain does to a place, scaled by how
far the virus has got beyond the county line (presence: nowhere else, a few
other counties, much of the state, or everywhere, drawn per seed and pinnable
with `-s outside.presence=0.7`). A strain the county beats, or one that never
left it, gets a COVID-style response: the grid holds, and line crews and fuel
trucks come in under escort. A brutal strain loose across the state takes
Texas down with it: the news from outside gets worse, then rolling evening
blackouts (stress 0.35), then the grid goes for good (0.55 held for two days).
Each reported evacuation incident adds 0.045 to the stress target, capped
at 1. The existing utility model decides how quickly stress rises.

Power reaches buildings through feeders (2 km squares). Lines come down from
wear, a car into a pole, or a line of thunderstorms every week or so, and
stay down until a crew can get there: crews have to be coming at all (fewer
as stress rises, none past 0.5), and won't work where the undead are thick.
Generators start wherever the power is out, and their noise draws the undead.

The water treatment plant (tagged on the map, or the likeliest building by the
lake nearest the county seat) needs power or diesel for its generator, and an
operator who still comes in. Six people from the county have the job "water
plant operator", in shifts; they stop when they die, leave, are cornered
where they are, or give up (more likely the worse it gets). With its own
people gone, a working state sends operators in. Escorted tankers refill the
generator while crews still come. The undead around the plant shut it. The
water towers carry the town for about a day and a half after it stops; town
taps run dry, and come back if the plant restarts. Country homes without a
hand-pump well lose water with their power.

`-s outside.mode=collapse` keeps the old fixed days instead (the grid fails
on a random day 9-12, the water a few days later).

**Ordinary life goes on until it can't** (`supplies.py`). Shops (groceries,
general stores, gas stations, restaurants, the food depot) restock toward
their normal stock each day, and pharmacies their prescriptions, at a rate
set by how well trucks get through: that falls as the rest of Texas's stress
rises, as the county loses people to run its shops, and by half while the
county line is sealed. Every lived-in home in a calm street (no undead within
about 800 m) keeps a week of food a head from the nearest shop with stock;
once the alert goes out, panic buying makes it two weeks and the shelves go
first. Homes with dry taps buy bottled water; people on prescriptions refill
them. Anyone outside in a calm street who is thirsty or hungry stops in
nearby for a drink or a bite, and nobody sits in a creeping jam until they
die of thirst. `-s run.outbreak=false` runs the county with no outbreak at
all, as a baseline; `-s supplies.enabled=false` turns the supply line off.

**Hunger strains a group** (`scarcity.py`). Once a day, every enclave or band
with its leader and at least four people inside looks at its food. Below
`7 + leadership` days a head the leader puts it on rations (three-quarter,
then half); a leader with compassion 7 or more eats last, on half. Each
hungry day costs the leader some trust: more if the leader is eating well
while the rest go short, less if they go hungry too. Hungry members who
don't trust the leader may steal from the stores (a hoarder keeps it and
stops sharing; a parent feeds a child). Missing food is noticed and blamed,
on the thief or, if nobody saw, on whoever has the least standing, and
everyone who believes it trusts them less. A harsh leader (compassion below
4.5) throws out the blamed person's household, and below 4 days a head
turns out the mouths it can't feed. And a group of 8 or more whose members
trust a rival more than the leader can split: the rival walks out with
their faction and their families and a share of the food (half if they
fought over it). Those who split off can't come back through the old gate
for 10 days, those thrown out for 30. The events are `rations`,
`stole_food`, `food_missing`, `cast_out` and `split`; the miner and the
director turn them into story lines and chapters, and cast lists now show
each adult's temperament (the two or three traits that stand out, e.g.
"quick to violence, a natural leader"). `-s scarcity.enabled=false` turns it all
off and gives the same run as before, byte for byte.

**How a group is run** (`rule.py`). Every enclave and band with its leader home
and four or more adults has a style of rule, from who is in it:

- *one strong leader*, followed willingly: the usual.
- *fear*: a leader quick to violence and short on kindness. The gate takes only
  the useful, the leader's family keeps full rations while the rest go short,
  throwing people out comes easily, and people are too afraid to walk out alone.
- *a council*: kind, sociable people who trust each other, with a kind leader
  who stands no higher than the next. Raids, clearing parties and throwing
  people out go to a vote, weighted by how the others regard each voter. Food is
  shared alike, so hunger costs the leader less trust, and they split less.

Styles drift, no faster than every six days: a council on rations and nearly
out of food hands power to whoever promises to fix it. When the leader looks
weak (low nerve or leadership, people lost on a raid, the group on rations, or
little support), the most respected ambitious member starts courting the
others (sharing food, looking out for people, or promising things will be
different). Once more of the group trusts the rival than the leader, they
challenge, and it ends in a backdown, an exile (under fear), a coup, a split,
or (if either is violent) a killing. A leader's death with two near-equal heirs,
each with backers, is a contested succession, and the loser may leave with
their people. A leader out on a raid or a clearing party stays the leader:
whoever minds the place hands it back when they return, and the group picks a
successor if they don't. An enclave's leader who is out (scavenging, say)
heads back to their people once it is safe to move, is a visitor rather than a
recruit in anyone else's house or enclave, and is replaced after 3 days
without coming home. The events are `rule`, `courting`, `challenge`, `vote`
and `succession` (and `split` with a `why`). `-s rule.enabled=false` turns it off
and gives the same run as before, byte for byte.

## Output

`runs/seed_NNNN/`
- `events.jsonl.gz` - every event (`{"t": tick, "k": kind, ...}`), closed off every sim hour as
  its own gzip piece so it can be read while the run goes on (it reads back as one log)
- `events.idx` - one line per piece: where it starts, how long, first and last tick, how many events
- `progress.json` - written at the start and every sim hour: how far the run has got (`tick`), the
  curve and counters so far, `running`; the last write, at the end, says `running: false`
- `lives.jsonl.gz` - one summary per person who became aware
- `people.jsonl.gz` - everyone's name, job, starting stats and traits, weight, strength and carry limit (kg)
- `summary.json` - counters and the daily survivor curve; `utilities` has the rest of Texas's
  presence, stress day by day, the share of buildings with power, the water, the plant
- `summary.json`'s `supplies` - the supply level at the end, food bought, shops stripped
- `summary.json`'s `recovery` - the all-clear day (or none), the undead the Guard put down in the open
  and in houses, wounds treated, enclaves stood down
- `power.json` - every power outage (feeder, start, end, cause) and when the taps were dry
- `world.npz`, `world.json` - the map, for the viewer (with the elevation grid, on maps built with it)
- `story_<id>.md`, `story_<id>.json` - written by `zombiesim direct`
- `checkpoints/day_NNN.pkl.gz` - with `--checkpoint-every N`
- `frames/day_NNN_hHH.npz` - written every sim hour (`frames/day_NNN.npz`, a whole day, in older
  runs or with `-s run.live_every_ticks=0`). Every tick (5 minutes): the living (position, action, building, floor, in a
  car), the undead (position, state, building, floor), buildings with anything going on
  (occupants, the undead pressing outside, barricade, breached, the undead inside) and loud
  sounds with their range, plus every corner each person turned since the last frame
  (street corners, road junctions, the end of a drive) so the viewer can follow the real
  path. Delta-encoded: each frame holds only rows that changed, and the
  first frame of each day holds everyone. About 70 MB for 100 days of the small county;
  `-s run.snapshot_every_ticks=3` saves every 15 minutes at half the size. How often frames
  are saved doesn't change the run itself.

## Viewer

```powershell
.venv\Scripts\python -m zombiesim view runs\seed_0002
```

Then open http://127.0.0.1:8765/. The first open of a run indexes its event
log into `runs/<run>/viewer.db` (about 1.5 minutes and ~450 MB for a
57,200-person run) and converts the frames in the background.

**Watching a run as it goes.** `view` works on a run that is still going: start `run` in one
terminal and `view` on its folder in another. The viewer indexes each hour of the log as it's
written and the timeline grows; **Live** jumps to the newest data and stays with it, about two
sim hours behind, keeping pace with the run (a little faster when further back, slower when
close, never past the edge). Under the buttons: whether you're live, or how far behind, and how
fast the run is writing. The story miner waits for the end; when the run finishes, the viewer
says so, loads the life summaries and the stories, and from then on it's like any other run.
What it costs the run: about 2% (each hour's frames are compressed lightly and written once;
nothing is rewritten), and nothing at all to its results - a seed's log is the same, byte for
byte, with live output on or off.

- **Map**: drag to pan, wheel to zoom. Blue dots are the living out in the open,
  light-blue rectangles are cars, warm-lit buildings have people sheltering inside,
  red is the undead (a heat map with labeled crowds and their moan range when zoomed
  out). Buildings are drawn by use: their real outlines on a map built from
OpenStreetMap; on the synthetic county, rectangles sized for their use (homes by household,
with some variety) turned to face their road and nudged a few metres clear of roads and
each other (drawing only: the sim keeps its points), with fields around farms. Night darkens the map.
  Where the power is on, porch lights and lit windows show; neighborhoods that have lost
  it go dark, with only candles and generators. Under the counts: the share of buildings
  with power, whether the town has water, and how the rest of Texas is doing. Rings show loud sounds at their real
  range (gunshots, generators, the combine, an air horn, tin cans) and recent
  events; barking dogs and idling engines only at street level. Faint lines from
  country buildings are their drives and farm tracks, the way people and cars come
  and go. Between frames, people and cars follow the corners they really turned. "Hidden infections" shows the bitten in orange: the timer only the sim
  can see.
- **Close in, the view tilts** (the **3D** button by the zoom buttons, or the T key). Past
  about 1.5 pixels a metre (single houses readable) the map turns 45 degrees and leans back
  into an isometric view over the next doubling of zoom; zooming out tilts it back, and the
  county view is exactly as before. Buildings stand up by their floors (3.2 m a storey),
  roofs coloured by use, walls in two tones; at night their windows light up where people
  are, warm where the power is on and dim where it's candles. A building's roof turns red when
  the undead are inside, a pink ring at its foot is the undead pressing on it (the pressers are
  pink too), a dashed pale outline marks one they've broken into, and a counter over the
  roof says how many in words ("3 inside · 18 at the walls"). The living and the undead are small upright figures (brutes bigger,
  with their ember; howlers with their ring; lurkers an outline; crawlers on the ground) that
  step as they walk and lean the way they're going; cars are boxes on the road. Select a
  building, or follow someone into one, and its roof comes off: its floors, and who is on
  each. A shot from a roof or window draws its tracer from the shooter's height. The person
  you follow shows through buildings as a faint figure. The button cycles **3D** (tilt when
  close), **3D+** (tilt from town scale) and **2D** (never). The ground stays flat, with the
  hill shading on it.
  Tilted, **Q** and **E** turn the view 45 degrees at a time, and dragging with the right
  button turns it freely, about the middle of the screen; the compass under the 3D button
  points north, and clicking it turns the view back. Walls are lit from the north-west, like
  the hills, so the light stays put as you turn. Zoomed out, the map is always north-up.
- **Between frames, close in** (from about a third of a pixel a metre, flat or tilted). The
  sim moves a walker in a straight line from one 5-minute frame to the next, the undead
  through buildings (they don't plan a path), and one of the undead that's idle stands
  stock-still until it drifts off or hears something. Drawn as it is, that reads as a swarm of
  insects, so the viewer fills in, for drawing only: a straight walk that would pass
  through a building goes round it, over its corners; the idle undead shuffle where they
  stand and the living shift their weight; the undead pressing on a building are drawn up
  against its wall, a row or two deep and spread along it, throwing themselves at it; one of the undead within
  reach of someone lunges at them while they swing back, and someone near a gunshot who
  is fighting fires at the nearest of the undead (a flash at the muzzle). Nobody is drawn
  more than a step or two from where the sim has them, except those pressing on a wall,
  and a detour's ends are the sim's. The small motions are full at real time and fade
  out by a few minutes a second, where they'd only blur.
- **Building**: zoom in and click a building to look inside: floor by floor, who
  is on each floor and how many of the undead are there with them (on a run with
  rooms, a floor plan of each storey seen from above, the street along the bottom:
  each room with the living and the undead in it, red where they're together, dashed
  where the door locks; click a dot to follow that person), the bunker
  underneath if there is one, the barricade, the undead pressing outside, who lives
  there and recent events. Select **Floor plan** for a larger view. Auto follows
  the most threatened floor, prioritizing rooms where the living and undead
  are together. Choose a floor to pin it. Escape closes the enlarged view.
- **Time**: play/pause (space), ±1 hour (arrow keys), ±1 day (shift+arrow),
  or click the graph. Uninfected residents, active undead and everyone outside
  share a scale. Hover over a town name for its local counts. **Key +** expands
  the map legend. Speed runs from real time (a second a second: everyone
  moves at the pace the sim gives them, a walk of about a metre a second, the undead
  shambling at half that) through 10 seconds and 1 minute a second (watch one person or one
  fight up close) to a day a second; it starts at 15 minutes a second, where a shambler
  covers 400 m every second you watch. Frames are saved every 5 minutes, and movement between
  them is interpolated.
- **Stories**: the story miner's top lives. Click one to follow them, or "▶ Play
  their story": the camera jumps from one of their biggest moments to the next,
  playing up to eight scenes at five simulated minutes per second. Linked events
  stay together and the last scene holds on the outcome. Back, Next and Stop
  control playback. "▶ Play story" on a person's card does the same for anyone.
- **Captions** (on by default): the person you follow gets a speech-bubble caption
  over their head for each moment of their life as it happens, and the weightiest
  few events in view get captions where they happen (a breach, a brawl, someone
  holding a door). Crippled undead are drawn flat and darker, crawling.
- **Person**: click any dot (or search a name). The camera follows them,
  and after they die, it follows what they became. The card shows stats
  (start → end), traits, what they are doing now, their latest decision with
  each option's score and the options fear struck off the list, trust in
  others as of the current moment, and their whole life as a timeline you can
  click to jump to. Under each decision, "Why" lists what fed it: the undead nearby,
  food and water at hand, hunger, injury, family elsewhere, their group, night,
  what they know. A dashed line shows where they are heading.
  **Combat** lists every fight they were in, as one of the living and, after they
  rose, as one of the undead (the sim logs every tick of contact; ticks within half
  an hour and 150 m of each other are one engagement). Click one to jump there and
  see everyone in it: for the living, their weapon, shots, hits that got through,
  kills, gear, skills and how it ended for them; for the undead, who they were,
  whether they were put down or crippled, who got through to them and whom they got.
  Fights with the living are there too, marked "the living": a shooting at the gate,
  being taken for one of the undead, a brawl, a raid that was fought; click one for
  everyone in it, what they were in it (raider, defender, the one who fired) and how
  it ended for them.
  Click any name to follow them. Runs recorded before this have no combat histories.
- **Events**: the last 24 hours of notable events, clickable.

The page is static (`zombiesim/viewer/static`); the server
(`zombiesim/viewer/server.py`) only reads the run folder.

## Story mining

`zombiesim mine` scores every life: days survived (weighted toward low
stats), big stat changes, big trust drops, low-scoring picks and options cut
by fear, kills and saves, the moments that make a story (leading people out,
raids, gates, decoys, confessing a bite, dying within reach of safety), and
a bonus for crossing paths with other high scorers. `--person` prints the
whole life as a timeline, including each decision's option list.

## The director

The miner finds lives one at a time; `zombiesim direct` (`director.py`)
picks a cast whose stories are knotted together and tells that knot in
chapters. It starts from the miner's top life (or `--person`) and adds, one
at a time, whoever is most tied to the people already in the cast: family,
shared moments, debts, bonds, guilt, being left behind or turned away, the
person whose noise drew the horde that killed one of them, the corpse that
bit them. Each event gets its causes in brackets (the horde and what drew it,
the errand someone was waiting on, the door shut on them the day before).
Turning points (a death, a bite, a breach, a door held, a raid, getting out)
close chapters, and each chapter opens with the decision that led into it
and its reasons, from the decision's logged inputs. `--stories N` writes N
stories with different casts. Routine is kept short: a wound dressed, a food run
made for the cast or a raid planned once in a few days, nothing for leaving a car,
and four or more routine lines in a row over a day or more (food runs, trades,
people let in or turned away, people growing close) told as one ("From day 12 to
day 17, the routine: ..."). A title that comes up again says so ("They hold,
again"), and the cast who are alive at the end are listed in one line.

## Strains, special infected and fights

**Every run has its own undead** (`strain.py`). A run draws a hidden
virulence score v from its seed (a z-score: 0 is the typical strain, +2 the
worst in about twenty runs), then each trait as `weight * v + noise`, so
traits mostly move together without moving in lockstep. The traits scale
config values: speed, hearing, sight, toughness (how hard to put down),
aggression (how hard they go for you), strength (how hard they push on a
door), scent (whether they know someone is behind a door, however quiet),
how often a bite carries it, how often the killed rise, incubation (not tied
to v: fast and slow are each dangerous in their own way), how fast they rot,
how many come back as something worse, and whether their legs give out as
they rot (a bad strain keeps them walking). The draw is the run's first event
(`strain`, with a line like "The undead are slow, easy to put down and quick
to rot; a bite turns you in about 77 minutes; not every bite takes") and is
in `summary.json`. Pin it with `-s strain.virulence=1.5`, pin one trait with
`-s strain.fix={speed: 1.0}`, or turn it off with `-s strain.enabled=false`.

**The undead age and rot** (`zombies.decay`). The newly risen are the worst: still
warm and whole, they move and grip `zombies.fresh_boost` (35%) harder, fading
over their first few days (`zombies.fresh_days`). Then a body's condition
halves every `zombies.decay_halflife_days` (each at its own rate), and a
rotting body is weaker at a door and in a fight, and slower: by the time it
gives out for good (below `zombies.decay_collapse`) it is down to
`zombies.speed_floor` (35%) of its pace. Some never get that far on their feet:
once their condition is below `zombies.legs_cond`, `zombies.legs_fail` of the
bodies (40% for the typical strain, fewer for a bad one) lose their legs and
crawl out the rest of their time. Specials go their own way
(`specials.floor`, `specials.legs_fail`, `specials.legs_cond`): a brute's frame
holds, and it keeps a higher floor; a runner burns its legs out early, and nine
in ten end up crawling. A weak strain rots in weeks; a strong one outlasts the
run.

**Fights are fought out** (`combat.py`, `body.py`). Everyone in a scene fights all
the undead in it, in four rounds per tick. Every blow and every shot is settled
with the same d100 dice, for the living and the undead alike:

1. *To hit*: d100 under the attacker's chance, from their skill with that kind
   of weapon (`firearm` for guns, `melee` for the rest), the weapon, the light,
   their nerve, the range, and a long gun swung around in close quarters
   (`arms.hit_*`, a weapon's `hit`, `range` and `cq`).
2. *Where*: the head, the torso, an arm or a leg (`arms.loc`). People who know
   to go for the head aim there (`arms.aim_*`); people who have never faced one
   don't. With a gun the pull toward the head falls off with range: full to 30 m,
   0.7 to 100 m, 0.4 to 300 m, 0.15 past that (`arms.aim_range`), and to 0.6 of
   that in the dark (`arms.aim_night`, 0.8). With a gun, the pull climbs steeply with
   skill: 0.06 x 10 x (skill/10)^2 (`arms.aim_gun`, `arms.aim_pow`), so a poor shot
   hardly ever finds the head on purpose. Of their hits at a window, a shooter of skill
   2.5 (the town's median) puts about 12% in the head, an average one (4.4) about 20%,
   a practiced hunter (7.3) about 40%, and that hunter at 200 m about 21%. Fear
   takes more off (below).
3. *Through*: d100 plus the weapon's penetration must beat the armor on that
   part. A fresh zombie's hide and skull is about 20 and rots down to a
   quarter of that (`arms.zombie_armor`, times the strain's toughness); a
   brute's frame is over 100 (`arms.brute_armor`), so bare hands never get
   through. Some of the undead still have on what they died in, and so do the
   living: hard hats on the plant floor and the utility crews, the deputies'
   vests, a firefighter's helmet, a biker's helmet, a heavy work jacket
   (`arms.gear`).
4. *Damage*: the weapon's damage (plus or minus a quarter) comes off that
   part. A destroyed head puts one down; a destroyed torso (the spine gone) only
   leaves it crawling, still biting (`arms.torso_downs: false`); so does a
   destroyed leg; a destroyed arm loosens its grip, and one
   with no arms can only bite. How much a part takes scales with the body it
   rose in, how far it has rotted, and the strain (`arms.zombie_hp`).

Then each zombie still up and not rocked back lunges, at the asleep, the slow
and the children first. A grab can be pulled off by a free friend; otherwise
it bites or scratches. The more of them on you, the more it holds you still
and the likelier the teeth (`encounter.bite_share`). A bite carries it 99% of
the time (`infection.bite_infect_prob`); a scratch about half the time
(`infection.scratch_infect_prob`) and goes bad with an ordinary infection more
often. Someone scratched knows they were scratched, not whether it took: they
tell themselves it's only a scratch, and if it hasn't turned them by the end
of the longest incubation, they know (`scratch_clean`). Three on one can kill
outright.

**Weapons** (`arms.weapons`). Each has damage and penetration; guns also fire
so many shots a round (more for a skilled hand with a handgun or a carbine),
hold a magazine, take rounds to reload, and lose accuracy with range (close to
30 m, medium to 100, long to 300, extreme past that):

| | dmg | pen | notes |
|---|---|---|---|
| fists | 2 | 0 | blunt; what the unaware fight with |
| knife | 7 | 25 | in every kitchen |
| bat | 8 | 10 | blunt: rocks one back even when it doesn't get through |
| pipe | 7 | 15 | blunt; tire iron, crowbar |
| machete | 9 | 30 | |
| axe | 12 | 40 | farms, firehouses; heavy, harder to land |
| handgun | 9 | 30 | 2-3 shots a round, 15 in the magazine; poor past 30 m |
| rifle | 15 | 75 | the bolt-action deer rifle: one shot a round, 5 in the magazine; clumsy up close, good to 500 m |
| carbine | 10 | 60 | the AR: two shots a round, 30 in the magazine, good to 350 m |
| shotgun | 12 | 55 | hits easily, two pellet strikes, knocks even a brute back; 6 shells, two rounds to reload; nothing past 50 m |

Everyone has something they'd fight with (`H.melee_w`: a kitchen knife or a bat
in most homes, an axe or a machete on farms, a tire iron in the shop); the
empty-handed pick something up once they know what's happening. Guns come out
of the house's cabinet by type: a farmhouse's deer rifle, a gun shop's rack, the
sheriff's armory of shotguns and carbines. Against the typical strain, at a
fight's first contact, one fighter with a knife puts down one of the undead
93% of the time, with bare hands 35%; one with a handgun clears three 87%, one
with a shotgun 80%, one with a deer rifle in close only 47%.

**Before contact** (`combat.approach`). Out in the open, the armed shoot at the
undead coming for them: a round of fire for every 40 m they still have to cover
(`encounter.approach_*`), with each gun's range penalty, and only as far as
they can see at night.

**Keeping watch** (`watch.py`, `sight.py`). Every 15 minutes, the people
keeping watch look out: anyone on guard, an enclave's rifles at its base, and a
steady hand with a rifle in a house the undead have been around (a few to a
building, the best shots; flat roofs get climbed). They shoot at the undead coming
for their building, the ones near, and a brute or a howler anywhere in range,
but not at far-off wanderers: every shot is heard for kilometers, and draws the
rest. First they need a line on it: the county is gridded (50 m) by how much of
each cell is under a roof and how tall the roofs are (floors x 3.2 m), and a
sight line is walked cell by cell; wherever it runs below the roofs, the
buildings there may stand in the way, and out past the buildings the tree
lines, fences and the lie of the ground take their share (`sight.clutter_m`),
less of it from up high. A hard enclave's sentry (a violent leader, or one who
rules by fear) fires a warning shot at a stranger walking up to the gate, or
shoots them (`warned_off`, `shot_stranger`). And at dusk, at night or at long
range, a jumpy guard can take a limping, bloodied figure for one of the undead
(`mistaken`, `watch.mistake`): less often when nobody has seen the undead near
there in days, and less each time for a guard who has done it before. Their group
trusts them less for it, and one who killed someone is taken off the watch for ten
days (`off_watch`). The viewer draws each long shot as a tracer.

**Shooting from the windows** (`Actions._shoot_from_building`, `window:`). People
fighting from inside a building the undead are pressing on fire a volley every 15
minutes (`every_ticks`): two rounds of fire, never more than a magazine, from at
most three windows a floor (`per_floor`). The undead at the walls are right below and
as good as point blank; once those are down they shoot at the undead out on the street
within 60 m (40 at night; `street_m`, `night_m`), nearest first, where the range
penalties, the light and a clear line from their window all count, as for a lookout.

**Nerves** (`arms.nerves`, `Arms.steady`). Past a fear of 3 the hands shake: at a
fear of 10 a shooter hits up to 40% less often and finds the head up to 80% less
often. Their nerve and what they have lived through (20 encounters survived or 30 of
the undead put down) take most of that away, up to 85%: a frightened novice with an
average nerve at fear 8 hits about two thirds as often and finds the head a little over half
as often, while a hardened survivor with a good nerve barely notices. This covers
every gun: before contact, up close, on watch, at a window, and against the living.

**Ammunition** is counted round by round: a household's 20 to 300 rounds (one in five
has a case or two more), 6,000 to 9,000 at a gun shop, taken 300 at a time from
wherever people are. Lookouts keep ten back. `rounds_fired` in the summary counts
every round, with `rounds_window`, `rounds_watch`, `rounds_approach`, `rounds_close`
and `rounds_people` by kind (`shots` counts bursts of fire, which draw the undead). The
lookouts' settings are in the `watch:` block. With `arms.nerves.enabled: false`,
`arms.aim_gun: [0.10, 0.05]`, `arms.aim_pow: 1` and `window: {every_ticks: 1,
per_floor: 0, street_m: 0}` a run is exactly as before.

**Stealth** (`stealth.py`, `stealth:`). Someone moving carefully outdoors (aware, knowing
the undead follow sound, on foot and not running; a scout always) is noticed only closer
in: the usual range (35 m sight by day, 12 by night, 30 m before a fight starts) times
1.15 - 0.06 x their stealth, more if they are hurt, terrified, laden or in company. Within
half of that they are always noticed, beyond it less and less: so a careful person can get
past one of the undead that would catch anyone else (`slipped_past`), or one or two pressing
on the walls. Not a crowd: five within reach of a fight, a dozen in the same 100 m, or three
at the walls (the door opens into them, and no scout sets out), and they are seen like
anyone; and a walker whose way in one tick crosses a horde stops there and meets it
(`horde_stops`; not those running for their lives). Stealth (0-10)
comes from fitness, age, nerve, a hunter's eye and a deputy's or a farmer's work, and grows
with every trip out they come back from.

**Breaking away** (`stealth.evade`). Seen all the same by one or two of the undead in the
open, someone careful, fit enough and unhurt doesn't have to fight: they back off and walk
away at a pace the undead can't match (`broke_away`). Not from three or more, not from a
runner or anything as quick as they are (the newly risen, still whole), not laden, badly
hurt or with someone in tow, and not if they came out to fight. The chance (about half for
one, less for two, less again for each extra person in the party, more in the dark, less
in a panic) grows with fitness and stealth. The undead still follow, slowly.

**News of a death** (`news.py`, `news:`). Only those there when someone dies know at
once. Their family, partner and friends elsewhere grieve when word reaches them: from
someone in the same building who knows (who can then tell the next), by coming to where
it happened, or from a scout sent to look; some never hear. The line says who told them
and how long ago it was.

**What a scratch means** (`infection.scratch_wise`). Most people tell themselves a
scratch isn't a bite. Medics (skill 7+), and anyone who has watched a scratch turn
someone, know better: when one carries it, they know.

**Scouting** (`scout.py`, `scout:`). Every six hours a holdout may send its stealthiest
(family goes after family, even the less able) out on foot to find something out: where a
relative who isn't with them has got to, whether the refuge on the radio still holds, where
there is food before theirs runs out, or how many of the undead are out there. The trip is
an errand (`what: scout`, with `why`, `found` and `about`); they come back with the relative,
with news of what became of them (the family `grief`s: "learns that ... is one of the undead
now"), with a pack of food, with the undead on their heels (`chased`), or not at all. On
East Navarro (seed 2, 20 days) holdouts sent 1,377 scouts: 139 brought a relative home and
129 came back with news of one dead or turned; 78 never came back and 213 were pinned down
and overdue. With `stealth.enabled: false` and `scout.enabled: false` a run is exactly as
before.

**The living against the living** (`gunfight.py`). The same dice, aimed at
people: they shoot center mass (only the very good aim higher), a vest stops a
pistol round more often than not, and a head or torso wound past the worst is
death while a bad one puts them down, to live or die of it later. A raid is
fought out: a violent party comes in shooting; a quiet one is met at the door
by anyone with a gun and the nerve. The defenders fight from behind walls, and
if someone was on watch they start shooting while the raiders are still
crossing the yard. A side breaks when it has lost half its people or its
leader, and a raid that breaks goes home with nothing (`raid_repelled`). A
brawl that comes to a gun is two shots across a room, which may not kill; a
violent challenge for the lead marks the winner too.

**Wounds** (`body.Wounds`, `wounds`). People's injuries are kept part by part:
how badly each is hurt and what the wound has become. Each day an open wound
heals or goes bad (the worse it is, the likelier); an infected one gets worse,
in a limb turns necrotic after a few days and then gets into the blood, and in
the head or torso kills once it has run its course. A medic with medicine beats
an infection back; a good one (`wounds.amputate_skill`) takes off a limb that
has gone black (`amputation`), and a bad leg means a crutch (under half pace)
or being carried. Everything that read the old 0-10 injury still does: it is
worked out from the parts.

**Clearing parties** (`social.py`). An enclave with four or more able
fighters may go out to kill the crowd nearest its walls, judging its size by
eye. How the trip goes (kills, losses) changes how bold and how far the next
one is, so against an easy strain the living start winning.

**Special infected** (`specials.py`). When a body rises it may come back as:
a *brute* (one in ten thousand of the undead, whatever the strain, from the
biggest, strongest adults; its armor is over 100 and every part takes two to
three times as much, so bare hands never get through, a knife or a pistol now
and then, a rifle, a carbine or a shotgun most of the time; crushes what it
grabs, breaks doors like eight of the others). A brute takes a team: the steady
and the well-armed turn their fire on it (`encounter.focus_brute`); hanging
off it, people keep it from getting hold of anyone (`brute_pin`); nobody pulls
one off alone but two or three together can (`brute_team_pull`); and people
with little nerve run from it only when they are alone or unarmed. Against a
brutal strain: six people with bare hands never put one down; six with axes do
61% of the time and lose more than one of their own; three pistols 22%; three
carbines 65%; three shotguns 94%, losing almost no one. Then a
*howler* (0.3%; screams at whatever it is after, and the undead come from a
kilometer around), a *lurker* (0.5%; silent, deaf to most sound, its first
lunge comes before anyone sees it) or a *runner* (1%; fast; the young and
fit). The strain scales all four. All four are followed from rising to being
put down (`special`, `brute_breach`, `howl`, `special_down`), and the viewer
draws each its own way: brutes big, near-black and glowing, runners as a
bright streak, howlers with a pulsing ring, lurkers as a faint outline.

**The body it rose in** (`specials.body`). Every one of the undead keeps
something of who it was: its strength (grip, weight on a door) follows the
person's, so a child's is weak and a strong adult's strong, and brutes come
mostly from the strongest; its pace follows their fitness and age, so a child
or an old body is slow; and the bedridden, the very old (more of them from 75,
all of them from 88) and a fifth of those torn apart before they rose come
back already crawling.
Turn them off with `-s specials.enabled=false`, or one kind with
`-s specials.brute=0`.

**The spread of outcomes** (`zombiesim sweep`). Small county, 40 seeds,
100 days (a run stops early once one side is gone):

| | alive at day 100 | before walkers kept to the roads | before the supply line |
|---|---|---|---|
| median | 7.0% | 5.8% | 3.7% |
| middle half | 1.7-15.7% | 1.3-12.7% | 1.1-11.4% |
| 5th-95th percentile | 0.4-84.6% | 0.2-87.6% | 0.2-13.6% |
| geometric mean (log10 sd) | 6.0% (0.81) | 4.3% (0.81) | 3.0% (0.72) |
| zombies gone | 3 of 40 (days 3, 26, 62) | 4 of 40 (days 1, 3, 53, 65) | 2 of 40 |
| down to a handful | 14, 33 and 36 survivors | 5, 20 and 22 | 1, 8 and 22 |

Keeping walkers to the roads nudged survival up (seed for seed, x1.4 on
average, 1.6 standard errors: within the noise but leaning up), and runs take
about 8% longer for the extra route lookups.

Each step of one sd in v moves survival by about 5x (log10 slope -0.68);
the other traits and luck add a residual log10 sd of 0.41. By strain: v
below -1.5, about 80% alive with the undead gone or nearly; -1.5 to -0.5,
12%; around 0, 6%; 0.5 to 1.5, 0.7%; v = 2.5, 0.3%. Before strains, the same
county ended at 1.0-1.5% in nearly every run. Since the supply line, a run
the living win stays won: nobody starves once the undead are gone, so the
best runs end near 80% instead of 12%. In the sweep before it, the worst
strain left one survivor: a 69-year-old farmer who climbed into the bunker
under his farm on day 9 and never came out.

Navarro (57,200 people) on the same seeds, so the same strains:

| seed | v | Navarro | small county |
|---|---|---|---|
| 1 | -2.15 | the undead gone on day 1 (patient zero's chain died out) | the undead gone on day 33 |
| 3 | -0.48 | 8.2% alive | 8.6% |
| 2 | +0.16 | 5.8% | 2.7% |
| 5 | +2.46 | 0.8% (451 people) | 0.01% (1 person) |

A big county has more places to hold out (the lake, more bunkers, more
enclaves), so a full wipeout there is much rarer than in the small one.

## Checkpoints and branches

`run --checkpoint-every N` pickles the whole simulation every N days at
midnight. `zombiesim resume CHECKPOINT -o NEW` copies the parent's world,
people, frames and events up to that midnight into a new folder, applies the
change and runs on: `--set section.key=value` for anything read while
running, and `--do` for one-off changes (`kill:ID`, `cure:ID`, `arm:ID`,
`move:ID:BLD`, `supply:BLD`, `gunshot:BLD`, `nocordon`). A `branch` event
records what changed. A branch with no change replays the parent run event
for event (a test checks this).

## Tests

`pytest` checks the plan's "done when" lines on a small county: same seed
gives the same log; every home can route to the hospital and every exit;
the island is offshore; a generator gathers a crowd; the undead wade the lake slowly and never drown; a crippled one crawls;
a crowd with no sign of the living goes quiet; the newly risen are the fastest, and slow as they rot to a floor
or a crawl (a brute never crawls, a runner almost always does); nobody stands on a roof; a brawl hurts both, turns the room and carries
outside; hunger and grief wear someone down until they break; two who trust each other get together and part when
the trust is gone;
nerve 2 and nerve 9 in the same spot under siege choose differently; a
crowd's moan pulls stragglers in but not its own members, and a real sound
beats a moan; a full run can be mined, mapped and served to the viewer;
three armed people beat what one can't, a brute takes a team, and a shotgun does more to one than a pistol;
bare hands never get through a brute's armor and a hard hat adds to a skull's; a scratch only sometimes carries
it and they don't know which; a leg left to rot goes black and a medic takes it off, and they walk on a crutch;
an injury written straight into the old 0-10 scale lands on the body; a roof sees over town and a field sees far;
a guard with a rifle picks off the undead walking in; dug-in defenders with shotguns drive off a raid more often
than not; a walker turns back from a door the undead are milling around;
a child's body rises weak and slow, a strong one strong, and the old and bedridden rise crawling; a strain
is drawn from the seed, can be pinned, and changes how hard the undead are to
put down; specials can be turned off; a county whose virus never left it keeps
its grid while one with a brutal strain loose across Texas loses it; line crews
skip feeders thick with the undead; the town taps run dry when nobody runs the
water plant, and a working state sends operators in; bodies follow age and
sex, a load slows a walker, looting stops at what they can carry, and a party
shares the car it came in. The map builder runs on a tiny made-up county
written as a download cache: a creek stays one cell wide and off mapped
buildings, and a corner cut from it keeps what was inside, ends its roads at
the edge as ways out, finds stand-ins for the places it lost and runs a day. The mechanics tests run with the strain off.

## Performance

People don't re-think everything every time. A routine re-think is skipped
when nothing has changed since the last one (same place, same danger, no new
needs); people far from danger with nothing they need re-think every 12
hours; and destinations (supplies, a doctor, a farm, company) are only
searched for when that option wins.

Some of the bookkeeping is done the cheap way, with the same results (a run's
event log is identical, byte for byte):
- the counts of the undead near each spot (the 3x3, 7x7 and 17x17 cells
  around it) come from one summed-area table a tick, and flocking adds up
  neighbors only where zombies are;
- a walking route's shortest-path search stops at three times the
  straight-line distance (at least 3 km) instead of covering the county, and
  goes further only when a trip needs it; a search cut short is exact inside
  its limit. Driving keeps whole-map searches, which many cars share;
- looking for shelter, supplies or a doctor uses cheaper exact steps (a square
  test before the circle, sorting rather than hashing short id lists);
- the event log is written in batches and compressed lightly (gzip level 1:
  about a third bigger, 98 MB for 100 days of Navarro).

Together these took 100 days of Navarro (seed 2, no frames) from 45 to 35
minutes, and East Navarro from 6.1 to 5.6 minutes, with four runs sharing 4
cores. The first five days of a full run take about 200 s; the small county
runs at ~2-8 s per sim day (about 7 minutes for 100 days); East Navarro takes
about 3 s a day, and a sweep of 12 of its seeds on 4 cores took 16 minutes. A sweep of 12 full-county seeds, all running at once on 12 cores,
took about 56 minutes; each run is slower in parallel than it would be alone. Sweeps run seeds in parallel processes. Turn off frames
(`-s run.snapshot_every_ticks=0`) and decision logging
(`-s run.log_decisions=none`) for faster, smaller sweep runs.

## What a run looks like

Navarro County, seed 1, 100 days (57,200 people). Living, not infected:
day 1 56,492 · day 3 51,200 · day 7 41,864 · day 14 32,651 · day 30 17,815 ·
day 60 7,467 · day 100 2,920 (5.1%). 2,436 got out: 213 on the first night,
the rest on foot after the cordon lifted on day 21 (4,944 set out; most
never made it). The small county (`configs/small.yaml`, seed 1) ends with
193 of 10,000 (1.9%) still in the county.

In the same Navarro run: 40,625 errands (81% came back with something,
9% of runners bitten or killed on the way), 757 people held a door (418
died there), 472 raids planned (197 called off), 474 trades at another
enclave's gate, 310 horde sieges, 1,575 nights spent in a car, 267 tanks
siphoned, 4 boat crossings to the lake.

## Known gaps / tuning knobs

- **Hordes** grow through moans (`zombies.moan_*`); how far and how often a
  quiet horde drifts depends on `zombies.spontaneous_wander_prob`,
  `zombies.follow_prob` and `zombies.drift_stop_prob`.
- **Enclaves** need 14 people in a defensible building with 10 days of food
  a head (`social.enclave_*`).
- **Hordes** are named at 60 (`zombies.horde_min_size`); a smaller county
  has few.
- **Holding the door** needs a sacrifice score of 8+ (`Sim._hold_door`); it
  is the miner's highest-weighted moment, so if it is too common it will
  crowd the top list. Someone who isn't bitten does it half as often, and less
  as the days go on, down to 0.3 of that (`hold_door:`); the bitten, who have
  nothing to lose, as often as ever.
- **Freezing up** with one of the undead close gets rarer with each encounter
  lived through: 1 / (1 + 0.5 x encounters) (`humans.freeze_seasoned`).
- **Cornered**: with one of the undead beside them for 30 minutes
  (`humans.cornered_ticks`), whatever they chose, fighting with what's to hand
  takes no nerve, and so does running if no more than 8 of the undead are around
  outside (`humans.cornered_bolt_near`). Before, fear at its peak left only
  staying put and freezing, and households sat with one in the kitchen for a day.
- **Mending**: people build their walls up in the first month; after that they
  still mend walls the undead have worn below their original strength
  (`humans.mend_below`). Before, from day 30 nobody mended, and two of the undead
  at a farmhouse door wore it through in about seven hours.
- **Seasoned**: weeks into it, people keep something between them and the undead
  and don't let one get a hand on them. Awake and aware, a lunge lands
  1 / (1 + 0.5 x days since they knew / 10) as often, counting up to 60 days
  (`encounter.seasoned_k`, `encounter.seasoned_cap_days`): half as often by day 20.
- **Staying put when it works**: once word comes that the county line is open,
  someone fed, watered and with nothing at their walls weighs the long walk at
  0.3 of what they would otherwise (`humans.settled_evac`). Before, about three
  in four who set out after day 60 died on the way.
- **Gardens**: a house out in the country forages (a garden, hens, a deer stand)
  at half a farm's yield (`humans.forage_house`).
- **Food runs**: a group's leader short of food or water, with a grown-up to
  leave the others with, goes alone and brings it back, as an errand
  (`humans.food_run_alone`); before, the whole group, children included, walked
  to the store and stayed there. Errand runners go alone on the same terms.
- **The curve**: with these, the share of the living dying each day eases
  off as the weeks go on. County seed 12: 3.5% a day at day 2-5, 2.7-3.2% through
  day 50, 4.2% at day 60-70, then 3.1, 2.5, 2.3 (2,542 living at day 100, against 1,570
  before). Seed 13, which used to climb from 4.4% to 7% a day as the living
  thinned out (199 left), now holds at 3.5-4.3% and eases to 2.7% (1,241 left).
  The middle weeks are still close to flat.
- **Combat** is four rounds per tick (`combat.ROUNDS`); the weapon table
  (`arms.weapons`), armor and part health (`arms.*`) and wound course
  (`wounds.*`) set the balance. No ammunition types, no suppressors, no
  military weapons or police armory break-ins yet, no injuries from falls, no
  vehicles as weapons.
- **The spread** comes mostly from `strain.TRAITS` (weight on v, noise, size
  of one unit per trait) and `strain.virulence_sd`; `zombies.scent_prob`,
  `zombies.push_strength` and `zombies.decay_halflife_days` set the typical
  strain.
- **Aging** (`zombies.fresh_*`, `speed_floor`, `legs_*`): how much faster the
  newly risen are, how slow the old ones get, and how many end up crawling.
- **Walls** keep resting places off roofs but don't block a walker mid-step
  (5-minute ticks); cornering in the open would need sub-steps.
- **Strain** (`mood.*`): how often people break (`break_at`,
  `break_prob_per_hour`), fight (`slight`, `brawl_prob`) and pair off (`love`,
  `love_trust`).
- No weather, seasons, or crop growth: it is always early December.

## Open questions (from the plan) and what this build does

- Tick length: 5 minutes (configurable).
- Vision: sound plus a short fixed sight range; no vision cone.
- Separate repo, Canticle's event-log/viewer split copied in spirit.
