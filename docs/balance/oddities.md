# Balance runs: oddities and story slips

Running list kept while the balance runs go. Build: `simulation` at 546a061. Worst first within each section; ids are person numbers (`python -m zombiesim mine RUN --person ID`).

## Story inconsistencies

- **Left behind, then led out, then guilt for leaving him** (county seed 12, Tyler Boone #6348, day 3). 03:15 Tyler "leaves Frank Lopez and Kenneth Sanchez behind" and Kenneth's trust drops. 04:05 Kenneth is among the five Tyler "gets to safety" ("owes Tyler Boone (led me out)"). 06:55 Kenneth dies and Tyler "carries it: they left them behind". Either the left-behind person still counts as led out when the band arrives, or the guilt check ignores the rescue that followed.
- **A food run reads as walking out** (Tyler Boone #6348, day 1). 14:55 Rachel Boone goes out for food; 45 minutes later "Tyler Boone takes charge: Rachel Boone has gone their own way." A food runner should not hand over leadership as if they had left.
- **Places change with no travel line** (James Tidwell #38745, day 2; Tyler Boone #6348, days 2–3). James gets 14 people to the Price house at 04:40, then at 10:45 leads 14 out of "a factory in Corsicana" with no line saying he went there. Tyler reaches Sally Beauty, then next leads people out of the Murphy house 5 km southwest. The life story needs a short "makes it to X" line when the person's building changes.
- **Decisions that never resolve** (both). "Decides: reunite" or "seek_safe_place -> a church" is followed minutes later by a different choice, and the story never says whether they arrived or gave up. James picks the church at 18:45 and ends up spending the night in Brookshire's after a scavenge stop.
- **Let in at the gate, then no door will open** (East seed 18, Margaret Rogers #4835, day 33). 07:20 "At the gate of the Whitfield farm: Kyle Sanchez lets Margaret Rogers in." 19:35 "No door will open for Margaret Rogers: they spend the night locked in a car left on the road, 2 km east of Kerens." The next line about her is 3 days later, "Leaves the car and goes on foot."
- **The leader drives off from her own clearing party** (Margaret #4835, day 41). She leads a party of 7 out; mid-clearing the party has "31 days of food to carry home", and she "Drives to the Whitfield farm alone", then the party gets home without her. Food to carry on a clearing run also reads oddly.
- **Two places with the same name** (Margaret #4835): "the Whitfield farm, 4 km east of Kerens" and "the Whitfield farm, 2 km northeast of Kerens" in the same paragraph. Readers will take them for one place.
- **"45 chronic"** in a loot line ("Takes 1.5 water, 7.0 food, 4 meds, 45 chronic"): this should say something like "45 days of someone's prescription".
- **Head counts that disagree in one breath** (county seed 12, Juan Pickens #43271, day 47). "Juan Pickens ends up in charge of 44 people at a school in Mildred" and, the same minute, "puts all 16 of them on three-quarter rations: 12.0 days of food a head". Three days earlier Robert Granger "leaves with 8 others, taking 411 days of food", more than the stores hold by that count.
- **The group's base jumps between places** (Juan #43271). Rachel Howard lets him into a school in Mildred (day 37), then sends him out "for the 21 at a shed 1 km northwest of Mildred". On day 51 he's "in charge of 60 people at a grocery store in Corsicana", and on day 53 food goes missing "from the stores at a school in Mildred".
- **"Hasn't been home in days" after one night** (Juan #43271). Rachel Howard sends him out at day 39 17:25; at day 40 06:00 he "takes charge: Rachel Howard hasn't been home in days".
- **Clearing-party leaders wander off mid-clearing** (Juan, day 54; Margaret, day 41). Both lead a party out at 06:00 and within the hour are scavenging, foraging and "reuniting" on their own.
- **Long silent gaps**: Juan's story jumps from day 3 (at the church in Kerens) to day 21 (the dog growls at his own farm), with no line saying he went home.
- **Identical repeated decisions not folded**: "Decides: forage" four times in six hours with the same scores (Juan, day 35).
- **Kills with no line** (James Tidwell #38745). "kills by day: day 1: 2", but nothing on day 1 mentions a fight.
- **Awkward food-run wording** (Tyler Boone #6348): "goes out for food for the 3 at Walmart Pharmacy (0.0 days left), to Tractor Supply Company (and 1 more like it, through day 1)". The "(0.0 days left)" reads as debug text.
- **Missing subject in two-person lines** (East seed 18, George Stewart #3971). In a person's own story, "And Eugene Vasquez have become close (treated me)." and "And Wayne Peterson come to blows at Food Rite..." drop the person's own name. Should read "George and Eugene Vasquez have become close".
- **The place picked and the place looted differ** (George #3971, day 17–18). "Decides: scavenge -> Dollar General" is followed by "Takes 2.6 water from CEFCO"; "scavenge -> the Spradlin house" by "Takes 3.3 water from CEFCO".
- **Zero-amount loot lines**: "Takes 0.0 water from the Chavez house", "Takes 0.0 water, 0.2 food". Lines under 0.05 should be dropped or read "finds nothing".
- **Folded lines that run ahead of the clock**: on day 17, "Comes back with food (0.8 days; and 1 more like it, through day 19)" tells the reader about day 19 before it happens.
- **"a brute among them" with one undead**: "stands against 1 of the undead, a brute among them". With one it should be "stands against a brute".
- **Conceals the bite the minute they turn** (George #3971, day 49): "Decides: conceal_bite / Hides the bite / DIES: turned" all at 17:20, 45 minutes after a 47-minute bite timer. The decision is moot and reads oddly.
- **"Leads a family of 2"** opens James's story and the family is never mentioned again; he goes scavenging alone the same evening.

## Behaviour oddities

- **The old and unfit lead the biggest rescues.** In the seed-12 day-3 top 10, five lead bands of 14–16 people out of danger and are 61–75 years old (James Tidwell, 69, fitness 1, "keeps to themself", saves 28 in one day). Leadership is weighed, but fitness and age don't seem to limit leading a crowd out at a run.
- **Rescued bands are almost always exactly 14 followers** ("Leads a band of 15. Gathers 14 people", repeated). Looks like a cap that shows through as a pattern.
- **A beauty shop and a tyre shop as places of safety** (Tyler's bands go to Sally Beauty and Mavis Tires & Brakes). Plausible as nearest door, but worth checking these score as low-quality shelter.
- **Flip-flopping every 5–30 minutes** between stay and flee at fear 9–10, sometimes 10+ times in a few hours, even with the folded "goes back and forth" lines.
- **"Go rural" to a house in town**: George picks "go_rural -> the Strickland house in Kerens" (and "the Gomez farm in Kerens"). A town address as the rural refuge looks like a target-picking slip.
- **Clearing parties trade lives badly in some seeds**: East seed 13 had 13 clearings that put down 47 undead and lost 22 people; seed 11 put down 83 for 22 lost. George's group at Food Rite lost two people to put down three. Small in the death totals, but it reads like the leaders don't learn.
- **Children are 27% of East Navarro at the start** (2,374 of 8,922 under 13). Texas is closer to 17%. Worth a check of household generation; it also makes child deaths a large share of every story.
- **Nearly every top life is a "factory worker" or "retired"** (5 of the top 10 on the county day-3 list, 5 of 8 in East seed 18). It's the job mix: in East Navarro 3,072 of 8,922 people are factory workers, about two in three working-age adults, against 288 store clerks, 69 office workers and 52 teachers. Ages 0–9 are 22% of everyone (Texas is about 13%).
- **Drive five minutes, then walk**: "Drives to the Roberts farm, 5 km northeast of Kerens alone. / 04:10 Leaves the car and goes on foot." Same for George on day 1. Cars are given up almost at once. Worth checking whether blocked roads are the cause, and if so, saying so in the line.
- **Score outlier**: "flee=67.0" against others of 1–8 (Tyler, day 3 11:00).
