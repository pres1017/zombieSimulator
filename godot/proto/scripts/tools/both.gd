extends "res://scripts/tools/bench.gd"
## The same crowd at the same moment in the look of Phase 5 and in that of Phase 4: menu, Developer, "Measure both
## looks". The run is saved, and opened anew for each: Phase 5, 4, 4, 5, so that a phone that gets warm is as hard on
## the one as on the other. Each time the largest crowd of the undead out of doors: standing still, then from the
## street and from close by for as long as the run plays, over the same ticks.
## On a computer: -- --both=FILE and what bench.gd takes.

const ORDER: Array[bool] = [true, false, false, true]
## Pixels per meter, and how many times `seconds` it is looked at.
const STREET := 14.0
const CLOSE := 30.0

var _dir := ""
var _save := -1


func run() -> void:
	if Main.arg("both") == "":
		_warn()
		return
	await frames(5)
	if Main.arg("open") != "":
		main.open(Main.arg("open"), int(Main.arg("save", "-1")))
		await until(func() -> bool: return main.world != null and main.sim.tick() >= 0)
	elif not await begin(Main.arg("county", "small"), Main.arg("severity", "severe"), int(Main.arg("seed", "1"))):
		main.quit(1)
		return
	if int(Main.arg("at", "0")) > 0:
		await play_to(int(Main.arg("at")), 3000.0)
	main.measuring = true
	_away = main.away
	await _go()
	main.quit()


func lasts() -> float:
	return ORDER.size() * (seconds * 5.0 + 8.0)


func _asks() -> String:
	return "This takes about %d seconds, with the screen changing between the two looks. Best with a crowd of undead somewhere in the street. The run is saved, and afterwards you are back at this moment." % lasts()


func _go() -> void:
	var town := main as TownMain
	var was := Look.era
	var tick := main.sim.tick()
	_dir = main.run_dir
	_away = main.away
	if is_instance_valid(_ui) and _ui.is_inside_tree():
		_bar()
	if not await _keep():
		main.hud.notice("Not measured: the run could not be saved first. It is as it was", 12.0)
		_end()
		return
	town._stood = town._stands()
	var stood := town._stood
	var crowd := main.sim.stage_crowd()
	var out := {"device": main.device.report(main.sim, main.status), "tick": tick, "crowd": int(crowd.z),
			"closest_held_back": TownRig.held_back, "pixels": Town.TREATMENTS[Town.treatment], "looks": []}
	for on in ORDER:
		if not await _in(on) or not await _keep():
			break
		_bar()
		var d := await _crowd(crowd)
		if d.is_empty():
			break
		d.phase = 5 if on else 4
		out.looks.append(d)
		print("BENCH both ", JSON.stringify(d))
	town._stood = stood
	var back := await _in(was)
	_ui = Control.new()
	var whole: bool = out.looks.size() == ORDER.size()
	if back:
		out.after = main.device.report(main.sim, main.status)
		if whole:
			var text := JSON.stringify(out, "  ")
			DisplayServer.clipboard_set(text)
			var f := FileAccess.open(Main.arg("both", "user://both.json"), FileAccess.WRITE)
			if f != null:
				f.store_string(text)
				f.close()
			main.hud.notice("Both looks measured, and on the clipboard. The run is where you left it", 10.0)
		else:
			main.hud.notice("Stopped measuring. The run is where you left it", 10.0)
	print("ZOMSIM measured both: ", whole, ", from tick ", tick, ", back at ", main.sim.tick())
	_end()


## The run as it was saved, in one of the looks.
func _in(on: bool) -> bool:
	if main.world != null:
		_save = main.stands_on()
	main.leave()
	(main as TownMain).era(on)
	((main as TownMain).menu as TownMenu).dress()
	main.open(_dir, _save)
	await until(func() -> bool: return main.world != null and main.sim.tick() >= 0 or main.status.get("phase") == "failed")
	return main.world != null and main.run_dir == _dir


func _bar() -> void:
	if is_instance_valid(_ui):
		_ui.queue_free()
	_ui = Control.new()
	_panel = PanelContainer.new()
	_ui.add_child(_panel)
	_ui.theme = Look.theme()
	main.hud.add_child(_ui)
	_ui.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	_box([Look.button("Stop measuring", func() -> void: _stop = true)], Control.PRESET_CENTER_BOTTOM)


## Nothing if it was stopped or the app went out of sight.
func _crowd(at: Vector3) -> Dictionary:
	var t := main.world as Town
	var d := {}
	RenderingServer.viewport_set_measure_render_time(get_viewport().get_viewport_rid(), true)
	main.set_playing(false)
	for part: Array in [["still", STREET, false, 1.0], ["street", STREET, true, 2.0], ["close", CLOSE, true, 2.0]]:
		main.rig.follow = Callable()
		main.rig.go(Vector2(at.x, at.y), part[1], true)
		await until(func() -> bool: return _over() or t.settled(), 15.0)
		await frames(10)
		if _over():
			return {}
		if part[2]:
			main.set_speed(4)
			main.set_playing(true)
		var s := await _stage(part[2], part[1], true, part[3])
		if _over():
			return {}
		main.set_playing(false)
		s.frame_ms.over_33 = Array(main.device._frames).filter(func(ms: float) -> bool: return ms > 34.0).size()
		d[part[0]] = s
	return d
