# Five families, traced

For [4D](phase-4d.md). Each table has what the record says, by tick (five minutes each, from day 0, 20:00), and what the app says of it on the family's page and in their stories. All are severe outbreaks of five days on engine 13.

They can be played again with `zsim run DIR --new --config configs/NAME.yaml --severity severe --set run.seed=N --set run.origin=ORIGIN --ticks 1500`.

## The Burnses: a family falls apart at a shelter

Little Tallis (`small`), seed 1, `emergency_room`. Nicholas (1829), his partner Janet (1828) and their sons James (1830) and Thomas (1831).

| When | The record | The app |
|---|---|---|
| Day 0, 23:05 | 37: `aware` 1829, `heard`; he decides `reunite` | "He hears it, and knows that something is very wrong." He goes to find family, and comes home |
| Day 1, 11:30 | 186: 1830 decides `seek_safe`, for building 16 | "The whole family leaves a house in Ashford for Ashford Middle School. Looking for somewhere safer. James decides it." |
| 11:50 | 190: `reached_refuge` 1829 | "He reaches Ashford Middle School, where the broadcast said to go." |
| Day 2, 02:05 | 361: 1829 and 1828 each decide `flee`, one of the undead right there, 649 people in the building | "He, Janet and Thomas run from Ashford Middle School. One of the undead is right there. James is not with him." |
| 02:10 | 362: both decide `stay`, neither beside the other | "Nicholas and James each get separated from Janet and Thomas." Before this review the page had only Nicholas in it |
| To day 6 | None of them has word of the others | "All four alive, not all together" |

## Linda Powell: another place than she set out for, a door she cannot reach, and her family again

Little Tallis, seed 2, `closed_doors`. Linda (333), 18, with her mother Tiffany (332) and her brothers.

| When | The record | The app |
|---|---|---|
| Day 2, 07:10 | 422: 332 decides `go_rural`, for building 2797 | "She, Tiffany, Noah, Justin and Clive leave a house in Ashford for a farm 2 km north of Ashford. Tiffany decides it. They come to a store in Ashford instead." |
| 11:25, 13:40 | An errand for food, and she comes to another house | "She goes out for food. Sharon Maxwell sends her." "Tiffany, Noah, Justin and Clive are not with her." |
| 16:45 | 537: `turned_from_door` 333 at 191, 52 of the undead before it; 538: `group_leave`, `lost them` | "The undead keep her from the door of a house in Ashford." |
| Day 3, 04:35 | 679: she decides `reunite` | "She goes to find family. She comes home." Nobody is there |
| 18:55 | 851: back at 191, the errand ends `empty`, `group_join` | "She is with Tiffany, Noah, Justin and Clive again. After 29 hours apart." |
| 23:25 | 905: `errand` for food, `sent_by` 570, food for 0.7 days | "She goes out for food. Sharon Maxwell sends her. There is enough left for one day." She does not see them again by day 6 |

## Daniel Powers: a father who does not get home

East Navarro (`navarro_east`), seed 7, `emergency_room`. Daniel (3) works in Kerens. His partner Kaylee and three small children are at a farm 3 km north of Winkler.

| When | The record | The app |
|---|---|---|
| Day 0, 21:15 | 15: `aware` 3, `heard` | "He hears it, and knows that something is very wrong." Five minutes later Kaylee "hears from Daniel that something is very wrong" |
| Day 1, 05:35 | 115: he decides `reunite`, and drives for building 1465, his home | "He goes to find family. A child of his is somewhere else." |
| 05:40 | 116: `no_way` | "He finds no way through." |
| 14:00 to 15:10 | 216: `seek_safe`; 230: `took_in` by 6364 | He leaves for a church, then for the country. "Linda McDaniel takes him in at a farm 2 km northwest of Kerens." |
| To day 6 | No meeting, no word | "He has not seen his family since it began." On her side: "With Gerald, Kim and John, without Daniel" |

## The Rowes: one stays, one runs

Little Tallis, seed 44, `closed_doors`. Carly (4039), Cristian (4040) and their sons Henry (4041) and Christopher (4042). Film 85.

| When | The record | The app |
|---|---|---|
| Day 2, 10:00 | 444: they joined 174, Margaret Ballou, and her people an hour before; they go along | "The whole family leaves a farm 2 km south of Ashford for Ashford High School with 10 others. Margaret Ballou decides it." |
| 10:30 | 462: `left_behind` by 174 of 4041; `kin_stayed` 4040; `kin_went_on` 4039, `afraid`; Henry's trust in his mother falls by 3.95 | "Margaret Ballou leaves Henry behind: too slow. Cristian stays behind with Henry. Carly goes on without Henry, too afraid to stay." |
| To day 4 | She stays indoors with Margaret Ballou's people for 39 hours. The other three find another house | "She stays in at a house in Ashford. For 39 hours." |
| Day 4, 03:25 | 953: `bitten` 4039; 954: `death`, killed; 960: `rose` | "She dies outdoors in Ashford. Killed by the undead. She gets back up at 04:00, of the bite at 03:25 from what had been Joshua Nilson." |
| 08:20 | 1012: `death` of 4042, 4041 and 4040. No `grief` anywhere: nobody told them of her, or anybody of them | "Carly dies outdoors in Ashford. Cristian does not know." Then the three |

## The Hecks: word of a death

Little Tallis, seed 50, `closed_doors`. Randy (519), Sandra (520), who is the children's guardian, David (521), Rosa (522) and Tammy (523).

| When | The record | The app |
|---|---|---|
| Day 1, 10:15 | 171: `left_behind` by 519 of 523; `kin_stayed` 520 with 522; `kin_went_on` 521, `afraid` | "Randy leaves Tammy behind: too slow. Sandra and Rosa stay behind with Tammy. David goes on without Tammy, too afraid to stay." |
| 10:20 | 172: `bitten` 521 and 519 | Both bites, each with by whom |
| 11:45 | 189: `death` 521, `turned`, `bitten_at` 172 | "He dies at a house in Kemper. Of the bite at 10:20 from what had been Brandyn Williams. He gets back up." |
| 12:00 | 192: `grief` 520, `heard` from 519, `phone`; 522 and 523 `heard` from 520 | "Randy phones Sandra: David is dead." "Sandra tells Rosa." "Sandra tells Tammy." |
| 15:55 | 239: `death` 519. No `grief` | "Randy dies at a house in Kemper. Sandra, Rosa and Tammy do not know" |
