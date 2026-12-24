extends Steps
## What interiors cost, and whether they leave anything behind: --rooms=ROUNDS [--county=navarro_east].
## First every type of building: time to plan it and to make its mesh, and what is kept, times how
## many the county has. Then the same buildings again and again, with the memory after each round.

func open(b: int) -> void:
	main.show_one(3, b)
	main.rig.go(main._where(3, b), (main as TownMain)._whole(b), true)
	var t := main.world as Town
	await until(func() -> bool:
		main._stale = true
		return t.opened == b and not t.is_opening(), 20.0)


func closed(at: Vector2) -> void:
	main.hud.back()
	main.rig.follow = Callable()
	main.rig.go(at, 3.0, true)
	var t := main.world as Town
	await until(func() -> bool:
		main._stale = true
		return t.opened < 0 and t.settled() and not t.is_opening(), 20.0)


func now(what: String) -> void:
	var m := main.sim.memory()
	print("ROOMS %-16s now %d MiB, most %d MiB, video %.1f MiB, nodes %d, objects %d" % [what, m.get("VmRSS", 0) / 1024,
			m.get("VmHWM", 0) / 1024, Performance.get_monitor(Performance.RENDER_VIDEO_MEM_USED) / 1048576.0,
			Performance.get_monitor(Performance.OBJECT_NODE_COUNT), Performance.get_monitor(Performance.OBJECT_COUNT)])


func run() -> void:
	await frames(3)
	if not await begin(Main.arg("county", "navarro_east"), Main.arg("severity", "severe"), int(Main.arg("seed", "1"))):
		main.quit(1)
		return
	await play_to(int(Main.arg("at", "3")))
	Engine.max_fps = 0
	DisplayServer.window_set_vsync_mode(DisplayServer.VSYNC_DISABLED)
	var home: Vector2 = main.world.towns[0].at
	await closed(home)
	now("before any")
	var some := PackedInt32Array()
	var time := 0.0
	var kib := 0.0
	var count := 0
	for kind in 25:
		var all := main.sim.stage_buildings(kind)
		if all.is_empty():
			continue
		var plan := PackedFloat32Array()
		var mesh := 0.0
		var kept := 0.0
		for k in mini(4, all.size()):
			var b := all[k * (all.size() - 1) / maxi(mini(4, all.size()) - 1, 1)]
			some.append(b)
			var was := main.sim.stage_inside_cost().z
			await open(b)
			var c := main.sim.stage_inside_cost()
			plan.append(c.x)
			mesh = maxf(mesh, c.y)
			kept = maxf(kept, c.z - was)
		var mean: float = Array(plan).reduce(func(a: float, b: float) -> float: return a + b) / plan.size()
		time += mean * all.size()
		kib += kept / 1024.0 * all.size()
		count += all.size()
		print("ROOMS type %2d, %5d in the county: plan %.2f ms (at most %.2f), mesh at most %.2f ms, at most %.0f KiB more kept" % [
				kind, all.size(), mean, Array(plan).max(), mesh, kept / 1024.0])
	print("ROOMS all %d buildings at once would take %.1f s to plan and at most %.0f MiB" % [count, time / 1000.0, kib / 1024.0])
	for turn in int(Main.arg("rooms", "4")):
		for b in some:
			await open(b)
		await closed(home)
		now("after round %d" % (turn + 1))
	main.quit()
