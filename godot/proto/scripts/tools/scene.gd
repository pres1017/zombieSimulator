extends Steps
## Pictures of one place, for judging the look while it is made:
##   godot --path godot res://proto/town.tscn -- --scene=DIR [--county=navarro_east] [--at=TICKS] \
##       [--look=NAME:PPM:HOUR,...]   NAME: a building type's number, a town (t0) or county

var _dir := ""


func run() -> void:
	_dir = Main.arg("scene")
	DirAccess.make_dir_recursive_absolute(_dir)
	await frames(3)
	if not await begin(Main.arg("county", "navarro_east"), Main.arg("severity", "hard_won"), int(Main.arg("seed", "1"))):
		printerr("SCENE it did not start: ", main.status)
		main.quit(1)
		return
	var at := int(Main.arg("at", "0"))
	if at > 0:
		await play_to(at)
	get_window().content_scale_factor = float(Main.arg("scale", "2.625"))
	main.hud.visible = Main.arg("hud", "1") == "1"
	(main.world as Town).quality = int(Main.arg("quality", "1"))
	await frames(3)
	(main.rig as TownRig).turn(int(Main.arg("turn", "0")), true)
	for l in Main.arg("look", "6:7:10").split(","):
		var p := l.split(":")
		var place := main.world.size * Vector2(0.5, -0.5)
		if p[0].begins_with("t"):
			place = main.world.towns[int(p[0].substr(1))].at
		elif p[0].begins_with("p") or p[0].begins_with("z"):
			place = outdoors(0 if p[0][0] == "p" else 1, int(p[0].substr(1)))
		elif p[0] != "county":
			var b := sim_building(int(p[0]))
			place = Vector2(b.x, b.z)
		main.rig.follow = Callable()
		main.rig.go(place, float(p[1]) if p[0] != "county" else main.rig.widest(), true)
		if p.size() > 2:
			(main.world as Town).held = float(p[2])
			main.world.set_hour(0.0)
			main.world.renew()
		main._share = float(p[3]) if p.size() > 3 else 1.0
		main._stale = true
		await frames(3)
		await until(func() -> bool:
			main._stale = true
			return (main.world as Town).settled(), 40.0)
		main._stale = true
		await frames(4)
		await RenderingServer.frame_post_draw
		get_viewport().get_texture().get_image().save_png(_dir.path_join("%s.png" % l.replace(":", "_")))
		print("SCENE ", l, " ", (main.world as Town).counts, " made ", main.sim.stage_made(), " calls ",
				Performance.get_monitor(Performance.RENDER_TOTAL_DRAW_CALLS_IN_FRAME), " tris ", Performance.get_monitor(Performance.RENDER_TOTAL_PRIMITIVES_IN_FRAME))
	# someone followed for a while: --follow=KIND:NTH:PPM --shots=N --every=SECONDS --pace=K
	var who := Main.arg("follow", "")
	if who != "":
		var p := who.split(":")
		(main.world as Town).held = -1.0
		main.world.set_hour(fmod(main.sim.minute() / 60.0, 24.0))
		var id := int(p[1])
		if p.size() > 3:
			id = moving(int(p[0]), int(p[1]))
		main.show_one(int(p[0]), id)
		main.rig.go(main._where(int(p[0]), id), float(p[2]), true)
		main.set_speed(int(Main.arg("pace", "0")))
		main.set_playing(true)
		for k in int(Main.arg("shots", "6")):
			await get_tree().create_timer(float(Main.arg("every", "2"))).timeout
			await RenderingServer.frame_post_draw
			get_viewport().get_texture().get_image().save_png(_dir.path_join("follow_%02d.png" % k))
			print("SCENE follow ", main.sim.tick(), " share ", snappedf(main._share, 0.01), " at ", main._where(int(p[0]), id), " ", (main.world as Town).counts)
	main.quit()


## The nth in view who is on the way somewhere on foot.
func moving(kind: int, nth: int) -> int:
	var was := {}
	for share: float in [0.40, 0.42]:
		main.world.show_view(main.rig.view(), main.rig.ppm(), share)
		for id in 12000:
			var a := main.sim.stage_place(kind, id, share)
			if not is_finite(a.x) or a.w != -1.0:
				continue
			var at := Vector2(a.x, a.z)
			if share < 0.41:
				was[id] = at
			elif was.has(id) and at.distance_to(was[id]) > 0.6 and at.distance_to(was[id]) < 12.0:
				nth -= 1
				if nth < 0:
					return id
	print("SCENE nobody walks here")
	return 0


func sim_building(kind: int) -> Vector4:
	var all := main.sim.stage_buildings(kind)
	return main.sim.stage_place(3, all[0] if not all.is_empty() else 0, 1.0)


## Where the nth person or undead stands with company out of doors.
func outdoors(kind: int, nth: int) -> Vector2:
	var all := PackedVector2Array()
	for id in 12000:
		var p := main.sim.stage_place(kind, id, 1.0)
		if is_finite(p.x) and p.w == -1.0:
			all.append(Vector2(p.x, p.z))
	var best: Array = []
	for a in all:
		var n := 0
		for b in all:
			if a.distance_squared_to(b) < 400.0:
				n += 1
		best.append([n, a])
	best.sort_custom(func(a: Array, b: Array) -> bool: return a[0] > b[0])
	print("SCENE out of doors: ", all.size(), " most together ", best[0] if not best.is_empty() else null)
	return best[mini(nth, best.size() - 1)][1] if not best.is_empty() else Vector2.ZERO
