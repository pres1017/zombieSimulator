extends "res://scripts/tools/check.gd"
## The app's own checks (tools/check.sh), of the prototype: godot --headless --path godot
## res://proto/town.tscn -- --check. What differs is where things are to be touched.


func _by_touch() -> void:
	get_window().size = Vector2i(1280, 720)
	await frames(3)
	var rig := main.rig as TownRig
	main.hud.back()
	rig.overview(true)
	await frames(3)
	var town: Dictionary = main.world.towns[0]
	var mid := get_viewport().get_visible_rect().size / 2
	var at := rig.on_screen(town.at) + mid
	_finger(0, at, true)
	_finger(0, at, false)
	await until(func() -> bool: return main.hud.card.visible, 10.0)
	hold("a tap on a town opens its card", main.hud.card.visible and main.hud.card.kind == 4, main.hud.card.shown.get("title"))
	main.hud.back()
	# what is under the finger stays under it, however the camera leans and wherever it looks
	for turned in 2:
		rig.turn(turned, true)
		for z: float in [0.1, 0.5, 8.0]:
			rig.go(town.at, z, true)
			await frames(2)
			var from := mid + Vector2(-90, 40)
			var held := rig.at_pixel(from)
			_finger(0, from, true)
			_slide(0, from, from + Vector2(100, -70))
			_finger(0, from + Vector2(100, -70), false)
			await frames(2)
			var off := (rig.on_screen(held) + mid).distance_to(from + Vector2(100, -70))
			hold("a finger drags the ground along", off < 1.5, [z, off])
	rig.go(town.at, 0.5, true)
	await frames(3)
	_finger(0, mid - Vector2(50, 0), true)
	_finger(1, mid + Vector2(50, 0), true)
	_slide(1, mid + Vector2(50, 0), mid + Vector2(150, 0))
	await frames(20)
	_finger(0, mid, false)
	_finger(1, mid, false)
	hold("two fingers zoom", absf(rig.ppm() - 1.0) < 0.02, rig.ppm())
	hold("and open nothing", not main.hud.card.visible)
	await _followed()


## Whoever is out on foot can be touched, and followed: they stay where the eye is.
func _followed() -> void:
	var rig := main.rig as TownRig
	var mid := get_viewport().get_visible_rect().size / 2
	var share := 0.5
	var found := -1
	for id in 12000:
		var p := main.sim.stage_place(0, id, share)
		if is_finite(p.x) and p.w == -1.0:
			rig.go(Vector2(p.x, p.z), 20.0, true)
			main._stale = true
			await frames(3)
			var now := main.sim.stage_place(0, id, main._share)
			if (main.world as Town).counts[0] > 0 and now.w == -1.0:
				var at := rig.on_screen(Vector2(now.x, now.z)) + mid
				_finger(0, at, true)
				_finger(0, at, false)
				await frames(3)
				if main.hud.card.kind == 0:
					found = main.hud.card.id
					break
	hold("someone in the street can be touched", found >= 0, found)
	if found < 0:
		return
	main.show_one(0, found)
	main.set_speed(1)
	main.set_playing(true)
	await get_tree().create_timer(3.0).timeout
	var lies := main.sim.stage_place(0, found, main._share)
	var off := rig.on_screen(Vector2(lies.x, lies.z)) + main.hud.covered()
	hold("and followed, played on", off.length() < 90.0 and rig.follow.is_valid(), off)
	main.set_playing(false)
	main.hud.back()
	await until(func() -> bool: return main.status.get("phase") == "paused")


func _saving() -> void:
	(main.hud as TownHud).show_counts(true)
	await frames(2)
	await super()
