# The close-range look: four treatments compared

Phase 3F, the experiment between part 3 and combat (3F.5). **Preston chose D on 25 December 2026**, after trying the four on his Pixel 7a. The app now starts with it, and with the closest zoom held back 15%, as it was in his screenshots. The other three stay in the app for comparison until the end of the phase and are then deleted. The text below is that of the experiment.

He had two criticisms. *Every zombie seems to crawl:* that is so in the run, not in the picture, and stays until 3G ([what was found](phase-3f-prototype.md#why-so-many-of-the-undead-crawl)). *The hospital is oddly empty, with a zombie among orderlies at work:* it was, and so was every other large building ([what was done](phase-3f-prototype.md#large-buildings)).

The question was whether the closest views can stop looking blocky and plastic, and look more like a real place seen through a low-resolution window, while the views that already work stay as they are.

**On the phone, look D** (Pixel 7a, app 0.3.96, all of Navarro, severe, seed 1457, first two days): 60 frames a second in all stages, 941 MiB at most. [The numbers](phase-3f-prototype.md#measured).

| | Larger pixels close by | Refined shapes, stuffs and light |
|---|---|---|
| **A** as it is | | |
| **B** | yes | |
| **C** | | yes |
| **D** | yes | yes |

Try them in the app: menu, Developer, "Compare close-range looks" (up to Phase 3G in the menu itself). A bar at the edge switches A, B, C and D at the same place and moment, and turns the held-back closest zoom on and off. Changing the look changes nothing in the run.

![A crowd as close as the camera goes: A and D, each also with the closest zoom 15% farther away](phase-3f/close-look/closest.jpg)

## What each one does

**B, larger pixels.** Up to 13 pixels to the meter nothing changes: on a Pixel 7a one pixel of the picture is 3 of the screen. From there they grow in whole steps, to 5 when one looks at individuals (26 to the meter) and 6 at the closest (46). Menus, text, the marker over who is followed and touch stay at full sharpness. The picture is moved by whole pixels of its own and the rest is made up on the screen, so nothing shimmers when the camera follows somebody. Each step is taken back only some way after it was taken, so that resting near one does not make the picture jump.

**C, refined.**
- *People:* narrower shoulders, separate arms and legs, more builds, ages, hair and clothes in quieter colors, no black outline. The undead lean, drag and let their heads hang; the dead lie in more ways. Close by people are drawn about 12% less enlarged than in A. Everybody has a soft shadow where they touch the ground.
- *Houses:* they stand at the outlines that the map really has. Until now the prototype drew the rectangle that the engine uses, which in Navarro is 1.43 times too large for half of all buildings. Now there are wings, cross gables, lower ends and porches.
- *Outdoors:* trees that grow from trunk to twigs, yards with sheds, beds, hedges and what people leave about; weathered walls, worn asphalt, darker ground where things stand. Cars that find no place at a crowded shelter stand at angles and on the grass.
- *Indoors and at night:* lamps light their surroundings and corners stay dark, floors are worn, beds and sofas are less boxy. Out of the light one can still make out that something moves.

**D** is B and C together.

No film grain, sepia, vignette, outlines, tilt-shift or blurring were used.

## Side by side

The four parts of a picture show the same run, tick, camera and hour: A and B above, C and D below. All are East Navarro, severe, seed 1, but 37, which is a catastrophic outbreak, seed 7587. The scenery is not quite the same in all four: C and D have more trees, hedges and sheds, and vehicles parked in other places. Each quarter has the pixels of a Pixel 7a.

| | |
|---|---|
| ![](phase-3f/close-look/31-suburban-street.jpg) An ordinary street, day 1 | ![](phase-3f/close-look/32-walk-and-run.jpg) Somebody on the way, followed |
| ![](phase-3f/close-look/33-house-interior.jpg) A furnished house | ![](phase-3f/close-look/34-hospital.jpg) The hospital the morning after the first night |
| ![](phase-3f/close-look/35-night-encounter.jpg) An attack at a crossing at night, with street lamps | ![](phase-3f/close-look/39-power-cut.jpg) People on the way during the power cut |
| ![](phase-3f/close-look/36-late-street.jpg) A street on day 15 of a severe outbreak | ![](phase-3f/close-look/37-closest.jpg) The closest view, from the film that goes from the middle to it and back (catastrophic, seed 7587) |

Nine films show the same in motion (31 to 39 in `godot/proto/scripts/tools/film.gd`): a street, somebody followed on foot, a house, the hospital, the night attack, the late street, the camera going from the middle view to the closest and back, somebody followed while the camera turns all the way around, and the power cut. They are rendered offline with true timing, so they show the motion but not the frame rate.

**Switching looks while the run stands** (film 40, East Navarro, severe, seed 1, at 12 times life): from left to right look A stopped in the middle of a stride, D, A again, and A a second and a half after it goes on. Everybody stands exactly where they stood, also back in the first look, whoever walks is still the chosen one and goes on from there, and no mark of the tick comes early; the light, the shadows and the parked vehicles are as they were. Up to build 0.3.102 one who was walking jumped to the end of the step.

![](phase-3f/close-look/40-switched.jpg)

## What it costs

Measured on a desktop without a graphics card, at the size of a Pixel 7a's screen, day 21 of a severe run in East Navarro; each look in its own process, twice. **These are not phone numbers**; only D was measured there. The processor draws the pixels here, so the frame times below say only which way it goes.

| | A | B | C | D |
|---|---|---|---|---|
| Picture that is drawn, one person (38 to the meter) | 362 × 802 | 182 × 402 | 362 × 802 | 182 × 402 |
| Whole frame there | 42 to 48 ms | 34 to 35 ms | 44 to 49 ms | 36 to 37 ms |
| Whole frame, hospital corner (9 to the meter) | 57 to 59 ms | 60 ms | 63 to 69 ms | 59 to 67 ms |
| The app's own work in a frame, six places | 1.0 to 1.9 ms | 1.0 to 1.9 ms | 1.1 to 1.9 ms | 1.0 to 1.8 ms |
| Triangles, by place | 36,000 to 93,000 | the same | 60,000 to 124,000 | as C |
| Draw calls, by place | 23 to 43 | the same | 28 to 47 | as C |
| Memory of the app | 582 to 584 MiB | 581 to 583 MiB | 607 MiB | 607 to 609 MiB |
| Graphics memory, as Godot counts it | 111 MiB | 111 MiB | 116 MiB | 116 MiB |

- B draws about a quarter of the pixels at the closest and costs nothing elsewhere.
- C and D need about 25 MiB more and a third to two thirds more triangles, in one night view 2.7 times as many. That is little for a phone's graphics chip, but it is an estimate until it has been measured there.
- Going from A or B to C or D and back rebuilds the town: a third of a second, and under a second until all of the view is there. That happens only in this comparison.
- Four more pictures come with C and D (1.6 MB in the app).

## What gets harder to read

- **B and D:** faces and hands are a few pixels. Who somebody is comes from the outline, clothes and posture. Injuries show as red on the body, not as wounds. Tufts of dry grass and other thin things become little blocks. Where a roof or tree is seen through, its dots are coarser.
- **C and D:** people are smaller and quieter in color, so they stand out less from the ground than A's outlined figures, most of all at night and in a crowd. Wide treetops hide more. It is the price of looking less like toys, and the part to look at first on a phone.
- **C and D change all distances a little.** Outlines of houses, trees and yards are the same objects near and far, so the middle view shows different houses and trees too. Colors, framing and pixels of the far and middle views are those of A. If the middle view must stay exactly as it is, that speaks against C and D in this form.
- People about a building stand elsewhere in C and D than in A, because the building has another outline. Where the engine has them is the same.
- Buildings in C and D no longer match the rectangles by which the engine measures distances. It is a picture only; giving the engine the true outlines would change what happens in a run and is on the list for 3G.
- **In all four:** people sometimes walk through parked trucks, and bodies can lie on one.

## The closest zoom

The first picture shows it: held back by 15% (39 pixels to the meter instead of 46), about a third more of the surroundings is in view and figures show less of how simple they are. What is lost is that one person fills less of the screen; the largest pixels are still 6 of the phone's. It works with every treatment and changes nothing else.

## The recommendation before the choice

D with the closest zoom held back. Larger pixels alone (B) hide detail but leave the toy shapes; refined shapes alone (C) are better but show at the closest how simple they are. Together each covers what the other lacks, and D is no slower than A in the close views that matter. The point against it is readability at night and in crowds.

## How to throw it away

The treatments hang on two questions, `Town.pixelated()` and `Town.refined()`, and one flag in the shaders. To keep A, revert the commits of this experiment. To keep another, answer the two questions for good and delete the other branch of each, the bar, and the pictures that no longer have a user. No combat pictures were made.

## Pixels an eighth smaller

Preston asked (26 December 2026) to compare D with pixels 10 to 15% smaller close by. **D stays as it is; this is a
switch.** Menu, Developer, "Compare close-range looks", button **Finer**. It is off when the app starts.

- 12.5% smaller, only where D enlarges them (from about 13 pixels to the meter on). Farther away nothing changes. The
  closest zoom stays 15% back.
- On the Pixel 7a D's pixels are 5 or 6 of the screen's there. One step fewer would be 17 to 20%, so these are not whole
  steps: all have the same size, and only the single screen pixel that two of them share is a mixture of both.
- Films 55 and 56 against 41 and 42. In the picture people keep a clearer outline of head, arms and weapon; the ground
  looks a little calmer. The difference is small.
- About 30% more pixels to work out close by, still fewer than in A. Not measured on the phone.
