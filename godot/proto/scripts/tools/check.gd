extends "res://scripts/tools/check.gd"
## The app's own checks (tools/check.sh), of the prototype: godot --headless --path godot
## res://proto/town.tscn -- --check. What differs is where things are to be touched.


## --check=stories, --check=watch, --check=keep, --check=hand (turning and lights), --check=stride: only what is told of people, the camera that finds its
## own way, or what one keeps an eye on.
func run() -> void:
	if Main.arg("check") not in ["stories", "watch", "keep", "ends", "hand", "stride", "era", "older"]:
		await super()
		return
	await frames(3)
	if Main.arg("check") == "ends":
		await _ends()
		print("CHECK ", "all hold" if _bad == 0 else "%d FAILED" % _bad)
		main.quit(mini(_bad, 1))
		return
	await begin("small", "hard_won", 3)
	await play_to(TICKS)
	match Main.arg("check"):
		"stories":
			await _stories()
		"watch":
			await _watched()
		"keep":
			await _keeping()
		"stride": # (as late as in the whole of it, when many are about)
			await play_to(200)
			await _mid_stride()
		"era": # (what only the look of Phase 5 has)
			get_window().size = Vector2i(1080, 2400)
			get_window().content_scale_factor = 2.625
			await frames(3)
			await _skies()
			await _in_sight()
			await _learned()
			await _other_look()
			await _both()
			await _older()
		"older":
			await _older()
		"hand":
			get_window().size = Vector2i(1280, 720)
			await frames(3)
			await _turned()
			await _lit()
	print("CHECK ", "all hold" if _bad == 0 else "%d FAILED" % _bad)
	main.quit(mini(_bad, 1))


func _by_touch() -> void:
	get_window().size = Vector2i(1280, 720)
	await frames(3)
	var rig := main.rig as TownRig
	await frames(30)
	hold("everything has been drawn once before anybody looks closely", main.world.cold.is_empty() and main.world.is_warm(), main.world.cold)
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
	await _turned()
	await _lit()
	await _followed()
	await _stories()
	await _watched()
	await _indoors()
	await _looks()
	await _mid_stride()
	await _keeping()
	# (last: they open the run anew)
	await _skies()
	await _in_sight()
	await _learned()
	await _other_look()
	await _both()
	await _older()


## Whoever is out on foot can be touched, and followed: they stay where the eye is.
func _followed() -> void:
	var rig := main.rig as TownRig
	var mid := get_viewport().get_visible_rect().size / 2
	var found := -1
	for id in 12000:
		var p := main.sim.stage_place(0, id)
		if is_finite(p.x) and p.w == -1.0:
			rig.go(Vector2(p.x, p.z), 20.0, true)
			main._stale = true
			await frames(3)
			var now := main.sim.stage_place(0, id)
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
	main.set_speed(4)
	main.set_playing(true)
	var told := {}
	var early := false
	for n in 30:
		await get_tree().create_timer(0.1).timeout
		told[main._told] = true
		var c := main.hud.card
		early = early or c.shown.get("tick", 0) > main.seen_tick() or main._told > int(main.sim.minute())
	var shown: Array = told.keys()
	hold("the clock goes on between two ticks", shown.size() >= 3 and shown.back() - shown[0] <= 5, shown)
	hold("and the card does not run ahead of it", not early)
	# stopped in the middle of a step: all stands still, and goes on from there
	var tick := main.sim.tick()
	main.set_playing(false)
	await frames(20)
	var at_rest := [main._told, main._share, main.sim.stage_place(0, found)]
	await frames(20)
	var still := [main._told, main._share, main.sim.stage_place(0, found)]
	hold("stopped in the middle of a step, it stays there", main.sim.tick() - tick <= 1 and main._share < 1.0
			and at_rest == still, [at_rest, still, main.sim.tick() - tick])
	hold("with what is still to come held back", main._news.all(func(n: Dictionary) -> bool: return n.seen > main.seen_tick()))
	main.set_playing(true)
	await until(func() -> bool: return main._share >= 1.0 or main.sim.tick() > tick + 1, 10.0)
	await frames(3)
	hold("and goes on", main._told > at_rest[0], [at_rest[0], main._told])
	var lies := main.sim.stage_place(0, found)
	var off := rig.on_screen(Vector2(lies.x, lies.z)) + main.hud.covered()
	hold("and followed, played on", off.length() < 90.0 and rig.follow.is_valid(), off)
	main.set_playing(false)
	main.hud.back()
	await until(func() -> bool: return main.status.get("phase") == "paused")


## The camera that finds its own way: it says nothing early, takes the controls off the picture, and is the
## player's again at the first touch.
func _watched() -> void:
	var before := get_window().size
	get_window().size = Vector2i(430, 932)
	await frames(5)
	var m := main as TownMain
	var hud := main.hud as TownHud
	var rig := main.rig as TownRig
	var d := m.director
	hud.card.close_card()
	var mid := get_viewport().get_visible_rect().size / 2
	var early := [0]
	var spy := func(number: int, json: String) -> void:
		var a: Variant = JSON.parse_string(json)
		if a is Dictionary and a.get("kind") == "watch":
			early[0] += int(a.beats.any(func(b: Dictionary) -> bool: return int(b.tick) >= main.seen_tick() + 1))
	main.answered.connect(spy)
	await _eye(m)
	m.watch_from(-1)
	hold("asked to, the camera finds a story", d.on and await until(func() -> bool: return d.people.size() > 0 and d.who >= 0, 30.0), d.lead)
	hold("and the controls leave the picture", not hud._pill.visible and not hud._left.visible and not hud._watch.visible and hud._cast.visible)
	await until(func() -> bool: return d._since > 0.5 and d._fade == 0.0, 20.0)
	var at := m._where(0, d.who)
	hold("somebody of it is in the picture", at.is_finite() and _well_in(rig.on_screen(at)), rig.on_screen(at) if at.is_finite() else at)
	hold("with their faces, and who it is", hud._cast.get_child_count() == d.people.size() and d.people.any(func(p: Dictionary) -> bool: return int(p.id) == d.who))
	await until(func() -> bool: return d.log.any(func(l: Array) -> bool: return str(l[1]) == "says"), 20.0)
	hold("and it says so", hud._says[0].text != "" and "<" not in hud._says[0].text + hud._says[1].text, hud._says[0].text)
	# (quicker than it would by itself, to see more of it)
	d.own_pace = true
	main.set_speed(6)
	var from := main.sim.tick()
	await get_tree().create_timer(12.0).timeout
	hold("time goes on meanwhile", main.playing and main.sim.tick() > from + 20, main.sim.tick() - from)
	hold("it has heard nothing early", early[0] == 0, early[0])
	var shots := d.log.filter(func(l: Array) -> bool: return str(l[1]) != "says")
	hold("and does not flit about", shots.size() <= 3, shots)
	# one touch
	main.set_speed(2)
	await until(func() -> bool: return d._then.is_null(), 5.0)
	var was := rig.position
	_finger(0, mid, true)
	hold("one touch gives the camera back at once", not d.on and not rig.follow.is_valid() and hud._pill.visible and not hud._cast.visible)
	hold("where it was", rig.position.distance_to(was) < 3.0, rig.position.distance_to(was))
	_slide(0, mid, mid + Vector2(120, 0))
	_finger(0, mid + Vector2(120, 0), false)
	await frames(3)
	hold("and the same finger moves it", rig.position.distance_to(was) > 1.0 and not rig.follow.is_valid(), rig.position.distance_to(was))
	hold("whom it was with is on the sheet", hud.card.kind == 0 and hud.card.id == d.who, hud.card.id)
	var with := hud.card.id
	hud.show_unfolding()
	var stay := hud.unfolding._all.get_child(0) as Button
	hold("the eye offers to stay with whom one has open", hud.unfolding.visible and stay.text.begins_with("Stay with "), stay.text)
	stay.pressed.emit()
	hold("from the sheet it stays with them", d.on and d.lead == with, [with, d.lead])
	await until(func() -> bool: return d._then.is_null() and d.who >= 0, 10.0)
	main.notification(NOTIFICATION_WM_GO_BACK_REQUEST)
	hold("the way back ends it too", not d.on and not main.menu.visible)
	main.answered.disconnect(spy)
	await _captions(d)
	await _unfolds(d)
	await _together(d)
	await _another(d)
	await _light_taps(m)
	main.set_playing(false)
	hud.back()
	hud.card.close_card()
	await until(func() -> bool: return main.status.get("phase") == "paused")
	get_window().size = before
	await frames(5)


func _well_in(at: Vector2) -> bool:
	return Rect2(-mid_of() * Director.ROOM, mid_of() * 2.0 * Director.ROOM).grow(24.0).has_point(at)


func mid_of() -> Vector2:
	return get_viewport().get_visible_rect().size / 2


## Two who belong together are in one picture as long as there is room, and then it keeps to the one it is with.
func _together(d: Director) -> void:
	var m := main as TownMain
	var rig := main.rig as TownRig
	var out: Array = []
	for id in 12000:
		var p := main.sim.stage_place(0, id)
		if is_finite(p.x) and p.w == -1.0:
			out.append([id, Vector2(p.x, p.z)])
	# (one with somebody else some way off, and one for whom there is no room, whichever way they stand)
	var room := mid_of() * 2.0 * Director.ROOM
	var fits := func(v: Vector2) -> float:
		return minf(room.x / absf(v.dot(rig.right())), room.y / absf(v.dot(rig.away() * sin(rig.pitch()))))
	var one := -1
	var near := -1
	var far := -1
	for a: Array in out:
		for b: Array in out:
			var l: float = a[1].distance_to(b[1])
			if l > 9.0 and l < 14.0:
				one = a[0]
				near = b[0]
			elif l > 45.0 and one == a[0] and fits.call(b[1] - a[1]) < Director.WIDE * 0.9:
				far = b[0]
		if near >= 0 and far >= 0 and one == a[0]:
			break
		near = -1
		far = -1
	hold("there are some to try it on", near >= 0 and far >= 0, out.size())
	if near < 0 or far < 0:
		return
	m.watch_from(one)
	await until(func() -> bool: return d._then.is_null() and d.who == one, 10.0)
	main.set_playing(false)
	d.set_process(false)
	var with := func(ids: Array) -> void:
		d.people = ids.map(func(id: int) -> Dictionary: return {"id": id, "how": "well"})
		d._could = 99.0
		d._frame(false)
		d._mid_now = d._mid
		rig.go(m._where(0, one) + d._mid, minf(Director.WITH, d._fits_at), true)
	var seen := func(id: int) -> bool: return _well_in(rig.on_screen(m._where(0, id)))
	with.call([one, near])
	hold("two who are near each other are both in the picture", seen.call(one) and seen.call(near), [d._fits_at, d._mid])
	hold("no wider than it may be", d._fits_at >= Director.WIDE, d._fits_at)
	with.call([one, near, far])
	hold("one who is too far off does not push anybody out", seen.call(one) and seen.call(near) and not seen.call(far), d._fits_at)
	d._fits_at = Director.WIDE
	d._could = 0.0
	d.people = []
	d._frame(false)
	hold("it stays wide for a moment after", d._fits_at == Director.WIDE)
	for n in ceili(Director.AFTER / 0.3) + 1:
		d._frame(false)
	hold("and then comes nearer again", d._fits_at == INF and d._mid == Vector2.ZERO, [d._fits_at, d._mid])
	d.set_process(true)
	main.set_playing(true)


## What is said of somebody waits until they are in the picture, and is gone with them.
func _captions(d: Director) -> void:
	var m := main as TownMain
	var far := -1
	var one := -1
	for id in 12000:
		var at := m._where(0, id)
		if not at.is_finite():
			continue
		if one < 0:
			one = id
		elif at.distance_to(m._where(0, one)) > 300.0:
			far = id
			break
	m.watch_from(one)
	await until(func() -> bool: return d._then.is_null() and d.who == one, 10.0)
	# (by hand from here on, with nothing else to tell)
	d.set_process(false)
	d._say_nothing()
	d._pending = []
	var read: Array = []
	var hear := func(head: String, _why: String, _know: String) -> void: read.append(head)
	d.said.connect(hear)
	var beat := {"kind": "hide", "tick": m.seen_tick(), "hour": "", "head": "One hides", "why": [], "know": "", "weight": 3, "who": one, "all": [float(one)]}
	d._tell(beat, one)
	d._take(far, true)
	for n in 20:
		d._read(0.1)
	hold("what one does is not said over another's house", read.is_empty(), read)
	d._take(one, true)
	d._read(0.7)
	hold("but once they are in the picture", read == ["One hides"], read)
	d._take(far, true)
	hold("and it goes when the picture does", read == ["One hides", ""], read)
	d._tell(beat, one)
	for n in 9:
		d._read(5.0)
	hold("nor does it wait for ever", d._lines.is_empty() and read.size() == 2, d._lines)
	# danger that stays as it is does not begin anew because it is summed up, or was out of the picture for a moment
	d._take(one, true)
	d._same = 50.0
	d._tell(beat.merged({"tick": m.seen_tick() - 4}, true), one)
	hold("what sums up what was seen does not slow it again", d._same == 50.0, d._same)
	# what came of one moment is told in its order, and not left before a death has been told
	d._say_nothing()
	read.clear()
	d._tell(beat.merged({"kind": "death", "head": "One dies", "weight": 11, "nth": 2}, true), one)
	d._tell(beat.merged({"kind": "rescue", "head": "One saves somebody", "weight": 6, "nth": 1, "big": true}, true), one)
	d._hold = 0.0
	d._since = 60.0
	d._fought = Director.PARTS
	d._pending = [beat.merged({"kind": "death", "who": far, "all": [float(far)], "weight": 11, "nth": 3, "age": 0.0}, true)]
	d._decide(0.1)
	hold("it stays until a death has been told", d.who == one and d._then.is_null(), d.who)
	for n in 14:
		d._read(1.0)
	hold("whom somebody saved, and then that they died of it", read.filter(func(h: String) -> bool: return h != "") == ["One saves somebody", "One dies"], read)
	# left by one, with somebody who stays: both are told before it goes to anybody else
	d._say_nothing()
	read.clear()
	d._tell(beat.merged({"kind": "turn", "head": "One stays", "weight": 5, "nth": 2, "big": true}, true), one)
	d._tell(beat.merged({"kind": "turn", "head": "One is left", "weight": 5, "nth": 1, "big": true}, true), one)
	d._hold = 0.0
	d._since = 60.0
	d._fought = Director.PARTS
	d._read(1.0)
	d._hold = 0.0
	d._pending = [beat.merged({"kind": "turn", "who": far, "all": [float(far)], "weight": 5, "nth": 3, "age": 0.0}, true)]
	d._decide(0.1)
	hold("who stays is told before it goes to anybody else", d.who == one and d._then.is_null() and d._pending.size() == 1, [d.who, read])
	# whoever left is far away by now: that they did is still told before who stayed, and over whoever stayed
	d._say_nothing()
	read.clear()
	var left := beat.merged({"kind": "turn", "who": far, "all": [float(far), 77.0], "head": "One is left", "weight": 5, "nth": 4, "big": true, "age": 0.0}, true)
	d._pending = [left, beat.merged({"kind": "turn", "who": one, "all": [float(one), 77.0], "head": "One stays", "weight": 5, "nth": 5, "big": true, "age": 0.0}, true)]
	d._decide(0.1)
	for n in 14:
		d._read(1.0)
	hold("that somebody was left is told before who stayed with them", read.filter(func(h: String) -> bool: return h != "") == ["One is left", "One stays"] and d.who == one, [d.who, read])
	# bitten, two of them got loose by one of theirs, and that one dies of it: all of it, however it comes in
	var of_one := [["bitten", "Su is bitten", 10], ["rescue", "Al gets one off Su", 8], ["rescue", "Al gets one off Jen", 8], ["death", "Al dies", 11]]
	for order: Array in [[0, 1, 2, 3], [3, 2, 1, 0], [2, 0, 3, 1]]:
		d._pending = []
		d._say_nothing()
		read.clear()
		var all: Array = []
		var whole := func(head: String, why: String, _know: String) -> void: all.append(head if why == "" else head + " / " + why)
		d.said.connect(whole)
		d._lines.append({"head": "Al, 17", "why": "", "know": "", "weight": 10, "who": one})
		for k: int in order:
			d._tell(beat.merged({"kind": of_one[k][0], "head": of_one[k][1], "weight": of_one[k][2], "nth": k + 1, "big": true}, true), one)
		for n in 40:
			d._read(1.0)
		d.said.disconnect(whole)
		var told := all.filter(func(h: String) -> bool: return h not in ["", "Al, 17"])
		hold("four things of one moment, each told, as they came", told == ["Su is bitten", "Al gets one off Su / Al gets one off Jen", "Al dies"], told)
	d._pending = []
	d._say_nothing()
	d._take(one, true)
	d._same = 50.0
	d._take(far, true)
	hold("somebody else's danger is new", d._same == 0.0, d._same)
	d._clock += 8.0
	d._take(one, true)
	hold("and the first one's is as old as it was", d._same > 40.0, d._same)
	d._tell(beat, one)
	hold("something new does slow it", d._same == 0.0, d._same)
	await _ways(d, beat, one)
	d._say_nothing()
	d.said.disconnect(hear)
	d.set_process(true)
	m.stop_watching()


## What the eye opens: a few people in the midst of something, one of each kind, as of the moment that is seen. Whom
## one touches the camera stays with; the list keeps its order while time goes on.
func _eye(m: TownMain) -> void:
	var hud := m.hud as TownHud
	var u := hud.unfolding
	hud.show_unfolding()
	hold("the eye opens what is unfolding", u.visible and not m.director.on)
	await until(func() -> bool: return not u.heard.is_empty() and u._asked < 0, 20.0)
	var all := u.heard.duplicate()
	hold("a few people in the midst of something", u.ids.size() == mini(all.size(), Unfolding.SHOWN) and all.size() > 0, [u.ids, all.size()])
	hold("as of the moment that is seen, nothing later", all.all(func(x: Dictionary) -> bool: return int(x.since) <= m.seen_tick() + 1), all.map(func(x: Dictionary) -> Variant: return x.since))
	hold("one of a kind first", _kinds_of(all.slice(0, 3)).size() == mini(3, all.size()), all.slice(0, 3).map(func(x: Dictionary) -> Variant: return x.kind))
	hold("the camera's own choice stands on top", (u._all.get_child(0) as Button).text == "Let the camera choose")
	await frames(3)
	var out := u._all.get_children().filter(func(c: Control) -> bool: return not Rect2(Vector2.ZERO, get_viewport().get_visible_rect().size).intersects(c.get_global_rect()))
	hold("all of it on the screen", out.is_empty(), out.size())
	var a := {"id": 1, "kind": "ill"}
	var b := {"id": 2, "kind": "door"}
	var c := {"id": 3, "kind": "food"}
	var was: Array[int] = [2, 1]
	hold("who is still in it keeps their place", Unfolding.kept(was, [c, a, b]) == [b, a, c] and Unfolding.kept(was, [c, a]) == [c, a])
	if not u.ids.is_empty():
		var p := u.ids[0]
		(u._all.get_child(1) as Button).pressed.emit()
		hold("whom one touches the camera stays with", m.director.on and m.director.lead == p and m.director.chosen and not u.visible, [p, m.director.lead])
		await until(func() -> bool: return m.director.who == p, 30.0)
		hold("and begins with them", m.director.who == p, [p, m.director.who])
		m.stop_watching()
	hud.card.close_card()
	hud.show_unfolding()
	m.notification(NOTIFICATION_WM_GO_BACK_REQUEST)
	hold("the way back closes it", not u.visible and not m.menu.visible)


func _kinds_of(all: Array) -> Dictionary:
	var out := {}
	for x: Dictionary in all:
		out[x.kind] = true
	return out


## Whom the player chose it stays with and comes back to; what it found itself it leaves for something else that is
## unfolding when nothing more comes of it. Who is bitten it looks in on before what comes of it, and what was before
## says so and is told first.
func _unfolds(d: Director) -> void:
	var m := main as TownMain
	var one := -1
	var far := -1
	for id in 12000:
		# (with none of the undead about: danger has its own ways)
		if not m._where(0, id).is_finite() or main.sim.stage_near(id, 120.0).x > 0.0:
			continue
		if one < 0:
			one = id
		elif m._where(0, id).distance_to(m._where(0, one)) > 300.0:
			far = id
			break
	var person := func(id: int, how := "well") -> Dictionary:
		return {"id": id, "name": "P%d" % id, "first": "P%d" % id, "age": 40, "how": how, "looks": null, "tie": "sister", "where": "at home", "mate": false}
	var quiet := func(with: int, idle: float) -> void:
		d._take(with, true)
		d._then = Callable()
		d._asked = -1
		d._asked_what = ""
		d._pending = []
		d._say_nothing()
		d._left = {}
		d._looked = {}
		d._reads = -1.0
		d._hold = 0.0
		d._calm = 99.0
		d._quiet = idle
		d._idle = idle
		d._since = idle
		d._fought = 99.0
	for chosen: bool in [true, false]:
		m.watch_from(one, not chosen)
		await until(func() -> bool: return d._then.is_null() and d.who == one, 10.0)
		d.set_process(false)
		d.people = [person.call(one)]
		quiet.call(one, 500.0)
		d._decide(0.1)
		if chosen:
			hold("whom the player chose it does not leave because nothing happens", d.lead == one and d._asked_what == "", [d.lead, d._asked_what])
		else:
			hold("what it found itself it leaves then for what is unfolding", d.lead == -1 and d._asked_what == "unfolding", [d.lead, d._asked_what])
		d._asked = -1
		d.lead = one
		d.chosen = chosen
	d.chosen = true
	d.people = [person.call(one), person.call(far)]
	quiet.call(far, Director.RETURNS + 1.0)
	d._decide(0.1)
	hold("and it comes back to them", d._then.is_valid() and d.log[-1][1] == one and d.log[-1][2] == "back", d.log[-1])
	d.people[1] = person.call(far, "bitten").merged({"ill": {"since": main.seen_tick() - 80, "fever": false, "text": "Bitten six hours ago, and knows it"}})
	quiet.call(one, 20.0)
	d._decide(0.1)
	hold("it looks in on who is bitten before what comes of it", d.log[-1][1] == far and d.log[-1][2] == "bitten", d.log[-1])
	hold("and says so", d._lines.any(func(l: Dictionary) -> bool: return l.why.begins_with("Bitten six hours ago")), d._lines)
	quiet.call(far, 100.0)
	d._decide(0.1)
	hold("and stays with them", d._then.is_null() and d.who == far, d.log[-1])
	d._look_about()
	hold("and no hours go by in a moment", main.speed <= Director.QUIET, main.speed)
	# (but what it found itself it does not sit by for hours when nothing more is heard)
	d.chosen = false
	d.people = [person.call(one, "bitten").merged({"ill": {"since": main.seen_tick() - 80, "fever": false, "text": "Bitten six hours ago"}})]
	for idle: float in [Director.WAKE, Director.ENOUGH + Director.WAKE + 1.0]:
		quiet.call(one, idle)
		d._decide(0.1)
		hold("with one of the bitten it stays a while" if idle == Director.WAKE else "and then goes on", (d._asked_what == "unfolding") == (idle > Director.WAKE), [idle, d._asked_what])
	d._asked = -1
	d.lead = one
	d.chosen = true
	# somebody to whom nothing happens
	d.people = [person.call(one)]
	quiet.call(one, 20.0)
	d._still = {"id": one, "head": "One has been at home for ten hours", "why": "Behind barred doors"}
	d._decide(0.1)
	hold("when nothing happens it says what they are doing there", d._lines.size() == 1 and d._lines[0].head == d._still.head, d._lines)
	d._explained = false
	d._lines = []
	d._decide(0.1)
	hold("and that once", d._lines.is_empty(), d._lines)
	# a wound and the death of it, heard of late and the wrong way round
	quiet.call(one, 0.0)
	var read: Array = []
	var hear := func(head: String, why: String, _know: String) -> void: if head != "": read.append([head, why])
	d.said.connect(hear)
	var now := main.seen_tick()
	var beat := {"kind": "death", "tick": now - 5, "hour": "12:45", "head": "One dies", "why": [], "know": "", "weight": 11, "who": one, "all": [float(one)], "nth": 1}
	d._tell(beat, one)
	d._tell(beat.merged({"kind": "bitten", "tick": now - 6, "hour": "12:40", "head": "One is scratched", "weight": 10, "nth": 2}, true), one)
	for n in 20:
		d._read(1.0)
	hold("the wound is told before the death, and that both were before", read == [["One is scratched", "Earlier, at 12:40"], ["One dies", "Earlier, at 12:45"]], read)
	d.said.disconnect(hear)
	# of all that unfolds not the same kind again and again, nor only the worst
	d._kinds = ["ill"]
	d._tones = ["danger"]
	d._told = {}
	d._choose_going([{"id": one, "kind": "ill", "tone": "danger", "much": 79, "text": "", "more": ""}, {"id": far, "kind": "found", "tone": "good", "much": 66, "text": "P has found Q", "more": ""}])
	hold("after danger comes something else", d.lead == far and d._going.kind == "found", [d.lead, d._going])
	d._asked = -1
	d.set_process(true)
	m.stop_watching()


## The camera begins with somebody else: what it hears of them is nothing one has seen of whoever it was with
## before, whether that comes before the picture has changed or after; and one touch in between opens the new one.
func _another(d: Director) -> void:
	var m := main as TownMain
	var w := m.watching
	var was := w.marks
	var now := main.seen_tick()
	var up := range(12000).filter(func(id: int) -> bool: return m._where(0, id).is_finite())
	var a: int = up[0]
	var b: int = up[-1]
	main.set_playing(false)
	d.set_process(false) # (by hand)
	for early: bool in [true, false]:
		m.watch_from(a)
		main.set_playing(false)
		d._then.call()
		d._then = Callable()
		d.people = [{"id": a, "how": "well"}]
		m.stop_watching()
		main.hud.card.close_card()
		w.marks = [{"kind": 0, "id": a, "name": "", "looked": 3}, {"kind": 0, "id": b, "name": "", "looked": 3}]
		m.watch_from(b)
		main.set_playing(false)
		var says := JSON.stringify({"kind": "watch", "id": b, "tick": now, "state": "", "beats": [],
				"people": [{"id": b, "name": "Bo", "age": 40, "how": "well", "looks": null, "tie": "", "state": "", "where": ""}]})
		var cut := func() -> void:
			d._then.call()
			d._then = Callable()
			m._tell()
		if not early:
			cut.call()
		d.take(d._asked, says)
		m._tell()
		var looked := func() -> Array: return w.marks.map(func(x: Dictionary) -> int: return x.looked)
		hold("what is heard of somebody new is not of the one before, %s the picture is there" % ["before" if early else "once"],
				looked.call() == ([3, 3] if early else [3, now]), looked.call())
		if early:
			cut.call()
			hold("and it is of them when it is", looked.call() == [3, now], looked.call())
		m.stop_watching()
		main.hud.card.close_card()
		w.store()
		w.open(main.run_dir, now)
		var beat := {"tick": 5, "kind": "hide", "all": [a, b]}
		var since := {"beats": [beat], "places": [], "people": [a, b].map(func(id: int) -> Dictionary:
			return {"id": id, "name": "Ada" if id == a else "Bo", "age": 40, "how": "well", "looks": null, "state": ""})}
		var rows := KeptView.rows(since, w, func(_k: int, _i: int) -> void: pass)
		var new := rows.map(func(r: Control) -> bool:
			return r.find_children("*", "Label", true, false).any(func(l: Label) -> bool: return l.text == "1 new"))
		hold("closed and opened again, one has not read what happened to the one before", new == [true, false], new)
		for r in rows:
			r.free()
	# within one go of the camera too: from one story to the next
	w.marks = [{"kind": 0, "id": a, "name": "", "looked": 3}]
	m.watch_from(a)
	main.set_playing(false)
	d._then.call()
	d._then = Callable()
	d._keep_to(b)
	d.take(d._asked, JSON.stringify({"kind": "watch", "id": b, "tick": now, "state": "", "beats": [],
			"people": [{"id": b, "name": "Bo", "age": 40, "how": "well", "looks": null, "tie": "", "state": "", "where": ""}]}))
	m._tell()
	hold("nor from one story to the next", w.marks[0].looked == 3 and d.who == a, w.marks)
	m.stop_watching()
	main.hud.card.close_card()
	m.watch_from(b)
	m.stop_watching()
	hold("touched before the picture is there, it is with the new one", main.hud.card.kind == 0 and main.hud.card.id == b, [main.hud.card.id, a, b])
	main.hud.card.close_card()
	w.marks = was
	DirAccess.remove_absolute(main.run_dir.path_join(Watching.FILE)) # (as it was: nothing had been marked)
	d.set_process(true)


## The four ways of the settings: each does what it says there, and the one chosen is kept.
func _ways(d: Director, small: Dictionary, one: int) -> void:
	var m := main as TownMain
	var menu := main.menu as TownMenu
	hold("it slows for new danger and then goes faster, unless one wants it otherwise", Director.way == "fresh")
	var late := {"tick": m.seen_tick() - 4}
	var does := {}
	for w: String in Director.WAYS:
		menu.settings()
		var boxes := menu._box.get_children().filter(func(c: Node) -> bool: return c is CheckBox and c.get_meta("way") == w)
		boxes[0].pressed.emit()
		Director.way = "none"
		Director.read_way()
		hold("chosen in the settings, it is kept: %s" % Director.WAYS[w][0], boxes.size() == 1 and Director.way == w, Director.way)
		d._say_nothing()
		d._pending = []
		d._known = {}
		d._same = 50.0
		d._tell(small.merged(late, true), one)
		var slows := d._same == 0.0
		var says_small := not d._lines.is_empty()
		d._lines = []
		d._tell(small.merged({"kind": "bitten", "weight": 8, "head": "One is bitten"}, true), one)
		var says_bite := not d._lines.is_empty()
		d._heard({"tick": m.seen_tick(), "people": d.people, "state": "", "beats": [small.merged({"key": "small", "big": false}, true),
				small.merged({"key": "bite", "big": true, "kind": "bitten"}, true)]})
		does[w] = [slows, says_small, says_bite, d._pending.size(), d._slower()]
	hold("and each does what it says", does == {"fresh": [false, true, true, 2, 1.0], "filmed": [true, true, true, 2, 1.0],
			"few": [true, false, true, 2, 1.0], "calm": [false, true, true, 1, 2.0]}, does)
	Director.choose_way("fresh")
	menu.first()
	menu.visible = false


## The tap that takes the camera back opens nothing and closes nothing, wherever it falls; the next one does.
## The view turned by keys, by the mouse, by a finger that rests and by two that twist.
func _turned() -> void:
	var rig := main.rig as TownRig
	var town: Dictionary = main.world.towns[0]
	var mid := get_viewport().get_visible_rect().size / 2
	main.hud.back()
	main.set_playing(false)
	rig.follow = Callable()
	rig.face(0.0)
	rig.go(town.at, 8.0, true)
	await frames(3)
	# (what lies over the edge of the picture moves the middle of it)
	var stood := rig.position
	var key := func(code: Key, down: bool) -> void:
		var e := InputEventKey.new()
		e.physical_keycode = code
		e.keycode = code
		e.pressed = down
		Input.parse_input_event(e)
	var by := {}
	for code: Key in [KEY_Q, KEY_E]:
		var was := rig.turned
		key.call(code, true)
		await until(func() -> bool: return absf(rig.turned - was) > 0.2, 5.0)
		key.call(code, false)
		await frames(3)
		by[code] = rig.turned - was
	hold("Q and E turn the view, each its own way", by[KEY_Q] > 0.15 and by[KEY_E] < -0.15, by)
	hold("about the middle of the screen", rig.position.distance_to(stood) < 0.1, rig.position.distance_to(stood))
	var before := rig.turned
	var press := InputEventMouseButton.new()
	press.button_index = MOUSE_BUTTON_RIGHT
	press.position = mid
	press.pressed = true
	Input.parse_input_event(press)
	var move := InputEventMouseMotion.new()
	move.position = mid + Vector2(80, 0)
	move.relative = Vector2(80, 0)
	move.button_mask = MOUSE_BUTTON_MASK_RIGHT
	Input.parse_input_event(move)
	var up: InputEventMouseButton = press.duplicate()
	up.pressed = false
	Input.parse_input_event(up)
	await frames(3)
	hold("so does the right button of the mouse", absf(rig.turned - before) > 0.3 and rig.position.distance_to(stood) < 0.1, rig.turned - before)
	# a finger that moves at once drags, one that rests first turns, and neither opens anything
	before = rig.turned
	_finger(0, mid, true)
	_slide(0, mid, mid + Vector2(80, 0))
	_finger(0, mid + Vector2(80, 0), false)
	await frames(3)
	hold("a finger that moves at once drags the ground", rig.turned == before and rig.position.distance_to(stood) > 5.0, rig.position.distance_to(stood))
	rig.go(town.at, 8.0, true)
	await frames(3)
	stood = rig.position
	_finger(0, mid, true)
	await until(func() -> bool: return rig.turning, 3.0)
	_slide(0, mid, mid + Vector2(80, 0))
	await frames(2)
	_finger(0, mid + Vector2(80, 0), false)
	await frames(3)
	hold("one that rests first turns the view", absf(rig.turned - before) > 0.3 and rig.position.distance_to(stood) < 0.1, [rig.turned - before, rig.position.distance_to(stood)])
	hold("and touches nothing there", not main.hud.card.visible and not rig.turning)
	# two fingers, one going around the other
	before = rig.turned
	var a := mid - Vector2(100, 0)
	_finger(0, a, true)
	_finger(1, mid + Vector2(100, 0), true)
	var last := mid + Vector2(100, 0)
	for k in 12:
		var to := a + Vector2.from_angle((k + 1) * 0.05) * 200.0
		_slide(1, last, to)
		last = to
	await frames(3)
	_finger(1, last, false)
	_finger(0, a, false)
	hold("two fingers that twist turn it too", absf(rig.turned - before) > 0.3, rig.turned - before)
	rig.overview(true)
	await frames(3)
	key.call(KEY_Q, true)
	await frames(20)
	key.call(KEY_Q, false)
	await frames(2)
	hold("the map of the county keeps north up", absf(rig.yaw()) < 0.001, rig.yaw())
	rig.face(0.0)


## The lights about the living and the undead: only those asked for, and also about those indoors.
func _lit() -> void:
	var hud := main.hud as TownHud
	var t := main.world as Town
	var rig := main.rig as TownRig
	var kept: Array = Town.made_out.duplicate()
	var file := FileAccess.get_file_as_string(Director.SETTINGS) if FileAccess.file_exists(Director.SETTINGS) else ""
	for l: Array in TownHud.LIGHTS:
		hud.light_up(l[0], false)
	hud.back()
	rig.go(main.world.towns[0].at, 1.0, true)
	var lit := func() -> int:
		main._stale = true
		await frames(4)
		return t.glowing
	hold("nobody has a light about them unless asked", await lit.call() == 0, t.glowing)
	hud._glow.pressed.emit()
	await frames(2)
	hold("a button at the side opens the three switches", hud._lights.visible and hud.get_global_rect().encloses(hud._lights.get_global_rect()), hud._lights.get_global_rect())
	(hud._lights.find_child("living", true, false) as BaseButton).button_pressed = true
	var living: int = await lit.call()
	var out: int = t.counts[0]
	hold("the living have one, also those in closed houses", living > out + 50, [living, out])
	(hud._lights.find_child("living", true, false) as BaseButton).button_pressed = false
	(hud._lights.find_child("undead", true, false) as BaseButton).button_pressed = true
	(hud._lights.find_child("special", true, false) as BaseButton).button_pressed = true
	for id in 2000:
		var p := main.sim.stage_place(1, id)
		if is_finite(p.x) and p.w == -1.0:
			rig.go(Vector2(p.x, p.z), 4.0, true)
			break
	var undead: int = await lit.call()
	hold("the undead have theirs", undead > 0 and undead >= t.counts[1], [undead, t.counts[1]])
	hold("the choice is kept, and the camera's beside it", Director.settings().get("highlight") == ["undead", "special"] and Director.settings().has("camera") == ("camera" in file), Director.settings())
	hud._glow.pressed.emit()
	await frames(2)
	hold("and the switches close again", not hud._lights.visible)
	for l: Array in TownHud.LIGHTS:
		hud.light_up(l[0], l[0] in kept)
	hud.back()


func _light_taps(m: TownMain) -> void:
	var hud := main.hud as TownHud
	var rig := main.rig as TownRig
	var d := m.director
	var mid := get_viewport().get_visible_rect().size / 2
	main.set_playing(false)
	await until(func() -> bool: return main.status.get("phase") == "paused", 20.0)
	# what a finger would touch there
	var under := func(p: Vector2) -> Vector2i: return main.sim.stage_touch(rig.at_pixel(p), rig.up(), maxf(Rig.REACH / rig.zoom.x, 0.9))
	# somewhere on the picture itself, with nothing there or with somebody other than `one`
	var spot := func(one: int, somebody: bool) -> Vector2:
		for y in range(-240, 200, 12):
			for x in range(-190, 200, 12):
				if _covered(hud, mid + Vector2(x, y)):
					continue
				var hit: Vector2i = under.call(mid + Vector2(x, y))
				if hit.x == 0 and hit.y != one if somebody else hit.x < 0:
					return mid + Vector2(x, y)
		return Vector2.INF
	for what: String in ["blank ground", "another figure"]:
		var at := Vector2.INF
		var one := -1
		for id in 12000:
			var p := main.sim.stage_place(0, id)
			if not is_finite(p.x) or p.w != -1.0:
				continue
			one = id
			m.watch_from(one)
			main.set_playing(false)
			await until(func() -> bool: return d._then.is_null() and d.who == one, 10.0)
			await frames(5)
			at = spot.call(one, what == "another figure")
			if at.is_finite():
				break
			m.stop_watching()
			hud.back()
		var there: Vector2i = under.call(at)
		hold("there is %s beside somebody" % what, at.is_finite(), there)
		# (a finger stays for a moment, and the sheet is there before it leaves)
		_finger(0, at, true)
		await until(func() -> bool: return hud.card.visible, 20.0)
		_finger(0, at, false)
		await frames(3)
		hold("a light tap on %s gives the camera back and leaves them on the sheet" % what, not d.on and hud.card.visible
				and hud.card.kind == 0 and hud.card.id == one, [hud.card.visible, hud.card.kind, hud.card.id, one])
		if what == "another figure":
			# (without the sheet, and with whoever is out on foot: a house closes when nobody in it is followed)
			hud.back()
			for id in 12000:
				var p := main.sim.stage_place(0, id)
				if is_finite(p.x) and p.w == -1.0:
					rig.go(Vector2(p.x, p.z), 21.0, true)
					main._stale = true
					if await until(func() -> bool: return spot.call(-1, true).is_finite(), 1.0):
						break
		at = spot.call(-1, what == "another figure")
		there = under.call(at)
		_finger(0, at, true)
		_finger(0, at, false)
		await frames(3)
		hold("and the next one is a tap again", at.is_finite() and (hud.card.id == there.y if what == "another figure" else not hud.card.visible), [hud.card.kind, hud.card.id, there, at])
		hud.back()


## Whether a button or a panel lies there, which has the finger to itself.
func _covered(by: Node, at: Vector2) -> bool:
	if by is Control:
		if not by.visible:
			return false
		if by.mouse_filter != Control.MOUSE_FILTER_IGNORE and by.get_global_rect().has_point(at):
			return true
	return by.get_children().any(func(c: Node) -> bool: return _covered(c, at))


## In two runs the same number is two people, with two faces; and a portrait that was still being made for
## the one is not the other's.
func _two_faces() -> void:
	var a := [0, "e0b090", "302018", "405060", 30, 4]
	var b := [1, "704830", "d0d0d0", "a03030", 71, 4]
	var on := Control.new()
	main.hud.add_child(on)
	for looks: Array in [a, b]:
		Face._want(on, Face.key_of(looks, Face.WELL), Face.WELL, looks)
	var both := func() -> bool: return [a, b].all(func(l: Array) -> bool: return Face._made.has(Face.key_of(l, Face.WELL)))
	var there := await until(both, 20.0)
	var pics := [a, b].map(func(l: Array) -> PackedByteArray: return Face._made[Face.key_of(l, Face.WELL)].get_image().get_data()) if there else []
	hold("the same number in another run has another face", there and pics[0] != pics[1])
	on.queue_free()


## That somebody gets up again is told once, when it is seen: also when their death was known long before,
## and not again when they attack.
func _risen(w: Watching) -> void:
	var told: Array = []
	var hear := func(a: Dictionary) -> void: told.append([a.why, a.head])
	w.alert.connect(hear)
	var kept := [w._known, w._began, w.on.duplicate()]
	w._known = {}
	w._began = 100
	w.on = {"deaths": true, "risen": true, "bites": true, "ties": true, "places": false}
	var death := {"key": "death of 5", "kind": "death", "tick": 101.0, "who": 7.0, "head": "Ada dies", "hour": "04:25", "day": "Day 1", "why": []}
	var bite := {"key": "undead of 9", "kind": "undead", "tick": 140.0, "who": 7.0, "head": "Ada attacks Ben", "hour": "07:40", "day": "Day 1", "why": []}
	var says := func(tick: int, up: Variant, beats: Array) -> void:
		w._asked = 1
		w.take(1, JSON.stringify({"tick": tick, "beats": beats, "places": [],
				"people": [{"id": 7, "name": "Ada", "up": up, "rose": null if up == null else "Day 1, 06:00", "how": "turned", "looks": null}]}))
	says.call(102, null, [death])
	says.call(119, null, [death])
	hold("a death is told when it is seen", told == [["deaths", "Ada dies"]], told)
	says.call(121, 120, [death])
	says.call(122, 120, [death])
	says.call(141, 120, [bite])
	hold("that they get up is told once, and what they do then is not that", told == [["deaths", "Ada dies"], ["risen", "Ada gets back up"]], told)
	w._known = {}
	w._began = 130
	says.call(131, 120, [])
	hold("nor is it told of whoever was up before", told.size() == 2, told)
	w.alert.disconnect(hear)
	w._known = kept[0]
	w._began = kept[1]
	w.on = kept[2]
	w._asked = -1


## Whom one marks is kept beside the run and through closing it, what is to be told is told once and not
## early, and a run that was watched goes as one that was not.
func _keeping() -> void:
	var before := get_window().size
	get_window().size = Vector2i(430, 932)
	await frames(5)
	var m := main as TownMain
	var hud := main.hud as TownHud
	var card := hud.card as TownCard
	var w := m.watching
	var dir := main.run_dir
	var from := main.seen_tick()
	hold("nothing is marked at first, and nothing written", w.marks.is_empty() and not FileAccess.file_exists(dir.path_join(Watching.FILE)))
	# those whom something befalls soon: found by playing on, for the check to know what is to come
	var offered: Dictionary = await ask({"do": "discover", "tick": from})
	var who := int(offered.all[0].id)
	hud.choose(who)
	await until(func() -> bool: return card.visible and int(card.story.get("id", -1)) == who, 30.0)
	card._marks()
	hold("the ribbon on the sheet marks them", w.has(0, who) and card._mark.icon_name == "marked", w.marks)
	var home := int(card.story.home)
	main.show_one(3, home)
	await until(func() -> bool: return card.visible and card.shown.get("kind") == "building", 30.0)
	card._marks()
	hold("and a building", w.has(3, home), w.marks)
	for p: Dictionary in offered.all.slice(1):
		w.turn(0, int(p.id), p.name)
	w.turn(4, 0, main.world.towns[0].name)
	hud.back()
	var heard: Array = []
	var early := [0]
	w.alert.connect(func(a: Dictionary) -> void: heard.append(a))
	main.answered.connect(func(_n: int, json: String) -> void:
		var a: Variant = JSON.parse_string(json)
		if a is Dictionary and a.get("kind") == "since":
			early[0] += int(a.beats.any(func(b: Dictionary) -> bool: return int(b.tick) > main.seen_tick())))
	for a: Array in Watching.ALERTS:
		w.set_alert(a[0], true)
	w.set_stops(true)
	main.set_speed(6)
	main.set_playing(true)
	var stopped := await until(func() -> bool: return not heard.is_empty() and not main.playing, 60.0)
	hold("something happens to one of them: one is told, and the clock stops", stopped and hud._alert.visible, [main.seen_tick() - from, heard.map(func(a: Dictionary) -> String: return a.head)])
	w.set_stops(false)
	main.set_playing(true)
	await get_tree().create_timer(10.0).timeout
	main.set_playing(false)
	await until(func() -> bool: return main.status.get("phase") == "paused" and main._share >= 1.0, 20.0)
	hold("nothing was heard early", early[0] == 0, early[0])
	var twice := {}
	for a: Dictionary in heard:
		if a.why != "near":
			var key := str([a.head, a.text, a.id])
			twice[key] = twice.get(key, 0) + 1
	hold("and nothing twice", twice.values().all(func(n: int) -> bool: return n == 1), twice)
	_risen(w)
	await _two_faces()
	hud.show_panel(hud.news)
	hud.news_of("since")
	hud.back()
	hold("closed before there was an answer, the news have not been looked at", w.looked == 0, w.looked)
	hud.show_panel(hud.news)
	hold("opened again they are asked for again", hud._since_asked >= 0)
	hud.take(hud._since_asked, JSON.stringify({"error": "it could not be read"}))
	hud.back()
	hold("nor have they when there was no answer to show", w.looked == 0, w.looked)
	hud.show_panel(hud.news)
	await until(func() -> bool: return hud._since_asked < 0, 20.0)
	await frames(3)
	hold("what happened since one looked is told in the news", hud._kept._box.get_child_count() > w.marks.size() * 2, hud._kept._box.get_child_count())
	hold("which goes back to when one looked: never, since it was begun", w.looked == 0, w.looked)
	var now := main.seen_tick()
	hud.back()
	hold("and then it has been looked at", w.looked == now, [w.looked, now])
	hud.show_panel(hud.news)
	await until(func() -> bool: return hud._since_asked < 0, 20.0)
	await play_to(now + 2)
	hud.back()
	hold("up to what was shown, and not to what came while it stood open", w.looked == now and main.seen_tick() > now, [w.looked, now, main.seen_tick()])
	now = main.seen_tick()
	# one after another through what has been
	hud.choose(who)
	await until(func() -> bool: return card.visible and int(card.story.get("id", -1)) == who, 30.0)
	var beats: Array = card.story.beats
	card.steps_wanted.emit(beats, 0, who)
	await until(func() -> bool: return hud.steps._asked < 0, 20.0)
	hold("one can go through what has been", hud.steps.visible and not card.visible and not hud._pill.visible and hud.steps.people.size() > 0)
	hud.steps.step(1)
	await until(func() -> bool: return hud.steps._asked < 0, 20.0)
	hold("one after another", hud.steps.k == mini(1, beats.size() - 1), [hud.steps.k, beats.size()])
	hud.back()
	hold("and back to now", not hud.steps.visible and hud._pill.visible and main.sim.tick() == now, main.sim.tick())
	_passed()
	await _edges(m)
	# closed and opened again
	hud.back()
	var marks := str(w.marks.map(func(x: Dictionary) -> Array: return [x.kind, x.id]))
	w.set_alert("near", false)
	main.leave()
	await frames(5)
	main.open(dir)
	await until(func() -> bool: return main.world != null and main.sim.tick() >= 0, 60.0)
	hold("closed and opened again, they are still marked", str(w.marks.map(func(x: Dictionary) -> Array: return [x.kind, x.id])) == marks and not w.on.near, w.marks.size())
	hud = main.hud as TownHud
	hold("and nothing old is told again", not hud._alert.visible and hud._alerts.is_empty())
	# with the camera on its own way, marks and alerts, and closed once in between; and all alone
	main.set_speed(5)
	m.watch_from(who)
	await get_tree().create_timer(8.0).timeout
	m.stop_watching()
	main.set_playing(false)
	await until(func() -> bool: return main.status.get("phase") == "paused", 20.0)
	var to := main.sim.tick() + 3
	await play_to(to)
	var watched: Dictionary = await ask({"do": "digest"})
	main.leave()
	await frames(5)
	await begin("small", "hard_won", 3)
	await play_to(to)
	var plain: Dictionary = await ask({"do": "digest"})
	hold("watched, marked, closed and opened, a run ends as one that was left alone", watched.tick == plain.tick and watched.digest == plain.digest, [watched, plain])
	get_window().size = before
	await frames(5)


## Going through what has been, nobody stands in one thing as they were in another: not while the answer is
## still to come, not when there is none, and not when that of another comes late.
func _passed() -> void:
	var p := Past.new(main.sim)
	main.hud.add_child(p)
	var all := [10, 20, 30].map(func(t: int) -> Dictionary: return {"tick": t, "head": "At %d" % t, "day": "Day 1", "hour": "05:00", "at": {"x": 0.0, "y": 0.0}})
	var says := func(how: String) -> String: return JSON.stringify({"people": [{"id": 7, "name": "Ada", "how": how, "at": {"x": 0.0, "y": 0.0}, "looks": null}]})
	var stand := func() -> Array: return p.people.map(func(q: Dictionary) -> String: return q.how)
	p.open(all, 2, 7)
	p.take(p._asked, says.call("dead"))
	hold("whoever a story is about stands where they were", stand.call() == ["dead"], stand.call())
	p.step(-1)
	hold("one thing back nobody stands there dead before the answer", stand.call() == [] and "Ada" in p._when.text, [stand.call(), p._when.text])
	var late := p._asked
	p.step(-1)
	hold("nor by the answer to what one has gone on from", not p.take(late, says.call("bitten")) and stand.call() == [], stand.call())
	p.take(p._asked, says.call("well"))
	hold("but by that to this one", stand.call() == ["well"], stand.call())
	p.step(1)
	p.take(p._asked, JSON.stringify({"error": "it could not be read"}))
	hold("and nobody does when there is no answer", stand.call() == [] and p._asked < 0, stand.call())
	p.open(all, 0, 7)
	late = p._asked
	p.open(all, 0)
	hold("nor in the county's news by a story's", not p.take(late, says.call("dead")) and stand.call() == [], stand.call())
	p.pins.free()
	p.queue_free()


## What happens in a tick is first told of as of the next: one who last looked in between has not seen it. And
## one has seen a place as its card has it, which may be older than the picture. Both through closing the run.
func _edges(m: TownMain) -> void:
	var dir := main.run_dir.path_join("edges")
	DirAccess.make_dir_absolute(dir)
	var fresh := func() -> Watching:
		var w := Watching.new()
		w.main = m
		w.open(dir, main.seen_tick())
		return w
	var now := main.seen_tick()
	var all: Dictionary = await ask(JSON.parse_string(m.watching.question(0, now)))
	var found := false
	for b: Dictionary in all.beats:
		var t := int(b.tick)
		var who := int(b.who)
		if t <= 0 or t >= now or b.kind == "learns":
			continue
		var w: Watching = fresh.call()
		w.marks = [{"kind": 0, "id": who, "name": "", "looked": 0}]
		var then: Dictionary = await ask(JSON.parse_string(w.question(t, t + 1)))
		if not then.beats.any(func(o: Dictionary) -> bool: return o.key == b.key):
			w.free()
			continue # (it was told of only later)
		found = true
		var before: Dictionary = await ask(JSON.parse_string(w.question(0, t)))
		hold("what happens in a tick is not told of as of that tick", not before.beats.any(func(o: Dictionary) -> bool: return o.key == b.key), b.head)
		var new: Array = []
		for upto: int in [t, t + 1]:
			w.looks_at(0, who, upto)
			w.store()
			w.free()
			w = fresh.call()
			var rows := KeptView.rows(then, w, func(_k: int, _i: int) -> void: pass)
			new.append(rows.any(func(r: Control) -> bool:
				return r.find_children("*", "Label", true, false).any(func(l: Label) -> bool: return l.text.ends_with(" new"))))
			for r in rows:
				r.free()
		hold("last looked at then, it is new; looked at a tick later, it is not", new == [true, false], [b.head, t, new])
		w.free()
		break
	hold("something happened to try that with", found)
	# a card told two ticks ahead of the picture, and asked for one before it
	var card := main.hud.card as TownCard
	var was := m.watching.marks
	m.watching.marks = [{"kind": 3, "id": 0, "name": "", "looked": 0}]
	card.open(3, 0)
	card.keep_up(now, 2)
	var says := {"title": "A house", "sub": "", "tick": now + 2, "people": [], "more": 0, "events": [], "lines": [["Inside", "Nobody"]]}
	says.seen = {"tick": now - 1, "people": [], "more": 0, "events": [], "lines": [["Inside", "One"]]}
	card.take(card._asked, JSON.stringify(says))
	m._tell()
	m.watching.store()
	m.watching.open(m.run_dir, now)
	hold("a place has been seen as its card has it, and no later", m.watching.marks[0].looked == now - 1 and "One" in card._text.get_parsed_text(), [m.watching.marks, now])
	card.keep_up(now + 2, 2)
	hold("and as of the step once that is there", card.told_to() == now + 2 and "Nobody" in card._text.get_parsed_text(), card.told_to())
	card.close_card()
	m.watching.marks = was
	m.watching.store()
	DirAccess.remove_absolute(dir.path_join(Watching.FILE))
	DirAccess.remove_absolute(dir)


## The sheet of somebody one follows grows from how things stand to their story and to the page of
## lines, tells nothing ahead of the clock, and whom to follow is offered by what has happened to them.
func _stories() -> void:
	var before := get_window().size
	get_window().size = Vector2i(430, 932)
	await frames(5)
	var hud := main.hud as TownHud
	var card := hud.card as TownCard
	hud.show_panel(hud.find)
	hud._look_for("")
	await until(func() -> bool: return hud._found.get_child_count() > 1, 30.0)
	var offered: Dictionary = await ask({"do": "discover", "tick": main.seen_tick()})
	hold("somebody worth following is offered", offered.all.size() > 0 and hud._found.get_child_count() > offered.all.size(), offered.all.size())
	var who := int(offered.all[0].id)
	hud.choose(who)
	hold("and is told of when chosen", await until(func() -> bool: return card.visible and int(card.story.get("id", -1)) == who, 30.0), who)
	hud.find.visible = false
	card.pull(0)
	await frames(3)
	var small := card.size.y
	hold("the sheet is small at first, with the faces of their household", small < 450.0 and not card._text.visible
			and card.faces.size() == card.story.people.size(), small)
	card.pull(1)
	await frames(3)
	hold("pulled up it has their story", card.size.y > small + 150.0 and card._text.visible and card.story.beats.size() > 0
			and card._text.get_parsed_text().length() > 40, [card.size.y, card.story.beats.size()])
	var late := func(beats: Array) -> bool: return beats.any(func(b: Dictionary) -> bool: return int(b.tick) > main.seen_tick())
	hold("nothing of it is ahead of the clock", not late.call(card.story.beats), main.seen_tick())
	for of: String in ["family", "company", "these"]:
		card.page_wanted.emit(of)
		await until(func() -> bool: return hud.page.told.has("lanes"), 30.0)
		await frames(3)
		hold("the page of lines opens: " + of, hud.page.visible and hud.page.told.lanes.size() > 0
				and hud.page._body.get_child_count() > 0, hud.page.told.get("title"))
	var other := int(offered.all[-1].id)
	hud.page.picking.emit()
	hud.choose(other)
	await until(func() -> bool: return hud.page.told.get("lanes", []).size() == 2, 30.0)
	hold("somebody else can be put beside them", hud.page.told.lanes.any(func(l: Dictionary) -> bool: return int(l.id) == other), other)
	hud.back()
	await frames(2)
	hold("closed, the page gives the sheet back", not hud.page.visible and card.visible)
	# one of the undead: whose it was, how the infection came to them, and how their crowd came together
	var up := range(12000).filter(func(id: int) -> bool: return is_finite(main.sim.stage_place(1, id).x))
	hold("there are undead to look at", not up.is_empty(), up.size())
	for z: int in up:
		main.show_one(1, z)
		await until(func() -> bool: return card.kind == 1 and card.id == z and not card.story.is_empty(), 30.0)
		if not card.story.get("up", false):
			continue # (put down by now)
		hold("one of the undead is told of by who they were", card._title.text.ends_with(", undead") and card._body.visible, card._title.text)
		var was := int(card.story.id)
		if was == z:
			continue # (their numbers are to differ, or nothing would show a mix-up)
		for of: String in ["trace", "horde", "grew", "circle"]:
			card.page_wanted.emit(of)
			await until(func() -> bool: return hud.page.told.has({"trace": "back", "circle": "groups"}.get(of, "n")), 30.0)
			await frames(3)
			hold("its page opens: " + of, hud.page.visible and hud.page._body.get_child_count() > 0, hud.page._title.text)
			hold("and is of the same one", int(hud.page.told.id) == (was if of in ["trace", "circle"] else z), [hud.page.told.id, was, z])
		for of: String in ["these", "family"]:
			hud.page.open(1, z, of)
			await until(func() -> bool: return hud.page.told.has("lanes"), 30.0)
			hold("and beside the others it is who they were: " + of, int(hud.page.told.id) == was
					and hud.page.told.lanes.any(func(l: Dictionary) -> bool: return int(l.id) == was), [hud.page.told.id, was, z])
		hud.page.open(1, z, "horde")
		await until(func() -> bool: return hud.page.told.has("n"), 30.0)
		hud.page.add(who)
		await until(func() -> bool: return hud.page.told.get("lanes", []).size() == 2, 30.0)
		hold("with somebody put beside them too", hud.page.told.lanes.map(func(l: Dictionary) -> int: return int(l.id)) == [was, who], [was, who])
		hud.back()
		break
	hud.back()
	# somebody dead: whom to go on with, and all of it within the sheet
	var gone := -1
	for id in 12000:
		var told: Dictionary = await ask({"do": "story", "id": id, "tick": main.seen_tick()}) if main.sim.stage_place(0, id).w != -1.0 else {}
		if not told.get("went", []).is_empty():
			gone = id
			break
	if gone >= 0:
		card.pull(0)
		main.show_one(0, gone)
		await until(func() -> bool: return card.kind == 0 and int(card.story.get("id", -1)) == gone, 30.0)
		await frames(5)
		var under: Control = card._strip
		if Look.era: # (in the file, that is at the top of it)
			card.pull(2)
			await frames(5)
			under = card._went
		hold("after a death the sheet has room for whom to go on with", card._went.get_child_count() > 0
				and under.is_visible_in_tree() and under.get_global_rect().end.y <= card.get_global_rect().end.y, [under.get_global_rect(), card.get_global_rect()])
	hold("one of the dead has a story", gone >= 0, gone)
	if gone >= 0:
		hud.show_panel(hud.find)
		hud._look_for(card.story.title)
		await until(func() -> bool: return hud._found.get_child_count() == 1, 30.0)
		hold("and is found by name", hud._found.get_child_count() >= 1, card.story.title)
	hud.back()
	await _carriers(hud, card)
	hud.back()
	await _in_a_step(card, up.max() if not up.is_empty() else 0)
	hud.back()
	get_window().size = before
	await frames(5)


## All that is written on the page of lines.
func _page_says(page: LinesPage) -> String:
	return "\n".join(page._body.find_children("*", "Label", true, false).map(func(l: Label) -> String: return l.text))


## Whoever was killed and got up has it of what killed them. Whom they gave it to is on the page, also where
## nobody knows how they got it; a scratch that gave it is told as one.
func _carriers(hud: TownHud, card: TownCard) -> void:
	var found := {}
	for later in 8: # (a while on, if nobody has got up from it yet)
		if later > 0:
			await play_to(main.seen_tick() + 12)
		for z in 12000:
			var c: Dictionary = await ask({"do": "undead", "id": z})
			if c.has("error"):
				break
			if c.people.is_empty():
				continue
			var t: Dictionary = await ask({"do": "trace", "id": c.people[0].id, "tick": main.seen_tick()})
			if t.back.size() > 1 and "and killed" in t.back[0].text:
				found = t
				break
		if not found.is_empty():
			break
	hold("somebody carries it from the bite that killed them", not found.is_empty(), found.get("title"))
	if not found.is_empty():
		main.show_one(0, int(found.id))
		await until(func() -> bool: return int(card.story.get("id", -1)) == int(found.id), 30.0)
		card.page_wanted.emit("trace")
		await until(func() -> bool: return hud.page.told.has("back"), 30.0)
		await frames(3)
		var says := _page_says(hud.page)
		hold("and the page says so, and from whom", "and killed" in says and found.back[1].name in says and not "not known to carry" in says, says.left(300))
		# (made up: whom they gave it to. That is told also where nothing at all is known of how they got it)
		var to := {"id": 7, "name": "Bo Carr", "age": 30, "clock": "Day 1, 08:00", "text": "Bitten, outdoors", "looks": null, "how": "turned", "rests": found.id}
		for back: Array in [found.back, []]:
			hud.page.told = found.merged({"back": back, "on": [to], "reached": 1}, true)
			hud.page._show()
			says = _page_says(hud.page)
			hold("and whom they gave it to", "Bo Carr" in says and not "not known to carry" in says, says.left(300))
	# (made up: a crowd of which one was scratched by another and one bitten)
	var one := {"z": 1, "id": 1, "looks": null, "name": "Ada", "age": 40, "up": 5, "up_clock": "Day 1", "since": 5, "since_clock": "Day 1",
			"by": null, "by_scratch": false, "bit": 1, "scratched": 1, "tie": null, "rose": null}
	var two := one.merged({"z": 2, "id": 2, "name": "Bo", "by": 1, "by_scratch": true, "bit": 0, "scratched": 0}, true)
	var three := two.merged({"z": 3, "id": 3, "name": "Cy", "by_scratch": false, "tie": "her son"}, true)
	hud.page.what = "grew"
	hud.page.told = {"kind": "horde", "id": 1, "n": 3, "where": "", "since": "Day 1", "each": [one, two, three], "grew": [[5, "Day 1", 3]], "tick": 9, "clock": "Day 1"}
	hud.page._show()
	var said := _page_says(hud.page)
	hold("a crowd tells a scratch from a bite", "Bit one of them. Scratched one of them" in said and "Scratched by one of the others" in said
			and "who bit them" in said, said)


## Details that are opened while somebody's end is still on its way to be seen say nothing of it, and
## tell it when it has been. (Whoever gets up in a step is the newest of the undead after it.)
func _in_a_step(card: TownCard, newest: int) -> void:
	# a bite of an hour ago that is found in the step that is on its way: on the card of whoever has it, of
	# whoever gave it and of the house (made up here, for a run seldom has one: tests/story.rs has it whole)
	var bite := {"tick": 88, "clock": "Then", "text": "Ada is bitten by what had been Bo.", "big": true}
	for what: int in [0, 1, 3]:
		var fate := "Alive, bitten, and knows it" if what == 0 else "Undead"
		var c := {"title": "Ada", "sub": "", "tick": 101, "befell": true, "people": [], "more": 0, "events": [bite], "lines": [["Fate", fate], ["Doing", "Hiding a wound"]]}
		c.seen = {"people": [], "more": 0, "events": [], "lines": [["Fate", "Alive" if what == 0 else "Undead"]]}
		card.kind = what
		card._details = true
		card.shown = {}
		card.next = {}
		card._tick = 100
		card._asked = 1 << 40
		card.take(card._asked, JSON.stringify(c))
		var first := card._text.get_parsed_text()
		card.keep_up(101, 2)
		var then := card._text.get_parsed_text()
		hold("a bite found in a step is on the %s's details once that step has been seen" % Card.KINDS[what],
				not "bit" in first and not "wound" in first and "is bitten by" in then, [first, then])
	card.close_card()
	for n in 40:
		var tick := main.sim.tick()
		main.set_speed(4)
		main.set_playing(true)
		await until(func() -> bool: return main.sim.tick() > tick, 30.0)
		main.set_playing(false)
		await frames(3)
		var who := -1
		var was := {}
		while true:
			var z: Dictionary = await ask({"do": "undead", "id": newest + 1})
			if z.has("error"):
				break
			newest += 1
			if z.people.is_empty():
				continue
			was = await ask({"do": "person", "id": z.people[0].id, "tick": main.seen_tick()})
			if was.get("befell", false) and was.has("seen") and was.seen.lines[0][1] != was.lines[0][1]:
				who = int(was.id)
		if who < 0 or main._share >= 1.0:
			continue
		main.show_one(0, who)
		card.pull(1)
		card._turn_to(true)
		await until(func() -> bool: return not card.shown.is_empty(), 30.0)
		await frames(3)
		var said := card._text.get_parsed_text()
		hold("details opened in the middle of a step are of the moment seen", main._share < 1.0 and was.seen.lines[0][1] in said
				and not "got back up" in said and not "gets back up" in said, said.left(160))
		main.set_playing(true)
		await until(func() -> bool: return main._share >= 1.0 or main.sim.tick() > int(was.tick), 30.0)
		await until(func() -> bool: return "got back up" in card._text.get_parsed_text(), 30.0)
		hold("and tell the rest once it has been seen", "got back up" in card._text.get_parsed_text(), card._text.get_parsed_text().left(160))
		main.set_playing(false)
		await until(func() -> bool: return main.status.get("phase") == "paused")
		return
	hold("somebody gets up in a step that is looked at", false)


## A building opens when it is chosen from close by, with its rooms on the card; a staged scene takes
## the place of the run and gives it back.
func _indoors() -> void:
	var m := main as TownMain
	var t := main.world as Town
	var b := main.sim.stage_buildings(0)[0]
	main.show_one(3, b)
	await until(func() -> bool: return t.opened == b and not t.is_opening(), 10.0)
	hold("the roof comes off a chosen building", t.opened == b and t._inner.mesh != null, t.opened)
	hold("and its card tells of its rooms", not main.hud.card.shown.get("rooms", []).is_empty(), main.hud.card.shown.get("rooms"))
	main.rig.go(main.rig.position, 1.0, true)
	await until(func() -> bool: return t.opened < 0, 10.0)
	hold("it closes when one goes away, and stays chosen", t.opened < 0 and t._inner.mesh == null and main.hud.card.id == b, t.opened)
	main.hud.back()
	var tick := main.sim.tick()
	var names := main.sim.stage_scenes()
	hold("seven staged scenes and one street twice", names.size() == 7 + main.sim.stage_streets(), names.size())
	var played := 0
	for k in names.size():
		m.play_scene(k)
		if m._staged.is_empty():
			continue
		await until(func() -> bool: return not t.is_opening(), 10.0)
		while m._staged.step + 1 < m._staged.steps:
			m._next = 0.0
			await frames(2)
		played += 1
	m.end_scene()
	# again from a scene that stands open, on the same floor: its people are in there again
	m.play_scene(0)
	await frames(8)
	await until(func() -> bool: return not t.is_opening() and t.counts[0] > 0, 10.0)
	var inside: int = t.counts[0]
	m.play_scene(0)
	await frames(8)
	hold("played again, its people are there again", inside > 0 and t.counts[0] == inside, [inside, t.counts[0]])
	# the street that was lost: at its end marks and weeds are drawn, and one can go back and forth
	m.play_scene(7)
	while m._staged.step + 1 < m._staged.steps:
		m.step_scene(1)
		await frames(2)
	await frames(3)
	var ends: int = m._staged.step
	hold("a lost street keeps its marks", t.marked[0] > 0 and t.marked[1] > 0, t.marked)
	# and all that is in view gets ready while the camera and the clock stand still
	await until(t.settled, 10.0)
	hold("a view that stands still is made ready to the end", t.marked[5] == 0 and t.settled(), t.marked)
	m.step_scene(-1)
	await frames(2)
	hold("one step back", m._staged.step == ends - 1, m._staged.step)
	m.end_scene()
	await until(func() -> bool: return t.opened < 0, 10.0)
	hold("each plays to its end or has no building here", played > 0 and m._staged.is_empty(), played)
	hold("and the run is where it was", main.sim.tick() == tick and t.held < 0.0, main.sim.tick())
	main.hud.back()


## The four looks of the close-range experiment: the run goes on where it is, whoever is followed stays
## followed, an open building open and a staged scene at its step, and the look the app has comes back as it was.
func _looks() -> void:
	var m := main as TownMain
	var tick := main.sim.tick()
	var b := main.sim.stage_buildings(0)[0]
	main.show_one(3, b)
	await until(func() -> bool: return (main.world as Town).opened == b and (main.world as Town).settled(), 20.0)
	var tris := {}
	var ok := true
	for which: int in [3, 2, 1, 0, 3]:
		m.treat(which)
		await frames(3)
		await until(func() -> bool: return not (main.world as Town).is_opening() and (main.world as Town).settled(), 30.0)
		var t := main.world as Town
		ok = ok and t.settled() and t.opened == b and t._inner.mesh != null and main.hud.card.id == b
		var n: int = t._inner.mesh.get_faces().size() / 3 if t._inner.mesh != null else 0
		hold("look %s draws the same as before" % Town.TREATMENTS[which], tris.get(which, n) == n, [tris.get(which), n])
		tris[which] = n
	hold("an open building stays open in every look", ok)
	hold("larger pixels change nothing that is built, the refined look does", tris[0] == tris[1] and tris[2] == tris[3] and tris[0] != tris[2], tris)
	main.hud.back()
	m.play_scene(7)
	m.step_scene(1)
	var step: int = m._staged.step
	m.treat(0)
	await frames(3)
	hold("a staged scene goes on from its step", m._staged.step == step and step > 0, [step, m._staged.step])
	m.end_scene()
	m.treat(Town.CHOSEN)
	await frames(3)
	var rig := main.rig as TownRig
	# (what Phase 3F left to compare belongs to its own look)
	m.era(false)
	rig.hold(false)
	rig.go(rig.position, 1000.0, true)
	var near := rig.ppm()
	rig.hold(true)
	await until(func() -> bool: return absf(rig.ppm() / near - TownRig.HELD_BACK) < 0.01, 5.0)
	hold("the closest can be held back", absf(rig.ppm() / near - TownRig.HELD_BACK) < 0.01, rig.ppm() / near)
	await _smaller()
	m.era(true)
	rig.go(rig.position, 1000.0, true)
	await frames(3)
	hold("and the run has not moved", main.sim.tick() == tick, main.sim.tick())
	main.hud.back()


## The sky is behind the town at every closeness, upright and lying: its wall is farther than all that is looked at,
## and its lid is over the eye, or there is none.
func _skies() -> void:
	var t := main.world as Town
	var rig := main.rig as TownRig
	var bad: Array = []
	var shown := 0
	var was := rig.ppm()
	for tilt: float in [TownRig.TILTS.x, 0.0, TownRig.TILTS.y]:
		rig.tilted = tilt
		for z: float in [3.0, 4.4, 4.6, 4.8, 5.0, 5.5, 6.0, 7.0, 8.0, 9.0, 11.0, 13.0, 16.0, 24.0, 40.0]:
			rig.go(rig.position, z, true)
			await frames(2)
			if not t._sky.visible:
				continue
			shown += 1
			var wall: float = Town.SKY * t._sky.scale.x
			if wall < rig.eye_away() + TownRig.FARTHEST or Town.SKY_HIGH * t._sky.scale.y < t._cam.position.y:
				bad.append([z, tilt, wall, rig.eye_away(), t._cam.position.y])
	hold("the sky is behind the town", bad.is_empty() and shown > 10, [shown, bad])
	rig.tilted = 0.0
	rig.go(rig.position, was, true)
	await frames(2)


## Crickets fall silent and music begins only for what is to be seen: not for what is beside the picture or behind a
## panel, though that can be heard. Upright and lying, with each panel that can be open.
func _in_sight() -> void:
	var m := main as TownMain
	var rig := main.rig as TownRig
	var hud := main.hud as EraHud
	var before := [get_window().size, get_window().content_scale_factor]
	get_window().content_scale_factor = 2.625
	for size: Vector2i in [Vector2i(1080, 2400), Vector2i(2400, 1080)]:
		get_window().size = size
		var how := "upright" if size.y > size.x else "lying"
		await frames(3)
		hud.back()
		hud.card.close_card()
		rig.go(main.world.towns[0].at, 21.0, true)
		await frames(3)
		var half: Vector2 = hud.size / 2
		var at := func(on: Vector2) -> bool: return m.ears.in_sight(rig.position + rig.ground(on - half))
		var clear := half - rig.lean
		hold("in sight is what the picture shows, " + how, at.call(clear) and not at.call(Vector2(-40.0, clear.y)) and not at.call(Vector2(half.x * 2 + 40.0, clear.y)) and not at.call(Vector2(clear.x, -60.0)), [at.call(clear), half, rig.lean])
		for what: String in ["keys", "log", "find", "file", "unfolding"]:
			match what:
				"log":
					hud.view("log")
				"find":
					hud.show_panel(hud.find)
				"file":
					main.show_one(0, 0)
					hud.view("people")
					await _filled()
				"unfolding":
					hud.show_unfolding()
			await frames(5)
			var p: Control = {"keys": hud._keys_back, "log": hud.news, "find": hud.find, "file": hud.card, "unfolding": hud.unfolding}[what]
			var r := p.get_global_rect().intersection(Rect2(Vector2.ZERO, hud.size))
			var over := 0
			for x: float in [0.2, 0.5, 0.8]:
				for y: float in [0.2, 0.5, 0.8]:
					over += int(at.call(r.position + r.size * Vector2(x, y)))
			hold("nothing is in sight behind the %s, %s" % [what, how], p.is_visible_in_tree() and r.get_area() > 1000.0 and over == 0, [p.is_visible_in_tree(), r, over])
			hud.back()
			hud.card.close_card()
	get_window().size = before[0]
	get_window().content_scale_factor = before[1]
	await frames(3)


## What somebody has been told since is no secret of whoever watches; what they do not know is.
func _learned() -> void:
	main.show_one(0, 0)
	var c := main.hud.card as EraCard
	await until(func() -> bool: return not c.story.is_empty(), 20.0)
	var was := c.story
	c.story = was.duplicate(true)
	var beat := func(kind: String, head: String, know: String) -> Dictionary: return {"kind": kind, "head": head, "know": know, "tick": 5}
	c.story.beats = [beat.call("loss", "Ada dies", "Bo does not know"), beat.call("news", "Cy tells Bo: Di is dead", "Bo hears of it 3 hours later")]
	c._fill()
	hold("what they were told late is not among what only you know", "Bo does not know" in c._only.text and not "Di is dead" in c._only.text, c._only.text)
	c.story = was
	c._fill()


## The sheet of whoever it is open for is as high as it will be: the camera makes room for it.
func _filled() -> void:
	await until(func() -> bool: return main.hud == null or not main.hud.card.visible or not (main.hud.card as TownCard).story.is_empty(), 20.0)
	await frames(30)


## Settings, the other look: the run is opened anew, and one is where one was, with whom one was.
func _other_look() -> void:
	var m := main as TownMain
	var tick := main.sim.tick()
	for with: bool in [false, true]:
		var rig := main.rig as TownRig
		main.hud.back()
		main.hud.card.close_card()
		if with:
			main.show_one(0, 0)
			await _filled()
		rig.face(PI / 2)
		rig.tilted = -0.1
		rig.go(m._where(0, 0) if with else Vector2(main.world.towns[0].at), 21.0, true)
		await frames(3)
		# (whoever is followed may be some steps on: a run is opened at a tick and not between two; and the camera
		# comes after them gently)
		var from := func() -> Vector2: return m._stands().at - (m._where(0, 0) if with else Vector2.ZERO)
		var was := m._stands()
		was.at = from.call()
		for on: bool in [false, true]:
			m.to_menu()
			m.other_era(on)
			var back := await until(func() -> bool: return main.world != null and not main.menu.visible, 60.0)
			await _filled()
			var now := m._stands() if back else {}
			if back:
				now.at = from.call()
			var same: bool = back and now.at.distance_to(was.at) < (2.5 if with else 1.0) and absf(now.ppm - was.ppm) < 0.1 and absf(angle_difference(now.turned, was.turned)) < 0.01 and is_equal_approx(now.tilted, was.tilted) and now.follows == was.follows and now.card == was.card
			hold("the look of Phase %d from the settings: one is where one was%s" % [5 if on else 4, ", with whom one was" if with else ""],
				same and Town.horror == on and main.sim.tick() == tick, [was, now, main.sim.tick(), tick])
	main.hud.card.close_card()
	(main.rig as TownRig).face(0.0)
	(main.rig as TownRig).tilted = 0.0


## The same crowd measured in both looks: the same ticks, and the run and the look are what they were.
func _both() -> void:
	load("res://scripts/tools/bench.gd").seconds = 0.4
	var was := await _digest()
	var look := Look.era
	var tick := main.sim.tick()
	var saves := DirAccess.get_files_at(main.run_dir + "/ck").size()
	main.hud.bench_wanted.emit(true)
	await frames(3)
	_press("Measure")
	await until(func() -> bool: return not main.measuring, 180.0)
	hold("measured in both looks, the run is where it was", was == await _digest() and main.sim.tick() == tick and Look.era == look, [tick, main.sim.tick(), look, Look.era])
	var out: Variant = JSON.parse_string(FileAccess.get_file_as_string("user://both.json"))
	hold("one after the other, there and back", out is Dictionary and out.looks.map(func(d: Dictionary) -> int: return int(d.phase)) == [5, 4, 4, 5], out)
	hold("of a crowd", out is Dictionary and out.crowd > 0, out.crowd if out is Dictionary else 0)
	hold("and it was saved once, if at all", DirAccess.get_files_at(main.run_dir + "/ck").size() <= saves + 1, [saves, DirAccess.get_files_at(main.run_dir + "/ck").size()])


## An older save is open, and not played on from: the other look and both measurements stay with it, stopped halfway
## or not, and never show the newest save. If the run can't be saved first, all stays as it is.
func _older() -> void:
	load("res://scripts/tools/bench.gd").seconds = 0.2
	var m := main as TownMain
	var dir := main.run_dir
	var look := Look.era
	hold("the older one is saved", await main.saved() == "")
	var a := main.stands_on()
	var was := await _digest()
	await play_to(main.sim.tick() + 20)
	hold("and the newer one", await main.saved() == "" and main.stands_on() > a, [a, main.stands_on()])
	main.open(dir, a)
	await until(func() -> bool: return main.world != null, 60.0)
	hold("the older one is opened", was == await _digest() and main.stands_on() == a, [a, main.stands_on()])
	for on: bool in [not look, look]:
		m.to_menu()
		await m.other_era(on)
		await until(func() -> bool: return main.world != null and not main.menu.visible, 60.0)
		hold("in the other look it is still the older one", was == await _digest() and Look.era == on, main.sim.tick())
	var tick := main.sim.tick()
	for both: bool in [false, true]:
		for stop: bool in [true, false]:
			var file := "user://both.json" if both else "user://bench.json"
			DirAccess.remove_absolute(ProjectSettings.globalize_path(file))
			main.hud.bench_wanted.emit(both)
			await frames(3)
			_press("Measure")
			if stop:
				await until(func() -> bool: return main.world != null and main.sim.tick() > tick, 60.0)
				_press("Stop measuring")
			await until(func() -> bool: return not main.measuring, 180.0)
			hold("%s%s, it is still the older one" % ["both looks" if both else "drawing", " stopped" if stop else " measured"],
				was == await _digest() and Look.era == look, [tick, main.sim.tick()])
			var out: Variant = JSON.parse_string(FileAccess.get_file_as_string(file)) if FileAccess.file_exists(file) else null
			hold("and that is what was measured", stop or out is Dictionary and (not both or int(out.tick) == tick), out.get("tick") if out is Dictionary else null)
	# nowhere to write to
	await play_to(main.sim.tick() + 2)
	was = await _digest()
	var ck := dir.path_join("ck")
	DirAccess.rename_absolute(ck, ck + "-away")
	FileAccess.open(ck, FileAccess.WRITE).store_string("in the way")
	m.to_menu()
	await m.other_era(not look)
	hold("if it can't be saved, the look and the run stay", Look.era == look and main.world != null and not main.menu.visible and was == await _digest() and main.hud.said().begins_with("The look is as it was"), main.hud.said())
	main.hud.bench_wanted.emit(true)
	await frames(3)
	_press("Measure")
	await until(func() -> bool: return not main.measuring, 60.0)
	hold("and nothing is measured", was == await _digest() and main.hud.said().begins_with("Not measured"), main.hud.said())
	DirAccess.remove_absolute(ck)
	DirAccess.rename_absolute(ck + "-away", ck)
	hold("later it can be saved again", await main.saved() == "")


## The pixels an eighth smaller, close by and nowhere else, and as they were when that is off again.
func _smaller() -> void:
	var t := main.world as Town
	var rig := main.rig as TownRig
	var sizes := {}
	for ppm: float in [1000.0, 6.0]:
		rig.go(rig.position, ppm, true)
		for on: bool in [false, true, false]:
			(main.hud as TownHud).smaller_wanted.emit(on)
			await frames(3)
			var had: Array = sizes.get_or_add(ppm, [])
			had.append(t._view.size.y)
	var near: Array = sizes[1000.0]
	var far: Array = sizes[6.0]
	hold("close by the pixels are an eighth smaller when asked for", absf(near[0] / float(near[1]) - Town.SMALLER) < 0.02, sizes)
	hold("only there, and only then", near[2] == near[0] and far[1] == far[0] and far[2] == far[0], sizes)


## The look is switched while somebody is in the middle of a stride, at 12 times life, and back again: they
## stand where they stood, are still the chosen one, no mark comes early, and they go on from there.
func _mid_stride() -> void:
	var m := main as TownMain
	main.set_speed(2)
	main.set_playing(true)
	var who := -1
	for n in 60:
		var before := {}
		for id in 12000:
			var p := main.sim.stage_place(0, id)
			if is_finite(p.x) and p.w == -1.0:
				before[id] = p
		if before.is_empty():
			await get_tree().create_timer(0.5).timeout
			continue
		# (only those in view are on their way)
		var near: Vector4 = before.values()[n * 7 % before.size()]
		main.rig.go(Vector2(near.x, near.z), 5.0, true)
		await get_tree().create_timer(0.3).timeout
		for id: int in before:
			before[id] = main.sim.stage_place(0, id)
		await get_tree().create_timer(0.5).timeout
		# (and are not there yet: whoever has just arrived may stand still for the rest of the tick)
		var then := {}
		for id: int in before:
			then[id] = main.sim.stage_place(0, id)
		await get_tree().create_timer(0.2).timeout
		for id: int in before:
			var p := main.sim.stage_place(0, id)
			var gone := Vector2(p.x - before[id].x, p.z - before[id].z).length()
			var last := Vector2(p.x - then[id].x, p.z - then[id].z).length()
			if p.w == -1.0 and gone > 0.3 and gone < 5.0 and last > 0.1:
				who = id
				break
		if who >= 0:
			main.show_one(0, who)
			await frames(5)
			# (nor in the moment that it takes to go to them)
			var here := main.sim.stage_place(0, who)
			await get_tree().create_timer(0.15).timeout
			var p := main.sim.stage_place(0, who)
			if p.w == -1.0 and Vector2(p.x - here.x, p.z - here.z).length() > 0.05:
				break
			who = -1
	hold("somebody walks at 12 times life", who >= 0, [who, main.sim.tick()])
	if who < 0:
		return
	main.set_playing(false)
	await frames(20)
	await until(func() -> bool: return m.world.settled(), 10.0)
	var tick := main.sim.tick()
	var at := main.sim.stage_place(0, who)
	var light: Array = _light()
	var rest := [main._told, main._share, main.sim.stage_marks_known()]
	for which: int in [0, 3, 0, 3]:
		m.treat(which)
		await frames(5)
		var p := main.sim.stage_place(0, who)
		var off := Vector2(p.x - at.x, p.z - at.z).length()
		hold("in look %s they stand where they stood" % Town.TREATMENTS[which], p.w == at.w and off < 0.02, [at, p])
		var town := main.world as Town
		hold("and what stands before them is thinned out as it was", town._open == 1.0 and town._peep.distance_to(Vector2(at.x, at.z)) < 0.02,
				[town._open, town._peep])
		hold("in the same light, with the buildings as they were", light == _light(), [light, _light()])
		var here := [main._told, main._share, main.sim.stage_marks_known()]
		hold("and nothing of this tick comes early", here[0] == rest[0] and absf(here[1] - rest[1]) < 1e-3 and here[2] == rest[2]
				and main.sim.tick() == tick and main.hud.card.id == who and main.rig.follow.is_valid(), [rest, here])
	at = main.sim.stage_place(0, who)
	main.set_playing(true)
	await frames(3)
	var on := main.sim.stage_place(0, who)
	hold("and they go on from there", Vector2(on.x - at.x, on.z - at.z).length() < 3.0, [at, on])
	var gone := func() -> float:
		var p := main.sim.stage_place(0, who)
		return Vector2(p.x - at.x, p.z - at.z).length()
	# (standing still is under 2 cm; somebody caught a step before their door has no more than that step to go)
	await until(func() -> bool: return gone.call() > 0.04, 3.0)
	hold("and are on their way again", gone.call() > 0.04, [at, main.sim.stage_place(0, who), main.sim.tick() - tick])
	main.set_playing(false)
	main.follow(false)
	main.hud.back()


func _light() -> Array:
	var t := main.world as Town
	var g: ShaderMaterial = t._mats.solid
	return [t.hour, t._night, t._fall, g.get_shader_parameter("sun_dir"), g.get_shader_parameter("ambient"),
			hash(t._states.get_image().get_data()) if t._states.get_image() != null else 0]


func _saving() -> void:
	(main.hud as TownHud).show_counts(true)
	await frames(2)
	await super()


# --- beginnings and endings (Phase 4C) ------------------------------------------

## A new run by the page it is made on, an ordinary day that is skipped, a beginning that is not told, and
## the report.
func _ends() -> void:
	var menu := main.menu as TownMenu
	menu.choose()
	await frames(3)
	var page: SetupPage = menu._box.get_child(-1)
	var one := page._seed.text
	hold("a new run asks for no number", not page._more.visible and one.to_int() > 0, one)
	hold("a named outbreak is as it comes", page._name.text == "" and not page._reset.visible)
	page._how.select(2)
	page._how.item_selected.emit(2)
	page._sliders.bite[0].value = 0.6
	hold("whoever moves a number has an outbreak of their own", page._name.text.begins_with("Custom") and page._reset.visible and is_equal_approx(page._rules.bite, 0.6), page._name.text)
	page._sliders.runner[0].value = 1.0
	page._sliders.lurker[0].value = 1.0
	var all := 0.0
	for k: String in page._rules.shares:
		all += page._rules.shares[k]
	hold("the special undead are never more than all", all <= 1.0001 and page._rules.standard >= 0.0 and not page._go.disabled, page._rules.shares)
	hold("and the engine refuses more", "more than there are" in JSON.parse_string(sim_rules({"severity": "severe", "shares": {"runner": 0.7, "brute": 0.7}})).get("error", ""))
	hold("nor less than none", JSON.parse_string(sim_rules({"severity": "severe", "shares": {"runner": -0.1}})).has("error"))
	page._reset.pressed.emit()
	hold("and goes back", page._name.text == "" and page._rules.bite == 1.0 and page._rules.changed.is_empty())
	var write := func(rule: String, text: String) -> void:
		var f: LineEdit = page._sliders[rule][1]
		f.grab_focus()
		f.text = text
		f.text_submitted.emit(text)
	write.call("runner", "12.34 %")
	hold("a number can be written, to the point", is_equal_approx(page._rules.shares.runner, 0.1234) and page._rules.name == "Custom" and page._sliders.runner[1].text == "12.3%", page._sliders.runner[1].text)
	write.call("bite", "140")
	hold("more than all is refused, and said", page._go.disabled and "100%" in page._wrong.text and page._rules.bite == 1.0, page._wrong.text)
	write.call("bite", "often")
	hold("and what is no number", page._go.disabled and "often" in page._wrong.text, page._wrong.text)
	write.call("scratch", page._sliders.scratch[1].text)
	hold("another number, left as it was, is no excuse for it", page._go.disabled and "often" in page._wrong.text)
	write.call("bite", "140")
	write.call("bite", "100%")
	hold("the number it had before is one", not page._go.disabled and not page._wrong.visible and page._rules.bite == 1.0, page._wrong.text)
	write.call("bite", "62,5")
	hold("until it is one", not page._go.disabled and not page._wrong.visible and is_equal_approx(page._rules.bite, 0.625))
	page._starts.select(5)
	page._starts.item_selected.emit(5)
	hold("how it begins changes no number", is_equal_approx(page._rules.bite, 0.625))
	var was: Array = [page._rules.durability, page._besides.text]
	page._how.select(3)
	page._how.item_selected.emit(3)
	hold("another outbreak sets every number anew", page._rules.changed.is_empty() and page._sliders.bite[1].text == "100%" and page._rules.durability > was[0] and page._besides.text != was[1], [was, page._rules.durability, page._besides.text])
	page._how.select(2)
	page._how.item_selected.emit(2)
	page._sliders.bite[0].value = 0.9
	page._morning.button_pressed = true
	page._seed.text = "2"
	page._go.pressed.emit()
	var m := main as TownMain
	hold("it begins", await until(func() -> bool: return main.world != null and main.sim.tick() >= 0))
	await until(func() -> bool: return main.status.get("begins") != null, 5.0)
	var hud := main.hud as TownHud
	await frames(3)
	hold("on an ordinary morning, with a way to skip it", main.sim.minute() == 360.0 and hud._skip.visible, main.sim.minute())
	menu.details()
	var says := ""
	for l: Label in menu._box.find_children("*", "Label", true, false):
		says += l.text + "\n"
	hold("what was asked not to be told is not", "Not told" in says and "Custom, from Severe" in says and "\n2\n" in says, says)
	menu.choose()
	await frames(3)
	hold("the next one has another number", menu._box.get_child(-1)._seed.text not in ["2", one])
	menu.visible = false
	var to := int(main.status.begins)
	hud._skip.pressed.emit()
	hold("the day goes by to the minute it begins", await until(func() -> bool: return m._skip_to < 0, 120.0) and main.sim.tick() == to and main.sim.minute() == 1200.0, main.sim.tick())
	hold("and stands still there", not main.playing and not hud._skip.visible)
	await play_to(to + 2)
	m._tell()
	hold("nothing gives away how it began", not hud._said.any(func(n: Dictionary) -> bool: return "bite" in n.text or "carries" in n.text or "brought" in n.text), hud._said.slice(-3).map(func(n: Dictionary) -> String: return n.text))
	m.watching.stayed = {7: 100.0, 9: 1.0}
	var town := main.world as Town
	main.rig.go(Vector2(4000, -5000), 3.0, true)
	await frames(2)
	var from: Array = [main.rig.position, main.rig.ppm(), town.held]
	m.open_report()
	await frames(2)
	var crossing: Vector2 = Backdrop.CROSSINGS.small
	var seen: Vector2 = (main.rig as TownRig).on_screen(Vector2(crossing.x, -crossing.y)) + hud.size / 2
	hold("the report lies over the crossing it began at, in that light", seen.distance_to(Backdrop.square(hud.size).get_center()) < 3.0 and town.held > 19.0 and not hud._pill.visible, seen)
	var r := hud.report
	hold("the report is there while it goes on", await until(func() -> bool: return not r.told.is_empty(), 30.0) and r.told.outcome == "open", r.told.get("outcome"))
	hold("of those one was with", r.told.people.size() == 1 and int(r.told.people[0].id) == 7)
	hold("and keeps the beginning back", not r.told.told and not r.told.has("began") and not r.told.has("spread"))
	await frames(2)
	for b: Button in r._body.find_children("*", "Button", true, false):
		if b.text == "Close the book":
			b.pressed.emit()
	hold("until the book is closed", await until(func() -> bool: return r.told.get("told", false), 30.0) and r.told.began.origin != "surprise" and r.told.began.riddle, r.told.get("began", {}).get("text"))
	await frames(2)
	for b: Button in r._body.find_children("*", "Button", true, false):
		if b.text == "Play the county back":
			b.pressed.emit()
	var back := hud.playback
	hold("the county can be played back", await until(func() -> bool: return not back.told.is_empty(), 30.0) and back.visible and not r.visible and back.playing and town.empty)
	back.seek(back._starts.size() - 1)
	var up: int = main.sim.census().undead
	hold("to how it stands now", int(back.told.undead[-1]) == up and str(up) in back._counts.text, [back.told.undead[-1], up, back._counts.text])
	hud.back()
	await frames(2)
	hold("and then the report is there again", r.visible and not back.visible and not town.empty and town.held > 19.0)
	var has := func(chain: Array, first: bool) -> String:
		return ReportPage._infection({"chain": chain.map(func(n: String) -> Dictionary: return {"name": n}), "first": first, "reached": 11})
	hold("a first case is called one", "One of the first cases" in has.call(["A"], true) and "from B, one of the first" in has.call(["A", "B"], true) and "It began with C" in has.call(["A", "B", "C"], true))
	var unknown: Array = [["A"], ["A", "B"], ["A", "B", "C"]].map(func(c: Array) -> String: return has.call(c, false))
	hold("and nobody else is", unknown.all(func(t: String) -> bool: return "first" not in t and "began" not in t) and "not in the record" in unknown[0], unknown)
	hud.back()
	await frames(2)
	hold("and one can go on, from where one was", not r.visible and main.rig.position.distance_to(from[0]) < 1.0 and is_equal_approx(main.rig.ppm(), from[1]) and town.held == from[2] and hud._pill.visible, [main.rig.position, main.rig.ppm(), town.held])
	hud.tell_over("recovered")
	await frames(3)
	hold("that it is over is said over the town", hud._over.visible and hud._over.get_global_rect().end.y < hud._pill.get_global_rect().position.y)
	hud.back()
	hold("and put away", not hud._over.visible)


func sim_rules(of: Dictionary) -> String:
	return main.sim.rules("small", JSON.stringify(of))
