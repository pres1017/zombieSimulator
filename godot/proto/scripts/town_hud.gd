class_name TownHud
extends Hud
## The controls of the prototype: small, at the edges, and out of the way. The day and the hour
## open into the counts; the news go by one at a time and fade.

signal turned
signal slower_pressed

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
	for p: Control in [card, news, find, device]:
		move_child(p, -1)
	arrange()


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
	_fit()


func show_counts(on: bool) -> void:
	_stats.visible = on
	arrange()


func covered() -> Vector2:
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
