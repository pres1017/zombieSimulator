class_name TownHud
extends Hud
## The controls of the prototype: small, at the edges, and out of the way. The day and the hour
## open into the counts; the news go by one at a time and fade.

signal turned
signal slower_pressed
## One up or down in the building that is open.
signal floor_wanted(by: int)
signal scene_again
signal scene_over
## By how many steps to go on, or back.
signal scene_step(by: int)
## One of the four looks (Town.TREATMENTS), and whether the camera is held back.
signal look_wanted(which: int)
signal hold_back(on: bool)
## Whether look D's pixels are an eighth smaller close by.
signal smaller_wanted(on: bool)

const FONT := "res://proto/fonts/BarlowCondensed-Medium.ttf"
const BOLD := "res://proto/fonts/BarlowCondensed-SemiBold.ttf"
const STAYS := 7.0

var _chip := Button.new()
var _stats := PanelContainer.new()
var _more := IconButton.make("menu", "Menu", func() -> void: menu.emit())
var _pill := PanelContainer.new()
var _go := IconButton.make("play", "Play", func() -> void: play_pressed.emit(), true)
var _pace := Look.label("", 17)
var _left := HBoxContainer.new()
var _right := HBoxContainer.new()
var _told := 0.0
## The four looks to compare, when asked for in the menu.
var _looks := HBoxContainer.new()
var _floors := PanelContainer.new()
var _floor := Look.label("", 16)
var _higher := Look.button("\u25b2", func() -> void: floor_wanted.emit(1))
var _lower := Look.button("\u25bc", func() -> void: floor_wanted.emit(-1))
## Over a staged scene: that it is one, what it is called, what one sees.
var _staged := PanelContainer.new()
var _staged_what := Look.label("", 15, Color(0.10, 0.09, 0.06))
var _staged_name := Look.label("", 22)
var _staged_text := Look.label("", 18)


static func edge(b: StyleBoxFlat) -> StyleBoxFlat:
	b.set_border_width_all(1)
	b.border_color = Color(0.93, 0.91, 0.85, 0.13)
	return b


func _ready() -> void:
	super()
	theme.default_font = load(FONT)
	theme.default_font_size = 17
	theme.set_font("bold_font", "RichTextLabel", load(BOLD))
	theme.set_font_size("normal_font_size", "RichTextLabel", 17)
	theme.set_font_size("bold_font_size", "RichTextLabel", 17)
	theme.set_stylebox("panel", "PanelContainer", edge(Look.box(TownNames.CHROME.lerp(Color(0.055, 0.065, 0.075, 1.0), 0.5), 12, 10)))
	_top.visible = false
	_menu.visible = false
	_bottom.visible = false

	for s: String in ["normal", "hover", "pressed"]:
		var b := edge(Look.box(TownNames.CHROME, 0, 7))
		b.content_margin_left = 12
		b.content_margin_right = 12
		_chip.add_theme_stylebox_override(s, b)
	_chip.add_theme_font_override("font", load(BOLD))
	_chip.add_theme_font_size_override("font_size", 21)
	_chip.custom_minimum_size.y = 40
	_chip.focus_mode = FOCUS_NONE
	_chip.tooltip_text = "Counts"
	_chip.pressed.connect(func() -> void: show_counts(not _stats.visible))
	add_child(_chip)
	var in_stats := VBoxContainer.new()
	_stats.add_child(in_stats)
	_counts.reparent(in_stats)
	in_stats.add_child(Look.button("Save", func() -> void: save_pressed.emit()))
	_stats.visible = false
	add_child(_stats)
	add_child(_more)

	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 0)
	_pill.add_theme_stylebox_override("panel", edge(Look.box(TownNames.CHROME, 0, 22)))
	_pill.add_child(row)
	row.add_child(IconButton.make("slower", "Slower", func() -> void: slower_pressed.emit(), true))
	row.add_child(_go)
	row.add_child(IconButton.make("faster", "Faster", func() -> void: speed_pressed.emit(), true))
	row.add_child(_pace)
	row.move_child(_pace, 2)
	add_child(_pill)
	_pace.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_pace.custom_minimum_size.x = 62
	_pace.size_flags_vertical = SIZE_SHRINK_CENTER
	_left.add_child(IconButton.make("find", "Find someone", func() -> void: show_panel(find)))
	_left.add_child(IconButton.make("news", "News", func() -> void: show_panel(news)))
	_right.add_child(IconButton.make("turn", "Turn the view", func() -> void: turned.emit()))
	_right.add_child(IconButton.make("county", "The whole county", func() -> void: overview.emit()))
	# dark glass behind the news, soft at its edge: legible on noon grass and on a black street
	var glass := Look.box(Color(0.03, 0.035, 0.045, 0.58), 0, 9)
	glass.content_margin_left = 12
	glass.content_margin_right = 12
	glass.content_margin_top = 5
	glass.content_margin_bottom = 6
	glass.shadow_color = Color(0.03, 0.035, 0.045, 0.30)
	glass.shadow_size = 9
	_ticker.add_theme_stylebox_override("normal", glass)
	add_child(_left)
	add_child(_right)
	var in_floors := VBoxContainer.new()
	in_floors.add_child(_higher)
	in_floors.add_child(_floor)
	in_floors.add_child(_lower)
	_floor.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_floors.add_theme_stylebox_override("panel", edge(Look.box(TownNames.CHROME, 4, 9)))
	_floors.add_child(in_floors)
	_floors.visible = false
	add_child(_floors)
	_make_looks()
	_make_staged()
	for p: Control in [card, news, find, device]:
		move_child(p, -1)
	arrange()


func _make_looks() -> void:
	var group := ButtonGroup.new()
	for k in Town.TREATMENTS.size():
		var b := Look.button(Town.TREATMENTS[k], func() -> void: look_wanted.emit(k))
		b.toggle_mode = true
		b.button_group = group
		b.button_pressed = k == Town.treatment
		_looks.add_child(b)
	var far := Look.button("−15%", func() -> void: pass)
	far.toggle_mode = true
	far.button_pressed = TownRig.held_back
	far.toggled.connect(func(on: bool) -> void: hold_back.emit(on))
	_looks.add_child(far)
	var small := Look.button("Finer", func() -> void: pass)
	small.toggle_mode = true
	small.button_pressed = Town.smaller
	small.toggled.connect(func(on: bool) -> void: smaller_wanted.emit(on))
	_looks.add_child(small)
	for b: Button in _looks.get_children():
		b.custom_minimum_size = Vector2(36, 38)
	_looks.add_theme_constant_override("separation", 3)
	_looks.visible = false
	add_child(_looks)


func show_looks(on: bool) -> void:
	_looks.visible = on
	(_looks.get_child(Town.treatment) as Button).set_pressed_no_signal(true)
	(_looks.get_child(-2) as Button).set_pressed_no_signal(TownRig.held_back)
	(_looks.get_child(-1) as Button).set_pressed_no_signal(Town.smaller)
	arrange()


func _make_staged() -> void:
	var all := VBoxContainer.new()
	_staged.add_child(all)
	var tag := PanelContainer.new()
	tag.add_theme_stylebox_override("panel", Look.box(Color(0.93, 0.72, 0.28), 6, 4))
	_staged_what.add_theme_font_override("font", load(BOLD))
	tag.add_child(_staged_what)
	tag.size_flags_horizontal = SIZE_SHRINK_BEGIN
	all.add_child(tag)
	_staged_name.add_theme_font_override("font", load(BOLD))
	all.add_child(_staged_name)
	_staged_text.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_staged_text.custom_minimum_size.y = 48
	all.add_child(_staged_text)
	var row := HBoxContainer.new()
	row.add_child(Look.button("<", func() -> void: scene_step.emit(-1)))
	row.add_child(Look.button(">", func() -> void: scene_step.emit(1)))
	row.add_child(Look.button("Again", func() -> void: scene_again.emit()))
	row.add_child(Look.button("Back to the run", func() -> void: scene_over.emit()))
	all.add_child(row)
	_staged.visible = false
	add_child(_staged)


## A staged scene is on the screen: nothing of the run's is shown meanwhile. "" for name_: it is over.
func show_scene(name_: String, text: String, step: int, steps: int) -> void:
	_staged.visible = name_ != ""
	for c: Control in [_chip, _more, _pill, _left, _right]:
		c.visible = name_ == ""
	_ticker.self_modulate.a = 1.0 if name_ == "" else 0.0
	if name_ != "":
		_stats.visible = false
		_floors.visible = false
		_staged_what.text = "STAGED EXAMPLE, NOT PART OF YOUR RUN   %d/%d" % [step, steps]
		_staged_name.text = name_
		_staged_text.text = text
	arrange()


## The floor of the open building that is seen; -1 for none.
func show_floors(floor_: int, floors: int) -> void:
	var on := floor_ >= 0 and floors > 1
	var says := "%d/%d" % [floor_ + 1, floors]
	if on == _floors.visible and says == _floor.text:
		return
	_floors.visible = on
	_floor.text = says
	_higher.disabled = floor_ + 1 >= floors
	_lower.disabled = floor_ <= 0
	arrange()


func back() -> bool:
	if _staged.visible:
		scene_over.emit()
		return true
	return super()


func arrange() -> void:
	super()
	if _pill.get_parent() == null:
		return
	var at := _top.position
	var end := Vector2(_bottom.position.x + _bottom.size.x, _bottom.position.y + 44)
	_chip.position = at
	_chip.reset_size()
	_stats.position = at + Vector2(0, 46)
	_stats.reset_size()
	_looks.reset_size()
	_looks.position = Vector2(end.x - 50 - _looks.size.x, at.y + 1)
	if _looks.position.x < _chip.position.x + _chip.size.x + 6: # (a narrow screen: under the menu's button)
		_looks.position = Vector2(end.x - _looks.size.x, at.y + 46)
	_more.position = Vector2(end.x - 44, at.y - 2)
	_pill.reset_size()
	_pill.position = Vector2(at.x + (end.x - at.x - _pill.size.x) / 2, end.y - 46)
	_left.position = Vector2(at.x, end.y - 45)
	_right.position = Vector2(end.x - 92, end.y - 45)
	if size.x <= 656:
		for p: Control in [card, news, find, device]:
			p.size.y = size.y * (0.34 if p == card else 0.5)
			p.position.y = end.y - 56 - p.size.y
	else:
		for p: Control in [card, news, find, device]:
			p.position.y = at.y + 50
			p.size.y = end.y - 56 - p.position.y
	_foot = end.y - 56
	_floors.reset_size()
	_floors.position = Vector2(at.x, size.y * 0.36)
	var wide := minf(end.x - at.x, 440.0)
	_staged_text.custom_minimum_size.x = wide - 26
	_staged.reset_size()
	_staged.size.x = wide
	_staged.position = Vector2(at.x + (end.x - at.x - wide) / 2, end.y - _staged.size.y)
	_fit()


func show_counts(on: bool) -> void:
	_stats.visible = on
	arrange()


func covered() -> Vector2:
	if _staged.visible:
		return Vector2(0, _staged.size.y / 2)
	var c := super()
	return Vector2(0, size.y * 0.17) if c.y > 0.0 else c


func _process(d: float) -> void:
	_ticker.size.y = 0 # (no taller than what is said)
	super(d)
	_told += d
	_ticker.modulate.a = 1.0 - smoothstep(STAYS - 1.5, STAYS, _told) if _ticker.text != "" else 0.0


func set_time(minute: float) -> void:
	var m := int(minute)
	_chip.text = "DAY %02d   %02d:%02d" % [m / 1440, m % 1440 / 60, m % 60]


func set_playing(on: bool, speed: String) -> void:
	_go.sign_of("pause" if on else "play")
	_go.tooltip_text = "Pause" if on else "Play"
	_pace.text = speed


func set_counts(c: Dictionary) -> void:
	super(c)
	_counts.text = _counts.text.replace("   ", "\n")
	if _stats.visible:
		_stats.reset_size()


func tell(all: Array) -> void:
	if all.is_empty():
		return
	var before := _ticker.text
	super(all)
	_ticker.text = before
	# one at a time: what the whole county would talk of before what befalls a stranger
	var big := all.filter(func(n: Dictionary) -> bool: return n.county)
	if _told < 3.0 and big.is_empty():
		return
	_ticker.text = Look.plain((big if not big.is_empty() else all)[-1].text)
	_told = 0.0
	_fit()


## As wide as what is said, at most as wide as there is room.
func _fit() -> void:
	var line := _ticker.get_parsed_text()
	var wide := (load(FONT) as Font).get_string_size(line, HORIZONTAL_ALIGNMENT_LEFT, -1, 17).x + 34.0
	var most := size.x - (78.0 if size.x <= 656 else 368.0)
	_ticker.autowrap_mode = TextServer.AUTOWRAP_OFF if wide <= most else TextServer.AUTOWRAP_WORD_SMART
	_ticker.size = Vector2(minf(wide, most), 0)
