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
			await begin("small", 1, 5)
			main.speed = Main.SPEEDS.size() - 1
			main.set_playing(true)
			while true:
				await frames(1)
				if main.sim.tick() % 10 == 0:
					main.sim.save("")
				print("AT ", main.sim.tick())
		"whole":
			await begin("small", 1, 5)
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
			await _comings_and_goings()
			await _over_and_over()
			await _damaged()
			print("CHECK ", "all hold" if _bad == 0 else "%d FAILED" % _bad)
			main.quit(mini(_bad, 1))


func _digest() -> String:
	var d: Dictionary = await ask({"do": "digest"})
	return "%d %s" % [d.tick, d.digest]


func _same() -> void:
	await begin("small", 1, 3)
	await play_to(TICKS)
	var plain := await _digest()
	# the same run, looked at from everywhere at changing speeds, few frames a second, then many
	await begin("small", 1, 3)
	var k := 0
	var looked := 0
	for speed: int in [4, 2, 3, 4]:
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


func _comings_and_goings() -> void:
	main.set_speed(3)
	main.set_playing(true)
	await until(func() -> bool: return main.sim.tick() > TICKS + 5)
	main.notification(NOTIFICATION_APPLICATION_PAUSED)
	var s: Dictionary = JSON.parse_string(main.sim.status())
	var newest: Dictionary = main.menu._runs()[0].saves[0]
	hold("out of sight: paused and saved at that tick", s.phase == "paused" and newest.tick == s.tick, [s.tick, newest.tick])
	await frames(30)
	var later: Dictionary = JSON.parse_string(main.sim.status())
	hold("nothing happens out of sight", later.tick == s.tick)
	main.notification(NOTIFICATION_APPLICATION_RESUMED)
	await frames(3)
	main.set_playing(true)
	hold("and it goes on", await until(func() -> bool: return main.sim.tick() > s.tick + 3, 30.0))
	main.to_menu()
	hold("the menu offers to go on", main.menu.visible and main.menu.in_play)
	# back by the save, with its past
	var who: Dictionary = (await ask({"do": "building", "id": 9}))
	var tick: int = JSON.parse_string(main.sim.status()).tick
	main.open(main.run_dir)
	await until(func() -> bool: return main.sim.tick() >= 0)
	hold("opened again at the same tick", main.sim.tick() == tick, [main.sim.tick(), tick])
	var again: Dictionary = await ask({"do": "building", "id": 9})
	hold("with the same past", not who.events.is_empty() and JSON.stringify(who.events) == JSON.stringify(again.events), who.events.size())


func _over_and_over() -> void:
	var dir := main.run_dir
	var threads := []
	var memory := []
	var nodes := []
	for k in 12:
		main.open(dir)
		await until(func() -> bool: return main.sim.tick() >= 0)
		main.speed = 4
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
