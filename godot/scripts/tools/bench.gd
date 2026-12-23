extends Steps
## Measures drawing at each closeness, with the run paused and playing as fast as it can. In the
## app: Menu, Developer, "Measure drawing"; the result goes to the clipboard and user://bench.json.
## On a computer: -- --bench=FILE [--county=navarro] [--severity=0] [--seed=1] [--at=TICK]
## or [--open=FOLDER OF A RUN]; --free=1 for as many frames as it can

const SECONDS := 4.0


func run() -> void:
	var file := Main.arg("bench")
	var alone := file != ""
	if alone:
		if Main.arg("free") != "":
			DisplayServer.window_set_vsync_mode(DisplayServer.VSYNC_DISABLED)
			Engine.max_fps = 0
		await frames(5)
		if Main.arg("open") != "":
			main.open(Main.arg("open"))
			await until(func() -> bool: return main.world != null and main.sim.tick() >= 0)
		elif not await begin(Main.arg("county", "small"), int(Main.arg("severity", "0")), int(Main.arg("seed", "1"))):
			printerr("BENCH the run did not start: ", main.status)
			main.quit(1)
			return
		if int(Main.arg("at", "0")) > 0:
			await play_to(int(Main.arg("at")), 3000.0)
	main.hud.notice("Measuring: about 40 seconds. Hands off", 6.0)
	main.hud.show_panel(null)
	RenderingServer.viewport_set_measure_render_time(get_viewport().get_viewport_rid(), true)
	var seat: Dictionary = main.world.towns.filter(func(t: Dictionary) -> bool: return t.rank == 2)[0]
	var out := {"device": main.device.report(main.sim, main.status), "stages": []}
	for playing: bool in [false, true]:
		if playing:
			main.sim.play(0.0)
			main.playing = true
		for ppm: float in [main.rig.widest(), 0.2, 0.8, 3.0]:
			main.rig.follow = Callable()
			main.rig.go(seat.at if ppm > main.rig.widest() else main.world.size * Vector2(0.5, -0.5), ppm, true)
			await frames(10)
			out.stages.append(await _stage(playing, ppm))
	main.set_playing(false)
	out.after = main.device.report(main.sim, main.status)
	var text := JSON.stringify(out, "  ")
	var f := FileAccess.open(file if alone else "user://bench.json", FileAccess.WRITE)
	f.store_string(text)
	f.close()
	if alone:
		main.quit()
	else:
		DisplayServer.clipboard_set(text)
		main.hud.notice("Measured. The result is on the clipboard", 10.0)
		queue_free()


func _stage(playing: bool, ppm: float) -> Dictionary:
	main.device.forget()
	var from := main.sim.tick()
	var t := Time.get_ticks_msec()
	var draw := PackedFloat32Array()
	var gpu := 0.0
	var way := 0.0
	while Time.get_ticks_msec() - t < SECONDS * 1000:
		# (a slow pan, so that each frame shows something else)
		way += 1.0
		main.rig.position += Vector2.from_angle(way / 60.0) * 2.0 / ppm
		await get_tree().process_frame
		draw.append(main.draw_us / 1000.0)
		gpu = maxf(gpu, RenderingServer.viewport_get_measured_render_time_gpu(get_viewport().get_viewport_rid()))
	draw.sort()
	var d := {"playing": playing, "ppm": snappedf(ppm, 0.001), "frame_ms": main.device.frames(),
			"fill_ms_mean": snappedf(Array(draw).reduce(func(a: float, b: float) -> float: return a + b) / draw.size(), 0.01),
			"fill_ms_p99": snappedf(draw[int(draw.size() * 0.99)], 0.01), "gpu_ms_max": snappedf(gpu, 0.01),
			"drawn": main.sim.drawn(),
			"draw_calls": Performance.get_monitor(Performance.RENDER_TOTAL_DRAW_CALLS_IN_FRAME),
			"ticks": main.sim.tick() - from, "rss_mib": snappedf(main.sim.memory().get("VmRSS", 0) / 1024.0, 0.1)}
	d.merge(main.device.heat())
	print("BENCH ", JSON.stringify(d))
	return d
