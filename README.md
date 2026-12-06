# zombiesim

A headless simulation of a zombie outbreak in one county, from a single bite,
over 100 days, that produces stories nobody scripted. Built from the
*Navarro County Zombie Outbreak Sim Plan*.

The core writes a log; a story miner and a map viewer only read it.

```
                 config + seed
                       |
   +-------------------v--------------------+
   |  core (one tick, five fixed steps)      |
   |  1 world   2 sound   3 dead   4 living   |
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
.venv\Scripts\python -m zombiesim mine runs\seed_0001      # lives worth watching
.venv\Scripts\python -m zombiesim mine runs\seed_0001 --person 1234   # one life, in full
.venv\Scripts\python -m zombiesim direct runs\seed_0001 --stories 3   # casts tied together, told in chapters
.venv\Scripts\python -m zombiesim run -c configs\navarro.yaml --checkpoint-every 5 -o runs\a
.venv\Scripts\python -m zombiesim resume runs\a\checkpoints\day_020.pkl.gz -o runs\a_branch --do kill:1234
.venv\Scripts\python -m zombiesim sweep --seeds 20 --days 30 --workers 4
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
wadeable and stay off the water mask; rivers and lakes block. The emergency
broadcast sends people north on I-45.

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
loudness grow with its size (about 400 m for 100 of the dead, up to 2 km).
Moans live in their own field and are the lowest-priority sound: a zombie
only follows one when it hears nothing else and sees no light, a moan target
carries low interest so any real sound takes over, and a zombie ignores its
own crowd's moan (out to half its range) so a big crowd can still wander off
together. Each place hears the biggest crowd in earshot, so stragglers and
small crowds drift into big ones: that is how hordes grow. The living hear
a horde coming, and it frightens them. Deep water (lake, ponds) drowns them; the creek does not. At a
building they have heard noise from, they press; above the walls' holding
capacity the barricade breaks and they pour in, floor by floor.

**Character comes from a few numbers** (`humans.py`, `population.py`).
Everyone has nerve, fitness, and skills (firearm, melee, medical, driving,
farming, mechanic, leadership, survival), plus traits (compassion,
sociability, trust learning rate, independence, violence, attachment to
home). Jobs shape them: deputies, nurses, truckers, farmers, the gun shop
owner.

**Utility AI** (`ai.py`). Each decision builds a short list of options from
the situation, scores each as base x stat fit x situation, drops the ones
whose nerve requirement is above the person's *effective* nerve (fear eats
nerve), and picks with weighted randomness (`score ** (1/T)`). The log
records the list, the scores, what fear cut, and the pick. Options include:
stay, fortify, reunite with family, evacuate, flee, fight, hide, freeze,
scavenge, seek medical help, seek a safe place heard about, go rural, help
others out, seek company, forage/fish, harvest (loud), lure the dead away
with noise, go to the bunker, off-road out of a jam, abandon the car, man a
roadblock, answer a radio call for help, and, once bitten and once they
know what a bite means, isolate / hide it / confess.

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
rule (skill threshold that tightens as food runs low), noise discipline once
the leader understands sound, and raids on places members have talked
about. Homeowners decide whether to take in a stranger at the door.
Enclaves form only in buildings that can hold a crowd (a church, a school,
a store, a farm; not a house or a shed) and only with 10 days of food a head
(`social.enclave_buildings`, `social.enclave_min_food_days`). An enclave
short of food sends someone to trade with another enclave (ammunition,
medicine, clean water or a skill, for food) before it raids; the other
leader trades, says no, or robs them at the gate.

**Hordes have names** (`hordes.py`). Every three hours the outdoor dead are
counted on a 250 m grid; a crowd of 60+ that holds together for six hours
becomes horde N, and keeps its id from count to count by who is in it. The
log follows each one: formed, split, merged, grew, moved (and what drew
it: the sound, the building, and the person who made the noise), laid siege
to a building with people inside, thinned out. Bites, deaths by the dead and
breaches carry the horde id and the corpse's former identity (`zp`), so a
story can say "bitten by what had been Jack Ward, in the horde Dale's
gunshots drew".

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
leaves them behind, and when the dead break in, the person most bound to the
others may hold the door while they get out.

**Smaller things that make stories.** Dogs warn the people inside before
the dead reach the door (and their barking draws them). Radios run on
batteries once the power fails; a radio partner who stops answering is
logged. A car out of gas is refilled from one abandoned up the road; people
no door will open for spend the night locked in an abandoned car. On a map
with a marina and no island (Navarro), a houseboat anchored out on the
reservoir is inferred, and people near the lake know of it. When the cordon
lifts, word spreads and people walk out of the county.

**The world breaks on schedule** (`sim.py`). The authorities issue an alert
(evacuate by I-45 north) hours after the 911 calls start; the sheriff puts
roadblocks on the bridges; the state seals the county line six hours later
for three weeks; phones overload; the power fails on a random day 9-12 and
the water a few days after. Traffic (`traffic.py`) is a queue per road
segment, so one crash on the interstate backs up thousands of idling,
audible cars.

## Output

`runs/seed_NNNN/`
- `events.jsonl.gz` - every event (`{"t": tick, "k": kind, ...}`)
- `lives.jsonl.gz` - one summary per person who became aware
- `people.jsonl.gz` - everyone's name, job, starting stats and traits
- `summary.json` - counters and the daily survivor curve
- `world.npz`, `world.json` - the map, for the viewer
- `story_<id>.md`, `story_<id>.json` - written by `zombiesim direct`
- `checkpoints/day_NNN.pkl.gz` - with `--checkpoint-every N`
- `frames/day_NNN.npz` - every 15 minutes: the living (position, action, building, floor, in a
  car), the dead (position, state, building, floor), buildings with anything going on
  (occupants, the dead pressing outside, barricade, breached, the dead inside) and loud
  sounds with their range. Delta-encoded: each frame holds only rows that changed, and the
  first frame of each day holds everyone. About 5 MB per 12 days of the small county.

## Viewer

```powershell
.venv\Scripts\python -m zombiesim view runs\seed_0002
```

Then open http://127.0.0.1:8765/. The first open of a run indexes its event
log into `runs/<run>/viewer.db` (about 1.5 minutes and ~450 MB for a
57,200-person run) and converts the frames in the background.

- **Map**: drag to pan, wheel to zoom. Blue dots are the living out in the open,
  light-blue rectangles are cars, warm-lit buildings have people sheltering inside,
  red is the dead (a heat map with labeled crowds and their moan range when zoomed
  out). Buildings are drawn by use: their real outlines on a map built from
OpenStreetMap, rectangles with fields around farms on the synthetic county; night darkens the map
  and lit windows go dim when the power fails. Rings show loud sounds at their real
  range (gunshots, generators, the combine, an air horn, tin cans) and recent
  events. "Hidden infections" shows the bitten in orange: the timer only the sim
  can see.
- **Building**: zoom in and click a building to look inside: floor by floor, who
  is on each floor and how many of the dead are there with them, the bunker
  underneath if there is one, the barricade, the dead pressing outside, who lives
  there and everything that happened there.
- **Time**: play/pause (space), ±1 hour (arrow keys), ±1 day (shift+arrow),
  or click the survivor curve. Frames are hourly; movement between them is
  interpolated.
- **Stories**: the story miner's top lives. Click one to follow them.
- **Person**: click any dot (or search a name). The camera follows them,
  and after they die, it follows what they became. The card shows stats
  (start → end), traits, what they are doing now, their latest decision with
  each option's score and the options fear struck off the list, trust in
  others as of the current moment, and their whole life as a timeline you can
  click to jump to. Under each decision, "Why" lists what fed it: the dead nearby,
  food and water at hand, hunger, injury, family elsewhere, their group, night,
  what they know. A dashed line shows where they are heading.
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
stories with different casts.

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
the island is offshore; a generator gathers a crowd; deep water drowns;
nerve 2 and nerve 9 in the same spot under siege choose differently; a
crowd's moan pulls stragglers in but not its own members, and a real sound
beats a moan; a full run can be mined, mapped and served to the viewer.

## Performance

People don't re-think everything every time. A routine re-think is skipped
when nothing has changed since the last one (same place, same danger, no new
needs); people far from danger with nothing they need re-think every 12
hours; and destinations (supplies, a doctor, a farm, company) are only
searched for when that option wins. The first five days of a full run take
about 200 s; the small county runs at ~2-8 s per sim day (about 7 minutes for
100 days). A sweep of 12 full-county seeds, all running at once on 12 cores,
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
  crowd the top list.
- **Combat** is one dice roll per tick per person; no ammunition types, no
  injuries from falls, no vehicles as weapons.
- No weather, seasons, or crop growth: it is always early December.

## Open questions (from the plan) and what this build does

- Tick length: 5 minutes (configurable).
- Vision: sound plus a short fixed sight range; no vision cone.
- Separate repo, Canticle's event-log/viewer split copied in spirit.
