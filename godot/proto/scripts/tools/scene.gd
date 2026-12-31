extends Steps
## Pictures of one place, for judging the look while it is made:
##   godot --path godot res://proto/town.tscn -- --scene=DIR [--county=navarro_east] [--at=TICKS] \
##       [--look=NAME:PPM:HOUR,...]   NAME: a building type's number (its nth: 0.3), a town (t0), the
##       nth largest company of people or undead out of doors (p0, z0), the nth of the
##       places where most has happened (m0), a place (x1200/3400) or county
##   --treat=D: one of the four looks; --smaller=1: its pixels an eighth smaller close by; --cost=1 tells besides what each picture costs to draw, and at
##       the end the memory, and how long it takes to go over to the next look

var _dir := ""


func run() -> void:
	_dir = Main.arg("scene")
	DirAccess.make_dir_recursive_absolute(_dir)
	await frames(3)
	if Main.arg("era") != "": # (5, or 4: the look before it)
		(main as TownMain).era(Main.arg("era") == "5")
	# (nothing is drawn until it has come as far: on a machine without a graphics card that takes most of the time)
	RenderingServer.render_loop_enabled = false
	var ready := false
	if Main.arg("run") != "": # (a run there is, as it was last saved, or as its nth save has it)
		main.open(Main.arg("run"), int(Main.arg("save", "-1")))
		ready = await until(func() -> bool: return main.world != null and main.sim.tick() >= 0)
	else:
		ready = await begin(Main.arg("county", "navarro_east"), Main.arg("severity", "hard_won") if Main.arg("brutes") == "" else
				{"severity": Main.arg("severity", "hard_won"), "shares": {"brute": float(Main.arg("brutes"))}}, int(Main.arg("seed", "1")))
	if not ready:
		printerr("SCENE it did not start: ", main.status)
		main.quit(1)
		return
	var at := int(Main.arg("at", "0"))
	if at > 0:
		# (the run stops by itself when the outbreak is over: on from there)
		while not await play_to(at, 10.0):
			main.hud.visible = false
	RenderingServer.render_loop_enabled = true
	get_window().content_scale_factor = float(Main.arg("scale", "2.625"))
	main.hud.visible = Main.arg("hud", "1") == "1"
	if Main.arg("switches") != "": # (the ones for the lights about people, open)
		(main.hud as TownHud)._lights.visible = true
	(main.world as Town).quality = int(Main.arg("quality", "1"))
	(main as TownMain).treat(maxi(0, Town.TREATMENTS.find(Main.arg("treat", "D"))))
	Town.smaller = Main.arg("smaller") != ""
	if main.world is Town:
		(main.world as Town).skin()
	if Main.arg("pixel") != "":
		Town.PIXEL[1] = float(Main.arg("pixel"))
	(main.rig as TownRig).tilted = deg_to_rad(float(Main.arg("tilt", "0")))
	if Main.arg("wet") != "":
		(main.world as Town).wet = float(Main.arg("wet"))
		(main.world as Town).wet_held = true
	if Main.arg("sky") != "": # (cloud/rain/fog)
		(main.world as Town).sky_held = Array(Main.arg("sky").split_floats("/"))
	(main.hud as TownHud).show_looks(Main.arg("looks") == "1")
	await frames(3)
	(main.rig as TownRig).face(float(Main.arg("turn", "0")) * PI / 2)
	if Main.arg("page") != "":
		await page()
		main.quit()
		return
	if Main.arg("open") != "":
		await opened()
		main.quit()
		return
	if Main.arg("staged") != "":
		await staged()
		main.quit()
		return
	for l in Main.arg("look", "6:7:10").split(","):
		var p := l.split(":")
		var place := main.world.size * Vector2(0.5, -0.5)
		if p[0].begins_with("t"):
			place = main.world.towns[int(p[0].substr(1))].at
		elif p[0].begins_with("x"):
			place = Vector2(float(p[0].substr(1).get_slice("/", 0)), -float(p[0].get_slice("/", 1)))
		elif p[0].begins_with("p") or p[0].begins_with("z"):
			place = outdoors(0 if p[0][0] == "p" else 1, int(p[0].substr(1)))
		elif p[0].begins_with("m"): # (where most has happened)
			var all := main.sim.stage_worst(20)
			place = all[mini(int(p[0].substr(1)), all.size() - 1)][0] if not all.is_empty() else place
		elif p[0].begins_with("f"): # (before a building's front, looking at it)
			var all := main.sim.stage_buildings(int(p[0].substr(1)))
			var f := main.sim.stage_front(all[mini(int(p[0].get_slice(".", 1)) if "." in p[0] else 0, all.size() - 1)])
			place = Vector2(f.x, f.y) + Vector2(f.z, f.w) * 5.0
			(main.rig as TownRig).face(atan2(f.z, f.w) - TownRig.YAW + deg_to_rad(-24.0) + float(Main.arg("turn", "0")) * PI / 2)
		elif p[0] != "county":
			var b := sim_building(int(p[0]), int(p[0].get_slice(".", 1)) if "." in p[0] else 0)
			place = Vector2(b.x, b.z)
		main.rig.follow = Callable()
		main.rig.go(place, float(p[1]) if p[0] != "county" else main.rig.widest(), true)
		if p.size() > 2:
			(main.world as Town).held = float(p[2])
			main.world.set_hour(0.0)
			main.world.renew()
		main._share = 1.0
		main._stale = true
		await frames(3)
		await until(func() -> bool:
			main._stale = true
			return (main.world as Town).settled(), 40.0)
		main._stale = true
		# (everyone to where the last tick has them, and a little on)
		for n in 5:
			(main.world as Town).time += 4.0
			main._stale = true
			await frames(2)
		await RenderingServer.frame_post_draw
		get_viewport().get_texture().get_image().save_png(_dir.path_join("%s.png" % l.replace(":", "_").replace("/", "_")))
		print("SCENE ", l, " at ", place, " life ", snappedf((main.world as Town).life, 0.01), " ", (main.world as Town).counts, " marks ", (main.world as Town).marked, " made ", main.sim.stage_made(), " calls ",
				Performance.get_monitor(Performance.RENDER_TOTAL_DRAW_CALLS_IN_FRAME), " tris ", Performance.get_monitor(Performance.RENDER_TOTAL_PRIMITIVES_IN_FRAME))
		if Main.arg("cost") != "":
			await cost(l)
	if Main.arg("cost") != "":
		var rss: float = main.sim.memory().get("VmRSS", 0) / 1024.0
		var video := Performance.get_monitor(Performance.RENDER_VIDEO_MEM_USED) / 1048576.0
		var from := Time.get_ticks_msec()
		(main as TownMain).treat((Town.treatment + 2) % 4)
		var made := Time.get_ticks_msec() - from
		await until(func() -> bool:
			main._stale = true
			return (main.world as Town).settled(), 40.0)
		print("COST ", {look = Main.arg("treat", "D"), rss_mib = snappedf(rss, 0.1), video_mib = snappedf(video, 0.1),
				switch_ms = made, view_ready_ms = Time.get_ticks_msec() - from})
	# the same place for a while, at speed: --watch=PACE --shots=N --every=SECONDS
	if Main.arg("watch", "") != "":
		main.set_speed(int(Main.arg("watch")))
		main.set_playing(true)
		for k in int(Main.arg("shots", "6")):
			await get_tree().create_timer(float(Main.arg("every", "1"))).timeout
			await RenderingServer.frame_post_draw
			get_viewport().get_texture().get_image().save_png(_dir.path_join("watch_%02d.png" % k))
			print("SCENE watch ", main.sim.tick(), " ", (main.world as Town).counts)
	# someone followed for a while: --follow=KIND:NTH:PPM --shots=N --every=SECONDS --pace=K
	var who := Main.arg("follow", "")
	if who != "":
		var p := who.split(":")
		(main.world as Town).held = -1.0
		main.world.set_hour(fmod(main.sim.minute() / 60.0, 24.0))
		var id := int(p[1])
		if p.size() > 3:
			id = await moving(int(p[0]), int(p[1]))
		main.show_one(int(p[0]), id)
		main.rig.go(main._where(int(p[0]), id), float(p[2]), true)
		main.set_speed(int(Main.arg("pace", "2")))
		if Main.arg("sheet") != "":
			await sheet()
			main.quit()
			return
		main.set_playing(true)
		for k in int(Main.arg("shots", "6")):
			await get_tree().create_timer(float(Main.arg("every", "2"))).timeout
			await RenderingServer.frame_post_draw
			get_viewport().get_texture().get_image().save_png(_dir.path_join("follow_%02d.png" % k))
			print("SCENE follow ", main.sim.tick(), " share ", snappedf(main._share, 0.01), " at ", main._where(int(p[0]), id), " ", (main.world as Town).counts)
	main.quit()


## The sheet of the one followed, and pages of it, a picture of each:
## --sheet=keep:7/b8/t0,since:200,tell,alert,steps:3,small,story,details:12 (from its 12th line),family,company,trace,horde,find,with:7/8/9 (these beside them), mark:7
func sheet() -> void:
	var h := main.hud as TownHud
	var c := h.card as TownCard
	await until(func() -> bool: return not c.story.is_empty(), 20.0)
	for l in Main.arg("sheet").split(","):
		var t0 := Time.get_ticks_msec()
		match l.get_slice(":", 0):
			"small":
				c.pull(0)
			"story":
				c.pull(1)
			"details":
				c.pull(1)
				c._turn_to(true)
				await until(func() -> bool: return not c.shown.is_empty(), 20.0)
				if ":" in l: # (from this line of it on)
					await frames(3)
					c._text.scroll_to_line(int(l.get_slice(":", 1)))
			"map", "log", "watch", "people", "quiet":
				var e := h as EraHud
				if l == "quiet":
					e.quiet(not e._quiet)
				else:
					e.view(l)
				await frames(60)
			"place":
				main.show_one(3, int(c.story.home))
				await frames(90)
			"eye":
				h.show_unfolding()
				await frames(60)
			"alone":
				h.watch_wanted.emit(int(c.story.get("id", -1)))
				main.set_playing(true)
				await get_tree().create_timer(6.0).timeout
				main.set_playing(false)
			"find":
				h.show_panel(h.find)
				await until(func() -> bool: return h._found.get_child_count() > 0, 20.0)
			"keep": # (these are marked, people, then b7 for a building and t0 for a town)
				for p in l.get_slice(":", 1).split("/"):
					var kind := 3 if p.begins_with("b") else 4 if p.begins_with("t") else 0
					main.watching.turn(kind, int(p.trim_prefix("b").trim_prefix("t")), "somebody")
			"since": # (from this tick on)
				h.show_panel(null)
				h.show_panel(h.news)
				h.news_of("since", int(l.get_slice(":", 1)))
				await until(func() -> bool: return h._since_asked < 0, 20.0)
			"tell":
				h.show_panel(null)
				h.show_panel(h.news)
				h.news_of("tell")
			"alert":
				var p: Dictionary = c.story.people[0]
				h.alarm({"head": "%s is bitten" % p.name, "text": "12:05. By one of the undead at the door", "kind": 0, "id": p.id, "face": p})
			"steps": # (this one of their story)
				c.steps_wanted.emit(c.story.beats, int(l.get_slice(":", 1)), int(c.story.id))
				await until(func() -> bool: return h.steps._asked < 0, 20.0)
				await frames(40)
			"with":
				h.page.close()
				c.page_wanted.emit("these")
				for p in l.get_slice(":", 1).split("/"):
					h.page.add(int(p))
			"mark":
				h.page._marked = int(l.get_slice(":", 1))
				h.page._show()
			_:
				h.page.told = {}
				c.page_wanted.emit(l)
		await until(func() -> bool: return not h.page.visible or not h.page.told.is_empty() and h.page._asked < 0, 60.0)
		print("SHEET ", l, " ", Time.get_ticks_msec() - t0, " ms")
		await until(func() -> bool:
			main._stale = true
			return (main.world as Town).settled(), 40.0)
		for n in 6:
			(main.world as Town).time += 0.5
			main._stale = true
			await frames(2)
		await RenderingServer.frame_post_draw
		get_viewport().get_texture().get_image().save_png(_dir.path_join("sheet_%s.png" % l.replace(":", "_").replace("/", "_")))


## The menu's way into the buildings: --page=1
func page() -> void:
	main.menu.visible = true
	main.menu.first()
	if Main.arg("page") == "2":
		(main.menu as TownMenu).showcase()
	elif Main.arg("page") == "3":
		(main.menu as TownMenu).looks()
	elif Main.arg("page") == "4":
		(main.menu as TownMenu).settings()
	elif Main.arg("page") == "setup":
		await setup()
		return
	elif Main.arg("page") == "report": # (--people=7/8: those one followed; --screens=6)
		await report()
		return
	elif Main.arg("page") == "playback": # (--at=0.1/0.5/1: how far into the run)
		await playback()
		return
	elif Main.arg("page") == "unfolding": # (what the eye opens; with --with=ID on the sheet)
		main.menu.visible = false
		var h := main.hud as TownHud
		if Main.arg("with") != "":
			h.wanted.emit(0, int(Main.arg("with")))
			await until(func() -> bool: return not (h.card as TownCard).story.is_empty(), 60.0)
		h.show_unfolding()
		await until(func() -> bool: return h.unfolding.heard.size() > 0 and h.unfolding._asked < 0, 60.0)
	elif Main.arg("page") == "6": # (as the app opens)
		main.menu.in_play = false
		main.menu.first()
	elif Main.arg("page") == "5":
		pass # (the first page itself)
	else:
		(main.menu as TownMenu).interiors()
	await frames(5)
	await RenderingServer.frame_post_draw
	get_viewport().get_texture().get_image().save_png(_dir.path_join("page.png"))


## The page a new run is made on: as it opens, changed, and what is told of the run that is open.
func setup() -> void:
	var m := main.menu
	var shot := func(name_: String) -> void:
		await frames(5)
		await RenderingServer.frame_post_draw
		get_viewport().get_texture().get_image().save_png(_dir.path_join("setup_%s.png" % name_))
	m.choose()
	await shot.call("first")
	var p: SetupPage = m._box.get_child(-1)
	p._starts.select(5)
	p._starts.item_selected.emit(5)
	for b: Button in p.find_children("*", "Button", false, false):
		if b.text.begins_with("+"):
			b.pressed.emit()
	p.change("bite", 0.8)
	p.change("runner", 0.12)
	await shot.call("changed")
	m._scroll.scroll_vertical = 520
	await shot.call("changed_below")
	m.details()
	await shot.call("details")


## The closing report, screen after screen.
func report() -> void:
	main.menu.visible = false
	var h := main.hud as TownHud
	var shot := func(name_: String) -> void:
		await frames(12)
		await RenderingServer.frame_post_draw
		get_viewport().get_texture().get_image().save_png(_dir.path_join("report_%s.png" % name_))
	await frames(30)
	await shot.call("over")
	for p in Main.arg("people").split("/", false):
		main.watching.stayed[int(p)] = 100.0
	(main as TownMain).open_report()
	await until(func() -> bool: return not h.report.told.is_empty(), 60.0)
	await frames(20)
	for k in int(Main.arg("screens", "6")):
		h.report._scroll.scroll_vertical = int(k * (h.report.size.y - 40))
		await shot.call(str(k))


## The county played back, stopped at some moments of it.
func playback() -> void:
	main.menu.visible = false
	var h := main.hud as TownHud
	await frames(30)
	(main as TownMain).open_report()
	await until(func() -> bool: return not h.report.told.is_empty(), 60.0)
	h.report.playback_wanted.emit(h.report.told.turns, true)
	await until(func() -> bool: return not h.playback.told.is_empty(), 60.0)
	if Main.arg("movie") != "": # (with --fixed-fps: a picture of each frame, and a little of its end)
		var left := 40
		var n := 0
		while left > 0:
			await RenderingServer.frame_post_draw
			get_viewport().get_texture().get_image().save_jpg(_dir.path_join("movie_%04d.jpg" % n), 0.92)
			n += 1
			left -= 0 if h.playback.playing else 1
		return
	h.playback.play(false)
	for x in Main.arg("at", "0.05/0.25/0.5/1").split("/"):
		h.playback.seek(int(float(x) * (h.playback._starts.size() - 1)))
		h.playback._says.modulate.a = 1.0
		await frames(70)
		await RenderingServer.frame_post_draw
		get_viewport().get_texture().get_image().save_png(_dir.path_join("playback_%s.png" % x))


## Buildings with their roofs off: --open=TYPE.NTH:FLOOR:HOUR[:PPM[:c]],...  (or b1234 for one by number)
func opened() -> void:
	for l in Main.arg("open").split(","):
		var p := l.split(":")
		var b := int(p[0].substr(1))
		if p[0].begins_with("z"):
			var all := main.sim.stage_beset()
			print("SCENE beset: ", all.size())
			if all.is_empty():
				continue
			b = all[mini(b, all.size() - 1)]
		elif not p[0].begins_with("b"):
			var all := main.sim.stage_buildings(int(p[0]))
			b = all[mini(int(p[0].get_slice(".", 1)) if "." in p[0] else 0, all.size() - 1)]
		var t := main.world as Town
		if p.size() > 2:
			t.held = float(p[2])
			t.set_hour(fmod(main.sim.minute() / 60.0, 24.0))
			t.renew()
		main.show_one(3, b)
		(main as TownMain)._floor = int(p[1]) if p.size() > 1 else 0
		var near: float = float(p[3]) if p.size() > 3 else (main as TownMain)._whole(b)
		if p.size() > 4: # (nothing covers the picture, so its middle is the middle)
			main.rig.lean = Vector2.ZERO
		main.rig.go(main._where(3, b), near, true)
		await frames(3)
		await until(func() -> bool:
			main._stale = true
			return t.settled() and not t.is_opening(), 40.0)
		if p.size() > 4: # (without the controls; z: at one of the undead in there)
			main.hud.visible = false
			for id in 12000 if p[4] == "z" else 0:
				if main.sim.stage_place(1, id).w == b and main.sim.stage_floor(1, id) == int(p[1]):
					main.rig.go(main._where(1, id), near, true)
					break
		for n in 4:
			t.time += 1.0
			main._stale = true
			await frames(2)
		await RenderingServer.frame_post_draw
		get_viewport().get_texture().get_image().save_png(_dir.path_join("open_%s.png" % l.replace(":", "_")))
		print("SCENE open ", l, " building ", b, " ", t.counts, " ", main.sim.stage_inside_cost())


## Staged scenes, a picture of the end of each step: --staged=0,1,...
func staged() -> void:
	var m := main as TownMain
	for l in Main.arg("staged").split(","):
		var k := int(l)
		m.play_scene(k)
		if m._staged.is_empty():
			print("SCENE staged ", k, " none")
			continue
		print("SCENE staged ", k, " building ", m._staged.b, " steps ", m._staged.steps)
		var last := false
		while not last:
			await until(func() -> bool: return m._next < 0.4 or m._staged.holds - m._next > float(Main.arg("after", "99")), 60.0)
			await RenderingServer.frame_post_draw
			get_viewport().get_texture().get_image().save_png(_dir.path_join("staged_%d_%d.png" % [k, m._staged.step]))
			print("SCENE staged ", k, " step ", m._staged.step, " ", (m.world as Town).counts)
			last = m._staged.step + 1 >= m._staged.steps
			var was: int = m._staged.step
			if Main.arg("after") != "" and not last:
				m.step_scene(1)
			await until(func() -> bool: return m._staged.step != was or last, 30.0)
	m.end_scene()


## The nth in view who is on the way somewhere on foot, once somebody is: the run plays for that.
func moving(kind: int, nth: int) -> int:
	main.set_speed(int(Main.arg("pace", "2")))
	main.set_playing(true)
	var was := {}
	for n in 60:
		await get_tree().create_timer(0.6).timeout
		var now := {}
		var going := []
		for id in 12000:
			var a := main.sim.stage_place(kind, id)
			if not is_finite(a.x) or a.w != -1.0:
				continue
			now[id] = Vector2(a.x, a.z)
			if was.has(id) and now[id].distance_to(was[id]) > 0.4 and now[id].distance_to(was[id]) < 6.0:
				going.append(id)
		if going.size() > nth:
			return going[nth]
		was = now
	print("SCENE nobody walks here")
	return 0


func sim_building(kind: int, nth := 0) -> Vector4:
	var all := main.sim.stage_buildings(kind)
	return main.sim.stage_place(3, all[mini(nth, all.size() - 1)] if not all.is_empty() else 0)


## Where the nth person or undead stands with company out of doors.
func outdoors(kind: int, nth: int) -> Vector2:
	var all := PackedVector2Array()
	for id in 12000:
		var p := main.sim.stage_place(kind, id)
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


## What a picture costs: all of a frame, drawn anew each time and as fast as it goes, and the part of
## it that the app itself takes. Drawn by the processor, the first tells of the pixels only roughly.
func cost(of: String) -> void:
	DisplayServer.window_set_vsync_mode(DisplayServer.VSYNC_DISABLED)
	Engine.max_fps = 0
	var all := PackedFloat32Array()
	var own := PackedFloat32Array()
	for n in 90:
		main._stale = true
		(main.world as Town).time += 0.033
		var from := Time.get_ticks_usec()
		await get_tree().process_frame
		if n >= 10:
			all.append((Time.get_ticks_usec() - from) / 1000.0)
			own.append(main.draw_us / 1000.0)
	all.sort()
	own.sort()
	var view: SubViewport = (main.world as Town)._view
	print("COST ", {look = Main.arg("treat", "D"), at = of, frame_ms = snappedf(all[40], 0.1), app_ms = snappedf(own[40], 0.01),
			picture = view.size, calls = RenderingServer.viewport_get_render_info(view.get_viewport_rid(), RenderingServer.VIEWPORT_RENDER_INFO_TYPE_VISIBLE, RenderingServer.VIEWPORT_RENDER_INFO_DRAW_CALLS_IN_FRAME),
			triangles = RenderingServer.viewport_get_render_info(view.get_viewport_rid(), RenderingServer.VIEWPORT_RENDER_INFO_TYPE_VISIBLE, RenderingServer.VIEWPORT_RENDER_INFO_PRIMITIVES_IN_FRAME)})
