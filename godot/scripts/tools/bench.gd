extends Steps
## Measures drawing at each closeness, with the run paused and playing as fast as it can. In the
## app: Menu, Developer, "Measure drawing"; the result goes to the clipboard and user://bench.json.
## The run is saved first and nothing after that is kept, so no save is made while it measures.
## On a computer: -- --bench=FILE [--county=navarro] [--severity=severe] [--seed=1] [--at=TICK]
## or [--open=FOLDER OF A RUN [--save=NUMBER]]; --people=N for as many as the county does not really have; --free=1 for as many frames as it can

## How long at each closeness, twice: standing still and playing.
## (An emulator's speed says nothing of a phone: there it is enough to have been everywhere.)
static var brief := OS.get_name() == "Android" and OS.get_model_name().to_lower().contains("sdk")
static var seconds := 1.0 if brief else 4.0

var _ui := Control.new()
var _panel := PanelContainer.new()
var _stop := false
var _away := 0


func run() -> void:
	var file := Main.arg("bench")
	if file == "":
		_warn()
		return
	if Main.arg("free") != "":
		DisplayServer.window_set_vsync_mode(DisplayServer.VSYNC_DISABLED)
		Engine.max_fps = 0
	await frames(5)
	if Main.arg("open") != "":
		main.open(Main.arg("open"), int(Main.arg("save", "-1")))
		await until(func() -> bool: return main.world != null and main.sim.tick() >= 0)
	elif not await begin(Main.arg("county", "small"), Main.arg("severity", "severe"), int(Main.arg("seed", "1")),
			PackedStringArray(["county.population=" + Main.arg("people")] if Main.arg("people") != "" else [])):
		printerr("BENCH the run did not start: ", main.status)
		main.quit(1)
		return
	if int(Main.arg("at", "0")) > 0:
		await play_to(int(Main.arg("at")), 3000.0)
	if not await _keep():
		main.quit(1)
		return
	var f := FileAccess.open(file, FileAccess.WRITE)
	f.store_string(await _measure())
	f.close()
	main.quit()


# --- in the app ---------------------------------------------------------------

## Say what it does to the run before it does it. Nothing else can be touched from here on.
func _warn() -> void:
	main.measuring = true
	main.set_playing(false)
	main.hud.show_panel(null)
	_away = main.away
	_ui.theme = Look.theme()
	main.hud.add_child(_ui)
	_ui.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	var text := Look.label(_asks())
	text.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	text.custom_minimum_size.x = minf(420.0, main.hud.size.x - 60.0)
	_box([Look.label("Measure drawing?", 20), text,
			Look.button("Measure", _go), Look.button("Not now", _end)], Control.PRESET_CENTER)


func _asks() -> String:
	return "This takes about %d seconds. The run is saved, then played at full speed to see how the phone keeps up. What happens in that time is thrown away: afterwards you are back at this moment." % lasts()


## About how many seconds it takes.
func lasts() -> float:
	return seconds * (main.closeness.size() * 2 + 2 * main.measured_views().size()) + 12


func _box(what: Array[Control], where: Control.LayoutPreset) -> void:
	_panel.queue_free()
	_panel = PanelContainer.new()
	var v := VBoxContainer.new()
	v.add_theme_constant_override("separation", 10)
	for c in what:
		v.add_child(c)
	_panel.add_child(v)
	_ui.add_child(_panel)
	_panel.set_anchors_and_offsets_preset(where, Control.PRESET_MODE_MINSIZE, 24)
	_panel.grow_horizontal = Control.GROW_DIRECTION_BOTH
	_panel.grow_vertical = Control.GROW_DIRECTION_BOTH if where == Control.PRESET_CENTER else Control.GROW_DIRECTION_BEGIN


func _go() -> void:
	_box([Look.button("Stop measuring", func() -> void: _stop = true)], Control.PRESET_CENTER_BOTTOM)
	if not await _keep():
		main.hud.notice("Not measured: the run could not be saved first. It is as it was", 12.0)
		_end()
		return
	var dir := main.run_dir
	var tick := main.sim.tick()
	var at := main.rig.position
	var ppm := main.rig.ppm()
	var text := await _measure()
	# (what was played meanwhile was never kept)
	main.open(dir)
	await until(func() -> bool: return main.world != null and main.sim.tick() >= 0 or main.status.get("phase") == "failed" or main.run_dir != dir)
	if main.world != null and main.run_dir == dir:
		main.rig.go(at, ppm, true)
		if text == "":
			main.hud.notice("Stopped measuring. The run is where you left it", 10.0)
		else:
			DisplayServer.clipboard_set(text)
			var f := FileAccess.open("user://bench.json", FileAccess.WRITE)
			if f != null:
				f.store_string(text)
				f.close()
			main.hud.notice("Measured, and on the clipboard. The run is where you left it", 10.0)
		print("ZOMSIM measured: ", text != "", ", from tick ", tick, ", back at ", main.sim.tick())
	_end()


func _end() -> void:
	main.measuring = false
	if is_instance_valid(_ui):
		_ui.queue_free()
	queue_free()


# --- measuring ----------------------------------------------------------------

## Save the run, and keep nothing of what comes after. False if it could not be saved.
func _keep() -> bool:
	var said: Array = []
	var hear := func(n: int, why: String) -> void: said.append([n, why])
	main.save_done.connect(hear)
	var mine := main.sim.trial()
	var is_it := func(a: Array) -> bool: return a[0] == mine
	await until(func() -> bool: return said.any(is_it))
	main.save_done.disconnect(hear)
	return said.any(func(a: Array) -> bool: return a[0] == mine and a[1] == "")


func _over() -> bool:
	return _stop or main.away != _away or main.world == null


## What it found, or nothing if it was stopped or the app went out of sight.
func _measure() -> String:
	_away = main.away
	RenderingServer.viewport_set_measure_render_time(get_viewport().get_viewport_rid(), true)
	var seat: Dictionary = main.world.towns.filter(func(t: Dictionary) -> bool: return t.rank == 2)[0]
	var out := {"device": main.device.report(main.sim, main.status), "stages": []}
	for playing: bool in ([true] if brief else [false, true]):
		if playing:
			main.sim.play(0.0)
			main.playing = true
		for close: float in main.closeness:
			if _over():
				return ""
			var ppm := maxf(close, main.rig.widest())
			main.rig.follow = Callable()
			main.rig.go(seat.at if close > 0.0 else main.world.size * Vector2(0.5, -0.5), ppm, true)
			await frames(10)
			if _over():
				return ""
			out.stages.append(await _stage(playing, ppm))
	# what lies over the picture, and a camera that goes its own way
	var views := main.measured_views()
	for what: String in views:
		if _over():
			return ""
		await (views[what][0] as Callable).call()
		await frames(10)
		if _over():
			return ""
		var d := await _stage(main.playing, main.rig.ppm(), false, 2.0)
		d.view = what
		out.stages.append(d)
		(views[what][1] as Callable).call()
	if _over():
		return ""
	main.set_playing(false)
	out.answers_ms = await _answers()
	if _over():
		return ""
	out.after = main.device.report(main.sim, main.status)
	return JSON.stringify(out, "  ")


## How long it takes until everything that has been is told, at the end of what has been played: the median of
## a few, and the longest.
func _answers() -> Dictionary:
	var found: Variant = await ask({"do": "discover"})
	var who: Array = (found.all as Array).map(func(p: Dictionary) -> int: return int(p.id)) if found is Dictionary and found.get("all") is Array else []
	var out := {"tick": main.sim.tick()}
	if who.is_empty():
		who = [0, 1, 2]
	var a := int(who[0])
	for q: Array in [["story", {"do": "story"}], ["everyone", {"do": "circle"}], ["family", {"do": "lines", "of": "family"}],
			["since_the_beginning", {"do": "since", "from": 0, "county": true, "people": [a]}], ["discover", {"do": "discover"}],
			["report", {"do": "report", "closed": true}], ["playback", {"do": "playback", "closed": true}]]:
		var took: Array[float] = []
		for k in (1 if brief else 5):
			if _over():
				return out
			var of: Dictionary = q[1].duplicate()
			of.id = int(who[k % who.size()])
			var t := Time.get_ticks_usec()
			await ask(of)
			took.append(snappedf((Time.get_ticks_usec() - t) / 1000.0, 0.1))
		took.sort()
		out[q[0]] = [took[took.size() / 2], took[-1]]
	print("BENCH ", JSON.stringify(out))
	return out


func _stage(playing: bool, ppm: float, pan := true, longer := 1.0) -> Dictionary:
	main.device.forget()
	var from := main.sim.tick()
	var t := Time.get_ticks_msec()
	var draw := PackedFloat32Array()
	var calls := 0
	var gpu := 0.0
	var way := 0.0
	while Time.get_ticks_msec() - t < seconds * longer * 1000 and not _over():
		# (a slow pan, so that each frame shows something else)
		if pan:
			way += 1.0
			main.rig.position += Vector2.from_angle(way / 60.0) * 2.0 / ppm
		await get_tree().process_frame
		if main.world == null:
			return {}
		draw.append(main.draw_us / 1000.0)
		calls = maxi(calls, int(Performance.get_monitor(Performance.RENDER_TOTAL_DRAW_CALLS_IN_FRAME)))
		gpu = maxf(gpu, RenderingServer.viewport_get_measured_render_time_gpu(get_viewport().get_viewport_rid()))
	draw.sort()
	var d := {"playing": playing, "ppm": snappedf(ppm, 0.001), "frame_ms": main.device.frames(),
			"fill_ms_mean": snappedf(Array(draw).reduce(func(a: float, b: float) -> float: return a + b) / draw.size(), 0.01),
			"fill_ms_p99": snappedf(draw[int(draw.size() * 0.99)], 0.01), "gpu_ms_max": snappedf(gpu, 0.01),
			"drawn": main.drawn(),
			"draw_calls": calls,
			"textures_mib": snappedf(Performance.get_monitor(Performance.RENDER_TEXTURE_MEM_USED) / 1048576.0, 0.1),
			"buffers_mib": snappedf(Performance.get_monitor(Performance.RENDER_BUFFER_MEM_USED) / 1048576.0, 0.1),
			"ticks": main.sim.tick() - from, "rss_mib": snappedf(main.sim.memory().get("VmRSS", 0) / 1024.0, 0.1)}
	d.merge(main.device.heat())
	print("BENCH ", JSON.stringify(d))
	return d
