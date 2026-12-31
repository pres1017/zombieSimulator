class_name Ears
extends Node
## What is heard in the picture (Phase 5): where one looks from, as loud as it is near and from the side it is at. Every
## shot, blow, step and moan is of somebody who does that in the picture (sim-host `Live::heard`); what is always there,
## wind, insects, birds, the hum of the lines, follows from the hour and from how things stand in this place. It only
## listens, and nothing in it knows what comes.
##
## Insects fall silent where the undead walk, and where nobody is left there is only the wind.

const BEDS: Array[String] = ["wind", "crickets", "birds", "hum", "tubes", "nothing", "drips", "engine", "rain"]
## From this close on what one does is heard, pixels to the meter; from farther off only the place is.
const NEAR := 5.0
## A tick has to last so long, s, for one to hear what happens in it: at the quicker paces it would be a din.
const LONG := 2.5
const REACH := 130.0
const MOST := 14
## s from one piece of music to the next, at least.
const APART := 210.0

## 0 to 1, as the player wants it.
static var loud := 0.8
static var music := true

var main: TownMain
## The last things heard, for checks: [what, when].
var heard: Array = []
var _beds := {}
var _want := {}
var _pool: Array[AudioStreamPlayer] = []
var _all := {}
var _score := AudioStreamPlayer.new()
var _since := 60.0
var _look := 0.0
var _voices := {}
var _feet := {}
var _dread := 0.0
var _living := 0
var _undead := 0
var _hush := 0.0
var _clock := 0.0


static func read() -> void:
	loud = float(Director.settings().get("sound", 0.8))
	music = bool(Director.settings().get("music", true))


func _ready() -> void:
	read()
	for far: bool in [false, true]:
		for side in 3:
			var n := AudioServer.bus_count
			AudioServer.add_bus(n)
			AudioServer.set_bus_name(n, _bus(side - 1, far))
			var pan := AudioEffectPanner.new()
			pan.pan = (side - 1) * 0.65
			AudioServer.add_bus_effect(n, pan)
			if far: # (through a wall, or from streets away)
				var dull := AudioEffectLowPassFilter.new()
				dull.cutoff_hz = 750.0
				AudioServer.add_bus_effect(n, dull)
	for b in BEDS:
		var p := AudioStreamPlayer.new()
		p.stream = _sound(b, true)
		p.volume_db = -80.0
		p.bus = _bus(0, false)
		add_child(p)
		_beds[b] = p
		_want[b] = 0.0
	for k in MOST:
		var p := AudioStreamPlayer.new()
		add_child(p)
		_pool.append(p)
	add_child(_score)


static func _bus(side: int, far: bool) -> String:
	return "%s %d" % ["far" if far else "near", side]


func _sound(name_: String, round_ := false) -> AudioStream:
	if not _all.has(name_):
		var s: AudioStreamWAV = load("res://proto/sounds/%s.wav" % name_)
		if round_:
			s.loop_mode = AudioStreamWAV.LOOP_FORWARD
			s.loop_begin = 0
			s.loop_end = int(s.get_length() * s.mix_rate)
		_all[name_] = s
	return _all[name_]


## One of the desk's own sounds: a key, the radio.
func desk(name_: String, much := 0.5) -> void:
	_play(name_, much, 0, false, 1.0)


func _play(name_: String, much: float, side: int, far: bool, pitch: float) -> void:
	if much < 0.012 or loud <= 0.0:
		return
	for p in _pool:
		if not p.playing:
			p.stream = _sound(name_)
			p.volume_db = linear_to_db(much * loud)
			p.pitch_scale = pitch
			p.bus = _bus(side, far)
			p.play()
			heard.append([name_, _clock])
			if heard.size() > 60:
				heard = heard.slice(-40)
			return


## As loud as it is from up here: the camera hangs the higher the less near one is.
func _far(at: Vector2) -> float:
	var up := 9.0 * pow(30.0 / clampf(main.rig.ppm(), NEAR, 60.0), 0.9)
	return Vector2(at.distance_to(main.rig.position), up).length()


## Whether a place is in the picture and no panel lies over it. (What is just beside it or behind a panel can be heard,
## as from behind one's back; but the crickets do not fall silent and no music begins for what is not to be seen.)
func in_sight(at: Vector2) -> bool:
	return is_free((main.rig as TownRig).on_screen(at, 0.9) + main.hud.size / 2)


## Whether the town is to be seen at a place on the screen.
func is_free(on: Vector2) -> bool:
	if not Rect2(Vector2.ZERO, main.hud.size).has_point(on):
		return false
	for c: Node in main.hud.get_children():
		if (c is Panel or c is PanelContainer) and c.is_visible_in_tree() and (c as Control).get_global_rect().has_point(on):
			return false
	return true


func _at(name_: String, at: Vector2, much: float, carries: float, pitch := 1.0) -> void:
	var d := _far(at)
	var on := (main.rig as TownRig).on_screen(at).x / (main.hud.size.x * 0.5)
	var side := 0 if absf(on) < 0.3 else int(signf(on))
	_play(name_, much / (1.0 + pow(d / carries, 1.7)), side, d > carries * 2.6, pitch)


func _process(delta: float) -> void:
	_clock += delta
	_since += delta
	var on := main.world != null and main.hud != null and not main.menu.visible and Look.era and loud > 0.0
	var t := main.world as Town
	if on:
		_look -= delta
		if _look <= 0.0:
			_look = 0.12
			_listen(t)
	for b in BEDS:
		var p: AudioStreamPlayer = _beds[b]
		var to: float = _want[b] * loud if on else 0.0
		var now := db_to_linear(p.volume_db)
		now = move_toward(now, to, delta * (0.9 if to < now and b == "crickets" else 0.35))
		p.volume_db = linear_to_db(maxf(now, 0.0001))
		if now > 0.002 and not p.playing:
			p.play(randf() * 4.0)
		elif now <= 0.002 and p.playing:
			p.stop()
	if _score.playing:
		_score.volume_db = move_toward(_score.volume_db, linear_to_db(0.34 * loud) if on and music and not _loud_now() else -60.0, delta * 14.0)
		if _score.volume_db < -55.0:
			_score.stop()


func _loud_now() -> bool:
	return heard.any(func(h: Array) -> bool: return h[0].begins_with("shot") and _clock - h[1] < 5.0)


func _listen(t: Town) -> void:
	var ppm := main.rig.ppm()
	var near := ppm >= NEAR
	var mine := main.playing or not main._staged.is_empty()
	var slow := mine and main._between >= LONG or not main._staged.is_empty()
	var all: PackedFloat32Array = main.sim.stage_heard(main.rig.position.x, main.rig.position.y, REACH)
	_living = 0
	_undead = 0
	var beside := INF
	var car := 0.0
	var alive := {}
	for k in range(0, all.size(), 5):
		var what := int(all[k])
		var at := Vector2(all[k + 1], -all[k + 2])
		var much: float = all[k + 3]
		var id := int(all[k + 4])
		match what:
			10:
				if in_sight(at):
					_undead += 1
					beside = minf(beside, at.distance_to(main.rig.position))
			11:
				_living += int(in_sight(at))
			12:
				car = maxf(car, 1.0 / (1.0 + pow(_far(at) / 16.0, 1.6)))
		if not near or not slow:
			continue
		match what:
			1:
				_at("shot0", at, 1.0, 85.0, randf_range(0.95, 1.06))
			2:
				_at("shot1", at, 1.0, 110.0, randf_range(0.94, 1.04))
			3, 4:
				_at("blow%d" % (randi() % 2), at, 0.7, 14.0, randf_range(0.9, 1.1))
				if what == 4 and randf() < 0.5:
					_at("snarl%d" % (randi() % 2), at, 0.7, 20.0, randf_range(0.85, 1.05))
				if what == 4 and randf() < 0.4:
					_at("cry%d" % (id % 2), at, 0.7, 34.0, 0.86 + 0.05 * float(id % 7))
			5:
				_at("wood", at, 0.95, 40.0)
			6:
				_at("wreck", at, 0.95, 60.0)
			10:
				var key := -1 - id
				alive[key] = true
				if not _voices.has(key):
					_voices[key] = _clock + randf_range(0.5, 9.0)
				elif _clock > _voices[key]:
					_voices[key] = _clock + randf_range(5.0, 15.0) * (0.7 if much > 0.5 else 1.2)
					_at("moan%d" % (id % 5), at, 0.62, 17.0, 0.84 + 0.04 * float(id % 9))
				if much > 0.5 and _step(key, 0.95):
					_at("drag", at, 0.20, 9.0, randf_range(0.8, 1.15))
			11:
				alive[id] = true
				if _step(id, clampf(0.72 / maxf(much, 0.4), 0.24, 0.8)):
					_at("step%d" % (randi() % 3), at, 0.30, 9.0, randf_range(0.9, 1.1))
	for of: Dictionary in [_voices, _feet]:
		for key: int in of.keys():
			if not alive.has(key) and _clock - of[key] > 6.0:
				of.erase(key)
	# how the place itself sounds
	var night := t._night
	var close := clampf(inverse_lerp(0.3, 9.0, ppm), 0.0, 1.0)
	var within := 0.35 if t.opened >= 0 else 1.0
	var lit := t.counts.size() > 4 and int(t.counts[4]) > 0
	var left := is_free(main.hud.size / 2 - main.rig.lean) and _living == 0 and _undead == 0 and t.counts.size() > 0 and int(t.counts[0]) == 0 and t.marked.size() > 0 and int(t.marked[0]) > 6
	_hush = move_toward(_hush, 1.0 if beside < 42.0 and near else 0.0, 0.05)
	_want.wind = (0.10 + 0.10 * night + (0.16 if left else 0.0)) * lerpf(1.0, 0.6, 1.0 - within) + (1.0 - close) * 0.16
	_want.crickets = 0.17 * smoothstep(0.5, 0.95, night) * close * within * (1.0 - _hush)
	_want.birds = 0.24 * (1.0 - smoothstep(0.05, 0.4, night)) * close * within * (1.0 - 0.85 * _hush)
	_want.hum = 0.12 * close * (1.0 if lit or night < 0.1 and not left else 0.0)
	_want.tubes = 0.07 if t.opened >= 0 and lit else 0.0
	_want.nothing = 0.22 * close if left else 0.10 * _hush * night
	_want.drips = 0.20 * smoothstep(0.55, 1.0, t.wet) * close * within
	_want.rain = 0.42 * t.rain * lerpf(0.4, 1.0, close) * (0.5 if t.opened >= 0 else 1.0)
	_want.engine = 0.34 * car if near and slow else 0.0
	_play_on(near and mine, left, beside, night)


func _step(key: int, every: float) -> bool:
	if _feet.has(key) and _clock < _feet[key]:
		return false
	_feet[key] = _clock + every
	return true


## Seldom, and only of what one sees anyway: something near in the dark that has not found anybody, or a place where
## nobody is left.
func _play_on(on: bool, left: bool, beside: float, night: float) -> void:
	if not on or not music or _score.playing or _since < APART:
		_dread = 0.0
		return
	_dread += 0.12 if (beside > 14.0 and beside < 60.0 and night > 0.6 and _living > 0) or left else -0.12
	_dread = maxf(_dread, 0.0)
	if _dread < 7.0:
		return
	_dread = 0.0
	_since = 0.0
	_score.stream = _sound("after" if left else "unease")
	_score.volume_db = -34.0
	_score.play()
