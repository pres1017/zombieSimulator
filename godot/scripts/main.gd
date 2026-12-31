class_name Main
extends Node
## Holds the run and the screens together, and minds the app's comings and goings.
## With `-- --tour=DIR`, `--bench=FILE`, `--both=FILE` or `--check` it drives itself (scripts/tools).

## An answer nobody on the screen waited for.
signal answered(number: int, json: String)
## A save that was asked for is on the disk (`why` is empty), or failed.
signal save_done(number: int, why: String)

## Ticks (five minutes) a second, and what the button says.
const SPEEDS: Array = [[0.5, "2 min/s"], [1.0, "5 min/s"], [3.0, "15 min/s"], [8.0, "40 min/s"], [0.0, "Fastest"]]
## The engine keeps the ways it has worked out: with fewer of them the same things happen, in a
## third of the memory (docs/engine-phase3-e.md).
const ROUTES_KEPT := 150

var sim := SimHost.new()
var device := Device.new()
var status := {}
var run_dir := ""
var world: World
var rig: Rig
var hud: Hud
var menu: Menu
var playing := false
var speed := 1
var speeds: Array = SPEEDS
## Where tools/bench.gd measures: pixels to the meter, 0 for the whole county.
var closeness: Array[float] = [0.0, 0.2, 0.8, 3.0]
## What finding out what is in view and handing it over took, for the last frame.
var draw_us := 0
## What taking over the newest tick took, last frame (us).
var poll_us := 0
## The run is only being tried out (tools/bench.gd): the player's keys wait.
var measuring := false
## How often the app went out of sight.
var away := 0

var _names: Names
var _about := {}
var _ui := CanvasLayer.new()
var _maps := CanvasLayer.new()
var _wait_status := 0.0
var _card_due := 0.0
var _arrived := 0.0
var _between := 1.0
var _share := 1.0
## The minute that the clock shows.
var _told := -1
## What happened in the step that is being played, and how things stand after it: told when it is over.
var _news: Array[Dictionary] = []
var _census := {}
var _stale := true
var _was_size := Vector2.ZERO
var _tool: Node
## The save the player asked for and has not heard of yet.
var _saving := -1


func _ready() -> void:
	get_tree().auto_accept_quit = false
	var w := get_window()
	if OS.has_feature("mobile"):
		w.content_scale_factor = clampf(DisplayServer.screen_get_dpi() / 160.0, 1.0, 4.0)
		Engine.max_fps = 60
	DirAccess.make_dir_recursive_absolute(ProjectSettings.globalize_path(Menu.RUNS))
	add_child(_maps)
	_maps.layer = 1
	_ui.layer = 2
	add_child(_ui)
	var bad := sim.lay_out(ProjectSettings.globalize_path("user://county"))
	menu = make_menu()
	menu.begin.connect(begin)
	menu.open.connect(open)
	menu.resume.connect(func() -> void: menu.visible = false)
	menu.developer.connect(func() -> void:
		menu.visible = false
		hud.show_panel(hud.device))
	_ui.add_child(menu)
	if bad != "":
		menu.trouble("The maps could not be written: " + bad, "")
	print("ZOMSIM ready, engine ", sim.engine_rev())
	for a in OS.get_cmdline_user_args():
		for t: String in ["tour", "bench", "both", "check", "memory", "story"]:
			if a.trim_prefix("--").get_slice("=", 0) == t:
				_tool = load(tool_script(t)).new()
				_tool.main = self
				add_child(_tool)


func tool_script(name_: String) -> String:
	return "res://scripts/tools/%s.gd" % name_


static func arg(name_: String, other := "") -> String:
	for a in OS.get_cmdline_user_args():
		if a.trim_prefix("--").get_slice("=", 0) == name_:
			return a.get_slice("=", 1)
	return other


# --- runs -------------------------------------------------------------------

## `rules`: a named outbreak, or what SetupPage makes of one (sim_host `rules`).
func begin(county: String, rules: Variant, seed_value: int, more := PackedStringArray()) -> void:
	var asked := JSON.stringify(rules if rules is Dictionary else {"severity": rules})
	var name_ := ""
	for c: PackedStringArray in sim.counties():
		if c[0] == county:
			name_ = c[1]
	var how: Dictionary = JSON.parse_string(sim.rules(county, asked))
	leave()
	if how.has("error"):
		menu.visible = true
		menu.trouble(how.error, "")
		return
	var dir := ProjectSettings.globalize_path(Menu.RUNS).path_join(
			"%s-%d-%d" % [county, seed_value, int(Time.get_unix_time_from_system() * 1000)])
	_about = {"name": "%s, %s, seed %d" % [name_, how.name.to_lower(), seed_value], "where": name_, "county": county, "severity": how.severity,
			"rules": how, "seed": seed_value, "begun": Time.get_datetime_string_from_system()}
	var sets := PackedStringArray(["run.seed=%d" % seed_value, "run.routing_cache_trees=%d" % ROUTES_KEPT])
	sets.append_array(more)
	run_dir = dir
	var bad := sim.begin(dir, ProjectSettings.globalize_path("user://county"), county, asked, sets)
	menu.visible = true
	if bad != "":
		menu.trouble(bad, "")
		return
	menu.wait("Peopling the county")


func open(dir: String, save := -1) -> void:
	leave()
	run_dir = dir
	sim.open(dir, save)
	menu.visible = true
	menu.wait("Opening")


## The run opened anew where it was last saved or opened. (Not always at its newest save: an older one can be opened,
## and what came after that is not to be seen, or measured, in its place.)
func again() -> void:
	open(run_dir, stands_on())


func stands_on() -> int:
	var s: Variant = JSON.parse_string(sim.status())
	var n: Variant = s.get("save") if s is Dictionary else null
	return int(n) if n != null else -1


## Ask for a save and wait for it. "" once it is on the disk, or why it is not.
func saved() -> String:
	var mine := sim.save("")
	while true:
		var a: Array = await save_done
		if a[0] < 0:
			return "the run was closed"
		if a[0] == mine:
			await get_tree().process_frame # (it is said in the middle of a frame, and the run may be left now)
			return a[1]
	return ""


## Save the run, let go of it, and clear the screen.
func leave() -> void:
	playing = false
	_saving = -1
	sim.close()
	save_done.emit(-1, "closed") # (nobody is to wait for an answer any more)
	status = {}
	for n: Node in [world, rig, hud, _names]:
		if n != null:
			n.queue_free()
	world = null
	rig = null
	hud = null
	_names = null
	_about = {}
	menu.in_play = false


# What the screen is made of. The Phase 3F prototype (proto/) puts others in their place.
func make_world() -> World:
	return World.new(sim)


func make_rig() -> Rig:
	return Rig.new()


func make_names() -> Names:
	return Names.new()


func make_menu() -> Menu:
	return Menu.new(sim)


func make_hud() -> Hud:
	return Hud.new(sim)


func _arrive() -> void:
	if not _about.is_empty():
		var f := FileAccess.open(run_dir.path_join("about.json"), FileAccess.WRITE)
		if f != null:
			f.store_string(JSON.stringify(_about))
			f.close()
		_about = {}
	var about: Variant = JSON.parse_string(FileAccess.get_file_as_string(run_dir.path_join("about.json")))
	menu.about = about if about is Dictionary else {}
	menu.run_name = menu.about.get("name", "")
	device.run = menu.run_name
	world = make_world()
	add_child(world)
	rig = make_rig()
	add_child(rig)
	rig.make_current()
	rig.start(world.size)
	_names = make_names()
	_names.world = world
	_names.rig = rig
	_maps.add_child(_names)
	hud = make_hud()
	_ui.add_child(hud)
	_ui.move_child(hud, 0)
	rig.tapped.connect(_tapped)
	rig.held.connect(func() -> void: hud.card.set_following(false))
	hud.menu.connect(to_menu)
	hud.play_pressed.connect(func() -> void: set_playing(not playing))
	hud.speed_pressed.connect(func() -> void: set_speed((speed + 1) % speeds.size()))
	hud.save_pressed.connect(func() -> void:
		_saving = sim.save(Hud.clock(sim.minute()))
		hud.notice("Saving…", INF))
	hud.overview.connect(func() -> void:
		rig.overview()
		hud.card.set_following(false))
	hud.wanted.connect(show_one)
	hud.place_wanted.connect(func(at: Vector2) -> void: rig.go(at, maxf(rig.ppm(), 0.8)))
	hud.dev_toggled.connect(func(on: bool) -> void:
		sim.set_dev(on)
		hud.card.ask()
		_census = sim.census()
		_stale = true)
	hud.bench_wanted.connect(func(both: bool) -> void:
		var b: Node = load(tool_script("both" if both else "bench")).new()
		b.main = self
		add_child(b))
	hud.device_text = func() -> String: return Device.text(device.report(sim, status))
	hud.device_samples = device.table
	hud.card.wanted.connect(show_one)
	hud.card.closed.connect(func() -> void:
		sim.choose(-1, -1)
		rig.follow = Callable()
		_stale = true)
	hud.card.followed.connect(follow)
	_share = 1.0
	_told = -1
	_news = []
	set_speed(speed)
	menu.visible = false
	menu.in_play = true
	device.skip()
	device.peak_at_start = snappedf(sim.memory().get("VmHWM", 0) / 1024.0, 0.1)
	print("ZOMSIM in play at tick ", status.get("tick"))
	for n: String in status.get("notices", []):
		hud.notice(n, 12.0)
	device.forget()


func set_playing(on: bool) -> void:
	playing = on
	if on:
		sim.play(speeds[speed][0])
	else:
		sim.pause()
	hud.set_playing(on, speeds[speed][1])


func set_speed(k: int) -> void:
	speed = k
	set_playing(playing)


func to_menu() -> void:
	set_playing(false)
	sim.save("")
	menu.visible = true
	menu.first()


# --- looking ----------------------------------------------------------------

func _tapped(place: Vector2, reach: float) -> void:
	# from far away it is a town that is meant; from nearby whoever or whatever is there
	var far := rig.ppm() < World.BUILDINGS_FROM
	var hit := Vector2i(-1, -1) if far else sim.at(place, reach)
	if hit.x < 0 and rig.ppm() < 0.3:
		for k in world.towns.size():
			var t: Dictionary = world.towns[k]
			if t.at.distance_to(place) < maxf(t.r, reach * 1.5):
				hit = Vector2i(4, k)
	if hit.x < 0:
		hud.back()
		return
	_open_card(hit.x, hit.y)


func _open_card(kind: int, id: int) -> void:
	hud.show_panel(hud.card)
	sim.choose(kind, id)
	hud.card.open(kind, id)
	hud.card.set_following(false)
	rig.follow = Callable()
	_stale = true


## Tell of someone or something, and go there.
func show_one(kind: int, id: int) -> void:
	_open_card(kind, id)
	hud.card.visible = true
	rig.lean = hud.covered()
	var at := sim.place(kind, id, _share)
	if at.is_finite():
		rig.go(at, maxf(rig.ppm(), 2.0 if kind <= 1 else 0.8))
	if kind <= 1:
		follow(true)


func follow(on: bool) -> void:
	var kind := hud.card.kind
	var id := hud.card.id
	rig.follow = (func() -> Vector2: return sim.place(kind, id, _share)) if on else Callable()
	hud.card.set_following(on)
	if on and rig.ppm() < 0.8:
		var at := sim.place(kind, id, _share)
		if at.is_finite():
			rig.go(at, 2.0)


# --- each frame -------------------------------------------------------------

func _process(delta: float) -> void:
	device.frame(delta)
	if world != null:
		device.sample(delta, sim, status)
	_wait_status -= delta
	if _wait_status <= 0.0:
		_wait_status = 0.25
		var s := sim.status()
		status = JSON.parse_string(s) if s != "" else {}
		if status.get("phase") == "failed":
			var why: String = str(status.error)
			var dir := run_dir
			leave()
			menu.visible = true
			menu.trouble(why, dir)
			return
		if hud != null:
			if status.get("save_error") != null and _saving < 0:
				hud.notice("The last save failed: %s. The one before it stands." % status.save_error.replace(run_dir + "/", ""))
			if hud.device.visible:
				hud.device.text.text = Look.plain(hud.device_text.call())
	if world == null:
		if status.get("phase") in ["paused", "playing"] and sim.ready():
			_arrive()
		return
	for a: Array in sim.answers():
		if not hud.card.take(a[0], a[1]) and not hud.take(a[0], a[1]):
			answered.emit(a[0], a[1])
	for a: Array in sim.saves():
		if a[0] == _saving:
			_saving = -1
			hud.notice("Saved" if a[1] == "" else "Not saved: %s" % a[1].replace(run_dir + "/", ""), 5.0 if a[1] == "" else 15.0)
			print("ZOMSIM saved by hand: ", a[1] if a[1] != "" else "ok")
		save_done.emit(a[0], a[1])
	_card_due -= delta
	_arrived += delta
	var t := Time.get_ticks_usec()
	if sim.poll():
		_renew()
	poll_us = Time.get_ticks_usec() - t
	var share := clampf(_arrived / _between, 0.0, 1.0)
	rig.lean = hud.covered()
	var moved := rig.step(delta)
	var size := get_window().get_visible_rect().size
	if moved or share != _share or _stale or size != _was_size:
		_share = share
		_was_size = size
		_stale = false
		_tell_time()
		redraw()
	_tell()


## The time of what is seen: everybody is on the way from the last tick but one to the last, and so
## is the clock. It reaches the engine's when they do.
func minute() -> float:
	return sim.minute() - 5.0 * (1.0 - _share)


## The tick that all have come to who are seen: the last one, or the one before while they move.
func seen_tick() -> int:
	return sim.tick() - (1 if _share < 1.0 else 0)


## How far somebody is on the way there: 0 has not set out, 1 is on the way, 2 has come. The map of
## this app does not tell.
func going(_kind: int, _id: int) -> int:
	return 0 if _share < 1.0 else 2


## The floor that one looks at, of the building on the card.
func on_floor() -> int:
	return -1


func _tell() -> void:
	var at := seen_tick()
	hud.card.keep_up(at, going(hud.card.kind, hud.card.id) if at < sim.tick() and hud.card.kind in [0, 1] else 2, on_floor())
	if at >= sim.tick() and not _census.is_empty():
		hud.set_counts(_census)
		_census = {}
	var due := _news.filter(func(n: Dictionary) -> bool: return n.seen <= at)
	if not due.is_empty():
		_news = _news.filter(func(n: Dictionary) -> bool: return n.seen > at)
		hud.tell(due)


func _tell_time() -> void:
	var m := int(minute())
	if m != _told:
		_told = m
		hud.set_time(m)


## What else tools/bench.gd measures: by name, what begins it and what ends it.
func measured_views() -> Dictionary:
	return {}


## How many of each were drawn last, for tools/bench.gd.
func drawn() -> Array:
	return Array(sim.drawn())


func redraw() -> void:
	var t := Time.get_ticks_usec()
	world.show_view(rig.view(), rig.ppm(), _share)
	_names.chosen = sim.place(hud.card.kind, hud.card.id, _share) if hud.card.kind >= 0 else Vector2.INF
	draw_us = Time.get_ticks_usec() - t
	_names.queue_redraw()


func _renew() -> void:
	# as long as ticks take to come, so long the last one takes to be shown
	if playing:
		_between = clampf(lerpf(_between, _arrived, 0.3), 0.02, 4.0)
		if speeds[speed][0] > 0.0:
			_between = maxf(_between, 1.0 / speeds[speed][0])
	# (what a run is opened with has nothing before it to come from)
	_arrived = 0.0 if _told >= 0 else _between
	_stale = true
	world.renew()
	world.set_hour(fmod(sim.minute() / 60.0, 24.0))
	if not _census.is_empty():
		hud.set_counts(_census)
	_census = sim.census()
	for n: Dictionary in sim.news():
		n.seen = sim.tick()
		_news.append(n)
		n.clock = Hud.clock(sim.minute() - (sim.tick() - n.tick) * 5.0)
	if _card_due <= 0.0 and hud.card.visible:
		# (a large county's past takes a while to read: not at the cost of the run)
		_card_due = maxf(1.0, hud.card.took * 6.0)
		hud.card.renew()


# --- the app's comings and goings --------------------------------------------

func _notification(what: int) -> void:
	match what:
		NOTIFICATION_APPLICATION_PAUSED:
			# out of sight: Android may end the app at any time from here on. All is saved when this
			# is over, or at least the save before it stands.
			away += 1
			if world != null:
				playing = false
				var done := sim.rest(4000)
				print("ZOMSIM out of sight, saved: ", done)
		NOTIFICATION_APPLICATION_RESUMED:
			if rig != null:
				rig.let_go()
				hud.set_playing(false, speeds[speed][1])
				_stale = true
				device.forget()
				device.skip()
				print("ZOMSIM back in sight at tick ", sim.tick())
		NOTIFICATION_WM_GO_BACK_REQUEST:
			if measuring:
				away += 1 # enough of it
			elif menu.visible and world != null:
				menu.visible = false
			elif menu.visible:
				quit()
			elif not hud.back():
				to_menu()
		NOTIFICATION_WM_CLOSE_REQUEST:
			quit()


func quit(code := 0) -> void:
	sim.close()
	get_tree().quit(code)


## Where the buttons are on the screen, for a test that touches them from outside
## (tools/emulator.sh). Two pictures later: what a touch just before this has opened is laid out by then.
func _tell_buttons() -> void:
	for _k in 2:
		await get_tree().process_frame
	var k := get_window().content_scale_factor
	for b: Button in get_tree().root.find_children("*", "Button", true, false):
		if b.is_visible_in_tree() and not (menu.visible and hud != null and hud.is_ancestor_of(b)):
			var at := b.get_global_rect().get_center() * k
			print("ZOMSIM button %d %d %s" % [at.x, at.y, b.text if b.text != "" else b.tooltip_text])
	print("ZOMSIM tick ", sim.tick(), " ", status.get("phase", "none"), " drawn ", sim.drawn(),
			" card ", hud.card.kind if hud != null else -1, " at ", rig.position.round() if rig != null else Vector2.ZERO)


func _unhandled_key_input(e: InputEvent) -> void:
	if e.pressed and e.keycode == KEY_F9:
		_tell_buttons()
	if hud == null or measuring or not e.pressed or e.is_echo():
		return
	match e.keycode:
		KEY_SPACE:
			set_playing(not playing)
		KEY_ESCAPE:
			if not hud.back():
				to_menu()
		KEY_HOME:
			rig.overview()
		KEY_F3:
			hud.show_panel(hud.device)
