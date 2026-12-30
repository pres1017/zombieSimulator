extends "res://scripts/tools/bench.gd"
## First the fights of ten ticks at a minute a second from close by, played and not played in turn.
## Then the app's own measurement, and what interiors cost while the run plays: the street in front
## of a house, that house open, the hospital open, one building after another for as long as four
## stages, and the street once more with everything closed. In between, what the memory is used for.

const HOUSE := 0
const HOSPITAL := 8
## Ticks with fights that are looked at, half of them with the fights played.
static var fight_ticks := 2 if brief else 10


func lasts() -> float:
	return super() + seconds * 8 + 6 + fight_ticks * 5 + 25


func _measure() -> String:
	_away = main.away
	var parts := {before = main.sim.memory_parts()}
	# (first, while the run is where whoever measures left it)
	var fights := await _fights()
	parts.after_fights = main.sim.memory_parts()
	if Main.arg("only") == "fights":
		return JSON.stringify({fights = fights}, "  ")
	var openings := await _openings()
	if Main.arg("only") == "openings":
		return JSON.stringify({fights = fights, openings = openings}, "  ")
	var text := await super()
	if text == "" or _over():
		return ""
	parts.after_playing = main.sim.memory_parts()
	var out: Dictionary = JSON.parse_string(text)
	out.fights = fights
	out.openings = openings
	out.look = Town.TREATMENTS[Town.treatment]
	out.phase = 5 if Look.era else 4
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
	parts.after_interiors = main.sim.memory_parts()
	# (what of it was only kept in case somebody wants it again)
	out.give_back_ms = snappedf(main.sim.give_back(), 0.1)
	parts.after_giving_back = main.sim.memory_parts()
	out.memory_mib = parts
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


## The first houses and the hospital, each opened from the street and then once more: ms from the tap to
## the first picture of it (the roof begins to go), to the floor being there, to the roof being off (which
## is meant to take 400), and the longest single picture meanwhile, which is all that ever stands still.
func _openings() -> Array:
	var all := []
	var t := main.world as Town
	main.set_playing(false)
	for b: int in Array(main.sim.stage_buildings(HOUSE).slice(0, 1 if brief else 4)) + Array(main.sim.stage_buildings(HOSPITAL).slice(0, 1)):
		main.hud.back()
		main.rig.follow = Callable()
		main.rig.go(main._where(3, b), (main as TownMain)._whole(b), true)
		await until(func() -> bool: return _over() or t.settled() and not t.is_opening(), 15.0)
		for again: bool in [false, true]:
			main.hud.back()
			await until(func() -> bool: return _over() or t.opened < 0 and not t.is_opening(), 5.0)
			await frames(5)
			if _over():
				return all
			var began := Time.get_ticks_usec()
			var from := began
			var d := {b = b, again = again, first_ms = 0.0, floor_ms = 0.0, open_ms = 0.0, longest_ms = 0.0}
			main._open_card(3, b)
			while Time.get_ticks_usec() - began < 5_000_000 and d.open_ms == 0.0 and not _over():
				await get_tree().process_frame
				var now := Time.get_ticks_usec()
				d.longest_ms = maxf(d.longest_ms, (now - from) / 1000.0)
				from = now
				var since := (now - began) / 1000.0
				if d.first_ms == 0.0 and t._wants.x == b:
					d.first_ms = since
				if d.floor_ms == 0.0 and t.opened == b and t._inner.mesh != null:
					d.floor_ms = since
				if t.opened == b and not t.is_opening():
					d.open_ms = since
			d.merge(_cost())
			for k: String in ["first_ms", "floor_ms", "open_ms", "longest_ms"]:
				d[k] = snappedf(d[k], 0.1)
			print("BENCH opening ", JSON.stringify(d))
			all.append(d)
	main.hud.back()
	return all


## The busiest fight of each tick from close by, for as long as it is played.
func _fights() -> Dictionary:
	var was := main.speed
	var spans := {true: PackedFloat32Array(), false: PackedFloat32Array()}
	var works := {true: PackedFloat32Array(), false: PackedFloat32Array()}
	var blows := {true: 0, false: 0}
	var most := 0
	var worst: Array[Dictionary] = []
	var calls := {true: 0, false: 0}
	var seen := {true: 0, false: 0}
	for k in fight_ticks:
		var on := k % 2 == 0
		main.sim.stage_play_fights(on)
		var tick := main.sim.tick()
		# (a tick with a fight in it, looked for at a tick a second; there may be none to find)
		main.set_speed(5)
		main.set_playing(true)
		await until(func() -> bool: return _over() or main.sim.tick() > tick and main.sim.stage_fight().z > 0, 30.0)
		main.set_speed(4)
		var f := main.sim.stage_fight()
		if _over() or f.z <= 0:
			break
		main.rig.follow = Callable()
		main.rig.go(Vector2(f.x, f.y), 30.0, true)
		seen[on] += 1
		blows[on] += int(f.z)
		most = maxi(most, int(f.w))
		# (the first moments are of getting there)
		await until(func() -> bool: return _over() or (main.world as Town).settled(), 1.0)
		var from := Time.get_ticks_usec()
		var began := from
		var end := from + 3_200_000
		while from < end and not _over():
			await get_tree().process_frame
			var now := Time.get_ticks_usec()
			spans[on].append((now - from) / 1000.0)
			works[on].append(main.draw_us / 1000.0)
			worst.append(_where_it_went((now - from) / 1000.0, (now - began) / 1000.0, on))
			calls[on] = maxi(calls[on], int(Performance.get_monitor(Performance.RENDER_TOTAL_DRAW_CALLS_IN_FRAME)))
			from = now
	main.sim.stage_play_fights(true)
	main.set_playing(false)
	main.speed = was
	var out := {most_in_one = most}
	for on: bool in [true, false]:
		out["played" if on else "not played"] = {ticks = seen[on], blows = blows[on], frame_ms = Device.spread(spans[on]),
				fill_ms = Device.spread(works[on]), draw_calls = calls[on]}
	worst.sort_custom(func(a: Dictionary, b: Dictionary) -> bool: return a.ms > b.ms)
	out.worst = worst.slice(0, 12)
	out.rss_mib = snappedf(main.sim.memory().get("VmRSS", 0) / 1024.0, 0.1)
	print("BENCH fights ", JSON.stringify(out))
	return out


## What a frame of a fight was spent on, ms: the rest of it is Godot's own and the graphics card's.
func _where_it_went(ms: float, since: float, played: bool) -> Dictionary:
	var w := main.world as Town
	var d := {ms = snappedf(ms, 0.1), at_ms = roundi(since), tick = main.sim.tick(), played = played,
			new_tick = snappedf(main.poll_us / 1000.0, 0.1), waiting = int(main.sim.stage_made().x), firsts = " ".join(w.firsts)}
	for k in 4:
		d[["squares", "floor", "figures", "marks"][k]] = snappedf(w.spent[k] / 1000.0, 0.1)
	return d
