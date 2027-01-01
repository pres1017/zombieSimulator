extends Steps
## Films for an audit of what moves: frame by frame, each 1/30 s of play after the last however long
## it took to draw, and no tick shown before it is worked out. So a film has the times and the
## movement of the app at 30 frames a second, on any machine; it does not tell how fast the app is.
##   godot --path godot --fixed-fps 30 --resolution 1920x1080 res://proto/town.tscn -- \
##       --film=DIR --name=NAME [--short=1]     (needs ffmpeg; tools/film.sh makes them all)
## Beside each film NAME.json tells what is in it.

const FPS := 30
## Ticks a second: as the app's paces, and for Fastest what the Pixel 7a was measured to reach.
const FASTEST := 45.0
const INDOORS := ["severe", 1]
const DAYS := [1, 2, 3, 4, 6, 8, 11, 14, 21]

## Name: what is at the middle, m on the screen's height, pace, seconds, what else happens.
## The first four and the last are of one crowd from one moment on: 47 of the undead who set out
## together 3 s into the film (`among` is one of them, and the camera keeps up), in the open for six
## ticks. `at` is the tick each begins with. `who` is somebody
## known to be on foot all the while (the run is the same each time,
## until the engine changes: then they are to be chosen again).
const FILMS := {
	"01-speed-4x": {at = 1075, look = "z0", ppm = 17.0, pace = 1, lasts = 30, among = 48},
	"02-speed-12x": {at = 1075, look = "z0", ppm = 17.0, pace = 2, lasts = 30, among = 48},
	"03-speed-60x": {at = 1075, look = "z0", ppm = 17.0, pace = 4, lasts = 30, among = 48},
	"04-speed-fastest": {at = 1075, look = "z0", ppm = 17.0, pace = 7, lasts = 30, among = 48},
	"05-follow-civilian": {at = 190, look = "t0", ppm = 26.0, pace = 4, lasts = 45, follow = 0, who = 3664, portrait = true},
	"06-follow-undead": {at = 456, look = "z0", ppm = 26.0, pace = 4, lasts = 45, follow = 1, portrait = true},
	"07-dense-outbreak": {at = 488, look = "z0", ppm = 16.0, pace = 4, lasts = 45},
	"08-vehicles": {at = 200, look = "t0", ppm = 9.0, pace = 2, lasts = 30, drives = true},
	"09-zoom": {at = 488, look = "z0", ppm = 26.0, pace = 4, lasts = 30, zoom = true, portrait = true},
	"10-day-to-night": {at = 546, look = "shops", ppm = 7.0, pace = 5, lasts = 45, portrait = true},
	"11-late-outbreak": {at = 4214, look = "outskirts", ppm = 14.0, pace = 4, lasts = 45, portrait = true},
	"12-turning": {at = 500, look = "shops", ppm = 7.0, pace = 4, lasts = 30, turning = true},
	"13-speed-300x": {at = 1075, look = "z0", ppm = 17.0, pace = 5, lasts = 30, among = 48},
	# (indoors: a severe outbreak. A family of six flees its house for another down the street)
	"14-follow-indoors": {of = INDOORS, at = 324, look = "t0", ppm = 18.0, pace = 4, lasts = 30, follow = 0, who = 6632, portrait = true},
	"15-county-to-room": {of = INDOORS, at = 330, look = "t0", ppm = 18.0, pace = 2, lasts = 30, zoom = true, follow = 0, who = 6632, portrait = true},
	"16-hospital": {of = ["severe", 7], at = 61, look = "t0", ppm = 13.0, pace = 4, lasts = 45, building = 3207, floor = 0},
	"17-staged-scenes": {of = INDOORS, at = 40, look = "t0", ppm = 13.0, pace = 4, lasts = 600, staged = [0, 6], portrait = true},
	# (what an outbreak leaves behind. One staged street, lost and held; then the hospital of Kerens from
	# one place at five in the afternoon, day after day of two real runs, the hours between left out)
	"18-one-street": {of = INDOORS, at = 40, look = "t0", ppm = 13.0, pace = 4, lasts = 300, staged = [7, 8]},
	"19-hospital-severe": {of = INDOORS, at = 252, look = "t0", ppm = 9.0, pace = 2, lasts = 45, fixed = 3207, close = 15.0, days = DAYS},
	"20-hospital-contained": {of = ["contained", 1], at = 252, look = "t0", ppm = 9.0, pace = 2, lasts = 45, fixed = 3207, close = 15.0, days = DAYS},
	# (the close-range look, docs/phase-3f-close-look.md: each made four times, A to D, and put side by side by
	# film.sh: --treat=A. `pan`: m a second to the right and away; `turns`: quarter turns; `near`: goes there and back)
	"31-look-suburban-street": {of = INDOORS, at = 165, spot = Vector2(15393, 22210), look = "t0", ppm = 14.0, pace = 2, lasts = 20, looks = true, pan = Vector2(-0.5, -0.3)},
	"32-look-walk-and-run": {of = INDOORS, at = 475, look = "t0", ppm = 38.0, pace = 2, lasts = 24, follow = 0, who = 3670, looks = true},
	"33-look-house-interior": {of = INDOORS, at = 214, spot = Vector2(16552, 21458), look = "t0", ppm = 28.0, pace = 2, lasts = 16, building = 3607, floor = 0, looks = true, pan = Vector2(0.3, 0.0)},
	"34-look-hospital": {of = INDOORS, at = 146, spot = Vector2(15870, 21672), aside = Vector2(-1.4, 11), look = "t0", ppm = 17.0, pace = 2, lasts = 24, building = 3207, floor = 0, looks = true},
	"35-look-night-encounter": {of = INDOORS, at = 329, spot = Vector2(15602, 22014), aside = Vector2(-3, 5), look = "t0", ppm = 22.0, pace = 2, lasts = 24, looks = true},
	"36-look-late-street": {of = INDOORS, at = 4214, spot = Vector2(15930, 22060), look = "t0", ppm = 20.0, pace = 2, lasts = 20, looks = true, pan = Vector2(0.8, 0.4)},
	"37-look-close-to-middle": {at = 488, spot = Vector2(15951, 21712), aside = Vector2(-15, -5), look = "t0", ppm = 7.0, pace = 2, lasts = 24, looks = true, near = 46.0},
	"38-look-follow-and-turn": {of = INDOORS, at = 541, look = "t0", ppm = 38.0, pace = 2, lasts = 24, follow = 1, who = 136, looks = true, turns = 4},
	"39-look-power-cut": {of = INDOORS, at = 341, look = "t0", ppm = 26.0, pace = 2, lasts = 24, follow = 0, who = 154, looks = true},
	# stopped in the middle of a stride, and through the looks and back
	"40-look-switched-mid-stride": {of = INDOORS, at = 475, look = "t0", ppm = 38.0, pace = 2, lasts = 14, follow = 0, who = 3670,
		looks = true, begins = "A", switches = [[5.0, "A"], [6.5, "D"], [8.0, "A"], [9.5, ""]]},
	# (fights of a real run, docs/phase-3f-combat.md; sim-host/examples/fights.rs lists them all. `faces`: quarter
	# turns before it begins; `paces`: when it goes on at another pace, s, and which)
	"41-fight-shot-at-night": {of = INDOORS, at = 317, look = "t0", ppm = 30.0, pace = 2, lasts = 24, follow = 0, who = 8718, looks = true, faces = 2},
	"42-fight-shotgun-three-ticks": {of = INDOORS, at = 461, look = "t0", ppm = 30.0, pace = 2, lasts = 90, follow = 0, who = 2323, looks = true},
	"43-fight-rifle-and-machete": {of = INDOORS, at = 434, look = "t0", ppm = 26.0, pace = 2, lasts = 24, follow = 0, who = 5218, looks = true, faces = 2},
	"44-fight-axe-indoors": {of = INDOORS, at = 270, look = "t0", ppm = 30.0, pace = 2, lasts = 28, follow = 0, who = 4933, looks = true},
	"45-fight-crowd-at-night": {of = INDOORS, at = 303, look = "t0", ppm = 30.0, pace = 2, lasts = 28, follow = 0, who = 6962, looks = true},
	"46-fight-lost": {of = INDOORS, at = 392, look = "t0", ppm = 30.0, pace = 2, lasts = 24, follow = 0, who = 3963, looks = true},
	"47-fight-from-a-window": {of = INDOORS, at = 405, look = "t0", ppm = 22.0, pace = 2, lasts = 24, follow = 1, who = 176, looks = true},
	"48-fight-axe-indoors-slowest": {of = INDOORS, at = 270, look = "t0", ppm = 30.0, pace = 1, lasts = 60, follow = 0, who = 4933, looks = true},
	"49-fight-siege-60x": {of = INDOORS, at = 402, look = "t0", ppm = 18.0, pace = 4, lasts = 40, follow = 0, who = 4428, looks = true},
	"50-fight-siege-300x": {of = INDOORS, at = 402, look = "t0", ppm = 18.0, pace = 5, lasts = 24, follow = 0, who = 4428, looks = true},
	"51-fight-shotgun-60x": {of = INDOORS, at = 461, look = "t0", ppm = 30.0, pace = 4, lasts = 24, follow = 0, who = 2323, looks = true},
	"52-fight-shotgun-300x": {of = INDOORS, at = 459, look = "t0", ppm = 30.0, pace = 5, lasts = 12, follow = 0, who = 2323, looks = true},
	"53-fight-shotgun-60x-to-300x": {of = INDOORS, at = 461, look = "t0", ppm = 30.0, pace = 4, lasts = 14, follow = 0, who = 2323, looks = true,
		paces = [[9.0, 5]]},
	# (one of the undead who hears the shots of film 41, 52 m off: it goes there in the next tick, and then for whoever it sees)
	"54-undead-who-heard-the-shots": {of = INDOORS, at = 317, look = "t0", ppm = 24.0, pace = 2, lasts = 74, follow = 1, who = 0, looks = true, faces = 2},
	# (41 and 42 with the pixels an eighth smaller, to be compared with)
	"55-fight-shot-at-night-finer": {of = INDOORS, at = 317, look = "t0", ppm = 30.0, pace = 2, lasts = 24, follow = 0, who = 8718, looks = true, faces = 2, smaller = true},
	"56-fight-shotgun-finer": {of = INDOORS, at = 461, look = "t0", ppm = 30.0, pace = 2, lasts = 24, follow = 0, who = 2323, looks = true, smaller = true},
	# (Phase 3G's benchmark, docs/phase-3g.md: on from the moment before film 41's shot, kept by the engine of that day.
	# The same view; from farther off, with the crowd 30 m away; and the one that film 54 followed)
	"57-benchmark-shot-at-night": {of = INDOORS, at = 317, look = "t0", ppm = 30.0, pace = 2, lasts = 24, follow = 0, who = 8718, looks = true, faces = 2},
	"58-benchmark-the-crowd": {of = INDOORS, at = 317, look = "t0", ppm = 13.0, pace = 2, lasts = 74, follow = 0, who = 8718, looks = true, faces = 2},
	"59-benchmark-who-heard-the-shots": {of = INDOORS, at = 317, look = "t0", ppm = 24.0, pace = 2, lasts = 74, follow = 1, who = 0, looks = true, faces = 2},
	# (chosen from a Severe run with the repairs of the retrospective: three in a house against eight, with a bat, a
	# knife and their hands; three against three in the street, somebody held and pulled free; three in a house
	# against two)
	"60-last-stand": {of = INDOORS, at = 237, look = "t0", ppm = 26.0, pace = 2, lasts = 74, follow = 0, who = 1131, looks = true, faces = 2},
	"62-held-in-the-street": {of = INDOORS, at = 235, look = "t0", ppm = 30.0, pace = 2, lasts = 50, follow = 0, who = 2176, looks = true, faces = 2},
	"63-three-against-two": {of = INDOORS, at = 114, look = "t0", ppm = 30.0, pace = 2, lasts = 60, follow = 0, who = 8375, looks = true, faces = 2},
	# (from moments that were kept too, before the clean-up of the end of Phase 3, so that the same scene can be made
	# before and after a change: somebody by a red car is held and pulled free, twice; and seven leave a house in
	# one tick, seen from where they set out)
	"67-kept-two-rescues": {of = INDOORS, at = 201, look = "t0", ppm = 30.0, follow = 0, who = 1466, pace = 2, lasts = 26, looks = true, faces = 2},
	"68-kept-out-of-the-house": {of = INDOORS, at = 159, house_of = 2332, aside = Vector2(-12.0, 5.0), look = "t0", ppm = 15.0, pace = 2, lasts = 40, looks = true, faces = 2},
	# (on from film 41's moment: shots in several places in one tick; each turns to the one that it goes after)
	"69-benchmark-which-shot": {of = INDOORS, at = 354, look = "t0", ppm = 30.0, follow = 1, who = 104, pace = 2, lasts = 27, looks = true, faces = 2},
	# (one minute a second. The two are of the same moment: whoever hears the shot, 166 m off, and whoever fires it)
	"70-benchmark-turns-after-the-shot": {of = INDOORS, at = 353, look = "t0", ppm = 30.0, follow = 1, who = 61, pace = 4, lasts = 14, looks = true, faces = 2},
	"71-benchmark-the-shot-it-turns-to": {of = INDOORS, at = 353, look = "t0", ppm = 30.0, follow = 0, who = 7689, pace = 4, lasts = 14, looks = true, faces = 2},
	# (a camera on their way: a family of four comes by to a fight out of view, once)
	"66-past-on-their-way": {of = INDOORS, at = 467, spot = Vector2(15166, 22188), look = "t0", ppm = 17.0, pace = 2, lasts = 52, looks = true},
	# (four run for it past six at the door of the house of 60, in the tick after 236; the same at 4 times)
	"64-run-for-it": {of = INDOORS, at = 235, look = "t0", ppm = 24.0, pace = 2, lasts = 74, follow = 0, who = 1130, looks = true, faces = 2},
	# (Phase 4: the last of a family of six, from the hour they leave her behind to the night the others die. Her
	# story is open and tells it as it happens; then the six of them side by side)
	"72-the-last-of-six": {of = ["hard_won", 2], at = 1393, look = "t0", ppm = 9.0, pace = 4, lasts = 62, follow = 0, who = 3401, portrait = true,
			acts = [[3.0, "story"], [44.0, "stop"], [48.0, "family"]], paces = [[26.0, 6]], reads = [51.0, 61.0]},
	# (a fever, a death at home and bites in the family, twice over, beside the ten-year-old who sat with both of
	# them; just before the first gets up the run is saved, closed and opened again)
	"73-who-sat-with-them": {of = ["hard_won", 2], at = 206, look = "t0", ppm = 14.0, pace = 5, lasts = 84, follow = 0, who = 8794, portrait = true,
			acts = [[1.0, "story"], [8.0, "again"], [69.0, "stop"], [70.5, "family"]],
			paces = [[5.0, 6], [8.0, 4], [33.0, 5], [45.0, 4], [65.0, 6]], reads = [73.0, 83.0]},
	# (the camera finds its own way, Phase 4B: `watch` is whose story it begins with, -1 one that it picks)
	"80-watching": {county = "small", of = INDOORS, at = 440, look = "t0", ppm = 14.0, pace = 4, lasts = 240, watch = 3661, portrait = true},
	"80-watching-en": {of = ["severe", 19], at = 490, look = "t0", ppm = 14.0, pace = 4, lasts = 240, watch = 1581, portrait = true},
	# (a family that is apart when the undead get into the house. Preston has ten minutes of it, from tick 200:
	# --at=200 --lasts=600. That takes half an hour to make, so not each time)
	"81-watching-a-family-apart": {county = "small", of = INDOORS, at = 430, look = "t0", ppm = 14.0, pace = 4, lasts = 150, watch = 1829, portrait = true},
	# (three days of an outbreak in the closing report, and then the county played back at its own pace, Phase 4C)
	"82-the-county-played-back": {county = "small", of = INDOORS, at = 864, look = "t0", ppm = 9.0, pace = 2, lasts = 30, portrait = true,
			acts = [[2.0, "report"], [6.0, "playback"]]},
	# (engine 15; 83 and 85 with the undead, special ones and the living lit. Fifty-two people are in Prairie Market
	# as one of the undead gets in, too many to walk behind one of them: they break up into 14 groups. Eleven run for
	# it, each its own way, and three stay inside in fear)
	"83-a-crowd-breaks-up": {county = "small", of = ["severe", 22], more = ["run.origin=closed_doors"], at = 751, spot = Vector2(10709, 12320), look = "t0", ppm = 4.0, pace = 4, lasts = 50, paces = [[5.0, 2], [35.0, 3]], light = "undead+special+living", portrait = true},
	# (thirty-five people in Crossroads Market part, and she leaves with five of them)
	"84-she-goes-with-five": {county = "small", of = ["severe", 46], more = ["run.origin=closed_doors"], at = 772, look = "t0", ppm = 14.0, pace = 4, lasts = 60, watch = 8088, portrait = true},
	# (six of the undead are right there, and he stands still for five minutes, and then runs)
	"85-frozen-in-the-street": {county = "small", of = ["severe", 1], more = ["run.origin=closed_doors"], at = 173, look = "t0", ppm = 12.0, pace = 3, lasts = 55, paces = [[10.0, 2], [40.0, 3]], follow = 0, who = 7045, light = "undead+special+living", portrait = true},
	# (the camera by itself, as of the last assignment of Phase 4. `found`: with somebody it has found, not whom the
	# player chose. A girl was bitten seven hours ago, and her sister does not know; a father has been bitten among his
	# children; one of the undead walks by a store in which a man waits, and nothing comes of it; and a woman is bitten,
	# runs, and is taken in by a stranger)
	"86-the-bitten-sister": {county = "small", of = ["severe", 1], at = 385, look = "t0", ppm = 14.0, pace = 4, lasts = 130, watch = 3482, found = true, portrait = true},
	"87-a-father-is-bitten": {of = ["severe", 19], at = 486, look = "t0", ppm = 14.0, pace = 4, lasts = 185, watch = 6600, found = true, portrait = true},
	"88-nothing-comes-of-it": {of = ["severe", 19], at = 490, look = "t0", ppm = 14.0, pace = 4, lasts = 85, watch = 1581, found = true, portrait = true},
	"89-taken-in": {county = "small", of = ["severe", 52], more = ["run.origin=closed_doors"], at = 330, look = "t0", ppm = 14.0, pace = 4, lasts = 90, watch = 5331, found = true, portrait = true},
	# (Phase 5A, docs/phase-5a.md: with sound. One street from an ordinary evening to weeks later, lost and held, as
	# Phase 4 drew it beside it; a family that
	# leaves its house before dawn, by the camera itself; an ordinary morning in the street, lying; the undead in a crowd; and the four views, one after another)
	"90-one-street": {county = "small", of = INDOORS, at = 20, look = "t0", ppm = 13.0, pace = 4, lasts = 300, staged = [7, 8], portrait = true},
	"91-they-leave-the-house": {county = "small", of = INDOORS, at = 401, look = "t0", ppm = 14.0, pace = 4, lasts = 50, watch = 2052, found = true, portrait = true},
	"93-an-ordinary-morning": {county = "small", of = ["contained", 1], at = 160, spot = Vector2(8760, 6220), look = "t0", ppm = 11.0, pace = 2, lasts = 25, turning = true},
	"94-the-dead-in-the-street": {county = "small", of = INDOORS, at = 300, spot = Vector2(10752, 12225), look = "t0", ppm = 21.0, pace = 2, lasts = 25, pan = Vector2(0.4, 0.2), portrait = true},
	"95-four-views": {county = "small", of = INDOORS, at = 300, look = "t0", ppm = 14.0, pace = 2, lasts = 44, follow = 0, who = 4098, portrait = true,
			acts = [[6.0, "view story"], [13.0, "view watch"], [15.0, "view people"], [22.0, "view map"], [29.0, "view log"], [36.0, "view watch"], [38.0, "view quiet"]]},
	"96-on-her-own": {county = "small", of = ["severe", 3], at = 452, look = "t0", ppm = 14.0, pace = 4, lasts = 74, watch = 9925, found = true, portrait = true},
	# (fights in the look of Phase 5, and somebody's last moments and what he gets up as; sim-host/examples/fights.rs)
	"97-last-moments": {of = INDOORS, at = 222, look = "t0", ppm = 60.0, faces = 2, pace = 2, lasts = 34, follow = 0, who = 6477, portrait = true, soon = true},
	"98-one-against-four": {of = INDOORS, at = 243, look = "t0", ppm = 58.0, pace = 2, lasts = 34, follow = 0, who = 2295, portrait = true, soon = true},
	"99-the-door-is-down": {of = INDOORS, at = 270, look = "t0", ppm = 56.0, pace = 2, lasts = 62, follow = 0, who = 533, portrait = true, soon = true},
	"92-six-in-a-house": {of = INDOORS, at = 285, look = "t0", ppm = 60.0, pace = 2, lasts = 34, follow = 0, who = 1707, portrait = true, soon = true},
	# (Phase 5B, docs/phase-5b.md, in the look of Phase 5: one block at the same hour of an ordinary day, as people flee,
	# empty, taken back and lived in again; a storm over the town; a farm in the morning)
	"25-one-block-over-weeks": {county = "small", of = ["hard_won", 1], at = 170, spot = Vector2(9950, 12000), look = "t0", ppm = 9.0, pace = 3, lasts = 50, days = [1, 3, 6, 12, 22], portrait = true},
	"26-the-storm": {county = "small", of = ["hard_won", 1], at = 1091, spot = Vector2(9950, 12000), look = "t0", ppm = 11.0, pace = 4, lasts = 40, portrait = true},
	"27-a-farm-in-the-morning": {county = "small", of = ["hard_won", 1], at = 122, spot = Vector2(9586, 20186), look = "t0", ppm = 9.0, pace = 5, lasts = 30, portrait = true},
	# (four windows of the fights 92 and 97 to 99 for comparing motion, docs/phase-5c.md: the same frames, with the card
	# hidden; `from`: what is before that second is played and not filmed)
	"21-joan-motion": {of = INDOORS, at = 270, look = "t0", ppm = 56.0, pace = 2, from = 20, lasts = 28, follow = 0, who = 533, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	"22-dorothy-motion": {of = INDOORS, at = 222, look = "t0", ppm = 60.0, faces = 2, pace = 2, from = 16, lasts = 24, follow = 0, who = 6477, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	"23-laurie-motion": {of = INDOORS, at = 243, look = "t0", ppm = 58.0, pace = 2, from = 24, lasts = 28, follow = 0, who = 2295, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	"24-bernie-motion": {of = INDOORS, at = 285, look = "t0", ppm = 60.0, pace = 2, from = 28, lasts = 32, follow = 0, who = 1707, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	# (the blow that breaks the grip is before that window)
	"28-bernie-rescue": {of = INDOORS, at = 285, look = "t0", ppm = 60.0, pace = 2, from = 26, lasts = 32, follow = 0, who = 1707, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	# (a knife frees somebody in the round after she went down, before anything was fed on)
	"29-knife-rescue": {of = INDOORS, at = 434, look = "t0", ppm = 60.0, pace = 2, from = 19, lasts = 33, follow = 0, who = 253, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	# (three moments that the engine kept before every grip was settled in its fight, so that both engines and both
	# pictures go on from the same one: 534 and Joan the tick before film 99 and in it, and Dorothy in film 97)
	"74-grips-269-shooter": {of = INDOORS, at = 269, look = "t0", ppm = 56.0, pace = 2, from = 14, lasts = 29, follow = 0, who = 534, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	"75-grips-270-joan": {of = INDOORS, at = 270, look = "t0", ppm = 56.0, pace = 2, from = 14, lasts = 29, follow = 0, who = 533, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	"76-grips-221-dorothy": {of = INDOORS, at = 221, look = "t0", ppm = 60.0, faces = 2, pace = 2, from = 14, lasts = 57, follow = 0, who = 6477, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	# (two things that the picture left out until Astra's second review: somebody held who struggles in vain late in a
	# crowded fight, and the first shot of a fight that misses one of the undead that comes late to it. Since the third
	# from 8 s earlier and to the end of the tick, to see how the undead come; and 79, where nothing is in their way)
	"77-crowd-struggle": {of = INDOORS, at = 303, look = "t0", ppm = 56.0, faces = 2, pace = 2, from = 12, lasts = 30, follow = 0, who = 7160, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	"78-late-first-miss": {of = ["severe", 22], at = 404, look = "t0", ppm = 56.0, faces = 3, pace = 2, from = 10, lasts = 29, follow = 0, who = 4496, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	"79-clear-approach": {of = INDOORS, at = 179, look = "t0", ppm = 56.0, pace = 2, from = 10, lasts = 29, follow = 0, who = 7197, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	# (and the same kind of fight in the open: a family of five, one of them with a gun, and four of the undead)
	"30-shoved-off-outdoors": {of = INDOORS, at = 206, look = "t0", ppm = 56.0, pace = 2, from = 10, lasts = 29, follow = 0, who = 1590, portrait = true, soon = true, acts = [[0.0, "view quiet"]]},
	"65-run-for-it-slowly": {of = INDOORS, at = 235, look = "t0", ppm = 24.0, pace = 1, lasts = 220, follow = 0, who = 1130, looks = true, faces = 2},
}

var _dir := ""
var _label := Label.new()
var _on := false
var _due := 0.0
var _goal := 0
var _rate := 0.0
## The vehicle that is followed, where it was, for how many frames it stood, and where all stood.
var _car := -1
var _car_at := Vector2.INF
var _still := 0
var _car_tick := -1
var _parked := {}
## Which of the film's days is shown.
var _day := 0
## Seconds that the label still tells of a cut to another vehicle, or of what else was cut.
var _cut := 0.0
var _cut_to := "another vehicle from here"


## (all are of East Navarro but those that say otherwise)
func _county(film: String) -> String:
	return FILMS[film].get("county", "navarro_east")


func run() -> void:
	_dir = Main.arg("film")
	DirAccess.make_dir_recursive_absolute(_dir)
	process_priority = -10 # (before the app: it finds the tick there when its time has come)
	await frames(3)
	var n := Main.arg("name")
	# (those before Phase 5 are as they were made then)
	(main as TownMain).era(Main.arg("era", "5" if n.begins_with("9") or n.contains("-grips-") or n.left(2) in ["21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "77", "78", "79"] else "4") == "5")
	var of: Array = FILMS[n].get("of", ["catastrophic", 7587])
	var started: bool
	if Main.arg("run") != "": # (a moment that was kept: see film.sh)
		main.open(Main.arg("run"), -1)
		started = await until(func() -> bool: return main.world != null and main.sim.tick() >= 0)
	else:
		started = await begin(_county(n), of[0], of[1], PackedStringArray(FILMS[n].get("more", [])))
	if not started:
		printerr("FILM it did not start: ", main.status)
		main.quit(1)
		return
	var layer := CanvasLayer.new()
	layer.layer = 90
	add_child(layer)
	_label.add_theme_font_override("font", load(TownHud.BOLD))
	_label.add_theme_font_size_override("font_size", 15)
	var glass := Look.box(Color(0.03, 0.035, 0.045, 0.6), 6, 6)
	_label.add_theme_stylebox_override("normal", glass)
	layer.add_child(_label)
	# (one to a run of the app: a county does not go back to the moment another film began with)
	await _film(n, FILMS[n])
	main.quit()


func _process(delta: float) -> void:
	if not _on:
		return
	_say.call_deferred()
	if (main as TownMain).director.on and _rate != _rate_of(main.speed):
		# (the camera took another pace)
		_rate = _rate_of(main.speed)
		_play()
	_due += delta * _rate
	if _due >= 1.0:
		_goal += int(_due)
		_due -= int(_due)
		main.sim.until(_goal)
		# (what the engine has done; the app takes it up later in this frame)
		while JSON.parse_string(main.sim.status()).tick < _goal:
			OS.delay_usec(200)


## The clock and the pace, once the app has taken up this frame's ticks.
func _say() -> void:
	_label.text = "%s   %s   offline render, true timing" % [Hud.clock(main.minute()), _pace_text(main.speed)]
	if not (main as TownMain)._staged.is_empty():
		_label.text = "staged example, not a run   offline render, true timing"
	if (main as TownMain).director.on: # (the clock is in the picture)
		_label.text = _pace_text(main.speed)
	if _cut > 0.0:
		# (upright there is no room for more)
		var upright := get_viewport().get_visible_rect().size.x < 656
		_label.text = ("" if upright else _label.text + "   ") + "CUT: " + _cut_to
	if not main.hud.visible:
		_label.text = "%s   %s" % [Town.TREATMENTS[Town.treatment], Hud.clock(main.minute())]
	_label.visible = not (main.hud is EraHud and (main.hud as EraHud).seen() != "watch") # (it would lie on what is read)
	_label.reset_size()
	var wide := get_viewport().get_visible_rect().size.x
	_label.position = Vector2((wide - _label.size.x) / 2, 8 if wide > 656 and not Look.era or not main.hud.visible else 62)
	if (main as TownMain).director.on:
		_label.position = Vector2(wide - _label.size.x - 10, 62 if Look.era and wide < 656 else 14)


func _film(name_: String, f: Dictionary) -> void:
	var portrait: bool = f.get("portrait", false)
	if f.has("light"):
		Town.made_out = Array(f.light.split("+"))
	get_window().size = Vector2i(1080, 1920) if portrait else Vector2i(1920, 1080)
	get_window().content_scale_factor = 2.625 if portrait else 1.6
	if f.get("looks", false):
		# (a quarter of the picture, each of its pixels one of a phone's)
		get_window().size = Vector2i(960, 960)
		get_window().content_scale_factor = 2.625
		main.hud.visible = false
		Town.smaller = f.get("smaller", false)
		(main as TownMain).treat(maxi(0, Town.TREATMENTS.find(f.get("begins", Main.arg("treat", "D")))))
	main.follow(false)
	main.hud.back()
	main.playing = false
	await play_to(maxi(int(Main.arg("at", str(f.at))), main.sim.tick()))
	var rig := main.rig as TownRig
	var place: Vector2
	var who := -1
	if f.has("faces"):
		rig.turn(f.faces, true)
	if f.look.begins_with("t"):
		place = main.world.towns[0].at
	elif f.look == "shops": # (the pharmacy in Kerens and its neighbors, from the front)
		place = main._where(3, main.sim.stage_buildings(6)[0])
		rig.turn(2, true)
	elif f.look == "street":
		place = _street()
	elif f.look == "outskirts":
		place = _street(1500.0)
	else:
		place = _thick(_outside(0 if f.look[0] == "p" else 1).values())
	if f.has("spot"):
		var aside: Vector2 = f.get("aside", Vector2.ZERO)
		place = f.spot * Vector2(1, -1) + rig.right() * aside.x + rig.away() * aside.y
	rig.go(place, f.ppm, true)
	main.set_speed(f.pace)
	_rate = _rate_of(f.pace)
	_goal = int(main.sim.tick())
	_due = 0.0
	(main.world as Town).time += 5.0
	await _there()
	if f.has("follow"):
		_play()
		who = f.who if f.has("who") else await _walker(f.follow)
		main.show_one(f.follow, who)
		rig.go(main._where(f.follow, who), f.ppm, true)
	var house: int = f.get("building", main.sim.stage_about(0, f.house_of) if f.has("house_of") else -1)
	if house >= 0:
		main.show_one(3, house)
		(main as TownMain)._floor = f.get("floor", 0)
		rig.go(main._where(3, house), f.ppm, true)
		await until(func() -> bool:
			main._stale = true
			return not (main.world as Town).is_opening(), 60.0)
		if f.has("spot"):
			rig.go(place, f.ppm, true)
		elif f.has("aside"):
			rig.go(rig.position + rig.right() * f.aside.x + rig.away() * f.aside.y, f.ppm, true)
	if f.has("fixed"):
		# (the lot and the street before it, not its roof)
		rig.go(main._where(3, f.fixed), f.ppm, true)
		await frames(3)
		rig.go(rig.at_pixel(get_viewport().get_visible_rect().size * Vector2(0.72, 0.33)), f.close, true)
		await _there()
	if f.has("among"):
		who = f.among
		main.sim.stage_choose(1, who)
		rig.follow = func() -> Vector2: return main._where(1, who)
		rig.position = main._where(1, who)
	if f.get("drives", false):
		while not _ride():
			await play_to(main.sim.tick() + 1)
		_goal = main.sim.tick()
		_play()
		await frames(3)
		rig.position = main._where(2, _car)
	else:
		await frames(20)
	await _there()
	if f.has("staged"):
		(main as TownMain).play_scene(f.staged[0])
		_say()
	elif not _on:
		_play()
	if f.has("among"):
		_due = maxf(1.0 - 3.0 * _rate, 0.0)
	elif f.get("looks", false) or f.has("light") or f.get("soon", false):
		_due = maxf(1.0 - _rate, 0.0) # (they set out at once)
	if f.has("watch"):
		(main as TownMain).watch_from(int(Main.arg("watch", str(f.watch))), Main.arg("found", "1" if f.get("found", false) else "0") == "1") # (found: as one that it found itself)
		_due = maxf(1.0 - _rate, 0.0) # (as in the app, where the first step is made at once)
		_play()
	# (--every=10: a tenth of the frames, for a first look; what is between is not drawn)
	var every := maxi(int(Main.arg("every", "1")), 1)
	var size := get_window().size
	var out := _dir.path_join(name_ + ".mp4")
	var pipe := OS.execute_with_pipe("ffmpeg", ["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24",
			"-s", "%dx%d" % [size.x, size.y], "-r", str(float(FPS) / every), "-i", "-", "-c:v", "libx264", "-preset", "fast", "-crf", "21",
			"-pix_fmt", "yuv420p", "-movflags", "+faststart", out])
	var seconds: float = float(Main.arg("lasts", str(f.lasts))) * (0.2 if Main.arg("short") != "" else 1.0)
	var told := {file = name_ + ".mp4", county = "Little Tallis" if _county(name_) == "small" else "East Navarro", scenario = "", seed = 0,
			first_tick = main.sim.tick(), playback = main.speeds[f.pace][1], ticks_per_second = _rate,
			simulated_seconds_per_second = _rate * 300.0, seconds = seconds, frames_per_second = FPS,
			size = "%dx%d" % [size.x, size.y], place = [place.x, -place.y], pixels_per_meter = f.ppm,
			follows = who, commit = OS.get_environment("FILM_COMMIT"),
			made = "Rendered offline: every frame is 1/30 s of play after the last, however long it took to draw. "
				+ "Timing and movement are the app's; no frame is interpolated; this is not a measure of speed."}
	var of: Array = f.get("of", ["catastrophic", 7587])
	told.scenario = of[0]
	told.seed = of[1]
	if f.has("from"):
		told.filmed_from = f.from
	if f.has("staged"):
		told.staged = "Made-up scenes in buildings of this county; nothing in them happened in the run."
	# (where in what Godot writes itself, sound and all, this begins: film.sh takes the sound from there)
	told.sound_from = float(Engine.get_process_frames()) / FPS
	var began := Time.get_ticks_msec()
	# (what is to be read under the picture, and when: second of the film, tick of the run)
	var read: Array = []
	var at := [0]
	(main as TownMain).director.said.connect(func(head: String, why: String, _k: String) -> void:
		if head != "":
			read.append([snappedf(float(at[0]) / FPS, 0.1), main.seen_tick(), head, why]))
	var most := 0
	for n in int(seconds * FPS):
		at[0] = n
		var t := n / (seconds * FPS)
		if f.get("zoom", false):
			# from the street to the whole county and back
			var far: float = log(main.rig.widest())
			rig.go(main._where(f.follow, who) if who >= 0 else rig.position, exp(lerpf(log(f.ppm), far, smoothstep(0.05, 0.95, 1.0 - absf(1.0 - 2.0 * t)))), true)
		if f.has("pan"):
			rig.position += (rig.right() * f.pan.x + rig.away() * f.pan.y) / FPS
		if f.has("near"):
			rig.go(rig.position, exp(lerpf(log(f.ppm), log(f.near), smoothstep(0.08, 0.92, 1.0 - absf(1.0 - 2.0 * t)))), true)
		if f.has("turns") and n % (int(seconds * FPS) / int(f.turns)) == 45:
			rig.turn()
		_cut -= 1.0 / FPS
		for s: Array in f.get("switches", []):
			if n == int(s[0] * FPS):
				# (all stands still from the first of them to the last)
				if s[1] == "":
					_play()
				else:
					_on = false
					main.set_playing(false)
					(main as TownMain).treat(Town.TREATMENTS.find(s[1]))
					main.show_one(f.follow, who)
					_say()
					await _there()
				told.switches = told.get("switches", []) + [s]
		for s: Array in f.get("acts", []):
			if n == int(s[0] * FPS):
				await _act(s[1])
		if f.has("reads"): # (the page is read from its top to its end)
			var bar := (main.hud as TownHud).page._scroll.get_v_scroll_bar()
			bar.value = (bar.max_value - bar.page) * smoothstep(f.reads[0], f.reads[1], float(n) / FPS)
		for s: Array in f.get("paces", []):
			if n == int(s[0] * FPS):
				main.set_speed(s[1])
				_rate = _rate_of(s[1])
				_play()
				told.paces = told.get("paces", []) + [[s[0], main.speeds[s[1]][1]]]
		if f.has("days") and n > 0 and n % int(seconds * FPS / f.days.size()) == 0 and _day + 1 < f.days.size():
			# on to the same hour of another day; nothing of the days between is filmed
			_day += 1
			_on = false
			await play_to(f.at + 288 * (int(f.days[_day]) - 1))
			_goal = int(main.sim.tick())
			_due = 0.0
			await _there()
			_play()
			told.cuts = told.get("cuts", []) + [snappedf(float(n) / FPS, 0.1)]
		if f.has("days"): # (that it is over is not what this one shows)
			(main.hud as TownHud)._over.visible = false
		if f.get("drives", false) and _ride():
			_cut = 2.5
			told.cuts = told.get("cuts", []) + [snappedf(float(n) / FPS, 0.1)]
			rig.position = main._where(2, _car)
		if f.has("staged") and not _next_scene(f.staged[1]):
			seconds = float(n) / FPS
			told.seconds = snappedf(seconds, 0.1)
			told.scenes = main.sim.stage_scenes().slice(f.staged[0], f.staged[1] + 1)
			break
		if f.get("turning", false) and n % (int(seconds * FPS) / 8) == 12:
			rig.turn()
		var filmed: bool = n % every == 0 and n >= int(f.get("from", 0) * FPS)
		RenderingServer.render_loop_enabled = filmed
		if not filmed:
			await get_tree().process_frame
			continue
		await RenderingServer.frame_post_draw
		var img := get_viewport().get_texture().get_image()
		img.convert(Image.FORMAT_RGB8)
		pipe.stdio.store_buffer(img.get_data())
		most = maxi(most, (main.world as Town).counts[0] + (main.world as Town).counts[1])
		await get_tree().process_frame
	RenderingServer.render_loop_enabled = true
	pipe.stdio.close()
	var cut: bool = f.has("staged") and Main.arg("short") == "" and _next_scene(f.staged[1])
	await until(func() -> bool: return not OS.is_process_running(pipe.pid), 120.0)
	_on = false
	main.playing = false
	if cut:
		printerr("FILM ", name_, " was cut short in scene ", (main as TownMain)._scene + 1)
		await until(func() -> bool: return not OS.is_process_running(pipe.pid), 120.0)
		return # (no manifest: film.sh fails)
	told.last_tick = main.sim.tick()
	if f.has("watch"):
		told.cuts = (main as TownMain).director.log
		told.read = read
	if (main.hud as TownHud).playback.visible:
		told.playback = _label.text.get_slice("   ", 0)
		told.ticks_per_second = 0.0
		told.simulated_seconds_per_second = 0.0
	told.most_figures_in_view = most
	told.offline_milliseconds_a_frame = snappedf(float(Time.get_ticks_msec() - began) / (seconds * FPS), 0.1)
	var j := FileAccess.open(_dir.path_join(name_ + ".json"), FileAccess.WRITE)
	j.store_string(JSON.stringify(told, "  ", false))
	print("FILM ", name_, " ", told.first_tick, " to ", told.last_tick, ", ", told.offline_milliseconds_a_frame, " ms a frame")


## What a hand would do: the sheet drawn up, everything stopped, a page opened.
func _act(what: String) -> void:
	var h := main.hud as TownHud
	var c := h.card as TownCard
	if what == "stop":
		_on = false
		main.set_playing(false)
	elif what == "story":
		c.pull(1)
	elif what.begins_with("view ") and h is EraHud:
		if what == "view story":
			c.pull(2)
		elif what == "view quiet":
			(h as EraHud).quiet(true)
		else:
			(h as EraHud).view(what.trim_prefix("view "))
	elif what == "again":
		await _again()
	elif what == "report":
		_on = false
		(main as TownMain).open_report()
		await until(func() -> bool: return not h.report.told.is_empty(), 60.0)
		_label.visible = false
	elif what == "playback":
		h.report.playback_wanted.emit(h.report.told.turns, true)
		await until(func() -> bool: return not h.playback.told.is_empty(), 60.0)
		var p := h.playback
		_label.text = "played back at 1\u00d7: %.1f h a second   offline render, true timing" % ((p.told.to - p.told.from) * p.told.tick_min / 60.0 / p.lasts())
		_label.reset_size()
		_label.position.x = (get_viewport().get_visible_rect().size.x - _label.size.x) / 2
		_label.visible = true
	else:
		c.page_wanted.emit(what)
		await until(func() -> bool: return not h.page.told.is_empty() and h.page._asked < 0, 30.0)
		_label.visible = not h.page.visible


## The run is saved, closed and opened again, and whoever was followed is followed on.
func _again() -> void:
	var who := (main.hud as TownHud).card.id
	var kind := (main.hud as TownHud).card.kind
	var ppm: float = main.rig.ppm()
	var tick: int = main.sim.tick()
	_on = false
	main.set_playing(false)
	main.open(main.run_dir, -1)
	if not await until(func() -> bool: return main.world != null and main.sim.tick() == tick, 60.0):
		printerr("FILM the run did not come back at tick ", tick)
	main.show_one(kind, who)
	main.rig.go(main._where(kind, who), ppm, true)
	(main.world as Town).time += 5.0
	await frames(20)
	await _there()
	((main.hud as TownHud).card as TownCard).pull(1)
	_goal = tick
	_cut_to = "saved, closed and opened again"
	_cut = 4.0


## Scene after scene up to the `last`, each held for a while at its end; false after the last.
func _next_scene(last: int) -> bool:
	var m := main as TownMain
	if m._staged.is_empty() or (m._staged.step + 1 >= m._staged.steps and m._next < -0.5):
		if m._scene >= last:
			return false
		m.play_scene(m._scene + 1)
	return true


func _pace_text(k: int) -> String:
	return main.speeds[k][1] if main.speeds[k][0] > 0.0 else "Fastest (%d ticks/s, as on a Pixel 7a)" % FASTEST


func _rate_of(k: int) -> float:
	return main.speeds[k][0] if main.speeds[k][0] > 0.0 else FASTEST


## As when Play is pressed, but the ticks come by the film's clock.
func _play() -> void:
	main.set_playing(true)
	main._wait = -1.0
	main._between = 1.0 / _rate
	_on = true


func _there() -> void:
	await until(func() -> bool:
		main._stale = true
		return (main.world as Town).settled(), 60.0)


## The living or the undead who are out of doors, and where. (The dead who got up are found as both.)
func _outside(kind: int) -> Dictionary:
	var risen := {}
	if kind == 0:
		for at: Vector2 in _outside(1).values():
			risen[at] = true
	var out := {}
	for id in 12000:
		var p := main.sim.stage_place(kind, id)
		if is_finite(p.x) and p.w == -1.0 and not risen.has(Vector2(p.x, p.z)):
			out[id] = Vector2(p.x, p.z)
	return out


## Where the most of them are within 25 m.
func _thick(all: Array) -> Vector2:
	var best := main.world.towns[0].at as Vector2
	var most := 0
	for a: Vector2 in all:
		var n := 0
		for b: Vector2 in all:
			n += int(a.distance_squared_to(b) < 625.0)
		if n > most:
			most = n
			best = a
	print("FILM ", most, " together at ", best, " of ", all.size())
	return best


## The same, of all who are in the streets of a town, or `near` m from its middle.
func _street(near := 260.0) -> Vector2:
	var in_town := func(at: Vector2) -> bool:
		return main.world.towns.any(func(t: Dictionary) -> bool: return t.at.distance_to(at) < near)
	return _thick((_outside(0).values() + _outside(1).values()).filter(in_town))


## Somebody out of doors who is on the way somewhere: of those that walk now, who goes farthest.
func _walker(kind: int) -> int:
	var was := {}
	for n in 40:
		var now := _outside(kind)
		var best := -1
		var most := 0.25
		for id: int in now:
			var far: float = now[id].distance_to(was.get(id, now[id]))
			if far > most and far < 20.0:
				most = far
				best = id
		if best >= 0:
			return best
		was = now
		await frames(30)
	return was.keys()[0] if not was.is_empty() else 0


## Goes along with a vehicle on its way: when it has come to stand, with the next that sets out some
## way off in the tick that comes. Whether there is a new one.
func _ride() -> bool:
	var at: Vector2 = main._where(2, _car) if _car >= 0 else Vector2.INF
	_still = _still + 1 if at.distance_to(_car_at) < 0.02 else 0
	_car_at = at
	if _car >= 0 and _still < 45 or main.sim.tick() == _car_tick:
		return false
	_car_tick = main.sim.tick()
	var best := -1
	for id in 12000:
		var p: Vector2 = main._where(2, id)
		if not p.is_finite():
			continue
		var far: float = p.distance_to(_parked.get(id, p))
		if best < 0 and far > 500.0 and far < 2500.0 and id != _car:
			best = id
		_parked[id] = p
	if best < 0:
		return false
	_car = best
	_still = 0
	main.sim.stage_choose(2, best)
	main.rig.follow = func() -> Vector2: return main._where(2, best)
	return true
