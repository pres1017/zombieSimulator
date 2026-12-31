# Phase 5B: how places change

Started 31 December 2026, after 5A was merged. The assignment is in the [roadmap](product-roadmap.md#what-to-check-in-each-milestone).

## Done

![School, hospital, church and farm from inside](phase-5b/interiors.jpg)

| | |
|---|---|
| **Distinct interiors** | School: each its own color on lockers and walls, checkered corridor, posters, trophies, flags, long lunch tables, stands in the gym. Hospital: the lines on the floor, gurneys and wheelchairs in the corridor, curtains between beds, pale boxes on its shelves. Home for the old: carpet and wood along the walls. Church: carpet up the aisle between the pews, pulpit, cross, piano, wood along the walls; the fellowship hall has its long tables. Farm: wood stoves, a freezer, gun rack, boots, coats and feed sacks. |
| **The crowded school corridor** (film 91) | It was true: 143 people had the corridor as their room beside six empty classrooms. Preston chose that families share the classrooms. Engine 19: a family that shelters in a school has one room of it, by day and by night. **Who dies, flees and turns stays the same**: Little Tallis and East Navarro, severe, seed 1, are identical to engine 18 at ticks 300, 420 and 600 in everybody's state and building. Only the rooms differ. |
| **Homes left in a hurry** | The engine now logs when somebody leaves the home they live in to evacuate, flee, seek safety or go to the country (`leaves_home`; it changes nothing that happens). There, bags and a box may lie out front, and inside papers, a bag not taken and a chair knocked over, each once a day at most. In three of ten such homes the light in the living room burns on over nobody, for as long as there is power. All of it goes when people come back to stay. |
| **People drawn inside each other** | Up to 18 of 1,200, in small farm kitchens at meals. They now stand closer together, as near as can be to whom they have to do with. None within 0.4 m of another among about 7,600 looked at (`examples/crowded`); a test keeps it so. |
| **Who keeps a home** (`scars.rs` `kept`) | Bins and bicycles stand by lived-in homes. Where people fled or died they lie there, with litter about them, leaves on the walk, now and then an open front door, and a yard that grows over within some 16 days. A town that was taken back carries the searchers' orange cross on three walls in four, for good. When people come back, the rest is put right. |
| **Light that follows the place** (`Scars::life`) | By the share of homes within 130 m that somebody keeps: warm and full of color where all do, gray and cold where none does, pale in a town that was taken back. It counts homes and nothing else, so it gives no undead away. |
| **Weather** (`Town.sky`) | Clear and overcast days, fog on some mornings: made up from the run's seed, the same each time. Rain falls when the run has a storm (the engine's own, which also takes power lines down), with a sound of its own. None of it changes what happens. |
| **Farms and shops** (`chunk/farmyard.rs`) | Open sheds with hay, windpumps, pens, feed bins, gas tanks, tractors, bales in the meadows, fence posts by country roads. Benches, newspaper boxes, ice chests, dumpsters and pallets at the shops. |
| **Fronts against a wall** (issue 45) | 48 buildings of 7,253 in Little Tallis and East Navarro had their front against a neighbor's wall, 9 of them no homes. They now face a side with open ground; 4 farms and homes have none (`examples/fronts`). |

![The same store on an ordinary morning, half abandoned and after people came back; farms; a street that families have fled](phase-5b/places.jpg)

## Films

Made by the `films` workflow, with sound: `25` one crossing at the same hour on days 1, 3, 6, 12 and 22 of a county that comes through; `26` a storm over the town; `27` a farm in the morning; `91` the family that flees to the crowded school of film 91, whose classrooms are now shared.

## Open

- Speed and memory on the phone, for all of this too: measured at the end of Phase 5, with both looks (Preston, 30 December).
- The light is gray from about half the homes empty, not only when all are.
- What stands about farms and shops is not known to the engine: people may walk through a pen or a shed.
