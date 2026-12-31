# Phase 5C · Combat motion

Start from [the mobile baseline](https://github.com/pres1017/zombieSimulator/commit/a939fe48eb3b61bb73da073fb5943d7b7dfd4019) and the [roadmap checkpoint](product-roadmap.md#5c--combat-animation-checkpoint). Record both revisions, seed, camera and playback speed for each comparison. Use 10 simulated seconds per second and repeat with the status card hidden.

| Film | Window | What should be visible |
| --- | --- | --- |
| 99 · Joan | 00:20–00:28 | Resistance, contact through turns and the release or steps behind separation |
| 97 · Dorothy | 00:16–00:24 | The victim and the attackers actually in reach |
| 98 · Laurie | 00:24–00:28 | Individual reactions to the fall |
| 92 · Bernie | 00:28–00:32 | A broken grip, a brace and a return to standing |

[Joan’s earlier reproduction notes](https://github.com/pres1017/zombieSimulator/blob/6f607a2207f3cc3bb1abf8116163e4bae4b54f31/docs/5c-joan-motion-baseline.md) cover the prior render. Verify the current baseline before comparing motion.

Keep simulation traces, outcomes and save compatibility intact. Record offline renders separately from Pixel 7a results for the crowded interior and outdoor struggle.

## First pass · 31 December 2026

Only the picture of a fight changed: `rust/sim-host/src/proto/clash.rs` (who stands where and does what, when) and the poses that `live.rs` picks for it. No pose, model or texture is new. The engine (`sim-core`) is untouched.

| Film | It was | It is |
| --- | --- | --- |
| Joan | Still until the first blow, and then a hold that ended before the fight did. She slid 1.5 m in 0.4 s while drawn as held | She braces from the start. Held, she pushes and gives in turns, and whoever has her goes along with her weight. Each recorded struggle is a heave. At the end she shoves, they reel, and she walks backwards out of reach |
| Dorothy | Everyone at the same 0.48 m, inside each other | They keep apart, further ones reach in between, those who crawl have room for their length. They leave the side open from which one looks, where there is another |
| Laurie | All four went to their knees 0.3 s after she fell | The one that felled her goes down first. The others lose their hold and follow one after another over about a second |
| Bernie | The attacker went on feeding on nothing. He was on his knees, then up, then in his chair | The blow knocks it off and away from him. He gets onto his arms, his knees and his feet, and stays up until the next tick |

Two things apply to every fight: nobody holds a wound that they do not have yet, and a hold lasts until the fight itself lets go.

**The release at the end is made up**, as it was before. The engine records no release when somebody is still held in the last round and lives. It does record that the fight is over.

### Films

`godot/proto/tools/film.sh DIR 21-joan-motion 22-dorothy-motion 23-laurie-motion 24-bernie-motion 28-bernie-rescue` makes the windows above with the card hidden: East Navarro, severe, seed 1, 1080×1920, 10 simulated seconds per second. The blow that frees Bernie comes at about 00:26.7, before his window, so film 28 shows 00:26–00:32.

The baseline films are of `331de2b` and `827ac5e` (28). Those commits differ from `403cf20` only in the film tool.

### Checked offline

- The blow-by-blow trace of this run, ticks 1 to 304, is the same line for line before and after.
- Working out a frame (`Live::frame`, 30 s ticks, five passes, no graphics) in the busiest fights of ticks 222 to 303. This is not the phone, and it leaves out drawing.

| | Before, median / 99% / slowest | After |
| --- | --- | --- |
| Indoors, tick 270, building 3937: 7 people, 13 undead | 0.32 / 0.46 / 6.1–6.4 ms | 0.33 / 0.46 / 6.1–6.2 ms |
| Outdoors, tick 296, at 15640, 21986: 15 people, 18 undead | 0.32 / 0.39 / 2.7 ms | 0.33 / 0.40 / 2.7 ms |

### Correction after Astra's first review

If the blow that frees somebody came in the round right after they went down, with nothing fed on in between, the picture had already forgotten who had hold of them. The attacker reeled, went back to feeding, and they got up beside it. Now whoever goes down stays held until the recorded blow. That ends the feeding for good and knocks the attacker aside, and they get up only once the last grip is broken. Those who only knelt beside it stop then, too.

Film `29-knife-rescue` shows one from the same run (tick 435, person 253, 00:19–00:33, not staged). The film before is of `1fc4212`, which differs from the reviewed `07d1b15` only in the film tool.

### Still to do on the Pixel 7a

**Pending: no device was available.** For both the build of `403cf20` and this one:

1. Install the `zomsim-look` APK of that commit's godot run. Start East Navarro, severe, seed 1.
2. Indoors: stop at day 1, 18:25, find Joan Metcalf, and open her house. Run Measure drawing there. It plays ten ticks of fights first.
3. Outdoors: the same at day 1, 20:35, close by the fight at 15640, 21986 (person 1303).
4. Compare the 95% and the slowest frame of `fights` in the two reports. A spike that only the new build has is a defect.

### Known limits

- Joan and the person held beside her have similar hair and clothing and stand close together. The marker is still the surest way to tell them apart.
- Bernie is partly hidden by somebody in front of him, before and after.
- Where somebody goes down in the last round and the engine records no blow that frees them, but they live, whoever knelt over them still feeds as they get up. There is no recorded release to show.
- Feet do not step when somebody who is held shifts their weight. That needs new poses.
