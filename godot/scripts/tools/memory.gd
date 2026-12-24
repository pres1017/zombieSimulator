extends Steps
## What takes memory, step by step: --memory [--open=FOLDER | --county=... --severity=...] [--ticks=72]


func said(what: String) -> void:
	var m := main.sim.memory()
	print("MEMORY %-28s now %4d MiB, most %4d MiB, tick %d, video %d MiB" % [what, m.get("VmRSS", 0) / 1024, m.get("VmHWM", 0) / 1024,
			main.sim.tick(), Performance.get_monitor(Performance.RENDER_VIDEO_MEM_USED) / 1048576.0])


func run() -> void:
	await frames(5)
	said("the app, nothing open")
	if Main.arg("open") != "":
		main.open(Main.arg("open"))
		await until(func() -> bool: return main.world != null and main.sim.tick() >= 0)
	else:
		await begin(Main.arg("county", "small"), Main.arg("severity", "severe"), int(Main.arg("seed", "1")))
	await frames(10)
	said("a run open")
	var some: Array = await ask({"do": "suggest"})
	var t := Time.get_ticks_msec()
	await ask({"do": "person", "id": some[0].id})
	said("a card, the first: %d ms" % (Time.get_ticks_msec() - t))
	var from := main.sim.tick()
	var ticks := int(Main.arg("ticks", "72"))
	t = Time.get_ticks_msec()
	await play_to(from + ticks, 3000.0)
	said("%d ticks, %d ms each" % [ticks, (Time.get_ticks_msec() - t) / maxi(ticks, 1)])
	t = Time.get_ticks_msec()
	await ask({"do": "person", "id": some[0].id})
	said("a card after them: %d ms" % (Time.get_ticks_msec() - t))
	print("MEMORY ", JSON.stringify(main.device.report(main.sim, JSON.parse_string(main.sim.status()))))
	main.leave()
	await frames(5)
	said("let go of")
	main.quit()
