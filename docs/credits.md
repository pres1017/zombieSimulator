# Where the pictures, letters and sounds come from

Nothing in the app is taken from another game. Whatever comes from outside is listed here, and has to be before it is merged.

| What | From | License | Made into |
|---|---|---|---|
| Bodies, heads, hair, clothes of the people (Phase 5) | [MakeHuman](https://static.makehumancommunity.org/about/license.html) base mesh, targets and assets from its core package | CC0 | `godot/proto/people*`, `godot/proto/faces.png`, by `godot/proto/art/people.sh`: reduced to about 1,050 triangles, repainted, dithered |
| VT323, the letters of the interface | Peter Hull, Google Fonts | SIL Open Font License 1.1 (`godot/proto/fonts/OFL-VT323.txt`) | `VT323-Larger.ttf`: the same letters at another size to the em |
| Barlow, the letters of Phase 4 | Jeremy Tribby, Google Fonts | SIL Open Font License 1.1 | unchanged |
| All sounds and both pieces of music | Made here from noise and oscillators, `godot/proto/art/sounds.py` | the project's | `godot/proto/sounds` |
| Panels, keys, surfaces, plants, marks, glass | Made here, `godot/proto/art` | the project's | |

**To be confirmed before a merge:** MakeHuman's makers put its core files under CC0 in 2020 ([their page](https://static.makehumancommunity.org/oldsite/faq/what_changed_regarding_the_license_in_2020.html)). The copy used here is Debian's, whose files still have the older AGPL notice at their top, and their page could not be opened from where this was made.

**For sounds that are supplied from outside** (Preston's own, or bought): a WAV of 32 kHz or more, one channel, dry (no room on it), peaks at about -3 dB, ends at silence, or for a bed 20 to 40 s that can be looped. Say where it comes from and under what license; it goes in the table above. A file of the same name in `godot/proto/sounds` replaces the present one without a change to the code.
