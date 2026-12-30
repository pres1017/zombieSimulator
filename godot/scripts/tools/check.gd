extends Steps
## What must hold of the app as a whole, engine and all; it needs no screen:
##   godot --headless --path godot -- --check          the checks below; exit code 1 if one fails
##   godot --headless --path godot -- --check=play     begin a run and play until killed
##   godot --headless --path godot -- --check=whole --to=TICK   play one to a tick and tell its digest
##   godot --headless --path godot -- --check=again --to=TICK   open the newest run, go on to a tick
## tools/check.sh runs them all, with the kill in the middle.

const TICKS := 130
var _bad := 0


func hold(what: String, ok: bool, more: Variant = "") -> void:
	print("CHECK ", "ok   " if ok else "FAIL ", what, "  ", more)
	if not ok:
		_bad += 1


func run() -> void:
	await frames(3)
	match Main.arg("check"):
		"play":
			await begin("small", "hard_won", 5)
			main.speed = main.speeds.size() - 1
			main.set_playing(true)
			while true:
				await frames(1)
				if main.sim.tick() % 10 == 0:
					main.sim.save("")
				print("AT ", main.sim.tick())
		"whole":
			await begin("small", "hard_won", 5)
			await play_to(int(Main.arg("to")))
			print("DIGEST ", await _digest())
			main.quit()
		"again":
			var r: Dictionary = main.menu._runs()[0]
			main.open(r.dir)
			await until(func() -> bool: return main.sim.tick() >= 0)
			print("AGAIN from ", main.sim.tick())
			await play_to(int(Main.arg("to")))
			print("DIGEST ", await _digest())
			main.quit()
		_:
			await _same()
			await _by_touch()
			await _comings_and_goings()
			await _saving()
			await _measuring()
			await _sampling()
			await _over_and_over()
			await _damaged()
			print("CHECK ", "all hold" if _bad == 0 else "%d FAILED" % _bad)
			main.quit(mini(_bad, 1))


func _digest() -> String:
	var d: Dictionary = await ask({"do": "digest"})
	return "%d %s" % [d.tick, d.digest]


func _same() -> void:
	await begin("small", "hard_won", 3)
	await frames(3)
	hold("a run opens at the time it is", main._told == int(main.sim.minute()), [main._told, main.sim.minute()])
	await play_to(TICKS)
	var plain := await _digest()
	# the same run, looked at from everywhere at changing speeds, few frames a second, then many
	await begin("small", "hard_won", 3)
	var k := 0
	var looked := 0
	for speed: int in [main.speeds.size() - 1, main.speeds.size() - 3, main.speeds.size() - 2, main.speeds.size() - 1]:
		Engine.max_fps = [12, 60, 30, 0][looked % 4]
		looked += 1
		main.set_speed(speed)
		main.set_playing(true)
		var end := main.sim.tick() + 20
		while main.sim.tick() < end:
			k += 1
			var t: Dictionary = main.world.towns[k % main.world.towns.size()]
			main.rig.go(t.at, [0.02, 0.2, 0.9, 5.0][k % 4], true)
			if k % 15 == 0:
				main.show_one(0, k)
			if k % 40 == 0:
				main.sim.set_dev(k % 80 == 0)
				main.sim.save("")
			await frames(1)
	Engine.max_fps = 0
	main.set_playing(false)
	main.sim.set_dev(false)
	await until(func() -> bool: return main.status.get("phase") == "paused")
	hold("watched, it went not too far to compare", main.sim.tick() <= TICKS, main.sim.tick())
	await play_to(TICKS)
	var watched := await _digest()
	hold("a run is the same however it is watched", plain == watched, [plain, watched])


func _finger(index: int, at: Vector2, down: bool) -> void:
	var e := InputEventScreenTouch.new()
	e.index = index
	e.position = at
	e.pressed = down
	get_viewport().push_input(e)


func _slide(index: int, from: Vector2, to: Vector2) -> void:
	var e := InputEventScreenDrag.new()
	e.index = index
	e.position = to
	e.relative = to - from
	get_viewport().push_input(e)


func _by_touch() -> void:
	# (without a screen the window is 64 pixels wide, all of it buttons)
	get_window().size = Vector2i(1280, 720)
	await frames(3)
	main.hud.back()
	main.rig.overview(true)
	await frames(3)
	var town: Dictionary = main.world.towns[0]
	var mid := get_viewport().get_visible_rect().size / 2
	var at: Vector2 = (town.at - main.rig.position) * main.rig.ppm() + mid
	_finger(0, at, true)
	_finger(0, at, false)
	await until(func() -> bool: return main.hud.card.visible, 10.0)
	hold("a tap on a town opens its card", main.hud.card.visible and main.hud.card.kind == 4, main.hud.card.shown.get("title"))
	main.hud.back()
	main.rig.go(town.at, 0.5, true)
	await frames(3)
	var was := main.rig.position
	_finger(0, mid, true)
	_slide(0, mid, mid + Vector2(100, 0))
	_finger(0, mid + Vector2(100, 0), false)
	await frames(3)
	hold("a finger drags the map along", absf(was.x - main.rig.position.x - 200.0) < 1.0, was - main.rig.position)
	_finger(0, mid - Vector2(50, 0), true)
	_finger(1, mid + Vector2(50, 0), true)
	_slide(1, mid + Vector2(50, 0), mid + Vector2(150, 0))
	await frames(20)
	_finger(0, mid, false)
	_finger(1, mid, false)
	hold("two fingers zoom", absf(main.rig.ppm() - 1.0) < 0.02, main.rig.ppm())
	hold("and open nothing", not main.hud.card.visible)


func _comings_and_goings() -> void:
	main.set_speed(main.speeds.size() - 3) # (a few minutes to a second, whichever paces there are)
	main.set_playing(true)
	await until(func() -> bool: return main.sim.tick() > TICKS + 5)
	main.notification(NOTIFICATION_APPLICATION_PAUSED)
	var s: Dictionary = JSON.parse_string(main.sim.status())
	var newest: Dictionary = main.menu._runs()[0].saves[0]
	hold("out of sight: paused and saved at that tick", s.phase == "paused" and newest.tick == s.tick, [s.tick, newest.tick])
	hold("the list of saves counts the living as the map does", newest.living == main.sim.census().living, [newest.living, main.sim.census().living])
	await frames(30)
	var later: Dictionary = JSON.parse_string(main.sim.status())
	hold("nothing happens out of sight", later.tick == s.tick)
	main.notification(NOTIFICATION_APPLICATION_RESUMED)
	await frames(3)
	main.set_playing(true)
	hold("and it goes on", await until(func() -> bool: return main.sim.tick() > s.tick + 3, 30.0))
	main.to_menu()
	hold("the menu offers to go on", main.menu.visible and main.menu.in_play)
	hold("and says which run it is", main.get_tree().root.find_children("*", "Label", true, false).any(
			func(l: Label) -> bool: return l.text == main.menu.run_name and l.text.ends_with("seed 3") and l.is_visible_in_tree()), main.menu.run_name)
	var version: String = ProjectSettings.get_setting("application/config/version")
	hold("and which version of the app", main.get_tree().root.find_children("*", "Label", true, false).any(
			func(l: Label) -> bool: return l.text == "Version " + version and l.is_visible_in_tree()), version)
	# back by the save, with its past
	var who: Dictionary = (await ask({"do": "building", "id": 9}))
	var tick: int = JSON.parse_string(main.sim.status()).tick
	main.open(main.run_dir)
	await until(func() -> bool: return main.sim.tick() >= 0)
	hold("opened again at the same tick", main.sim.tick() == tick, [main.sim.tick(), tick])
	var again: Dictionary = await ask({"do": "building", "id": 9})
	hold("with the same past", not who.events.is_empty() and JSON.stringify(who.events) == JSON.stringify(again.events), who.events.size())


func _press(text: String) -> void:
	for b: Button in main.get_tree().root.find_children("*", "Button", true, false):
		if b.text == text and b.is_visible_in_tree() and not b.is_queued_for_deletion():
			b.pressed.emit()
			return
	hold("a button \"%s\"" % text, false)


## "Saved" is not said before that very save is on the disk.
func _saving() -> void:
	var ck := main.run_dir.path_join("ck")
	var count := func() -> int: return DirAccess.get_files_at(ck).size()
	var heard: Array = []
	var hear := func(n: int, why: String) -> void: heard.append([n, why, main.hud.said(), count.call()])
	main.save_done.connect(hear)
	# the run is busy, and has another save to make first
	main.speed = main.speeds.size() - 1
	main.set_playing(true)
	await until(func() -> bool: return main.status.get("phase") == "playing")
	var other := main.sim.save("another")
	var before: int = count.call()
	_press("Save")
	hold("a save asked for: \"Saving…\", and no more", main.hud.said() == "Saving…", main.hud.said())
	await until(func() -> bool: return heard.size() == 2, 60.0)
	hold("another save does not answer for it", heard[0][0] == other and heard[0][2] == "Saving…", heard)
	hold("\"Saved\" once it is on the disk", heard[1][1] == "" and heard[1][2] == "Saved" and heard[1][3] > before, heard)
	main.set_playing(false)
	await until(func() -> bool: return main.status.get("phase") == "paused")
	# nowhere to write to
	heard.clear()
	DirAccess.rename_absolute(ck, ck + "-away")
	FileAccess.open(ck, FileAccess.WRITE).store_string("in the way")
	_press("Save")
	hold("again \"Saving…\"", main.hud.said() == "Saving…", main.hud.said())
	await until(func() -> bool: return heard.size() == 1, 60.0)
	hold("a save that fails is said to have failed", heard[0][1] != "" and heard[0][2].begins_with("Not saved"), heard)
	DirAccess.remove_absolute(ck)
	DirAccess.rename_absolute(ck + "-away", ck)
	_press("Save")
	await until(func() -> bool: return heard.size() == 2, 60.0)
	hold("and the next one is made", heard[1][2] == "Saved", heard)
	main.save_done.disconnect(hear)


## Measuring says what it will do, and leaves the run as it was.
func _measuring() -> void:
	load("res://scripts/tools/bench.gd").seconds = 0.4
	var dir := main.run_dir
	var was := await _digest()
	main.hud.bench_wanted.emit(false)
	await frames(3)
	hold("it asks before it measures", main.measuring and main.status.get("phase") == "paused")
	_press("Not now")
	await frames(3)
	hold("and does nothing if told not to", not main.measuring and was == await _digest())
	for stop: bool in [false, true]:
		main.hud.bench_wanted.emit(false)
		await frames(3)
		_press("Measure")
		var from := main.sim.tick()
		var most := [from]
		if stop:
			await until(func() -> bool: return main.sim.tick() > from + 2, 60.0)
			_press("Stop measuring")
		await until(func() -> bool:
			most[0] = maxi(most[0], main.sim.tick())
			return not main.measuring)
		hold("it played on meanwhile", most[0] > from, [from, most[0]])
		var now := await _digest()
		hold("stopped halfway, the run is where it was" if stop else "measured, the run is where it was",
				now == was and main.run_dir == dir and main.world != null, [was, now, main.hud.said()])
		hold("told of in a few lines, not over the whole screen", main.hud._notice_box.size.y < 120.0, main.hud._notice_box.size)
		hold("and is an ordinary run again", (await _save_works()) == "")
	var out: Variant = JSON.parse_string(FileAccess.get_file_as_string("user://bench.json"))
	hold("it found something", out is Dictionary and out.stages.size() == main.closeness.size() * 2 + main.measured_views().size(), out.keys() if out is Dictionary else [])


func _save_works() -> String:
	var said: Array = []
	var hear := func(_n: int, why: String) -> void: said.append(why)
	main.save_done.connect(hear)
	main.sim.save("after measuring")
	await until(func() -> bool: return not said.is_empty(), 60.0)
	main.save_done.disconnect(hear)
	return said[0] if not said.is_empty() else "no answer"


## A bad stretch early on is still told of after a long good one.
func _sampling() -> void:
	var d := Device.new()
	for k in 40000:
		d.sample(0.1 if k > 1000 and k < 1100 else 1.0 / 60.0, main.sim, main.status)
	var w := d.worst()
	var rows := d.table().split("\n")
	hold("ten minutes of frames, a line each ten seconds", w.samples > 60 and rows.size() == w.samples + 1, w)
	hold("with the bad stretch in it", w.worst_p95 > 99.0 and w.samples_p95_over_33 in [1, 2] and d.frames().max == 0.0, w)


func _over_and_over() -> void:
	var dir := main.run_dir
	var threads := []
	var memory := []
	var nodes := []
	for k in 12:
		main.open(dir)
		await until(func() -> bool: return main.sim.tick() >= 0)
		main.speed = main.speeds.size() - 1
		main.set_playing(true)
		await until(func() -> bool: return main.status.get("tick", 0) > main.sim.tick() - 1 and main.sim.tick() % 5 == 4)
		main.leave()
		await frames(5)
		var m := main.sim.memory()
		threads.append(m.get("Threads", 0))
		memory.append(int(m.get("VmRSS", 0) / 1024.0))
		nodes.append(int(Performance.get_monitor(Performance.OBJECT_NODE_COUNT)))
	hold("no thread is left behind", threads[-1] <= threads[1], threads)
	hold("nor a node", nodes[-1] <= nodes[1], nodes)
	hold("nor much memory", memory[-1] - memory[3] < 60, memory)


func _damaged() -> void:
	var dir: String = main.menu._runs()[0].dir
	var ck := dir.path_join("ck")
	var files := Array(DirAccess.get_files_at(ck)).filter(func(f: String) -> bool: return f.ends_with(".zsav"))
	files.sort()
	var newest := ck.path_join(files[-1])
	var bytes := FileAccess.get_file_as_bytes(newest)
	var f := FileAccess.open(newest, FileAccess.WRITE)
	f.store_buffer(bytes.slice(0, bytes.size() / 2))
	f.close()
	main.open(dir)
	await until(func() -> bool: return main.sim.tick() >= 0, 30.0)
	hold("a damaged save: the one before it, and a word about it",
			main.world != null and main.status.get("notices", []).size() > 0, main.status.get("notices"))
	main.leave()
	var none := dir.get_base_dir().path_join("nothing")
	main.open(none)
	await until(func() -> bool: return main.status.get("phase") == "failed" or main.world == null and main.run_dir == none and main.status.is_empty() and main.menu.visible, 1.0)
	await get_tree().create_timer(1.0).timeout
	hold("no such run: said, and the app goes on", main.world == null and main.menu.visible)
	for n: String in files:
		f = FileAccess.open(ck.path_join(n), FileAccess.WRITE)
		f.store_string("not a save")
		f.close()
	main.open(dir)
	await get_tree().create_timer(2.0).timeout
	hold("no save that can be read: said, and the app goes on", main.world == null and main.menu.visible)
	Menu._remove(dir)
	hold("a run can be deleted", not DirAccess.dir_exists_absolute(dir))
