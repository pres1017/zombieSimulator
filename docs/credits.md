# Where the pictures, letters and sounds come from

Nothing in the app is taken from another game. Whatever comes from outside is listed here, and has to be before it is merged.

| What | From | License | Made into |
|---|---|---|---|
| Bodies, heads, hair, clothes of the people (Phase 5) | [MakeHuman](https://static.makehumancommunity.org/about/license.html) base mesh, targets and assets from its core package | CC0 | `godot/proto/people*`, `godot/proto/faces.png`, by `godot/proto/art/people.sh`: reduced to about 1,050 triangles, repainted, dithered |
| VT323, the letters of the interface | Peter Hull, Google Fonts | SIL Open Font License 1.1 (`godot/proto/fonts/OFL-VT323.txt`) | `VT323-Larger.ttf`: the same letters at another size to the em |
| Barlow, the letters of Phase 4 | Jeremy Tribby, Google Fonts | SIL Open Font License 1.1 | unchanged |
| All sounds and both pieces of music | Made here from noise and oscillators, `godot/proto/art/sounds.py` | the project's | `godot/proto/sounds` |
| Panels, keys, surfaces, plants, marks, glass | Made here, `godot/proto/art` | the project's | |

**About MakeHuman's license.** The files come from Debian's `makehuman-data` 1.1.1-1.2 of the time before 2020. Its copyright file says AGPL-3 for everything, and so do the notes in most of the files used here (the base mesh, the rig and its weights, skins, clothes, shoes, eyebrows). MakeHuman's makers have since put them under CC0, and say so for the works and not for a version of the program:

- "All core assets are shared under Creative Commons, CC0" ([license](https://static.makehumancommunity.org/about/license.html), read on 30 December 2026)
- "Targets, proxies and the base mesh are considered graphical assets, covered by CC0", "Targets are CC0 no matter how you got hold of them", and they ask to be told of notes that still say AGPL ([what changed in 2020](https://static.makehumancommunity.org/oldsite/faq/what_changed_regarding_the_license_in_2020.html), same day)

So the old notes are taken as left over. What the pages do not do is name each file. Nothing of MakeHuman's program is in the app, and nothing of its community's uploads, which have licenses of their own. Whoever wants no doubt at all makes `people*` and `faces.png` anew with `people.sh` from the data of a release after 2020.

**For sounds that are supplied from outside** (Preston's own, or bought): a WAV of 32 kHz or more, one channel, dry (no room on it), peaks at about -3 dB, ends at silence, or for a bed 20 to 40 s that can be looped. Say where it comes from and under what license; it goes in the table above. A file of the same name in `godot/proto/sounds` replaces the present one without a change to the code.
