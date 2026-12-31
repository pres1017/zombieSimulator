class_name Steps
extends Node
## What the tools that drive the app have in common.

var main: Main


func _ready() -> void:
	main.process_mode = Node.PROCESS_MODE_ALWAYS
	run()


func run() -> void:
	pass


func frames(n: int) -> void:
	for k in n:
		await get_tree().process_frame


## Wait for something, at most this long. False if it did not come.
func until(what: Callable, seconds := 120.0) -> bool:
	var end := Time.get_ticks_msec() + int(seconds * 1000)
	while not what.call():
		if Time.get_ticks_msec() > end:
			return false
		await get_tree().process_frame
	return true


func begin(county: String, rules: Variant, seed_value: int, more := PackedStringArray()) -> bool:
	main.begin(county, rules, seed_value, more)
	return await until(func() -> bool: return main.world != null and main.sim.tick() >= 0)


## Go on to a tick as fast as it can.
func play_to(tick: int, seconds := 600.0) -> bool:
	main.sim.until(tick)
	# (it stops by itself where the outbreak is over: on from there)
	var asked := [Time.get_ticks_msec()]
	var there := await until(func() -> bool:
		if main.sim.tick() < tick and Time.get_ticks_msec() - asked[0] > 5000:
			asked[0] = Time.get_ticks_msec()
			main.sim.until(tick)
		return main.sim.tick() >= tick, seconds)
	# (all of them where that tick has them)
	main._arrived = main._between
	await frames(2)
	return there


func ask(q: Dictionary) -> Variant:
	var got: Array = []
	var n := main.sim.ask(JSON.stringify(q))
	var hear := func(number: int, json: String) -> void:
		if number == n:
			got.append(JSON.parse_string(json))
	main.answered.connect(hear)
	await until(func() -> bool: return not got.is_empty(), 60.0)
	main.answered.disconnect(hear)
	return got[0] if not got.is_empty() else null
