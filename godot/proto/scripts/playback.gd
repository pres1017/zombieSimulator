class_name Playback
extends PanelContainer
## The county from its first hour to now, as from far above: the squares of it with undead in them glow, and
## each gets a darker red the longer there have been some (sim-host `story::playback`). The land under it is
## the county's own, darkened; nobody who lives there now is in the picture.

signal closed

## Seconds for a run: so many at least, and at most, and for each day of it in between.
const SHORTEST := 14.0
const LONGEST := 48.0
const A_DAY := 2.2
const PACES: Array[float] = [1.0, 2.0, 4.0, 0.5]
## A line of what happened stands so long, s.
const STANDS := 3.5

var sim: SimHost
var rig: TownRig
## What is drawn over the land, under the names.
var ground := Control.new()
var told := {}
## What happened, from the report: `{tick, text}`.
var turns: Array = []
var playing := false
## The step that is shown, and how far into the next one it is.
var step := -1
var at := 0.0

var _asked := -1
var _data: PackedByteArray
## Where each step begins in it.
var _starts := PackedInt32Array()
var _pixels: PackedByteArray
## How it was at every so manieth step, to go back from.
var _kept := {}
const KEPT := 60
var _across := 0
var _picture: ImageTexture
var _pace := 0
var _stood := 0.0
var _last_turn := -1
var _moving := false
var _clock := Look.label("", 25)
var _counts := Look.label("", 17, Look.FAINT)
var _says := Look.label("", 17)
var _go := IconButton.make("pause", "Pause", func() -> void: play(not playing), true)
var _slide := HSlider.new()
var _fast: Button


func _init(host: SimHost) -> void:
	sim = host
	visible = false
	ground.visible = false
	ground.mouse_filter = MOUSE_FILTER_IGNORE
	ground.set_anchors_preset(PRESET_FULL_RECT)
	var m := ShaderMaterial.new()
	m.shader = load("res://proto/shaders/spread.gdshader")
	ground.material = m
	ground.draw.connect(_draw_ground)


func _ready() -> void:
	var box := VBoxContainer.new()
	box.add_theme_constant_override("separation", 4)
	add_child(box)
	var top := HBoxContainer.new()
	_clock.add_theme_font_override("font", load(TownHud.BOLD))
	_clock.size_flags_horizontal = SIZE_EXPAND_FILL
	_counts.size_flags_vertical = SIZE_SHRINK_CENTER
	top.add_child(_clock)
	top.add_child(_counts)
	box.add_child(top)
	_says.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	# (two lines, whether anything is said or not: the bar stays as high as it is)
	_says.custom_minimum_size.y = 46
	_says.max_lines_visible = 2
	box.add_child(_says)
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 6)
	row.add_child(_go)
	_slide.size_flags_horizontal = SIZE_EXPAND_FILL
	_slide.size_flags_vertical = SIZE_FILL
	_slide.focus_mode = FOCUS_NONE
	_slide.scrollable = false
	_slide.value_changed.connect(func(x: float) -> void:
		if not _moving:
			seek(int(x)))
	row.add_child(_slide)
	_fast = Look.button("1\u00d7", func() -> void:
		_pace = (_pace + 1) % PACES.size()
		_fast.text = ("%d\u00d7" % int(PACES[_pace])) if PACES[_pace] >= 1.0 else "\u00bd\u00d7")
	row.add_child(_fast)
	row.add_child(Look.button("Close", close))
	box.add_child(row)
	box.add_child(Shades.new())


## `closed`: the player has closed the book, and may be told how it began.
func open(of: Array, book_closed: bool) -> void:
	turns = of
	told = {}
	step = -1
	at = 0.0
	visible = true
	_clock.text = "Going through the record"
	_counts.text = ""
	_says.text = ""
	_slide.editable = false
	_asked = sim.ask(JSON.stringify({"do": "playback", "closed": book_closed}))


func close() -> void:
	if not visible:
		return
	visible = false
	ground.visible = false
	playing = false
	_data = PackedByteArray()
	_kept = {}
	_asked = -1
	closed.emit()


func take(number: int, json: String) -> bool:
	if number != _asked:
		return false
	_asked = -1
	var said: Variant = JSON.parse_string(json)
	if not visible:
		return true
	if not said is Dictionary or said.has("error"):
		_clock.text = "There is nothing to show yet"
		return true
	told = said
	_data = Marshalls.base64_to_raw(told.data)
	told.erase("data")
	_starts.resize(told.undead.size())
	var from := 0
	for k in _starts.size():
		_starts[k] = from
		from += 4 + 4 * _data.decode_u32(from)
	_across = int(told.across)
	_last_turn = -1
	_kept = {}
	_clean()
	_picture = ImageTexture.create_from_image(_image())
	(ground.material as ShaderMaterial).set_shader_parameter("squares", _picture)
	(ground.material as ShaderMaterial).set_shader_parameter("shades", told.shades)
	ground.visible = true
	_moving = true
	_slide.max_value = _starts.size() - 1
	_moving = false
	_slide.editable = true
	_frame()
	seek(0)
	play(true)
	return true


## Where they were most and longest is in the middle, with what lies around it.
func _frame() -> void:
	_show(_starts.size() - 1)
	var all := 0.0
	var mid := Vector2.ZERO
	var far := Vector2.ZERO
	for c in _across * _across:
		var h := _pixels[2 * c]
		if h > 0:
			var at_ := Vector2(c % _across, c / _across)
			all += h * h
			mid += at_ * h * h
			far += at_ * at_ * h * h
	rig.overview()
	var room := Vector2(ground.size.x, ground.size.y - size.y - 24.0)
	if all == 0.0:
		return
	mid /= all
	far = far / all - mid * mid
	var wide := maxf(sqrt(maxf(far.x, far.y)) * 5.0, _across / 4.0)
	if wide > _across * 0.75:
		wide = _across / 0.95
		mid = Vector2.ONE * _across / 2.0
	mid *= float(told.cell)
	var ppm: float = minf(room.x, room.y) / (wide * told.cell)
	rig.lean = Vector2.ZERO
	# (in the middle of what the bar leaves free)
	rig.go(Vector2(mid.x, -mid.y) + rig.ground(Vector2(0, (ground.size.y - room.y) / 2.0), maxf(ppm, rig.widest() * 0.8)), ppm)


func _clean() -> void:
	_pixels = PackedByteArray()
	_pixels.resize(_across * _across * 2)
	step = -1


func _image() -> Image:
	return Image.create_from_data(_across, _across, false, Image.FORMAT_RG8, _pixels)


func play(on: bool) -> void:
	if told.is_empty():
		return
	if on and step >= _starts.size() - 1:
		seek(0)
	playing = on
	_go.sign_of("pause" if on else "play")
	_go.tooltip_text = "Pause" if on else "Play"


## How long all of it takes, s.
func lasts() -> float:
	var days: float = (told.to - told.from) * told.tick_min / 1440.0
	return clampf(SHORTEST + A_DAY * days, SHORTEST, LONGEST)


func seek(to: int) -> void:
	to = clampi(to, 0, _starts.size() - 1)
	at = to
	_show(to)


func _show(to: int) -> void:
	if to == step:
		return
	if to < step or to > step + KEPT:
		var near := step if to > step else -1
		for k: int in _kept:
			if k <= to and k > near:
				near = k
		if near != step:
			_clean()
			step = near
			if near >= 0:
				_pixels = _kept[near].duplicate()
	for k in range(step + 1, to + 1):
		var from := _starts[k]
		for i in _data.decode_u32(from):
			var b := from + 4 + 4 * i
			var p := 2 * _data.decode_u16(b)
			_pixels[p] = _data[b + 2]
			_pixels[p + 1] = _data[b + 3]
		if k % KEPT == 0 and not _kept.has(k):
			_kept[k] = _pixels.duplicate()
	step = to
	_picture.update(_image())
	ground.queue_redraw()
	_moving = true
	_slide.value = to
	_moving = false
	var t := tick()
	var m := int(told.start + t * told.tick_min)
	_clock.text = "DAY %d   %02d:%02d" % [m / 1440, m % 1440 / 60, m % 60]
	_counts.text = "%s undead   %s died" % [Look.number(int(told.undead[to])), Look.number(int(told.dead[to]))]
	var last := -1
	for k in turns.size():
		if turns[k].tick < t:
			last = k
	if last >= 0 and t - turns[last].tick > 720.0 / told.tick_min:
		last = -1 # (half a day later it is no news)
	if last != _last_turn:
		_last_turn = last
		_stood = 0.0
		_says.text = turns[last].text if last >= 0 else ""


## The end of the step that is shown.
func tick() -> int:
	return mini(int(told.from + (step + 1) * told.step), int(told.to))


func _process(delta: float) -> void:
	if ground.visible:
		ground.queue_redraw() # (the camera may have moved)
	if not playing or told.is_empty():
		return
	_stood += delta
	_says.modulate.a = 1.0 - smoothstep(STANDS - 0.6, STANDS, _stood)
	at += delta * PACES[_pace] * _starts.size() / lasts()
	_show(mini(int(at), _starts.size() - 1))
	if step >= _starts.size() - 1:
		play(false)
		_says.modulate.a = 1.0


func _draw_ground() -> void:
	if _picture == null or rig == null:
		return
	var w: float = told.cell * _across
	var mid := ground.size / 2
	var c := PackedVector2Array()
	var uv := PackedVector2Array([Vector2(0, 0), Vector2(1, 0), Vector2(1, 1), Vector2(0, 1)])
	for u in uv:
		c.append(rig.on_screen(Vector2(u.x, -u.y) * w) + mid) # (the engine counts northward)
	ground.draw_colored_polygon(c, Color.WHITE, uv)


## What the reds say.
class Shades:
	extends Control

	const SAYS := [["an hour", 1.0], ["a day", 24.0], ["a week", 168.0]]

	func _init() -> void:
		custom_minimum_size.y = 34

	func _draw() -> void:
		var font := get_theme_default_font()
		var head := "Undead there for"
		var from := font.get_string_size(head, HORIZONTAL_ALIGNMENT_LEFT, -1, 14).x + 12.0
		draw_string(font, Vector2(0, 13), head, HORIZONTAL_ALIGNMENT_LEFT, -1, 14, Look.FAINT)
		var wide := size.x - from
		for k in 64:
			draw_rect(Rect2(from + wide * k / 64.0, 3, wide / 64.0 + 0.5, 10), Playback.red(k / 63.0))
		for s: Array in SAYS:
			var x: float = from + wide * log(1.0 + s[1]) / log(337.0)
			var w := font.get_string_size(s[0], HORIZONTAL_ALIGNMENT_LEFT, -1, 14).x
			draw_string(font, Vector2(clampf(x - w / 2, from, size.x - w), 29), s[0], HORIZONTAL_ALIGNMENT_LEFT, -1, 14, Look.FAINT)


## As in the shader, over dark land.
static func red(h: float) -> Color:
	var day := Color(0.70, 0.06, 0.05, 0.90)
	var c := Color(0.60, 0.20, 0.15, 0.42).lerp(day, h / 0.55) if h < 0.55 else day.lerp(Color(0.23, 0.0, 0.025), (h - 0.55) / 0.45)
	return Color(0.13, 0.14, 0.14).lerp(Color(c, 1.0), c.a)
