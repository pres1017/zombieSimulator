extends "res://scripts/tools/bench.gd"
## The app's own measurement, and after it what interiors cost while the run plays: the street in
## front of a house, that house open, the hospital open, one building after another for as long as
## four stages, and the street once more with everything closed.

const HOUSE := 0
const HOSPITAL := 8


func lasts() -> float:
	return super() + seconds * 8 + 6


func _measure() -> String:
	var text := await super()
	if text == "" or _over():
		return ""
	var out: Dictionary = JSON.parse_string(text)
	out.look = Town.TREATMENTS[Town.treatment]
	out.closest_held_back = TownRig.held_back
	out.interiors = []
	var houses := main.sim.stage_buildings(HOUSE)
	var hospitals := main.sim.stage_buildings(HOSPITAL)
	main.sim.play(0.0)
	main.playing = true
	var close := (main as TownMain)._whole(houses[0])
	var stages := [["street", -1, houses[0]], ["house", houses[0], houses[0]]]
	if not hospitals.is_empty():
		stages.append(["hospital", hospitals[0], hospitals[0]])
	stages.append(["street again", -1, houses[0]])
	for s: Array in stages:
		if s[0] == "street again":
			out.interiors.append(await _one_after_another(houses))
		main.hud.back()
		if s[1] >= 0:
			main._open_card(3, s[1])
		main.rig.follow = Callable()
		main.rig.go(main._where(3, s[2]), close if s[1] < 0 else (main as TownMain)._whole(s[1]), true)
		await until(func() -> bool: return _over() or (main.world as Town).settled() and not (main.world as Town).is_opening(), 15.0)
		if _over():
			return ""
		var d := await _stage(true, main.rig.ppm())
		d.what = s[0]
		d.inside = _cost()
		out.interiors.append(d)
	main.set_playing(false)
	main.hud.back()
	out.after = main.device.report(main.sim, main.status)
	return JSON.stringify(out, "  ")


func _cost() -> Dictionary:
	var c := main.sim.stage_inside_cost()
	return {plan_ms = snappedf(c.x, 0.01), mesh_ms = snappedf(c.y, 0.01), kept_kib = snappedf(c.z / 1024.0, 0.1)}


## Roof after roof, each as soon as the one before it is off.
func _one_after_another(houses: PackedInt32Array) -> Dictionary:
	main.device.forget()
	var t := Time.get_ticks_msec()
	var opened := 0
	var worst := Vector2.ZERO
	var slowest := 0.0
	while Time.get_ticks_msec() - t < seconds * 4000 and not _over():
		var b := houses[opened % houses.size()]
		main._open_card(3, b)
		main.rig.go(main._where(3, b), (main as TownMain)._whole(b), true)
		var from := Time.get_ticks_msec()
		await until(func() -> bool: return _over() or (main.world as Town).opened == b and not (main.world as Town).is_opening(), 10.0)
		if _over():
			break
		slowest = maxf(slowest, Time.get_ticks_msec() - from)
		var c := main.sim.stage_inside_cost()
		worst = worst.max(Vector2(c.x, c.y))
		opened += 1
	if _over():
		return {}
	var d := {what = "one after another", opened = opened, slowest_ms = slowest, plan_ms_max = snappedf(worst.x, 0.01),
			mesh_ms_max = snappedf(worst.y, 0.01), frame_ms = main.device.frames(),
			rss_mib = snappedf(main.sim.memory().get("VmRSS", 0) / 1024.0, 0.1)}
	d.merge(main.device.heat())
	print("BENCH ", JSON.stringify(d))
	return d
