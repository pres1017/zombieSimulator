class_name Director
extends Node
## The camera that finds its own way (Phase 4B), when one asks for it: it keeps to the people of one
## story, goes to one of them when something has happened to them or one of the undead has come near,
## and says under the picture what it was. It knows what the story sheet knows, as of the moment that
## is seen, and nothing of what comes next. It asks the engine; it never tells it anything, but how
## fast to go on, and that a player does with the same buttons.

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
## After so long without anything it goes on to other people, s.
const ENOUGH := 80.0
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
const WEIGHT := {"death": 9, "loss": 4, "bitten": 8, "undead": 7, "rescue": 6, "fell": 5, "reunited": 7, "met": 6, "parted": 6, "news": 6, "gone": 6,
		"bite": 5, "turn": 3, "refuge": 5, "run": 5, "fight": 6, "leave": 4, "move": 4, "evacuate": 4, "door": 4, "aware": 3, "hide": 3, "group": 3, "breaks": 4}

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
## The player took another pace: it is left at that.
var own_pace := false
## Nothing has been said since one asked for it.
var _begins := false
## What it did and why, for the checks and the films: [tick, who, why], and what it said: [tick, "says", the words].
var log: Array = []

var _asked := -1
var _asked_what := ""
var _asked_at := 0
var _told_to := -1
## As of when it last heard how they all are.
var heard_to := -1
var _began := 0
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


## Begins with the story of `p`, or with one that it finds (-1).
func start(p := -1) -> void:
	stop()
	on = true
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
	_ask("discover", {"do": "discover", "tick": main.seen_tick()})


func _ask(what: String, q: Dictionary) -> void:
	_asked_what = what
	_asked_at = Time.get_ticks_msec()
	_asked = main.sim.ask(JSON.stringify(q))


## To the people of another story.
func _keep_to(p: int) -> void:
	lead = p
	_told[p] = true
	people = []
	_known = {}
	_pending = []
	_lines = []
	_seen_last = {}
	_over = false
	_quiet = 0.0
	_left = {}
	_told_to = -1
	heard_to = -1
	_began = main.seen_tick()
	_go(p, "a story", true)
	_hear()


func _hear() -> void:
	_told_to = main.seen_tick()
	_ask("watch", {"do": "watch", "id": lead, "from": maxi(_told_to - BACK, 0), "tick": _told_to})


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
	if _asked_what == "discover":
		_choose(a.get("all", []))
	elif _asked_what == "anyone":
		_keep_to(int(a.id))
	elif int(a.get("id", -1)) == lead:
		_heard(a)
	return true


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
	for b: Dictionary in a.beats:
		if _known.has(b.key):
			continue
		_known[b.key] = true
		# (what was before it began is known to whoever reads the sheet; here it is not news)
		if first and b.tick < _began - 2:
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
	_lines.append({"head": them if _begins else "%s, %d" % [p.name, int(p.age)], "why": a.state,
			"know": "Touch the map to take over" if _begins else "", "weight": 10, "who": lead})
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
	_same = _same + 0.3 if near.y < NEAR else maxf(_same - 3.0, 0.0)
	var danger := near.y < NEAR and _same < HOLDS
	_calm = 0.0 if danger else _calm + 0.3
	if near.y < NEAR * 2.0 and _same < HOLDS:
		_quiet = minf(_quiet, 20.0)
	var rig := main.rig as TownRig
	var slowly := minf(_since / (LINGERS * _slower()), 1.0)
	_frame(near.y < UPON)
	rig.lens(minf(TIGHT if danger else lerpf(WITH, WIDE, slowly) if _quiet > 12.0 else WITH, _fits_at))
	if own_pace:
		return
	var to := main.speed
	if _hold > 0.0 or danger and _same < TELLS:
		to = TENSE
	elif danger:
		to = PLAIN
	elif _calm > 6.0:
		# (a moment between two of them is not yet peace: it does not leap ahead and stop again)
		to = PLAIN if _calm < SAFE else HOURS if _quiet > 45.0 else (QUIET if _quiet > 20.0 else PLAIN)
	if to != main.speed:
		main.pace(to)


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
	if _over:
		if _next_line() < 0 and _reads <= 0.0:
			_find()
			_over = false
		return
	# to where something has happened
	var most := {}
	for b: Dictionary in _pending:
		if b.weight >= (8 if stays else 4) and (most.is_empty() or b.weight > most.weight) and main._where(0, int(b.who)).is_finite():
			most = b
	if not most.is_empty():
		_pending.erase(most)
		_go(int(most.who), most.kind)
		_tell(most, int(most.who))
		return
	if stays:
		return
	# to where one of the undead is upon somebody, if nobody is in danger here
	if _calm > 4.0:
		for p: Dictionary in people:
			var id := int(p.id)
			if id != who and p.how in ["well", "bitten", "apart"] and main.sim.stage_near(id, UPON).x > 0.0:
				_go(id, "danger")
				_lines.push_front({"head": _with_tie(p), "why": _beset(id), "know": "", "weight": 7, "who": id})
				return
	# or else, after a while, to one who is somewhere else; not away from danger, nor while it is near to
	# any of the others
	if _calm < 12.0 or _same < HOLDS and people.any(func(p: Dictionary) -> bool: return main.sim.stage_near(int(p.id), NEAR).x > 0.0):
		return
	if _quiet > ENOUGH * _slower():
		_find()
		return
	var r := _row(who)
	var gone: bool = not r.is_empty() and r.how in ["dead", "turned", "gone"]
	if _since > (STAYS + 4.0 if gone else LINGERS) * _slower() and (gone or _quiet > 15.0):
		var next := {}
		for p: Dictionary in people:
			var id := int(p.id)
			var at := main._where(0, id)
			if id == who or p.how not in ["well", "bitten", "apart"] or not at.is_finite():
				continue
			if not gone and at.distance_to(main._where(0, who)) < BESIDE:
				continue
			if next.is_empty() or _seen_last.get(id, 0) < _seen_last.get(int(next.id), 0):
				next = p
		if not next.is_empty():
			_go(int(next.id), "meanwhile")
			_lines.append({"head": _with_tie(next), "why": _cap(plain(next.where)), "know": "", "weight": 3, "who": int(next.id)})


## What is near to somebody, in a line.
func _beset(id: int) -> String:
	var n := int(main.sim.stage_near(id, NEAR).x)
	if n < 2:
		return "One of the undead is very near"
	return "%s of the undead are within %d meters" % [_cap(["two", "three", "four", "five", "six"][n - 2]) if n < 7 else str(n), int(NEAR)]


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
	if tie == "":
		return "%s, who is with %s" % [p.name, l.first] if p.how == "well" and p.get("mate", false) else p.name
	var of: String = l.first
	return "%s, %s%s %s" % [p.name, of, "'" if of.ends_with("s") else "'s", tie]


static func _cap(s: String) -> String:
	return s.left(1).to_upper() + s.substr(1)


## `over`: who is in the picture for it.
func _tell(b: Dictionary, over: int) -> void:
	_quiet = 0.0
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
	# (what comes to be known late has its hour)
	var late: String = b.hour + ". " if main.seen_tick() - int(b.tick) > 3 else ""
	var l := {"head": plain(b.head), "why": late + plain(why), "know": plain(b.know), "weight": b.weight, "beat": b, "who": over}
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
## What came of one moment is told in its order: whom somebody saved, and then that it cost them their life.
func _next_line() -> int:
	var k := _lines.find_custom(_fits)
	if k < 0 or not _lines[k].has("beat"):
		return k
	for i in _lines.size():
		var b: Dictionary = _lines[i].get("beat", {})
		if not b.is_empty() and b.tick == _lines[k].beat.tick and b.get("nth", 0) < _lines[k].beat.get("nth", 0) and _fits(_lines[i]):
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
	if who >= 0 and way in ["fresh", "calm"]:
		_left[who] = [_same, _clock]
	who = p
	_since = 0.0
	_calm = 0.0
	# (a second for each that it was away)
	var was: Array = _left.get(p, [0.0, 0.0])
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
