class_name Menu
extends Control
## The first screen: go on, begin anew, or open an older save.

signal begin(county: String, rules: Dictionary, seed_value: int)
signal open(dir: String, save: int)
signal resume
signal developer

const RUNS := "user://runs"

var sim: SimHost
## A run is open behind the menu.
var in_play := false
## What that run is: its county, how bad, its seed.
var run_name := ""
## And all that was noted of it when it was begun.
var about := {}
var last_choice := {}

var _box := VBoxContainer.new()
var _scroll := ScrollContainer.new()
## The room between the name and what one can do, where the town is.
var _sky: Control
var _plain := ColorRect.new()
## Behind the page a run is made on.
var _town := Backdrop.new()
## How high the phone's keys stand over it.
var _keys := 0.0


func _init(host: SimHost) -> void:
	sim = host


func _ready() -> void:
	set_anchors_and_offsets_preset(PRESET_FULL_RECT)
	theme = Look.theme()
	_plain.color = Color(0.07, 0.08, 0.085, 0.97)
	_plain.set_anchors_and_offsets_preset(PRESET_FULL_RECT)
	add_child(_plain)
	add_child(_town)
	_town.set_anchors_and_offsets_preset(PRESET_FULL_RECT)
	_town.visible = false
	_scroll.get_v_scroll_bar().value_changed.connect(func(y: float) -> void: _town.depth = clampf(y / 260.0, 0.0, 1.0))
	_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	Look.thin(_scroll)
	add_child(_scroll)
	_box.size_flags_horizontal = SIZE_EXPAND_FILL
	_box.add_theme_constant_override("separation", 10)
	var in_ := MarginContainer.new()
	in_.size_flags_horizontal = SIZE_EXPAND_FILL
	in_.add_theme_constant_override("margin_top", 44)
	in_.add_child(_box)
	_scroll.add_child(in_)
	resized.connect(_arrange)
	_arrange()
	first()


func _arrange() -> void:
	var w := minf(size.x - 40, 420)
	_scroll.position = Vector2((size.x - w) / 2, 0)
	_scroll.size = Vector2(w, size.y - 16 - _keys)
	if is_instance_valid(_sky):
		_sky.custom_minimum_size.y = maxf(size.y * 0.52 - 120.0, 20.0)
	var page := _box.get_child(-1) if _box.get_child_count() > 0 else null
	if page is SetupPage:
		page.leave_sky(size.y)
		var high: float = page.foot.get_combined_minimum_size().y
		page.foot.size = Vector2(w, high)
		page.foot.position = Vector2(_scroll.position.x, size.y - 14 - _keys - high)
		_scroll.size.y = page.foot.position.y - 8


## Whoever writes sees what they write: the page ends above the phone's keys.
func _process(_dt: float) -> void:
	var there := is_visible_in_tree() and DisplayServer.has_feature(DisplayServer.FEATURE_VIRTUAL_KEYBOARD)
	var k := DisplayServer.virtual_keyboard_get_height() * size.y / maxf(get_window().size.y, 1.0) if there else 0.0
	if k == _keys:
		return
	_keys = k
	_arrange()
	var at := get_viewport().gui_get_focus_owner()
	if k > 0 and at != null and _scroll.is_ancestor_of(at):
		_scroll.ensure_control_visible.call_deferred(at)


func _clear(title: String) -> void:
	_arrange.call_deferred()
	for c in _box.get_children():
		if c is SetupPage:
			c.foot.queue_free()
		_box.remove_child(c)
		c.queue_free()
	if title != "":
		_box.add_child(Look.label(title, 28))
	_town.visible = false


static func _where(r: Dictionary) -> String:
	var a: Dictionary = r.about if r.about is Dictionary else {}
	return a.get("name", "A run")


static func _how(s: Dictionary) -> String:
	return "Day %d, %02d:%02d   living %s, undead %s" % [s.day, int(s.minute) % 1440 / 60, int(s.minute) % 60,
			Look.number(s.living), Look.number(s.undead)]


func _runs() -> Array:
	return JSON.parse_string(sim.runs(ProjectSettings.globalize_path(RUNS)))


func first(note := "") -> void:
	_clear("zomSim" if in_play else "")
	if note != "":
		var l := Look.label(note, 14, Look.UNDEAD)
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		_box.add_child(l)
	if in_play:
		_box.add_child(Look.button("Back to the map", func() -> void: resume.emit()))
		_box.add_child(Look.label(run_name, 13, Look.FAINT))
		_box.add_child(Look.button("About this simulation", details))
	else:
		_box.add_child(Look.bold("zomSim", 46))
		_sky = Control.new()
		_box.add_child(_sky)
		_town.visible = true
		var good := _runs().filter(func(r: Dictionary) -> bool: return not r.saves.is_empty())
		if not good.is_empty():
			var r: Dictionary = good[0]
			_town.show_county(str((r.about if r.about is Dictionary else {}).get("county", "small")))
			_box.add_child(Look.button("Continue", func() -> void: open.emit(r.dir, -1)))
			_box.add_child(Look.label("%s\n%s" % [_where(r), _how(r.saves[0])], 13, Look.FAINT))
		else:
			_town.show_county("small")
	_box.add_child(Look.button("New simulation", choose))
	_box.add_child(Look.button("Saved simulations", saved))
	if in_play:
		_box.add_child(Look.button("Developer", func() -> void: developer.emit()))
	_box.add_child(Look.label("Version " + ProjectSettings.get_setting("application/config/version"), 13, Look.FAINT))


func choose() -> void:
	_clear("")
	_town.visible = true
	var page := SetupPage.new(sim, last_choice)
	page.county_shown.connect(_town.show_county)
	page.begin.connect(func(county: String, rules: Dictionary, seed_value: int) -> void: begin.emit(county, rules, seed_value))
	page.back.connect(first)
	_box.add_child(page)
	add_child(page.foot)
	page.foot.minimum_size_changed.connect(_arrange)
	_arrange()
	_scroll.scroll_vertical = 0


## What the run that is open was begun with. How it began stays untold where one asked for that.
func details() -> void:
	_clear("This simulation")
	var line := func(head: String, text: String) -> void:
		_box.add_child(Look.label(head, 14, Look.FAINT))
		var l := Look.label(text, 16)
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		_box.add_child(l)
	var r: Dictionary = about.get("rules", {})
	line.call("Where", about.get("where", run_name))
	if not r.is_empty():
		line.call("How bad it is", r.name if r.changed.is_empty() else "Custom, from %s" % r.from)
		if not r.changed.is_empty():
			var all := ["A bite infects %s, a scratch %s" % [SetupPage.percent(r.bite), SetupPage.percent(r.scratch)],
					"The undead are %s as hard to put down as the ordinary strain" % SetupPage.times(r.durability)]
			var kinds := []
			for k: PackedStringArray in sim.specials():
				kinds.append("%s %s" % [k[1].to_lower(), SetupPage.percent(r.shares[k[0]])])
			all.append("Special undead: " + ", ".join(kinds) if r.specials else "No special undead")
			line.call("What was changed", "\n".join(all))
		for b: PackedStringArray in sim.beginnings():
			if b[0] == r.origin:
				line.call("How it began", "Not told. The closing report tells." if b[0] == "surprise" else b[1])
	line.call("Seed", str(int(about.get("seed", 0))))
	_box.add_child(Look.button("Copy the seed", func() -> void: DisplayServer.clipboard_set(str(int(about.get("seed", 0))))))
	_box.add_child(Look.button("Back", first))


func saved() -> void:
	_clear("Saved simulations")
	var all := _runs()
	if all.is_empty():
		_box.add_child(Look.label("None yet.", 14, Look.FAINT))
	for r: Dictionary in all:
		_box.add_child(Look.label(_where(r), 17))
		if r.has("error"):
			var l := Look.label("It cannot be opened: %s" % r.error, 13, Look.UNDEAD)
			l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
			_box.add_child(l)
		for s: Dictionary in r.saves:
			var name_: String = s.name + "   " if s.name is String else ""
			var b := Look.button(name_ + _how(s), func() -> void: open.emit(r.dir, int(s.seq)))
			b.alignment = HORIZONTAL_ALIGNMENT_LEFT
			b.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
			_box.add_child(b)
		var gone := Look.button("Delete this simulation", func() -> void: pass)
		gone.pressed.connect(func() -> void:
			if gone.text.begins_with("Delete"):
				gone.text = "Press again: it is gone for good"
				return
			_remove(r.dir)
			saved())
		gone.disabled = in_play
		_box.add_child(gone)
	_box.add_child(Look.button("Back", first))


static func _remove(dir: String) -> void:
	for d in DirAccess.get_directories_at(dir):
		_remove(dir.path_join(d))
	for f in DirAccess.get_files_at(dir):
		DirAccess.remove_absolute(dir.path_join(f))
	DirAccess.remove_absolute(dir)


## Making or reading a run takes a moment.
func wait(what: String) -> void:
	_clear(what)
	_box.add_child(Look.label("This takes a few seconds.", 14, Look.FAINT))


func trouble(why: String, dir: String) -> void:
	_clear("It cannot go on")
	var l := Look.label(why, 14)
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_box.add_child(l)
	_box.add_child(Look.label("What was saved before is untouched.", 14, Look.FAINT))
	if not DirAccess.get_files_at(dir.path_join("ck")).is_empty():
		_box.add_child(Look.button("Open the last save", func() -> void: open.emit(dir, -1)))
	_box.add_child(Look.button("Copy the message", func() -> void: DisplayServer.clipboard_set(why)))
	_box.add_child(Look.button("Back", first))
