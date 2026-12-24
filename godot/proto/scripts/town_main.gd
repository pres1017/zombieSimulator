class_name TownMain
extends Main
## The prototype of Phase 3F (docs/phase-3f-prototype.md): the app of 3E, with another world to look
## at, another camera and quieter controls. Runs, saves and the engine are the same.

## Ticks (five minutes) a second.
const PACES: Array = [[1.0 / 75.0, "4\u00d7"], [0.04, "12\u00d7"], [0.2, "1 min/s"], [1.0, "5 min/s"], [6.0, "30 min/s"], [0.0, "Fastest"]]


## A building opens from so many pixels to the meter on.
const OPEN_FROM := 7.0
const SIZES: Array[String] = ["large", "medium", "small"]
var _quality := 1
## Until the engine is to go on, s: what the last tick brought is shown to its end first.
var _wait := -1.0
var _tick := -1
## The floor chosen to be seen.
var _floor := 0
## Ticks may come faster than people can walk: when that stops, they still walk to where they are, s.
var _settling := 0.0


func _ready() -> void:
	speeds = PACES
	speed = 2
	closeness = [0.0, 0.2, 0.8, 3.0, 9.0, 24.0]
	super()
	for a in OS.get_cmdline_user_args():
		if a.begins_with("--scene=") or a.begins_with("--film=") or a.begins_with("--pan="):
			_tool = load("res://proto/scripts/tools/%s.gd" % a.trim_prefix("--").get_slice("=", 0)).new()
			_tool.main = self
			add_child(_tool)


func tool_script(name_: String) -> String:
	return "res://proto/scripts/tools/check.gd" if name_ == "check" else super(name_)


func make_world() -> World:
	var t := Town.new(sim)
	t.quality = _quality
	return t


func make_rig() -> Rig:
	var r := TownRig.new()
	(world as Town).rig = r
	return r


func make_names() -> Names:
	return TownNames.new()


func make_hud() -> Hud:
	var h := TownHud.new(sim)
	h.turned.connect(func() -> void: (rig as TownRig).turn())
	h.slower_pressed.connect(func() -> void: set_speed(maxi(speed - 1, 0)))
	h.speed_pressed.connect(func() -> void:
		# (Main goes round; here fastest is the end)
		if speed == speeds.size() - 1:
			speed = speeds.size() - 2)
	var finer := Look.button("Pixels: " + SIZES[_quality], func() -> void: pass)
	finer.pressed.connect(func() -> void:
		_quality = (_quality + 1) % SIZES.size()
		(world as Town).quality = _quality
		finer.text = "Pixels: " + SIZES[_quality]
		_stale = true)
	h.device.buttons.add_child(finer)
	return h


## A tick is five minutes and at the slowest takes most of a minute to be shown. So to pause is to
## stand still in the middle of one, and to go on, at whatever pace, goes on from there.
func set_playing(on: bool) -> void:
	var pace: float = speeds[speed][0]
	playing = on
	sim.pause()
	_wait = -1.0
	_settling = 4.5 if not on and _between < 1.5 else 0.0
	if on:
		_between = 1.0 / pace if pace > 0.0 else 0.05
		_arrived = _share * _between
		_wait = (1.0 - _share) * _between
	hud.set_playing(on, speeds[speed][1])


func _process(delta: float) -> void:
	if world != null and not playing and _share < 1.0 and sim.tick() == _tick:
		_arrived -= delta
	_tick = sim.tick() if world != null else -1
	if not playing or world == null:
		_wait = -1.0
	if _wait >= 0.0:
		_wait -= delta
		if _wait < 0.0:
			sim.play(speeds[speed][0])
	if world != null and playing:
		(world as Town).time += delta
		if rig.zoom.x > 0.1:
			_stale = true
	elif world != null and _settling > 0.0:
		_settling -= delta
		(world as Town).time += delta
		_stale = true
	elif world != null and not (world as Town).settled():
		_stale = true
	if world != null:
		_open_up()
	super(delta)


## Which building is open: the one that was chosen, or the one that whoever is followed is in.
func _open_up() -> void:
	var t := world as Town
	var kind := hud.card.kind
	var b := -1
	var floor_wanted := 0
	if rig.zoom.x >= OPEN_FROM:
		if kind == 3:
			b = hud.card.id
			floor_wanted = _floor
		elif kind == 0 or kind == 1:
			var at := sim.stage_place(kind, hud.card.id)
			if is_finite(at.x) and at.w >= 0.0:
				b = int(at.w)
				floor_wanted = sim.stage_floor(kind, hud.card.id)
	t.open(b, floor_wanted)
	if t.is_opening():
		_stale = true


func drawn() -> Array:
	return Array((world as Town).counts)


func redraw() -> void:
	var t := Time.get_ticks_usec()
	(world as Town).lasts = _between
	var who := sim.stage_place(hud.card.kind, hud.card.id) if rig.follow.is_valid() and hud.card.kind <= 1 else Vector4(NAN, 0, 0, 0)
	(world as Town).watched = Vector2(who.x, who.z) if is_finite(who.x) and who.w == -1.0 else Vector2.INF
	world.show_view(rig.view(), rig.ppm(), _share)
	draw_us = Time.get_ticks_usec() - t
	var n := _names as TownNames
	n.mark = sim.stage_place(hud.card.kind, hud.card.id) if hud.card.kind >= 0 else Vector4(NAN, 0, 0, 0)
	if hud.card.kind == 3 and (world as Town).opened == hud.card.id:
		n.mark.x = NAN # (one sees which)
	n.portrait = sim.stage_portrait()
	n.larger = (world as Town).larger
	n.queue_redraw()


func _tapped(place: Vector2, reach: float) -> void:
	var r := rig as TownRig
	var hit := Vector2i(-1, -1)
	if r.zoom.x >= Town.FAR_FROM:
		hit = sim.stage_touch(place, r.up(), maxf(reach, 0.9))
	if hit.x < 0 and r.zoom.x < 0.3:
		for k in world.towns.size():
			var t: Dictionary = world.towns[k]
			if t.at.distance_to(place) < maxf(t.r, reach * 1.5):
				hit = Vector2i(4, k)
	if hit.x < 0:
		hud.back()
		return
	_open_card(hit.x, hit.y)


func _open_card(kind: int, id: int) -> void:
	super(kind, id)
	_floor = 0
	sim.stage_choose(kind, id)


func _where(kind: int, id: int) -> Vector2:
	var p := sim.stage_place(kind, id)
	return Vector2(p.x, p.z)


func show_one(kind: int, id: int) -> void:
	_open_card(kind, id)
	hud.card.visible = true
	rig.lean = hud.covered()
	var at := _where(kind, id)
	if at.is_finite():
		rig.go(at, maxf(rig.ppm(), 20.0 if kind <= 1 else (_whole(id) if kind == 3 else 0.8)))
	if kind <= 1:
		follow(true)


## So close that all of a building is in view.
func _whole(b: int) -> float:
	var s := sim.stage_size(b)
	var room := get_viewport().get_visible_rect().size
	return clampf(minf(room.x * 1.45 / (s.x + s.y), room.y * 1.1 / (s.x + s.y)), OPEN_FROM + 0.5, 30.0)


func follow(on: bool) -> void:
	var kind := hud.card.kind
	var id := hud.card.id
	rig.follow = (func() -> Vector2: return _where(kind, id)) if on else Callable()
	hud.card.set_following(on)
	if on and rig.ppm() < 5.0:
		var at := _where(kind, id)
		if at.is_finite():
			rig.go(at, 20.0)
