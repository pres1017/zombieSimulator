extends Steps
## Follows families chosen on the first evening, before anyone knows anything, through what the app
## shows of them: --story=DIR [--county --severity --seed] [--open=FOLDER] [--days=20] [--family=K]
## The cards of everyone in family K (all of the suggested ones without it) go to DIR/story.txt; with
## a screen, a picture each time something of weight happens to the one who is followed.


func run() -> void:
	var dir := Main.arg("story")
	DirAccess.make_dir_recursive_absolute(dir)
	if Main.arg("open") != "":
		main.open(Main.arg("open"))
		await until(func() -> bool: return main.world != null and main.sim.tick() >= 0)
	else:
		await begin(Main.arg("county", "small"), Main.arg("severity", "hard_won"), int(Main.arg("seed", "1")))
	var all: Array = await ask({"do": "suggest"})
	if Main.arg("family") != "":
		all = [all[int(Main.arg("family"))]]
	var out := FileAccess.open(dir.path_join("story.txt"), FileAccess.WRITE)
	out.store_line("run: " + main.run_dir)
	var seen := DisplayServer.get_name() != "headless"
	var last := ""
	var shots := 0
	while main.sim.tick() < int(Main.arg("days", "20")) * 288:
		await play_to(main.sim.tick() / 24 * 24 + 24)
		if not seen:
			continue
		var c: Dictionary = await ask({"do": "person", "id": all[0].id})
		var news: Array = c.events.filter(func(e: Dictionary) -> bool: return e.big)
		var now: String = news[-1].text if not news.is_empty() else ""
		if now != last and shots < 24:
			last = now
			shots += 1
			main.show_one(0, all[0].id)
			main.rig.go(main.sim.place(0, all[0].id, 1.0), 2.0, true)
			await frames(40)
			await RenderingServer.frame_post_draw
			get_viewport().get_texture().get_image().save_png(dir.path_join("day%02d-%04d.png" % [main.sim.tick() / 288, main.sim.tick()]))
	for one: Dictionary in all:
		out.store_line("\n=== %s, %d, %s" % [", ".join(one.family), one.id, one.home])
		var c: Dictionary = await ask({"do": "person", "id": one.id})
		var who := [one.id]
		for p: Dictionary in c.people:
			if p.tie != "friend" and not who.has(p.id):
				who.append(p.id)
		for id: int in who:
			c = await ask({"do": "person", "id": id})
			out.store_line("\n%s (%d), %s" % [c.title, id, c.sub])
			for l: Array in c.lines:
				out.store_line("  %s: %s" % l)
			for p: Dictionary in c.people:
				out.store_line("  - %s, %s: %s" % [p.name, p.tie, p.note])
			for e: Dictionary in c.events:
				out.store_line("  %s  %s" % [e.clock, e.text])
	out.close()
	main.quit()
