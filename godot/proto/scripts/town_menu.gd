class_name TownMenu
extends Menu
## The first screen of the prototype: with a way into the buildings.

signal place(b: int)
signal scene(k: int)


func first(note := "") -> void:
	super(note)
	if in_play:
		var b := Look.button("Explore interiors", interiors)
		_box.add_child(b)
		_box.move_child(b, 3)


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
	for k in names.size():
		_box.add_child(Look.button("%d.  %s" % [k + 1, names[k]], func() -> void: scene.emit(k)))
	_box.add_child(Look.button("Back", first))


func _say(text: String, large := 14, color := Look.FAINT) -> void:
	var l := Look.label(text, large, color)
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_box.add_child(l)
