extends Steps
## What fast travel leaves behind: --pan=1 [--county=navarro_east] [--at=TICKS]. The camera flies low
## over town after town, zooms out, looks at the whole county, and comes back, twice. Each line: memory now
## and at most, squares asked for and not there yet, squares kept, and how long until the view was whole.

var _most := 0
var _deepest := 0


func look(place: Vector2, ppm: float) -> void:
	main.rig.follow = Callable()
	main.rig.go(place, ppm, true)
	main._stale = true


func note_() -> void:
	var w := int(main.sim.stage_made().x)
	_most = maxi(_most, w)


func whole(what: String) -> void:
	var t := main.world as Town
	var from := Time.get_ticks_msec()
	await frames(1)
	while not t.settled() and Time.get_ticks_msec() - from < 60000:
		main._stale = true
		note_()
		await frames(1)
	var took := Time.get_ticks_msec() - from
	var left := int(main.sim.stage_made().x)
	# and what is still being made for nobody
	while main.sim.stage_made().x > 0 and Time.get_ticks_msec() - from < 90000:
		main._stale = true
		await frames(1)
	var m := main.sim.memory()
	print("PAN %-24s view whole after %5d ms, %3d more asked for then, quiet after %5d ms; most asked for %3d; near %3d far %3d; now %4d MiB, most %4d MiB, video %3d MiB, made %d" % [
			what, took, left, Time.get_ticks_msec() - from, _most, t._near.size(), t._far.size(), m.get("VmRSS", 0) / 1024,
			m.get("VmHWM", 0) / 1024, Performance.get_monitor(Performance.RENDER_VIDEO_MEM_USED) / 1048576.0, main.sim.stage_made().y])
	_most = 0


func fly(from: Vector2, to: Vector2, ppm: float, seconds: float) -> void:
	var start := Time.get_ticks_msec()
	while true:
		var s := (Time.get_ticks_msec() - start) / 1000.0 / seconds
		look(from.lerp(to, minf(s, 1.0)), ppm)
		note_()
		await frames(1)
		if s >= 1.0:
			return


func run() -> void:
	await frames(3)
	if not await begin(Main.arg("county", "navarro_east"), Main.arg("severity", "severe"), int(Main.arg("seed", "1"))):
		main.quit(1)
		return
	var at := int(Main.arg("at", "0"))
	if at > 0:
		await play_to(at)
	get_window().content_scale_factor = float(Main.arg("scale", "2.625"))
	var towns: Array = main.world.towns.map(func(t: Dictionary) -> Vector2: return t.at)
	towns = towns.slice(0, 6)
	look(towns[0], 3.0)
	await whole("the first town")
	for turn in 2:
		for k in towns.size() - 1:
			await fly(towns[k], towns[k + 1], 3.0, 1.5)
		await whole("low over %d towns" % towns.size())
		for k in towns.size() - 1:
			await fly(towns[k], towns[k + 1], 1.1, 0.8)
		look(towns[0], 0.4)
		await whole("and then farther out")
		look(main.world.size * Vector2(0.5, -0.5), main.rig.widest())
		await whole("the county")
		look(towns[0], 20.0)
		await whole("the first town, close")
	main.quit()
