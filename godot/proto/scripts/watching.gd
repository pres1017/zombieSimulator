class_name Watching
extends Node
## Whom and what one keeps an eye on (Phase 4B): people, buildings and towns that were marked, what one
## wants to be told of at once, and up to when one has looked. It is kept beside the run, in a file of its
## own, and never in it: the engine does not know of it, and a run goes the same way with it or without.
## It asks what the story sheet asks, as of the moment that is seen, and tells of nothing sooner.

## Something befell one of them that is to be told at once: `{head, text, kind, id, face, why}`.
signal alert(a: Dictionary)
## Somebody or some place was marked, or is no more.
signal changed

const FILE := "watching.json"
## What one can be told of, in the order it is shown: the name of the switch, what it says, the beats of a
## story that it is about, and whether it is on to begin with.
const ALERTS: Array = [
	["deaths", "A death", ["death", "loss"], true],
	["bites", "A bite or a fever", ["bitten", "bite"], true],
	["risen", "Somebody gets back up", [], true],
	["ties", "They find or lose each other", ["reunited", "met", "parted", "gone"], true],
	["news", "They learn of a death", ["news"], false],
	["near", "Undead close to them", [], false],
	["moves", "They go somewhere else", ["leave", "go", "move", "evacuate", "refuge", "reach"], false],
	["places", "A marked place is broken into", [], true],
]
## So many can be marked: each is asked after with every tick.
const MOST := 40
## A story may tell of something a while after it happened (`Director.BACK`).
const BACK := 36
## One of the undead so near is close, m; and it is told again only after so many ticks.
const CLOSE := 25.0
const AGAIN := 24
## Whoever one has been with so long is one of those one followed, s.
const STAYED := 45.0

var main: TownMain
## Each `{kind, id, name, looked}`: as SimHost.at numbers the kinds, and up to which tick one has looked.
var marks: Array = []
var on := {}
## Whether the clock is to stop for it.
var stops := false
## Whom one has stayed with, by their number: for how long, s. The closing report tells of them.
var stayed := {}
## How it came out, once the player was told.
var over := ""
## Up to which tick one has looked at the news of the county.
var looked := 0

var _path := ""
var _asked := -1
var _asked_at := 0
var _to := -1
var _known := {}
var _began := 0
var _again := 0.0
var _look := 0.0
var _near := {}


## The marks of the run in `dir`, which is at `tick`.
func open(dir: String, tick: int) -> void:
	_path = dir.path_join(FILE)
	marks = []
	on = {}
	stayed = {}
	over = ""
	stops = false
	looked = tick
	_asked = -1
	_known = {}
	_near = {}
	_to = -1
	_began = tick
	var was: Variant = JSON.parse_string(FileAccess.get_file_as_string(_path)) if FileAccess.file_exists(_path) else null
	if was is Dictionary:
		for m: Variant in was.get("marks", []):
			if m is Dictionary and m.get("kind") is float and m.get("id") is float:
				# (an earlier save may have been opened: what comes from here on has not been seen)
				marks.append({"kind": int(m.kind), "id": int(m.id), "name": str(m.get("name", "")), "looked": mini(int(m.get("looked", tick)), tick)})
		stops = was.get("stops") == true
		over = str(was.get("over", ""))
		if was.get("stayed") is Dictionary:
			for p: String in was.stayed:
				stayed[int(p)] = float(was.stayed[p])
		looked = mini(int(was.get("looked", tick)), tick)
		if was.get("alerts") is Dictionary:
			on = was.alerts
	for a: Array in ALERTS:
		on[a[0]] = on.get(a[0], a[3]) == true
	changed.emit()


func close() -> void:
	_path = ""
	marks = []


func store() -> void:
	if _path == "":
		return
	# (whole or not at all: the app may be ended at any time)
	var f := FileAccess.open(_path + ".new", FileAccess.WRITE)
	if f == null:
		return
	f.store_string(JSON.stringify({"marks": marks, "alerts": on, "stops": stops, "looked": looked, "stayed": stayed, "over": over}))
	f.close()
	DirAccess.rename_absolute(_path + ".new", _path)


func _notification(what: int) -> void:
	if what == NOTIFICATION_APPLICATION_PAUSED:
		store()


func _find(kind: int, id: int) -> int:
	return marks.find_custom(func(m: Dictionary) -> bool: return m.kind == kind and m.id == id)


func has(kind: int, id: int) -> bool:
	return _find(kind, id) >= 0


## Marks them, or no more. False if there are too many already.
func turn(kind: int, id: int, name_: String) -> bool:
	var k := _find(kind, id)
	if k >= 0:
		marks.remove_at(k)
	elif marks.size() >= MOST:
		return false
	else:
		marks.append({"kind": kind, "id": id, "name": name_, "looked": main.seen_tick()})
	# (what has already been is not to be told of now)
	_known = {}
	_to = -1
	_began = main.seen_tick()
	store()
	changed.emit()
	return true


func set_alert(which: String, to: bool) -> void:
	on[which] = to
	store()


func set_stops(to: bool) -> void:
	stops = to
	store()


## One has seen how it is with them, or with the county (-1), as of `to`: that of the answer that was
## shown, which may be older than what is in the picture. Nothing was shown: -1.
func looks_at(kind: int, id: int, to: int) -> void:
	if kind < 0:
		looked = maxi(looked, to)
	else:
		var k := _find(kind, id)
		if k >= 0:
			marks[k].looked = maxi(marks[k].looked, to)


## The player is with somebody, and so much longer.
func stays_with(p: int, for_: float) -> void:
	stayed[p] = stayed.get(p, 0.0) + for_


## Those one has followed: the ones that are marked, and then those one was with the longest.
func followed() -> Array:
	var all := marks.filter(func(m: Dictionary) -> bool: return m.kind == 0).map(func(m: Dictionary) -> int: return m.id)
	var others := stayed.keys().filter(func(p: int) -> bool: return stayed[p] >= STAYED and p not in all)
	others.sort_custom(func(a: int, b: int) -> bool: return stayed[a] > stayed[b])
	return all + others.slice(0, maxi(0, 8 - all.size()))


## The question for what has happened to all of them since `from`.
func question(from: int, tick: int, county := false) -> String:
	var of := func(kind: int) -> Array:
		return marks.filter(func(m: Dictionary) -> bool: return m.kind == kind).map(func(m: Dictionary) -> int: return m.id)
	return JSON.stringify({"do": "since", "from": from, "tick": tick, "people": of.call(0), "buildings": of.call(3),
			"towns": of.call(4), "county": county})


func _process(delta: float) -> void:
	if main.world == null or marks.is_empty() or main.menu.visible or not main._staged.is_empty():
		return
	_again -= delta
	_look -= delta
	if _look <= 0.0 and main.playing:
		_look = 0.5
		_look_about()
	var now := main.seen_tick()
	if _asked < 0 and _again <= 0.0 and now > _to and on.values().any(func(x: bool) -> bool: return x):
		_asked_at = Time.get_ticks_msec()
		_asked = main.sim.ask(question(maxi(now - BACK, 0), now))
		_to = now


func _look_about() -> void:
	if not on.near:
		return
	var now := main.seen_tick()
	for m: Dictionary in marks:
		if m.kind != 0:
			continue
		var n := main.sim.stage_near(m.id, CLOSE)
		if n.x < 1.0:
			continue
		if now - _near.get(m.id, -AGAIN) >= AGAIN:
			_tell({"head": "%s: undead close by" % m.name, "text": "%d within %d meters" % [int(n.x), int(CLOSE)], "kind": 0, "id": m.id, "why": "near"})
		_near[m.id] = now


## Whether the answer was for it.
func take(number: int, json: String) -> bool:
	if number != _asked:
		return false
	_asked = -1
	# (not at the cost of the run: a fifth of the time at the most)
	_again = maxf(0.25, (Time.get_ticks_msec() - _asked_at) / 1000.0 * 4.0)
	var a: Variant = JSON.parse_string(json)
	if not a is Dictionary or a.has("error"):
		return true
	for b: Dictionary in a.beats:
		var new: bool = not _known.has(b.key)
		_known[b.key] = true
		if not new or b.tick < _began:
			continue
		for s: Array in ALERTS:
			if b.kind in s[2] and on[s[0]]:
				var p := _row(a.people, int(b.who))
				_tell({"head": Director.plain(b.head), "text": _why(b, a.tick), "kind": 0, "id": int(b.who), "face": p, "why": s[0]})
	# (that somebody is up again is no beat of its own: it is told with their death, which may be long known)
	for p: Dictionary in a.people:
		if p.up == null or _known.has("up %d" % int(p.id)):
			continue
		_known["up %d" % int(p.id)] = true
		if int(p.up) >= _began and on.risen:
			_tell({"head": "%s gets back up" % p.name, "text": p.rose, "kind": 0, "id": int(p.id), "face": p, "why": "risen"})
	for p: Dictionary in a.places:
		var key := "%d %d" % [int(p.kind), int(p.id)]
		var last: Dictionary = _known.get(key, {})
		_known[key] = {"undead": p.undead[1], "broken": p.broken[1]}
		if last.is_empty() or not on.places:
			continue
		var broke: bool = p.broken[1] and not last.broken
		if broke or (int(p.kind) == 3 and p.undead[1] > 0 and last.undead == 0):
			_tell({"head": "%s: %s" % [p.name, "the doors are broken" if broke else "undead inside"], "text": p.state,
					"kind": int(p.kind), "id": int(p.id), "why": "places"})
	return true


static func _row(people: Array, id: int) -> Dictionary:
	for p: Dictionary in people:
		if int(p.id) == id:
			return p
	return {}


static func _why(b: Dictionary, now: float) -> String:
	var said: String = b.hour if now - b.tick <= 3 else "%s, %s" % [b.day, b.hour]
	if not b.why.is_empty():
		said += ". " + Director.plain(b.why[0])
	return said


func _tell(a: Dictionary) -> void:
	alert.emit(a)
	if stops and not main.director.on and main.playing:
		main.set_playing(false)
