class_name TownMain
extends Main
## The prototype of Phase 3F (docs/phase-3f-prototype.md): the app of 3E, with another world to look
## at, another camera and quieter controls. Runs, saves and the engine are the same.

## Ticks (five minutes) a second, and how much of their time goes by in one of ours.
const PACES: Array = [[1.0 / 300.0, "Real time"], [1.0 / 75.0, "4 s/s"], [1.0 / 30.0, "10 s/s"], [0.1, "30 s/s"],
		[0.2, "1 min/s"], [1.0, "5 min/s"], [6.0, "30 min/s"], [0.0, "Fastest"]]


## So many ticks gone by in seconds are worth a word on what happened in them.
const MISSED := 72
## A building opens from so many pixels to the meter on.
const OPEN_FROM := 7.0
const SIZES: Array[String] = ["large", "medium", "small"]
var _quality := 1
## Until the engine is to go on, s: what the last tick brought is shown to its end first.
var _wait := -1.0
var _tick := -1
## The floor chosen to be seen.
var _floor := 0
## The staged scene that is shown instead of the run: its step as the engine's side tells it, which one,
## and s until the next step.
var _staged := {}
var _scene := 0
## Where the camera was when the look was changed (`_stands`), until the run is open again.
var _stood := {}
## The run is being saved before it is opened in the other look.
var _changing := false
var _next := 0.0
## Ticks may come faster than people can walk: when that stops, they still walk to where they are, s.
var _settling := 0.0
## The camera that finds its own way, when asked for.
var ears := Ears.new()
var director := Director.new()
## Whom and what one keeps an eye on.
var watching := Watching.new()
## Since when it goes on by hours, or -1.
var _hours_from := -1
## The ordinary hours go by until this tick, or -1.
var _skip_to := -1


func _ready() -> void:
	var kept := Director.settings()
	era(int(kept.get("era", 5)) == 5)
	Town.PIXEL.assign(Town.PIXELS[clampi(int(kept.get("pixels", 1)), 0, 2)][1])
	speeds = PACES
	speed = 4
	closeness = [0.0, 0.2, 0.8, 3.0, 9.0, 24.0]
	super()
	director.main = self
	Director.read_way()
	var lit: Variant = Director.settings().get("highlight", [])
	Town.made_out = lit if lit is Array else []
	if arg("light") != "": # (for films and pictures: undead+special+living)
		Town.made_out = Array(arg("light").split("+"))
	Director.way = arg("way", Director.way) # (for films and checks)
	add_child(director)
	ears.main = self
	add_child(ears)
	answered.connect(director.take)
	watching.main = self
	add_child(watching)
	answered.connect(watching.take)
	watching.alert.connect(func(a: Dictionary) -> void: (hud as TownHud).alarm(a))
	for a in OS.get_cmdline_user_args():
		if a.begins_with("--scene=") or a.begins_with("--film=") or a.begins_with("--pan=") or a.begins_with("--rooms="):
			_tool = load("res://proto/scripts/tools/%s.gd" % a.trim_prefix("--").get_slice("=", 0)).new()
			_tool.main = self
			add_child(_tool)


func tool_script(name_: String) -> String:
	return "res://proto/scripts/tools/%s.gd" % name_ if name_ in ["check", "bench", "both"] else super(name_)


func make_world() -> World:
	var t := Town.new(sim)
	t.quality = _quality
	return t


## Shows another of the four treatments (Town.TREATMENTS).
func treat(which: int) -> void:
	var other := (which ^ Town.treatment) & 2 != 0
	Town.treatment = which
	if other and world != null:
		# another town over the same run: its buildings, trees and people are made anew
		var was := world as Town
		var now := make_world() as Town
		now.quality = was.quality
		now.time = was.time
		now.lasts = was.lasts
		now.go_on(was)
		remove_child(was)
		was.queue_free()
		world = now
		add_child(world)
		move_child(world, rig.get_index())
		now.rig = rig as TownRig
		_names.world = world
		if _staged.is_empty():
			now.open(was.opened, was.floor_)
			# (the light of the hour, and how the buildings are, come with a tick, and none may come)
			now.set_hour(was.hour)
			now.renew()
		else:
			# (a staged scene goes on from the step it was at)
			var step: int = _staged.step
			_staged = sim.stage_play(_scene)
			if step > 0:
				_staged = sim.stage_step(step)
			_next = _staged.holds
			now.held = _staged.hour
			now.set_hour(0.0)
			now.renew()
	_told = -1
	_stale = true


## The other look, and the run in it as it was.
func other_era(on: bool) -> void:
	if _changing:
		return
	var dir := run_dir if world != null else ""
	var save := -1
	if dir != "":
		end_scene()
		set_playing(false)
		_changing = true
		var why := await saved()
		_changing = false
		if world == null or run_dir != dir: # (it failed meanwhile, and that was said; or another run was opened)
			return
		if why != "":
			menu.visible = false
			hud.notice("The look is as it was: the run could not be saved first. %s" % why.replace(run_dir + "/", ""), 15.0)
			return
		_stood = _stands()
		save = stands_on()
		leave()
	Director.keep_setting("era", 5 if on else 4)
	era(on)
	(menu as TownMenu).dress()
	menu.first()
	if dir != "":
		open(dir, save)


## Where the camera is and with whom, for after the run was opened anew in the other look.
func _stands() -> Dictionary:
	var r := rig as TownRig
	var c := hud.card
	return {"at": r.position - r.ground(r.lean), "ppm": r.ppm(), "turned": r.turned, "tilted": r.tilted, "floor": _floor,
		"card": [c.kind, c.id] if c.visible else [], "follows": r.follow.is_valid(),
		"watch": director.who if director.on else -1, "chosen": director.chosen}


func _arrive() -> void:
	super()
	if _stood.is_empty():
		return
	var was := _stood
	_stood = {}
	var r := rig as TownRig
	if was.watch >= 0:
		watch_from(was.watch, not was.chosen)
	elif not was.card.is_empty():
		_open_card(was.card[0], was.card[1])
		hud.card.visible = true
		_floor = was.floor
		follow(was.follows and was.card[0] <= 1)
	r.face(was.turned)
	r.tilted = was.tilted
	r.lean = hud.covered()
	r.go(was.at, was.ppm, true)


## The look of Phase 5, or the one before it.
func era(on: bool) -> void:
	Town.horror = on
	Look.era = on
	TownRig.deep = on
	if world != null:
		(world as Town).skin()
		(world as Town).set_hour((world as Town).hour)
	_stale = true


func make_rig() -> Rig:
	var r := TownRig.new()
	(world as Town).rig = r
	r.touched.connect(func() -> void:
		r.taken = r.taken or director.on
		stop_watching())
	return r


func make_names() -> Names:
	return TownNames.new()


func make_menu() -> Menu:
	var m := TownMenu.new(sim)
	m.place.connect(func(b: int) -> void:
		menu.visible = false
		show_one(3, b))
	m.scene.connect(func(k: int) -> void:
		menu.visible = false
		play_scene(k))
	m.spot.connect(func(at: Vector2) -> void:
		menu.visible = false
		end_scene()
		hud.back()
		rig.follow = Callable()
		rig.go(at, 9.0))
	m.era.connect(other_era)
	m.report.connect(func() -> void:
		menu.visible = false
		open_report())
	m.compare.connect(func(on: bool) -> void:
		menu.visible = false
		(hud as TownHud).show_looks(on)
		if not on:
			(rig as TownRig).hold(true)
			treat(Town.CHOSEN))
	return m


func make_hud() -> Hud:
	var h: TownHud = EraHud.new(sim) if Look.era else TownHud.new(sim)
	h.place = menu.about.get("where", "")
	watching.open(run_dir, int(status.get("tick", 0)))
	h.watching_ = watching
	(h.card as TownCard).marked = watching.has
	(h.card as TownCard).mark_wanted.connect(func(k: int, i: int, name_: String) -> void:
		if not watching.turn(k, i, name_):
			h.notice("%d are marked already: take a mark from one of them first." % Watching.MOST))
	h.steps.shows.connect(func(at: Vector2) -> void:
		# (kept to, for how much of the picture is covered changes with what is said)
		rig.follow = func() -> Vector2: return at
		rig.go(at, clampf(rig.ppm(), 9.0, 16.0)))
	h.steps.closed.connect(func() -> void:
		rig.follow = Callable()
		h.stepping(false)
		_stale = true)
	h.steps_wanted.connect(step_through)
	h.skip_wanted.connect(skip)
	h.report_wanted.connect(open_report)
	h.report_shown.connect(to_crossing)
	h.playback.rig = rig as TownRig
	if h is EraHud:
		(h as EraHud).rig_ = rig
		(h as EraHud).ears = ears
	_maps.add_child(h.playback.ground)
	_maps.move_child(h.playback.ground, 0)
	h.tree_exited.connect(h.playback.ground.queue_free)
	h.past_shown.connect(func(on: bool) -> void:
		rig.follow = Callable()
		(_names as TownNames).of_then = on
		_names.visible = true
		var t := world as Town
		t.empty = on
		t.held = 13.0 if on else -1.0
		t.set_hour(fmod(sim.minute() / 60.0, 24.0))
		_stale = true)
	h.report.details_wanted.connect(func() -> void:
		h.report.close()
		menu.visible = true
		menu.details())
	h.floor_wanted.connect(func(by: int) -> void:
		var t := world as Town
		if hud.card.kind == 3 or not _staged.is_empty():
			_floor = clampi(t.floor_ + by, 0, t.floors - 1))
	h.spot_wanted.connect(func(at: Vector2) -> void:
		follow(false)
		rig.go(at, maxf(rig.ppm(), 14.0)))
	h.scene_again.connect(func() -> void: play_scene(_scene))
	h.scene_over.connect(end_scene)
	h.scene_step.connect(step_scene)
	h.look_wanted.connect(treat)
	# (each run opened gets controls of its own)
	h.ready.connect(func() -> void: h.show_looks((menu as TownMenu).comparing))
	h.hold_back.connect(func(on: bool) -> void: (rig as TownRig).hold(on))
	h.smaller_wanted.connect(func(on: bool) -> void:
		Town.smaller = on
		_stale = true) # (also while it stands still)
	h.turned.connect(func() -> void: (rig as TownRig).turn())
	h.slower_pressed.connect(func() -> void: set_speed(maxi(speed - 1, 0)))
	h.watch_wanted.connect(watch_from)
	h.watch_over.connect(stop_watching)
	director.cast.connect(h.show_cast)
	director.said.connect(h.caption)
	director.dark.connect(h.darken)
	h.cast_pressed.connect(func(p: int) -> void:
		stop_watching()
		show_one(0, p))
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
	h.device.buttons.add_child(Look.button("Compare close-range looks", func() -> void:
		menu.visible = true
		(menu as TownMenu).looks()))
	return h


## The camera goes its own way from here on: with `p`, whom the player has chosen, or with a story that it finds (-1).
func watch_from(p: int, found := false) -> void:
	end_scene()
	for k in 4: # (a page, a list over it, the sheet)
		hud.back()
	hud.card.close_card()
	(hud as TownHud).watching(true)
	director.start(p, found)


## Goes through what has been, one thing after another; the run stands still meanwhile.
func step_through(all: Array, at: int, person: int) -> void:
	stop_watching()
	set_playing(false)
	for k in 3: # (a page, the sheet)
		hud.back()
	hud.card.close_card()
	rig.follow = Callable()
	var h := hud as TownHud
	h.steps.rig = rig as TownRig
	h.stepping(true)
	h.steps.open(all, at, person)


## What has come of it all, down to those the player followed.
func open_report() -> void:
	stop_watching()
	set_playing(false)
	watching.store()
	(hud as TownHud).report.open(menu.about.get("where", "the county"), watching.followed())


## Where one looked before the report was opened: the place, how near, and which way round.
var _before: Array = []


## The report lies over the crossroads one began at, in the light of that evening; and back.
func to_crossing(on: bool) -> void:
	var t := world as Town
	var r := rig as TownRig
	t.held = 19.4 if on else -1.0
	t.set_hour(fmod(sim.minute() / 60.0, 24.0))
	_names.visible = not on
	rig.follow = Callable()
	_stale = true
	if not on:
		if not _before.is_empty():
			r.face(_before[2])
			r.lean = Vector2.ZERO
			r.go(_before[0], _before[1], true)
			r.lean = _before[3]
		_before = []
		return
	if _before.is_empty(): # (or it was laid aside for a while)
		_before = [r.position, r.ppm(), r.turned, r.lean]
	r.face(0.0)
	var known: Variant = Backdrop.CROSSINGS.get(menu.about.get("county", ""))
	var at: Vector2 = Vector2(known.x, -known.y) if known != null else world.towns[0].at
	(hud as TownHud).report.place = "The same crossing" if known != null else world.towns[0].name
	var s := Backdrop.square(hud.size)
	# (the crossing where the picture has it, and as large, but on a wide screen no nearer than it is good to see)
	r.lean = hud.size / 2 - s.get_center()
	r.go(at, minf(s.size.x / Backdrop.ACROSS, 9.0), true)


## The hours until the outbreak begins go by as all others do, only as fast as they can.
func skip() -> void:
	var to: Variant = status.get("begins")
	if to == null or sim.tick() >= int(to):
		return
	stop_watching()
	set_playing(false)
	_settling = 0.0
	_between = 0.05
	_skip_to = int(to)
	sim.until(_skip_to)
	hud.notice("The day goes by", INF)


## Whether there is a day to skip, and whether it is over.
func _look_at_ends() -> void:
	var h := hud as TownHud
	var to: Variant = status.get("begins")
	h.show_skip(to != null and sim.tick() < int(to) and _skip_to < 0 and _staged.is_empty())
	if _skip_to >= 0 and sim.tick() >= _skip_to:
		_skip_to = -1
		hud.notice(Hud.clock(sim.minute()), 4.0)
	var how: Variant = status.get("outcome")
	if how != null and how != watching.over and sim.tick() == int(status.get("tick", -1)) and _staged.is_empty():
		watching.over = how
		watching.store()
		stop_watching()
		set_playing(false)
		h.tell_over(how)


## And is the player's again, where it is.
func stop_watching() -> void:
	if not director.on:
		return
	var who := director.with()
	director.stop()
	rig.follow = Callable()
	(hud as TownHud).watching(false)
	if who >= 0:
		_open_card(0, who)
	hud.set_playing(playing, speeds[speed][1])


## Another pace, taken by the camera.
func pace(k: int) -> void:
	set_speed(k)


## After hours have gone by in seconds one may want to know what happened in them.
func _by_hours(on: bool) -> void:
	if on == (_hours_from >= 0):
		return
	var from := _hours_from
	_hours_from = seen_tick() if on else -1
	if not on and seen_tick() - from >= MISSED:
		var hours := (seen_tick() - from) / 12
		(hud as TownHud).alarm({"head": "%d hours went by" % hours if hours < 48 else "%d days went by" % (hours / 24), "text": "See what happened meanwhile", "kind": -1, "id": from, "why": "hours"})


## A tick is five minutes, and in real time it takes as long to be shown. So to pause is to
## stand still in the middle of one, and to go on, at whatever pace, goes on from there.
func set_playing(on: bool) -> void:
	if on:
		end_scene()
		(hud as TownHud).steps.close()
	if _skip_to >= 0:
		_skip_to = -1
		hud.notice("", 0.0)
	_by_hours(on and speed >= PACES.size() - 2 and not director.on)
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
	# (stopped in the middle of a step, but at the quicker paces, where all come to its end)
	if world != null and not playing and _share < 1.0 and sim.tick() == _tick and _settling <= 0.0:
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
		_look_at_ends()
	if world != null and not _staged.is_empty():
		_act(delta)
	elif world != null:
		_open_up()
	super(delta)


## Which building is open: the one that was chosen, or the one that whoever is followed is in.
func _open_up() -> void:
	var t := world as Town
	var kind := 0 if director.on else hud.card.kind
	var id := director.who if director.on else hud.card.id
	var b := -1
	var floor_wanted := 0
	if rig.zoom.x >= OPEN_FROM:
		if kind == 3:
			b = hud.card.id
			floor_wanted = _floor
		elif kind == 0 or kind == 1:
			b = sim.stage_about(kind, id)
			floor_wanted = maxi(sim.stage_floor(kind, id), 0) if b >= 0 else 0
	t.open(b, floor_wanted)
	if t.is_opening():
		_stale = true
	(hud as TownHud).show_floors(t.floor_ if t.opened >= 0 and kind == 3 else -1, t.floors)


# --- staged scenes ------------------------------------------------------------

## Show one of the made-up scenes (sim_host::proto::staged) in place of the run, which stands still.
func play_scene(k: int) -> void:
	stop_watching()
	end_scene()
	set_playing(false)
	hud.back()
	var d := sim.stage_play(k)
	if d.is_empty():
		hud.notice("This county has no building for that scene.")
		return
	_staged = d
	_scene = k
	_floor = 0
	_next = d.holds
	rig.follow = Callable()
	_show_staged()
	var t := world as Town
	t.reopen()
	t.renew()


func _show_staged() -> void:
	(hud as TownHud).show_scene(sim.stage_scenes()[_scene], _staged.text, _staged.step + 1, _staged.steps)
	var t := world as Town
	if t.held != _staged.hour:
		t.held = _staged.hour
		t.set_hour(0.0)
	rig.lean = hud.covered()
	if _staged.open:
		rig.go(_staged.at, _whole(_staged.b) * 0.92 * _staged.close)
	elif _staged.step == 0:
		# (from one place for all of it: a street and the houses along it)
		var room := get_viewport().get_visible_rect().size
		rig.go(_staged.at, clampf(maxf(room.y / 105.0, minf(room.x / 74.0, room.y / 58.0)) * _staged.close, 5.0, 16.0))


## To the step before or after, at once.
func step_scene(by: int) -> void:
	if _staged.is_empty():
		return
	var to := clampi(_staged.step + by, 0, _staged.steps - 1)
	if to == _staged.step:
		return
	_staged = sim.stage_step(to)
	_next = _staged.holds
	var t := world as Town
	t.reopen()
	_show_staged()
	t.renew()


func end_scene() -> void:
	if _staged.is_empty():
		return
	_staged = {}
	sim.stage_end()
	var t := world as Town
	t.held = -1.0
	t.open(-1)
	t.reopen()
	t.renew()
	t.set_hour(fmod(sim.minute() / 60.0, 24.0))
	(hud as TownHud).show_scene("", "", 0, 0)
	_stale = true


func _act(delta: float) -> void:
	var t := world as Town
	t.time += delta
	_stale = true
	# (it begins when the roof is off)
	t.open(_staged.b if _staged.open else -1, _floor)
	if t.is_opening() or menu.visible:
		return
	_next -= delta
	if _next <= 0.0 and _staged.step + 1 < _staged.steps:
		_staged = sim.stage_next()
		_next = _staged.holds
		_show_staged()
		t.renew()


var _looked_about := 0
var _lived := 1.0


func _tell_time() -> void:
	super()
	var t := world as Town
	if not t.wet_held:
		t.wet = Town.wetness(minute(), sim.stage_rain())
	if not Town.horror:
		return
	var sky := Town.sky(minute(), sim.stage_rain(), int(menu.about.get("seed", 0)))
	var now := Time.get_ticks_msec()
	if now >= _looked_about: # (twice a second is enough to see whether a street is lived in)
		_looked_about = now + 500
		var how := sim.stage_life(rig.position)
		_lived = smoothstep(0.3, 1.0, how) if how >= 0.0 else 0.8
	var was := [t.life, t.cloud, t.rain, t.fog]
	# (one comes into another street, and the light changes on the way)
	t.life = _lived if t.life_new else move_toward(t.life, _lived, get_process_delta_time() * 0.6)
	t.life_new = false
	t.cloud = sky[0]
	t.rain = sky[1]
	t.fog = sky[2]
	if t.sky_held.size() == 3:
		t.cloud = t.sky_held[0]
		t.rain = t.sky_held[1]
		t.fog = t.sky_held[2]
	if was != [t.life, t.cloud, t.rain, t.fog]:
		t.set_hour(t.hour)
	else:
		t._rains()


func leave() -> void:
	director.stop()
	watching.store()
	watching.close()
	_hours_from = -1
	_staged = {}
	super()


func to_menu() -> void:
	watching.store()
	(hud as TownHud).steps.close()
	stop_watching()
	end_scene()
	super()


func going(kind: int, id: int) -> int:
	return sim.stage_going(kind, id)


func on_floor() -> int:
	var t := world as Town
	return t.floor_ if hud.card.kind == 3 and t.opened == hud.card.id and t.floors > 1 else -1


func _tell() -> void:
	super()
	# (whoever is on the sheet is looked at)
	var card := hud.card as TownCard
	var w := card.whose()
	if hud.card.visible and w.y >= 0 and w.x >= 0:
		watching.looks_at(w.x, w.y, card.told_to())
		if w.x == 0 and playing:
			watching.stays_with(w.y, get_process_delta_time())
	elif director.on:
		watching.looks_at(0, director.who, director.seen_to())
		if playing:
			watching.stays_with(director.who, get_process_delta_time())
	(hud as TownHud).page.keep_up(seen_tick())
	(hud as TownHud).unfolding.keep_up(seen_tick(), get_process_delta_time())


## The camera on its own way, that camera going from one to another far off every second and a half, the sheet
## with all of a story, all the news since it began, the closing report, and the county played back.
func measured_views() -> Dictionary:
	var h := hud as TownHud
	var cuts: Array[Timer] = []
	var c := sim.census()
	var all := int(c.living + c.dead + c.gone)
	var cut := func() -> void:
		if director.on:
			director._go(randi() % maxi(all, 1), "measured", true)
	var of := func() -> int: return director.who if director.who >= 0 else 0
	return {
		"camera": [func() -> void: watch_from(-1), stop_watching],
		"camera, a cut every 1.5 s": [func() -> void:
			watch_from(of.call())
			cuts.append(Timer.new())
			add_child(cuts[0])
			cuts[0].timeout.connect(cut)
			cuts[0].start(1.5), func() -> void:
			cuts[0].queue_free()
			stop_watching()],
		"a story": [func() -> void:
			show_one(0, of.call())
			(h.card as TownCard).pull(2), func() -> void: h.back()],
		"since it began": [func() -> void:
			h.show_panel(h.news)
			h.news_of("since", 0), func() -> void: h.back()],
		"the report": [func() -> void:
			open_report()
			while h.report.visible and h.report.told.is_empty():
				await get_tree().process_frame, func() -> void: h.back()],
		"the county played back": [func() -> void:
			open_report()
			while h.report.visible and h.report.told.is_empty():
				await get_tree().process_frame
			# (of a run whose beginning is a riddle there is nothing to be seen)
			h.report.playback_wanted.emit(h.report.told.get("turns", []), false)
			while h.playback._asked >= 0:
				await get_tree().process_frame, func() -> void:
			h.back()
			h.back()],
	}


func drawn() -> Array:
	return Array((world as Town).counts)


func redraw() -> void:
	var t := Time.get_ticks_usec()
	(world as Town).lasts = _between if _staged.is_empty() else float(_staged.lasts)
	var kind := 0 if director.on else hud.card.kind
	var id := director.who if director.on else hud.card.id
	var who := sim.stage_place(kind, id) if rig.follow.is_valid() and kind <= 1 else Vector4(NAN, 0, 0, 0)
	(world as Town).watched = Vector2(who.x, who.z) if is_finite(who.x) and who.w == -1.0 else Vector2.INF
	world.show_view(rig.view(), rig.ppm(), _share)
	draw_us = Time.get_ticks_usec() - t
	var n := _names as TownNames
	n.mark = sim.stage_place(kind, id) if kind >= 0 else Vector4(NAN, 0, 0, 0)
	if hud.card.kind == 3 and (world as Town).opened == hud.card.id:
		n.mark.x = NAN # (one sees which)
	n.portrait = sim.stage_portrait()
	n.larger = (world as Town).larger
	n.queue_redraw()


func _tapped(place: Vector2, reach: float) -> void:
	if not _staged.is_empty():
		return # (nobody in it has a story to tell)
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
	end_scene()
	if hud.card.kind != kind or hud.card.id != id:
		_floor = 0
	super(kind, id)
	sim.stage_choose(kind, id)


func _where(kind: int, id: int) -> Vector2:
	var p := sim.stage_place(kind, id)
	return Vector2(p.x, p.z)


func show_one(kind: int, id: int) -> void:
	stop_watching()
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
