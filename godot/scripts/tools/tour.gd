extends Steps
## Goes to the same places at the same moments of one known run and takes pictures:
##   godot --path godot -- --tour=DIR [--county=small] [--seed=1] [--severity=hard_won]

var _dir := ""


func shot(name_: String, settle := 30) -> void:
	main._share = 1.0
	await frames(settle)
	await RenderingServer.frame_post_draw
	get_viewport().get_texture().get_image().save_png(_dir.path_join(name_ + ".png"))
	print("TOUR ", name_, " tick ", main.sim.tick(), " drawn ", main.sim.drawn())


func look(place: Vector2, ppm: float) -> void:
	main.rig.follow = Callable()
	main.rig.go(place, ppm, true)


func run() -> void:
	_dir = Main.arg("tour")
	DirAccess.make_dir_recursive_absolute(_dir)
	await frames(5)
	await shot("00-menu")
	main.menu.choose()
	await shot("01-new")
	if not await begin(Main.arg("county", "small"), Main.arg("severity", "hard_won"), int(Main.arg("seed", "1"))):
		printerr("TOUR the run did not start: ", main.status)
		main.quit(1)
		return
	var towns: Array = main.world.towns
	var seat: Dictionary = towns.filter(func(t: Dictionary) -> bool: return t.rank == 2)[0]
	await shot("02-county-evening")
	await play_to(6)
	look(seat.at, 0.25)
	await shot("03-town-evening")
	await play_to(30)
	look(seat.at, 0.7)
	await shot("04-town-night")
	var some: Array = await ask({"do": "suggest"})
	main.show_one(0, some[0].id)
	await until(func() -> bool: return main.hud.card.visible)
	await shot("05-family-at-night", 60)
	main.hud.back()
	await play_to(166)
	look(seat.at, 0.35)
	await shot("06-town-morning")
	look(seat.at, 1.2)
	await shot("07-block-morning")
	main.rig.overview(true)
	await shot("08-county-day")
	main.hud.show_panel(main.hud.news)
	await shot("09-news")
	main.hud.show_panel(main.hud.news)
	main.show_one(0, some[0].id)
	await shot("10-person-day", 60)
	main.hud.back()
	main.sim.set_dev(true)
	look(seat.at, 3.0)
	main.hud.show_panel(main.hud.device)
	await shot("11-developer", 40)
	main.sim.set_dev(false)
	main.hud.back()
	main.set_playing(false)
	get_window().size = Vector2i(411, 890)
	await frames(5)
	main.show_one(0, some[0].id)
	await shot("12-upright", 60)
	main.hud.back()
	main.rig.overview(true)
	await shot("13-upright-county")
	main.quit()
