class_name Director
extends Node
## The camera that finds its own way (Phase 4B), when one asks for it: it keeps to the people of one
## story, goes to one of them when something has happened to them or one of the undead has come near,
## and says under the picture what it was. It knows what the story sheet knows, as of the moment that
## is seen, and nothing of what comes next. It asks the engine; it never tells it anything, but how
## fast to go on, and that a player does with the same buttons.
##
## Whoever the player has chosen it stays with, and leaves only for those they belong to, and comes back
## (`chosen`). Left to itself it looks for what is unfolding at that moment, stays until it is over or
## until nothing more comes of it, and goes on to something of another kind.

## Somebody else is in the picture, or how they all are is known anew.
signal cast(people: Array, who: int)
## What is to be read under the picture: the words, the reason, who does not know. Empty: nothing.
signal said(head: String, why: String, know: String)
## The picture goes dark, 0 to 1, for a cut.
signal dark(much: float)

## So long somebody stays in the picture at the least, s, and when there is no hurry.
const STAYS := 9.0
const LINGERS := 34.0
## After a death it looks on for so long.
const MOURNS := 11.0
## Nearer than this it goes over to them, farther off it cuts, m.
const BESIDE := 45.0
## So long, s, danger that stays as it is holds the slow pace, and so long it holds the camera. What only
## sums up what has been seen does not begin that anew, nor does looking away for a moment.
const TELLS := 35.0
const HOLDS := 90.0
## The same for who is behind walls that hold, with none of the undead inside: that can go on for days.
const HOLDS_INSIDE := 40.0
const TELLS_INSIDE := 12.0
## What happened so many ticks ago or more is told, but it is not new.
const OLD := 3
const CUT := 0.45
## What is said of somebody waits so long for them to be in the picture, s.
const WAITS := 40.0
## One of the undead so near is danger to whoever is in the picture, and to somebody else, m.
const NEAR := 30.0
const UPON := 14.0
## The paces it takes (TownMain.PACES): in danger, else, when nothing has happened for a while, and when
## nothing has for so long that hours may pass in a few seconds.
const TENSE := 2
const PLAIN := 4
const QUIET := 5
const HOURS := 6
## After so long without anything it goes on to other people, s; so much longer it stays where one of the undead is
## near, and with somebody who is bitten and knows it.
const ENOUGH := 40.0
const BESET := 25.0
const VIGIL := 200.0
## With one of the bitten whom it found itself, and of whom nothing more is heard, s.
const WAKE := 80.0
## After so long without anything it says what they are doing there, s.
const EXPLAINS := 16.0
## Bitten so lately, ticks, or with the fever: that is seen minute by minute.
const FRESH := 12
## So long it looks on where somebody has died, and at who is left there, s.
const MOURNED := 15.0
## Danger that nothing has come of is not gone back to for so long, s.
const AGAIN := 60.0
## The player's own choice is gone back to after so long with somebody else, s.
const RETURNS := 18.0
## Pixels to the meter: with somebody, in danger, and to begin with or when all is quiet.
const WITH := 21.0
const TIGHT := 28.0
const WIDE := 12.0
## So wide at the most, pixels to the meter, for those of theirs who are about while one of the undead is upon them.
const STILL_TIGHT := 16.0
## So much of the picture, across and up, may be taken by those who belong in it: the rest is faces and words.
const ROOM := Vector2(0.76, 0.6)
## When it could come nearer again, it stays as it is for so long: what came of it is seen in the same picture, s.
const AFTER := 4.0
## Somebody was left behind, or stayed: it looks on for so long, and so long after a fight, s.
const PARTS := 6.0
## So long without danger, s, before it goes any faster than usual.
const SAFE := 15.0
## A story of the last day may still come in late (somebody hears of it, or it takes a while to be one).
const BACK := 36

## From this weight on it is a turn in the story of theirs, and is read to the end before it goes on to anybody.
const TURN := 5
## What makes it go to somebody else, and how much; what is not here is only told of those one sees.
## That somebody is found, got loose or got away counts for as much as that somebody is lost.
const WEIGHT := {"death": 9, "loss": 4, "bitten": 8, "undead": 3, "rescue": 7, "fell": 5, "reunited": 9, "met": 7, "parted": 6, "news": 6, "gone": 7,
		"bite": 5, "turn": 3, "refuge": 6, "run": 5, "fight": 6, "leave": 4, "move": 4, "evacuate": 4, "reach": 3, "door": 5, "aware": 3, "hide": 3, "group": 3, "breaks": 4}

## The ways it can go, for the settings: what each is called there and what it does. The first is the usual one.
const WAYS := {
	"fresh": ["Slow for new danger, then faster", "The clock slows when danger is new. While nothing changes it speeds up again, and a line that only sums up does not slow it."],
	"filmed": ["Slow for all that is told", "Every line about somebody in danger slows the clock again, so the camera can stay with one house for minutes."],
	"few": ["Fewer words", "Like the one above, but it says only who it is, bites, deaths and people finding each other."],
	"calm": ["Calmer, fewer cuts", "It stays at least twice as long with each person and leaves smaller events to their sheet."],
}
## Where the player's choice is kept: it is the app's and no run's.
const SETTINGS := "user://settings.json"
## In the calm way it stays so many times as long, and of what weighs less nothing is told.
const CALM := 2.0
const SMALL := 6
## All that is told with fewer words.
const FEW: Array[String] = ["bitten", "death", "loss", "reunited", "met", "rescue"]

static var way := "fresh"

var main: TownMain
var on := false
## Whose story it is, and who is in the picture.
var lead := -1
var who := -1
var people: Array = []
## It is with whom the player chose, and not with a story that it found.
var chosen := false
## The player took another pace: it is left at that.
var own_pace := false
## Nothing has been said since one asked for it.
var _begins := false
## What it did and why, for the checks and the films: [tick, who, why], and what it said: [tick, "says", the words].
var log: Array = []

## What it has come for, if it found it itself, and of which kinds and how they stood the last ones were.
var _going := {}
var _kinds: Array = []
var _tones: Array = []
## Whether it has been said what the one in the picture is doing there, and what the engine says of that.
var _explained := false
var _still := {}
var _said_of := -1
## Since when the one in the picture is no more, s; and how long nothing at all has come, whatever is near.
var _gone_for := 0.0
var _looked := {}
var _idle := 0.0

var _asked := -1
var _asked_what := ""
var _asked_at := 0
var _told_to := -1
## As of when it last heard how they all are.
var heard_to := -1
var _began := 0
## The tick of the latest thing that has been read.
var _newest := -1
var _known := {}
var _pending: Array = []
## What is still to be read, each with whom it is about, and the one that is being read.
var _lines: Array = []
var _line := {}
var _since := 0.0
var _quiet := 0.0
var _calm := 0.0
var _same := 0.0
## How long each had been in danger that stayed as it was when the picture left them, and when that was, s.
var _left := {}
var _clock := 0.0
var _hold := 0.0
var _reads := 0.0
var _look := 0.0
var _seen_last := {}
var _told := {}
var _fade := 0.0
var _then := Callable()
var _off := Vector2.ZERO
var _last := Vector2.INF
var _over := false
var _again := 0.0
## The middle of all who belong in the picture, from whoever it is with, where it is going to be and where it is
## now, and how near one may be to see them all, pixels to the meter.
var _mid := Vector2.ZERO
var _mid_now := Vector2.ZERO
var _fits_at := INF
## How long it could have come nearer, s, and how long the one in the picture has been out of a fight.
var _could := 0.0
var _fought := INF


## What the player chose for the app as a whole, whatever is played.
static func settings() -> Dictionary:
	var was: Variant = JSON.parse_string(FileAccess.get_file_as_string(SETTINGS)) if FileAccess.file_exists(SETTINGS) else null
	return was if was is Dictionary else {}


static func keep_setting(name_: String, value: Variant) -> void:
	var all := settings()
	all[name_] = value
	var f := FileAccess.open(SETTINGS, FileAccess.WRITE)
	if f != null:
		f.store_string(JSON.stringify(all))


static func read_way() -> void:
	var kept := str(settings().get("camera", ""))
	way = kept if WAYS.has(kept) else "fresh"


static func choose_way(to: String) -> void:
	way = to
	keep_setting("camera", way)


## So many times as long as usual it stays with somebody.
func _slower() -> float:
	return CALM if way == "calm" else 1.0


## Begins with the story of `p`, or with one that it finds (-1). `found`: with `p`, but as one that it found.
func start(p := -1, found := false) -> void:
	stop()
	on = true
	chosen = p >= 0 and not found
	_going = {}
	_kinds = []
	_tones = []
	own_pace = false
	_begins = true
	# (whoever was in the picture the last time is not in this one)
	who = -1
	heard_to = -1
	people = []
	log = []
	_told = {}
	_fade = 0.0
	if p >= 0:
		_keep_to(p)
	else:
		_find()
	if not main.playing:
		main.set_playing(true)


func stop() -> void:
	if not on:
		return
	on = false
	_asked = -1
	_then = Callable()
	_say_nothing()
	dark.emit(0.0)


func _find() -> void:
	lead = -1
	chosen = false
	_going = {}
	_ask("unfolding", {"do": "unfolding", "tick": main.seen_tick()})


func _ask(what: String, q: Dictionary) -> void:
	_asked_what = what
	_asked_at = Time.get_ticks_msec()
	_asked = main.sim.ask(JSON.stringify(q))


## To the people of another story.
func _keep_to(p: int, going := {}) -> void:
	lead = p
	_going = going
	_told[p] = true
	people = []
	_known = {}
	_pending = []
	_lines = []
	_seen_last = {}
	_over = false
	_quiet = 0.0
	_idle = 0.0
	_left = {}
	_told_to = -1
	heard_to = -1
	_began = main.seen_tick()
	_newest = -1
	_go(p, "a story" if _going.is_empty() else "a story: %s" % _going.kind, true)
	_hear()


func _hear() -> void:
	_told_to = main.seen_tick()
	var q := {"do": "watch", "id": lead, "from": maxi(_told_to - BACK, 0), "tick": _told_to}
	if _idle > EXPLAINS * 0.6 and not _explained:
		q.still = who
	_ask("watch", q)


## Up to when one has seen how it is with whoever is in the picture, or -1: until the picture is with those of
## a new story, what has been heard of them is nothing about the one it is still with.
func seen_to() -> int:
	return heard_to if not _row(who).is_empty() else -1


## Whom it is with: until the first picture is there, whom it is on the way to.
func with() -> int:
	return who if who >= 0 else lead


## Whether the answer was for it.
func take(number: int, json: String) -> bool:
	if number != _asked:
		return false
	_asked = -1
	_again = maxf(0.0, (Time.get_ticks_msec() - _asked_at) / 1000.0 * 3.0)
	var a: Variant = JSON.parse_string(json)
	if not on or not a is Dictionary or a.has("error"):
		return true
	if _asked_what == "unfolding":
		_choose_going(a.get("all", []))
	elif _asked_what == "discover":
		_choose(a.get("all", []))
	elif _asked_what == "anyone":
		_keep_to(int(a.id))
	elif int(a.get("id", -1)) == lead:
		_heard(a)
	return true


## Of what is unfolding: what has not been told yet, and rather something of another kind than the last, and one that
## stands otherwise. Where nothing is, one looks for a family by how they are.
func _choose_going(all: Array) -> void:
	var best := {}
	var most := -INF
	# (to begin with it is as likely somebody who has come through as somebody in danger: the most pressing of each)
	var tones := {}
	for x: Dictionary in all:
		tones[x.tone] = true
	var begin: Variant = tones.keys().pick_random() if _tones.is_empty() and not tones.is_empty() else null
	for k in all.size():
		var x: Dictionary = all[k]
		if _told.has(int(x.id)) or not main._where(0, int(x.id)).is_finite():
			continue
		var much := float(x.much) - 2.0 * k
		if x.tone == begin:
			much += 100.0
		if x.kind in _kinds:
			much -= 40.0
		if not _tones.is_empty() and x.tone == _tones[-1]:
			much -= 25.0
		# (and in the long run as often one that has come through, or of whom one does not know yet, as one in danger)
		much -= 15.0 * _tones.count(x.tone)
		if much > most:
			best = x
			most = much
	if best.is_empty():
		_ask("discover", {"do": "discover", "tick": main.seen_tick()})
		return
	_kinds = (_kinds + [best.kind]).slice(-3)
	_tones = (_tones + [best.tone]).slice(-9)
	_keep_to(int(best.id), best)


## A story that has not been told yet; those in the thick of it before those who have an ordinary day.
func _choose(all: Array) -> void:
	var left := all.filter(func(p: Dictionary) -> bool: return not _told.has(int(p.id)) and p.kind != "away")
	var from: Array = []
	for of: Array in [["apart", "last", "found", "strangers"], ["whole"], ["ordinary"]]:
		if from.is_empty():
			from = left.filter(func(p: Dictionary) -> bool: return p.kind in of)
	if from.is_empty():
		_ask("anyone", {"do": "anyone", "n": randi() % 1000000, "tick": main.seen_tick()})
	else:
		_keep_to(int(from.pick_random().id))


func _heard(a: Dictionary) -> void:
	var first := people.is_empty()
	heard_to = int(a.tick)
	people = a.people
	cast.emit(people, who)
	if a.get("still") is Dictionary:
		_still = a.still
	for b: Dictionary in a.beats:
		if _known.has(b.key):
			continue
		_known[b.key] = true
		# (what was before it began is known to whoever reads the sheet; here it is not news)
		if b.tick < _began and (first or b.kind not in ["death", "loss", "bitten"]):
			continue
		if b.kind == "learns":
			continue # (what somebody has come to understand is in their story, and nothing to look at)
		# (what those go through whom they have only fallen in with is no turn in this story)
		var theirs: bool = b.kind != "turn" or b.all.any(func(p: float) -> bool: return int(p) == lead or not _row(int(p)).get("mate", true))
		b.weight = int(WEIGHT.get(b.kind, 1)) + (2 if b.big and theirs else 0)
		if way == "calm" and b.weight < SMALL:
			continue
		b.age = 0.0
		b.nth = _known.size()
		_pending.append(b)
	if first:
		_introduce(a)
	var here := people.filter(func(p: Dictionary) -> bool: return p.how in ["well", "bitten", "apart"])
	_over = here.is_empty()


## Who they are, in a line; and the first time what this is, and how to get out of it.
func _introduce(a: Dictionary) -> void:
	var p := _row(lead)
	if p.is_empty():
		return
	var them := "Following %s and family" % p.name if people.any(func(q: Dictionary) -> bool:
		return int(q.id) != lead and not q.get("mate", true)) else "Following %s" % p.name
	var line := {"head": them if _begins and chosen else "%s, %d" % [p.name, int(p.age)], "why": a.state,
			"know": "Touch the map to take over" if _begins else "", "weight": 10, "who": lead, "intro": true}
	if p.has("ill"):
		line.why = p.ill.text
	if not _going.is_empty():
		line.why = _going.text + (". " + _going.more if _going.more != "" else "")
		if p.has("ill") and _going.kind != "ill":
			line.why = "%s. %s" % [_going.text, p.ill.text]
	_lines.append(line)
	_begins = false


func _row(id: int) -> Dictionary:
	for p: Dictionary in people:
		if int(p.id) == id:
			return p
	return {}


func _process(delta: float) -> void:
	if not on or main.world == null or not main._staged.is_empty():
		return
	_darken(delta)
	if not main.playing or main.menu.visible:
		return
	_again -= delta
	if _asked < 0 and lead >= 0 and _again <= 0.0 and main.seen_tick() > _told_to:
		_hear()
	_clock += delta
	_since += delta
	_quiet += delta
	_idle += delta
	_hold -= delta
	_look -= delta
	if _look <= 0.0:
		_look = 0.3
		_look_about()
	_read(delta)
	if _then.is_null() and lead >= 0:
		_decide(delta)


## How things are with whoever is in the picture: how near, how fast.
func _look_about() -> void:
	if who < 0:
		return
	var near := main.sim.stage_near(who, 120.0)
	# (somebody behind a door with one of them on the other side can be so for days)
	var holds := _holds()
	# (those outside a house come and go, and it is the same danger)
	var inside := holds != HOLDS
	_same = _same + 0.3 if near.y < NEAR else maxf(_same - (0.1 if inside else 3.0), 0.0)
	var danger := near.y < NEAR and _same < holds
	_calm = 0.0 if danger else _calm + 0.3
	if near.y < NEAR * 2.0 and _same < holds:
		_quiet = minf(_quiet, 20.0)
	var rig := main.rig as TownRig
	var slowly := minf(_since / (LINGERS * _slower()), 1.0)
	_frame(near.y < UPON)
	rig.lens(minf(TIGHT if danger else lerpf(WITH, WIDE, slowly) if _quiet > 12.0 else WITH, _fits_at))
	if own_pace:
		return
	var to := main.speed
	if _hold > 0.0 or danger and _same < (TELLS_INSIDE if inside else TELLS):
		to = TENSE
	elif danger:
		to = PLAIN
	elif _calm > 6.0:
		# (a moment between two of them is not yet peace: it does not leap ahead and stop again)
		to = PLAIN if _calm < SAFE else HOURS if _quiet > 45.0 else (QUIET if _quiet > 20.0 else PLAIN)
	# (while it looks for what is unfolding, no hours are let go by: something else would come to its end meanwhile)
	if not chosen and not _going.is_empty():
		to = mini(to, QUIET)
	# (what is about to happen to who is bitten nobody knows, but that something will: no hours go by in a moment, and
	# those with the fever and the newly bitten are seen minute by minute)
	var ill := _worst()
	if not ill.is_empty() and to > PLAIN:
		to = PLAIN if int(ill.id) == who and (ill.ill.fever or main.seen_tick() - int(ill.ill.since) < FRESH) else mini(to, QUIET)
	# (nor where one of the bitten has just died among the others)
	if _gone_for > 0.0 and _gone_for < MOURNED * 2.0 and to > PLAIN:
		to = PLAIN
	# (what has just cost blood is read where it happens, before the next hour comes)
	if _lines.filter(func(l: Dictionary) -> bool: return l.weight >= 8 and _fits(l)).size() > 1:
		to = TENSE
	if to != main.speed:
		main.pace(to)


## So long danger that stays as it is counts as danger where they are, s.
func _holds() -> float:
	var b: int = main.sim.stage_about(0, who)
	return HOLDS if b < 0 or main.sim.stage_near(who, UPON).x > 0.0 else HOLDS_INSIDE


## Who of them is bitten and knows it, and is alive: whoever the story is of first, then who has the fever, then who
## was bitten last. Nobody: {}.
func _worst() -> Dictionary:
	var worst := {}
	for p: Dictionary in people:
		if p.how != "bitten" or not p.has("ill") or chosen and p.get("mate", false):
			continue
		if not main._where(0, int(p.id)).is_finite():
			continue
		if worst.is_empty() or _ill_rank(p) > _ill_rank(worst):
			worst = p
	return worst


func _ill_rank(p: Dictionary) -> float:
	return (1e7 if int(p.id) == lead else 0.0) + (1e6 if p.ill.fever else 0.0) + float(p.ill.since)


func _lives(p: Dictionary) -> bool:
	return not p.is_empty() and p.how in ["well", "bitten", "apart"]


## Who belongs in the picture with whoever it is with, the most needed first, as many as there is room for: those
## who are upon them, who fights beside them, those of theirs who are about. As they part it widens, until they are
## too far apart for one picture; and what it was wide for it keeps in view for a moment after.
func _frame(danger: bool) -> void:
	var with := PackedInt32Array()
	for p: Dictionary in people:
		if p.how in ["well", "bitten", "apart"]:
			with.append(int(p.id))
	var of := main.sim.stage_scene(who, with)
	if of.size() < 2:
		return
	var rig := main.rig as TownRig
	var right := rig.right()
	var up := rig.away() * sin(rig.pitch())
	var room := get_viewport().get_visible_rect().size * ROOM
	var box := Rect2()
	var fits := INF
	for k in range(2, of.size()):
		var d := of[k] - of[1]
		var wider := box.expand(Vector2(d.dot(right), d.dot(up)))
		# (a person takes up some room too)
		var at := minf(room.x / (wider.size.x + 3.0), room.y / (wider.size.y + 3.0))
		if at >= (WIDE if k <= int(of[0].x) or not danger else STILL_TIGHT):
			box = wider
			fits = at
	_could = _could + 0.3 if fits > _fits_at * 1.05 else 0.0
	if _could > 0.0 and _could < AFTER:
		return
	_could = 0.0
	_fits_at = fits
	var mid := box.get_center()
	_mid = right * mid.x + rig.away() * mid.y / sin(rig.pitch())


func _decide(delta: float) -> void:
	for b: Dictionary in _pending:
		b.age += delta
	# of those in the picture it is told at once
	for b: Dictionary in _pending.filter(_is_here):
		# (and before it what it answers, also if that one is gone by now: "Randy leaves Tammy behind", and then who
		# stays with her)
		for c: Dictionary in _pending.filter(_leads_to.bind(b)):
			_pending.erase(c)
			_tell(c, who)
		if b in _pending:
			_pending.erase(b)
			_tell(b, who)
	_pending = _pending.filter(func(b: Dictionary) -> bool: return b.age < 40.0 or b.weight >= 8)
	if _hold > 0.0 or _since < STAYS * _slower():
		return
	# (nor before a death or a bite has been told where it was)
	if _lines.any(func(l: Dictionary) -> bool: return l.weight >= 8 and _fits(l)):
		return
	# (nor out of the middle of a fight, or before one has seen what came of it, but for a death or a bite: as long
	# as it is no fight that has been going on forever)
	var fights := main.sim.stage_fights(who)
	_fought = 0.0 if fights else _fought + delta
	var stays := _fought < PARTS and _same < HOLDS
	# (nor before all of a turn has been told: who went, and who stayed)
	stays = stays or _lines.any(func(l: Dictionary) -> bool: return l.weight >= TURN and _fits(l) and l.has("beat"))
	# (but a fight of which nothing comes, hour after hour, is no reason to stay with what it found itself)
	stays = stays and (chosen or _idle < ENOUGH + BESET)
	if _over:
		if _next_line() < 0 and _reads <= 0.0:
			_find()
			_over = false
		return
	# (who is chosen is not left in the middle of something for what befalls others)
	var in_it := chosen and who == lead and (_same > 0.0 and _same < _holds() or _row(lead).has("ill"))
	# to where something has happened
	var most := {}
	for b: Dictionary in _pending:
		var kin: bool = not _row(int(b.who)).get("mate", true)
		var least := 8 if stays or in_it or chosen and not kin else 4
		if in_it and not kin:
			continue
		if b.weight >= least and (most.is_empty() or b.weight > most.weight) and main._where(0, int(b.who)).is_finite():
			most = b
	if not most.is_empty():
		_go(int(most.who), most.kind)
		# (with what had befallen them before: it is told in its order)
		var of := _pending.filter(func(b: Dictionary) -> bool: return b == most or int(b.who) == int(most.who) and b.tick <= most.tick)
		for b: Dictionary in of:
			_pending.erase(b)
			_tell(b, int(most.who))
		return
	if stays:
		return
	var r := _row(who)
	var gone: bool = not r.is_empty() and not _lives(r)
	_gone_for = _gone_for + delta if gone else 0.0
	# to where one of the undead is upon somebody, if nobody is in danger here
	if _calm > 4.0 and not in_it and (not gone or _gone_for > MOURNED * 0.6):
		for p: Dictionary in people:
			var id := int(p.id)
			if id == who or not _lives(p) or chosen and p.get("mate", false) or main.sim.stage_near(id, UPON).x < 1.0:
				continue
			# (in the same house, with the same one at the door, there is nothing else to be seen)
			if not gone and _idle > STAYS and main._where(0, id).distance_to(main._where(0, who)) < 15.0:
				continue
			# (nor is one back every few seconds for what has stayed as it was)
			if _clock - float(_left.get(id, [0.0, -INF])[1]) < AGAIN and _idle > STAYS:
				continue
			_go(id, "danger")
			_lines.push_front({"head": _with_tie(p), "why": _beset(id), "know": "", "weight": 7, "who": id, "intro": true})
			return
	# to those who are left, where somebody has died: who is there with them first
	if gone:
		if _gone_for > MOURNED * _slower():
			var next := _left_of(who)
			if not next.is_empty():
				_go_on(next, "aftermath")
			elif not chosen:
				_find()
		return
	# to who is bitten, before what comes of it: one looks in on them, and stays
	var ill := _worst()
	if not ill.is_empty() and int(ill.id) != who and _since > STAYS + 4.0 and _calm > 4.0:
		if main._where(0, int(ill.id)).is_finite() and _seen_for(int(ill.id)) < VIGIL:
			_go(int(ill.id), "bitten")
			_lines.append({"head": _with_tie(ill), "why": _with_place(ill), "know": "", "weight": 7, "who": int(ill.id), "intro": true})
			return
	# what they are doing there, when nothing comes
	if _idle > EXPLAINS and not _explained and int(_still.get("id", -1)) == who:
		_explained = true
		var n := int(main.sim.stage_near(who, 120.0).x)
		var about := "" if n < 1 else ("One of the undead is" if n < 2 else _many(n) + " of the undead are") + " close by"
		var why := ". ".join([_still.why, about].filter(func(x: String) -> bool: return x != ""))
		# (once, as long as it stays with them)
		if why != "" and _said_of != who:
			_said_of = who
			_lines.append({"head": _still.head, "why": why, "know": "", "weight": 3, "who": who})
			return
	# back to whom the player chose
	if chosen and who != lead and _lives(_row(lead)) and _since > RETURNS * _slower() and _calm > 4.0:
		if not _row(who).has("ill") or _since > VIGIL * 0.5:
			_go_on(_row(lead), "back")
			return
	# or else, after a while, to one who is somewhere else; not away from danger, nor while it is near to
	# any of the others
	var close := func(p: Dictionary) -> bool: return main.sim.stage_near(int(p.id), NEAR).x > 0.0
	var sick := r.has("ill")
	var enough := ENOUGH + (WAKE if sick or not ill.is_empty() else BESET if people.any(close) else 0.0)
	if not chosen and _idle > enough * _slower():
		_find()
		return
	if _calm < 12.0 or _same < _holds() and people.any(close):
		return
	if _since > LINGERS * _slower() and _quiet > 15.0 and not (sick and _since < VIGIL):
		var next := {}
		for p: Dictionary in people:
			var id := int(p.id)
			var at := main._where(0, id)
			if id == who or not _lives(p) or not at.is_finite() or at.distance_to(main._where(0, who)) < BESIDE:
				continue
			# (whom they only fell in with is no reason to leave whom one has chosen)
			if chosen and p.get("mate", false):
				continue
			if next.is_empty() or _seen_last.get(id, 0) < _seen_last.get(int(next.id), 0):
				next = p
		_go_on(next, "meanwhile")


## On to somebody of theirs, with who they are and where, if there is anybody.
func _go_on(p: Dictionary, why: String) -> void:
	if p.is_empty() or int(p.id) == who:
		return
	_go(int(p.id), why)
	_lines.append({"head": _with_tie(p), "why": _with_place(p), "know": "", "weight": 3, "who": int(p.id), "intro": true})


## Who is left when `id` is no more: whoever is bitten, whom the story is of, who is there, and then the others.
func _left_of(id: int) -> Dictionary:
	var best := {}
	var most := -INF
	var from := main._where(0, id)
	for p: Dictionary in people:
		var at := main._where(0, int(p.id))
		if int(p.id) == id or not _lives(p) or not at.is_finite():
			continue
		# (one they had only fallen in with, and who is elsewhere, has nothing to do with it)
		if p.get("mate", false) and int(p.id) != lead and not at.distance_to(from) < BESIDE:
			continue
		var much := -at.distance_to(from) / 100.0 if from.is_finite() else 0.0
		much += (8.0 if at.distance_to(from) < BESIDE else 0.0) + (6.0 if int(p.id) == lead else 0.0) + (5.0 if p.how == "bitten" else 0.0)
		much -= 7.0 if p.get("mate", false) else 0.0
		if much > most:
			best = p
			most = much
	return best


## So long somebody has been in the picture in all, s.
func _seen_for(id: int) -> float:
	return _looked.get(id, 0.0) + (_since if id == who else 0.0)


func _with_place(p: Dictionary) -> String:
	return (p.ill.text + ". " if p.has("ill") else "") + _cap(plain(p.where))


## What is near to somebody, in a line.
func _beset(id: int) -> String:
	var n := int(main.sim.stage_near(id, NEAR).x)
	if n < 2:
		return "One of the undead is very near"
	return "%s of the undead are within %d meters" % [_many(n), int(NEAR)]


static func _many(n: int) -> String:
	return ["Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"][n - 2] if n < 10 else str(n)


func _is_here(b: Dictionary) -> bool:
	# (a death is where they died, and not with whoever has lost them)
	if int(b.who) == who:
		return true
	# (nor is it with one who went on that somebody else chose to stay behind: it goes there for that)
	var with: bool = b.kind not in ["death", "loss", "turn"] and b.all.any(func(p: float) -> bool: return int(p) == who)
	# (nor is what the others did after somebody had gone from them with the one who went)
	var at := main._where(0, int(b.who))
	return at.is_finite() and at.distance_to(main._where(0, who)) < (BESIDE if with else 15.0)


## Whether `b` is somebody's answer to what another did just before, in the same moment and to the same people.
func _leads_to(c: Dictionary, b: Dictionary) -> bool:
	return c.kind == "turn" and b.kind == "turn" and c.tick == b.tick and c.nth < b.nth and not _is_here(c) \
			and c.all.any(func(p: float) -> bool: return p in b.all)


func _with_tie(p: Dictionary) -> String:
	var l := _row(lead)
	var tie: String = p.tie
	if int(p.id) == lead or l.is_empty():
		return p.name
	if p.get("mate", false):
		return "%s, who %s with %s" % [p.name, "is" if p.how in ["well", "bitten"] and _lives(l) else "was", l.first]
	if tie == "":
		return p.name
	if tie == "same home":
		return "%s, who %s with %s" % [p.name, "lives" if p.how in ["well", "bitten"] and _lives(l) else "lived", l.first]
	var of: String = l.first
	return "%s, %s%s %s" % [p.name, of, "'" if of.ends_with("s") else "'s", tie]


static func _cap(s: String) -> String:
	return s.left(1).to_upper() + s.substr(1)


## `over`: who is in the picture for it.
func _tell(b: Dictionary, over: int) -> void:
	_quiet = 0.0
	_idle = 0.0
	_explained = false
	if main.seen_tick() - int(b.tick) < OLD or way in ["filmed", "few"]:
		_same = 0.0
		_left.erase(over)
	if b.kind in ["death", "loss"]:
		_hold = MOURNS
	elif b.kind == "bitten":
		_hold = 6.0
	elif b.kind in ["turn", "parted", "rescue"] and b.big and main.seen_tick() - int(b.tick) < OLD:
		_hold = maxf(_hold, PARTS)
	if way == "few" and b.kind not in FEW:
		return
	var why := ""
	for w: String in b.why:
		if why == "" or why.length() + w.length() < 90:
			why += ("" if why == "" else ". ") + w
	var l := {"head": plain(b.head), "why": plain(why), "know": plain(b.know), "weight": b.weight, "beat": b, "who": over}
	if not _joins(l):
		_lines.append(l)
	_lines.sort_custom(func(x: Dictionary, y: Dictionary) -> bool: return x.weight > y.weight)
	# (there is time for three; but of a moment that cost blood nothing is left out)
	while _lines.size() > 3 and _lines[-1].weight < 8:
		_lines.pop_back()


## One after the other got loose by the same hand, in the same moment, is one thing to read: both of them stand in it.
func _joins(l: Dictionary) -> bool:
	if l.beat.kind != "rescue":
		return false
	for o: Dictionary in _lines:
		var b: Dictionary = o.get("beat", {})
		if b.get("kind", "") != "rescue" or b.tick != l.beat.tick or absi(o.get("last", b.get("nth", 0)) - l.beat.get("nth", 0)) != 1:
			continue
		if not b.all.any(func(p: float) -> bool: return p in l.beat.all):
			continue
		var first: Dictionary = o if b.nth < l.beat.nth else l
		var then: Dictionary = l if first == o else o
		o.merge({"head": first.head, "why": _joined(first.why, then.head, then.why), "beat": first.beat, "last": maxi(o.get("last", b.nth), l.beat.nth),
				"weight": maxi(o.weight, l.weight)}, true)
		return true
	return false


static func _joined(a: String, b: String, c: String) -> String:
	return ". ".join([a, b, c].filter(func(s: String) -> bool: return s != "").map(func(s: String) -> String: return s.trim_suffix(".")))


## `<7|Ada>` is Ada.
static func plain(text: String) -> String:
	var r := RegEx.create_from_string("<b?-?\\d+\\|([^>]*)>")
	return r.sub(text, "$1", true)


## Whether a line is about what is in the picture: "Janet hides" is not to be read over another house.
func _fits(l: Dictionary) -> bool:
	return int(l.who) == who or l.has("beat") and _is_here(l.beat)


## The first line that goes with the picture, -1 if there is none. The others wait for whoever they are about.
## What happened is told in its order: the wound and then the death, whom somebody saved and then that it cost them
## their life.
func _next_line() -> int:
	# (who that is comes before what befalls them)
	var k := _lines.find_custom(func(l: Dictionary) -> bool: return l.get("intro", false) and _fits(l))
	if k >= 0:
		return k
	k = _lines.find_custom(_fits)
	if k < 0 or not _lines[k].has("beat"):
		return k
	for i in _lines.size():
		var b: Dictionary = _lines[i].get("beat", {})
		var than: Dictionary = _lines[k].beat
		var before: bool = not b.is_empty() and (b.tick < than.tick or b.tick == than.tick and b.get("nth", 0) < than.get("nth", 0))
		if before and _fits(_lines[i]):
			k = i
	return k


func _read(delta: float) -> void:
	_reads -= delta
	for l: Dictionary in _lines:
		l.waits = l.get("waits", 0.0) + delta
	_lines = _lines.filter(func(l: Dictionary) -> bool: return l.waits < WAITS)
	var k := _next_line() if _reads <= -0.6 and _then.is_null() else -1
	if k >= 0:
		var l: Dictionary = _lines.pop_at(k)
		if l.has("beat"):
			# (a small thing that has been overtaken by what came after it is left to the sheet; what counts is told all
			# the same, and says when it was)
			var late: bool = int(l.beat.tick) < _newest
			if late and l.weight < 8:
				return
			_newest = maxi(_newest, int(l.beat.tick))
		# (what is not of this moment has its hour, and says that it was before)
		if l.has("beat") and (main.seen_tick() - int(l.beat.tick) >= OLD or int(l.beat.tick) < _newest):
			l.why = "Earlier, at %s%s" % [l.beat.hour, ". " + l.why if l.why != "" else ""]
		_line = l
		_reads = clampf(2.5 + (l.head + l.why + l.know).length() * 0.05, 4.0, 9.0)
		said.emit(l.head, l.why, l.know)
		log.append([main.seen_tick(), "says", "%s / %s / %s" % [l.head, l.why, l.know]])
	elif _reads <= 0.0 and _reads + delta > 0.0:
		said.emit("", "", "")


func _say_nothing() -> void:
	_lines = []
	_line = {}
	_reads = 0.0
	said.emit("", "", "")


## To somebody else: over to them if they are beside, else the picture goes dark and is there.
func _go(p: int, why: String, cut := false) -> void:
	log.append([main.seen_tick(), p, why])
	var from := _aim()
	var to := main._where(0, p)
	var near := from.is_finite() and to.is_finite() and from.distance_to(to) < BESIDE and not cut
	if near:
		_off = from - to
		_take(p, false)
	else:
		_say_nothing_yet()
		_then = _take.bind(p, true)


func _say_nothing_yet() -> void:
	_reads = 0.0
	said.emit("", "", "")


func _take(p: int, at_once: bool) -> void:
	if who >= 0:
		_left[who] = [_same, _clock]
	if who >= 0:
		_looked[who] = _looked.get(who, 0.0) + _since
	who = p
	_since = 0.0
	_gone_for = 0.0
	_explained = false
	_still = {}
	_said_of = -1 if _said_of != p else p
	_calm = 0.0
	# (a second for each that it was away)
	var was: Array = _left.get(p, [0.0, 0.0]) if way in ["fresh", "calm"] else [0.0, 0.0]
	_same = maxf(was[0] - (_clock - was[1]), 0.0)
	_seen_last[p] = Time.get_ticks_msec()
	_fought = INF
	_could = 0.0
	_fits_at = INF
	_mid = Vector2.ZERO
	_mid_now = Vector2.ZERO
	main.sim.stage_choose(0, p)
	main.rig.follow = _aim
	if at_once:
		_off = Vector2.ZERO
		_last = Vector2.INF
		var at := main._where(0, p)
		if at.is_finite():
			(main.rig as TownRig).go(at, WITH, true)
	main._stale = true
	cast.emit(people, who)
	# (beside each other or not: what was said of the one before is over)
	if _reads > 0.0 and not _line.is_empty() and not _fits(_line):
		_say_nothing_yet()


## Where the camera looks: at whoever is in the picture and those who belong there, and coming from the one before.
func _aim() -> Vector2:
	if who < 0:
		return Vector2.INF
	var at := main._where(0, who)
	if at.is_finite():
		_last = at
	return _last + _mid_now + _off


func _darken(delta: float) -> void:
	_off = _off.lerp(Vector2.ZERO, 1.0 - exp(-delta * 1.6))
	_mid_now = _mid_now.lerp(_mid, 1.0 - exp(-delta * 0.9))
	if _then.is_valid():
		_fade = minf(_fade + delta / CUT, 1.0)
		if _fade >= 1.0:
			_then.call()
			_then = Callable()
		dark.emit(_fade)
	elif _fade > 0.0:
		_fade = maxf(_fade - delta / CUT, 0.0)
		dark.emit(_fade)
