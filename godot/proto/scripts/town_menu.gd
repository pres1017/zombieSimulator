class_name TownMenu
extends Menu
## The first screen of the prototype: with a way into the buildings.

signal place(b: int)
signal scene(k: int)
signal spot(at: Vector2)
## The bar with the four looks: whether it is to be there.
signal compare(on: bool)
## What has come of it all so far.
signal report
## Phase 5 is being tried out: its look, or the one before it, to compare them.
signal era(on: bool)

var comparing := false


func _ready() -> void:
	super()
	dress()


## In the letters and colors of the look there is.
func dress() -> void:
	theme = Look.theme()
	theme.default_font = load(TownHud.FONT)
	theme.default_font_size = 17


func first(note := "") -> void:
	super(note)
	# (above what is for developers, or else above the version)
	var s := Look.button("Settings", settings)
	_box.add_child(s)
	_box.move_child(s, -3 if in_play else -2)
	if in_play:
		var r := Look.button("Close the book", func() -> void: report.emit())
		r.tooltip_text = "What came of it all"
		_box.add_child(r)
		_box.move_child(r, 4)
		var b := Look.button("Explore interiors", interiors)
		_box.add_child(b)
		_box.move_child(b, 3)
		var o := Look.button("What was left behind", showcase)
		_box.add_child(o)
		_box.move_child(o, 4)


func settings() -> void:
	_clear("Settings")
	_say("The camera that finds its own way", 17, Look.PAPER)
	_say("Touch the eye at the top of the map and it follows a story by itself. It can go in four ways. None of them changes what happens.")
	var group := ButtonGroup.new()
	for w: String in Director.WAYS:
		var b := CheckBox.new()
		b.text = Director.WAYS[w][0]
		b.button_group = group
		b.button_pressed = w == Director.way
		b.focus_mode = FOCUS_NONE
		b.custom_minimum_size.y = 44
		b.set_meta("way", w)
		b.pressed.connect(func() -> void: Director.choose_way(w))
		_box.add_child(b)
		_say(Director.WAYS[w][1])
	_say("Sound", 17, Look.PAPER)
	_say("All that is heard is also to be seen: the flash of a shot, the light about the undead, the line under the picture.")
	var how := HFlowContainer.new()
	for v: Array in [["Off", 0.0], ["Low", 0.4], ["Full", 0.8]]:
		var b := Look.button(v[0], func() -> void:
			Ears.loud = v[1]
			Director.keep_setting("sound", v[1])
			settings())
		if Look.era and is_equal_approx(Ears.loud, v[1]):
			Look.keyed(b, 9, true)
		how.add_child(b)
	how.add_child(Look.button("Music: on" if Ears.music else "Music: off", func() -> void:
		Ears.music = not Ears.music
		Director.keep_setting("music", Ears.music)
		settings()))
	_box.add_child(how)
	_say("The look (Phase 5 is being tried out)", 17, Look.PAPER)
	_say("The same run, place and moment as Phase 4 showed them, or as Phase 5 does. Your run is saved and opened again; nothing in it changes.")
	_box.add_child(Look.button("Show it as Phase 4 did" if Town.horror else "Show it as Phase 5 does", func() -> void: era.emit(not Town.horror)))
	if Town.horror:
		_say("Pixels. Medium is what is proposed; the others are there to compare.")
		var row := HFlowContainer.new()
		for k in Town.PIXELS.size():
			var b := Look.button(Town.PIXELS[k][0], func() -> void:
				Town.PIXEL.assign(Town.PIXELS[k][1])
				Director.keep_setting("pixels", k)
				settings())
			if Look.era and Town.PIXEL[1] == Town.PIXELS[k][1][1]:
				Look.keyed(b, 9, true)
			row.add_child(b)
		_box.add_child(row)
	_box.add_child(Look.button("Back", first))


## Buildings of this county to look into, and the staged scenes.
func interiors() -> void:
	_clear("Explore interiors")
	_say("In your run", 17, Look.PAPER)
	_say("Any building opens when you touch it and come close, and so does the one that whoever you follow is in. A few to begin with, as they stand now:")
	var beset := sim.stage_beset()
	if not beset.is_empty():
		_box.add_child(Look.button("Under attack right now", func() -> void: place.emit(beset[0])))
	var some := HFlowContainer.new()
	for e: Array in sim.stage_examples():
		some.add_child(Look.button(e[0], func() -> void: place.emit(e[1])))
	_box.add_child(some)
	_say("Staged examples", 17, Look.PAPER)
	_say("Made up to show what can be told by rooms. The buildings are this county's, but nothing in these scenes happened in your run, and nothing in them changes it.")
	var names := sim.stage_scenes()
	for k in names.size() - sim.stage_streets():
		_box.add_child(Look.button("%d.  %s" % [k + 1, names[k]], func() -> void: scene.emit(k)))
	_box.add_child(Look.button("Back", first))


## The places of the run where most has happened, and one street compared through an outbreak.
func showcase() -> void:
	_clear("What was left behind")
	_say("In your run", 17, Look.PAPER)
	var worst := sim.stage_worst(6)
	if worst.is_empty():
		_say("Nobody has died yet. What happens stays to be seen where it happened: come back here later.")
	else:
		_say("Where most has happened so far. Blood, broken windows, trodden yards and cars left behind each come from an event of your run at that place.")
	for w: Array in worst:
		var says := "%s%s:  %d died" % [_near_to(w[0]), (", " + w[3]) if w[3] != "" else "", w[1]]
		if w[2] > 0:
			says += ", %d broken into" % w[2]
		_box.add_child(Look.button(says, func() -> void: spot.emit(w[0])))
	_say("Staged comparison", 17, Look.PAPER)
	_say("One street of this county from one place: an ordinary evening, the first night, the flight, the collapse and weeks later. Made up, drawn by the same rules as your run, and nothing in it changes your run. The burning house is in the staged street alone: runs have no fires yet.")
	var names := sim.stage_scenes()
	for k in range(names.size() - sim.stage_streets(), names.size()):
		_box.add_child(Look.button(names[k], func() -> void: scene.emit(k)))
	_box.add_child(Look.button("Back", first))


## For developers since Phase 3 ended: the same run and place in the four treatments of 3F, of which D won.
func looks() -> void:
	_clear("Compare close-range looks")
	_say("The app uses D. Here the same run, place and moment can be shown in the other three ways too. It changes only the picture, never what happens. From far away A and B are the same, and C and D have other trees and houses.")
	_say("A   as it was before", 17, Look.PAPER)
	_say("B   larger pixels as you come near", 17, Look.PAPER)
	_say("C   pixels as before, with true building shapes, new trees, people, yards, surfaces and light", 17, Look.PAPER)
	_say("D   both: the look of the app", 17, Look.PAPER)
	_say("The last button keeps the camera 15 percent farther away at its closest; the app does that too.")
	_box.add_child(Look.button("Hide the bar" if comparing else "Show the bar and look around", func() -> void:
		comparing = not comparing
		compare.emit(comparing)))
	_box.add_child(Look.button("Back", first))


## The town a place is in, or the one it is out in the country from.
func _near_to(at: Vector2) -> String:
	var best := {}
	var far := INF
	for t: Dictionary in sim.county().towns:
		if t.at.distance_to(at) < far:
			far = t.at.distance_to(at)
			best = t
	if best.is_empty():
		return "Out in the county"
	return best.name if far < best.r * 1.2 else "Outside " + best.name


func _say(text: String, large := 14, color := Look.FAINT) -> void:
	var l := Look.label(text, large, color)
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_box.add_child(l)
