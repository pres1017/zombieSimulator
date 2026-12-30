class_name Face
extends Button
## Somebody's portrait, coarse, in the same colors as their figure in the town (sim-host `proto::face`),
## with who they are to the one followed and how they are.

const SIDE := 46.0
## The strip of faces is this high.
const HIGH := SIDE + 52
## How many cells a portrait has from side to side.
const CELLS := 18
## And one of Phase 5, made of heads that were modeled and lit beforehand (sim-host `proto::gallery`).
const CELLS_ERA := 48
const NEWS := Color(0.62, 0.76, 0.84)
const TIE := Color(0.91, 0.85, 0.69)
enum { WELL, DEAD, UP }
## Those of the undead that are more than one of many, in the order of `proto::face::HOWS`.
const VARIANTS: Array[String] = ["brute", "howler", "lurker", "runner"]

## The portraits there are, by all that makes them what they are (in another run the same number is
## somebody else); and who waits for one.
static var _made := {}
static var _waiting := {}
static var _maker: RefCounted
static var _of_era := false

var who := {}
## The one that is followed.
var chosen := false


## `of` has id, looks, first, how, note as the engine's side tells them (sim-host `story`).
static func make(of: Dictionary, done: Callable) -> Face:
	var f := Face.new()
	f.focus_mode = FOCUS_NONE
	f.flat = true
	for s: String in ["normal", "hover", "pressed"]:
		f.add_theme_stylebox_override(s, StyleBoxEmpty.new())
	f.custom_minimum_size = Vector2(64, HIGH - 1)
	f.show_who(of)
	f.pressed.connect(func() -> void: done.call(f))
	return f


func show_who(of: Dictionary) -> void:
	who = of
	tooltip_text = of.get("name", "")
	queue_redraw()


func _draw() -> void:
	var at := Rect2(Vector2((size.x - SIDE) / 2, 3), Vector2(SIDE, SIDE))
	var how: String = who.get("how", "well")
	Face.paint(self, at, who.looks, how, who.get("variant"))
	if chosen:
		draw_rect(at.grow(2.0), Color(Look.LINK), false, 2.0)
	elif how == "apart":
		for k in 4:
			var a := at.position + Vector2([0, 1, 1, 0][k], [0, 0, 1, 1][k]) * SIDE
			var b := at.position + Vector2([1, 1, 0, 0][k], [0, 1, 1, 0][k]) * SIDE
			draw_dashed_line(a, b, LinesPage.APART, 1.5, 4.0)
	var font: Font = load(TownHud.FONT)
	var line := func(text: String, y: float, c: Color) -> void:
		var s := 14
		while s > 11 and font.get_string_size(text, HORIZONTAL_ALIGNMENT_LEFT, -1, s).x > size.x - 2:
			s -= 1
		draw_string(font, Vector2(1, y), text, HORIZONTAL_ALIGNMENT_CENTER, size.x - 2, s, c)
	line.call(who.get("first", ""), at.end.y + 15, Look.PAPER if chosen or how != "dead" else Look.FAINT)
	var y := at.end.y + 30
	if who.get("tie", "") != "":
		line.call(who.tie, y, TIE)
		y += 15
	line.call(who.get("note", ""), y, Look.UNDEAD if how in ["bitten", "turned"] else NEWS if how == "apart" else Look.FAINT)


## What there is of them until their portrait is made.
static func _shadow(on: CanvasItem, at: Rect2, looks: Array) -> void:
	on.draw_rect(at, Color(0.15, 0.17, 0.18))
	var c := Color(looks[1]).darkened(0.62)
	on.draw_circle(at.position + at.size * Vector2(0.5, 0.45), at.size.x * 0.25, c)
	on.draw_rect(Rect2(at.position + at.size * Vector2(0.38, 0.6), at.size * Vector2(0.24, 0.4)), c)


## The face itself. `looks`: body, skin, hair, what they wear, age, their number. `variant`: as what
## kind of the undead they got up, if not as one of the many.
static func paint(on: CanvasItem, at: Rect2, looks: Variant, how := "well", variant: Variant = null) -> void:
	if looks == null:
		looks = [0, "98a088", "4a4a42", "55564f", 40, 0]
	var is_ := UP if how == "turned" else DEAD if how == "dead" else WELL
	if is_ == UP and variant != null:
		is_ = UP + 1 + VARIANTS.find(variant)
	if Look.era:
		is_ = {"hurt": 7, "bitten": 8}.get(how, is_)
	var key := Face.key_of(looks, is_)
	var of: Texture2D = _made.get(key)
	if of == null:
		_want(on, key, is_, looks)
		_shadow(on, at, looks)
		return
	on.draw_texture_rect(of, at, false, Color(0.72, 0.92, 0.86) if how == "gone" else Color.WHITE)


## As `Portraits.made` gives them back.
static func key_of(looks: Array, is_: int) -> String:
	return "%s%d %d %d %d %s %s %s" % ["era " if Look.era else "", int(looks[5]), is_, int(looks[0]), int(looks[4]), looks[1], looks[2], looks[3]]


static func _want(on: CanvasItem, key: String, is_: int, looks: Array) -> void:
	if _maker == null:
		_maker = ClassDB.instantiate("Portraits")
		(Engine.get_main_loop() as SceneTree).process_frame.connect(_take)
	if _of_era != Look.era:
		_of_era = Look.era
		_maker.heads((load("res://proto/faces.png") as Texture2D).get_image().get_data() if Look.era else PackedByteArray())
	var girl: bool = int(looks[0]) == 2 and looks.size() > 6 and not looks[6]
	_maker.want(key, int(looks[5]), is_, CELLS_ERA if Look.era else CELLS, 3 if girl and Look.era else int(looks[0]), int(looks[4]), Color(looks[1]), Color(looks[2]), Color(looks[3]))
	var all: Array = _waiting.get_or_add(key, [])
	if not all.any(func(w: WeakRef) -> bool: return w.get_ref() == on):
		all.append(weakref(on))


## Those that have been made: whoever shows them is drawn again.
static func _take() -> void:
	if _waiting.is_empty():
		return
	for m: Array in _maker.made():
		var key: String = m[0]
		var pic := Image.create_from_data(m[1], m[1], false, Image.FORMAT_RGB8, m[2])
		# (each cell as large as it is on the screen, or its edges would be blurred)
		var large := 6 if m[1] <= CELLS else 4
		pic.resize(m[1] * large, m[1] * large, Image.INTERPOLATE_NEAREST)
		_made[key] = ImageTexture.create_from_image(pic)
		for w: WeakRef in _waiting.get(key, []):
			var on: CanvasItem = w.get_ref()
			if on != null:
				on.queue_redraw()
		_waiting.erase(key)


## A face at the left and what is said of them at the right, to be pressed.
static func row(of: Dictionary, name_: String, text: String, done: Callable, side := 40.0, hue := Look.FAINT) -> Control:
	var b := Button.new()
	b.focus_mode = FOCUS_NONE
	b.custom_minimum_size.y = side + 12
	for s: String in ["normal", "hover", "pressed"]:
		b.add_theme_stylebox_override(s, Look.box(Color(1, 1, 1, 0.0 if s == "normal" else 0.06), 4, 6))
	var line := HBoxContainer.new()
	line.mouse_filter = MOUSE_FILTER_IGNORE
	line.add_theme_constant_override("separation", 10)
	line.set_anchors_and_offsets_preset(PRESET_FULL_RECT)
	b.add_child(line)
	var pic := Control.new()
	pic.mouse_filter = MOUSE_FILTER_IGNORE
	pic.custom_minimum_size = Vector2(side + 4, side)
	pic.draw.connect(func() -> void:
		Face.paint(pic, Rect2(4, (pic.size.y - side) / 2, side, side), of.get("looks"), of.get("how", "well"), of.get("variant")))
	line.add_child(pic)
	var says := VBoxContainer.new()
	says.mouse_filter = MOUSE_FILTER_IGNORE
	says.alignment = BoxContainer.ALIGNMENT_CENTER
	says.size_flags_horizontal = SIZE_EXPAND_FILL
	says.add_theme_constant_override("separation", -3)
	line.add_child(says)
	var called := Look.label(name_, 17)
	called.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	says.add_child(called)
	if text != "":
		var l := Look.label(text, 15, hue)
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		says.add_child(l)
	# (as high as the text needs, once it is known how wide it is)
	says.minimum_size_changed.connect(func() -> void:
		b.custom_minimum_size.y = maxf(side + 12, says.get_combined_minimum_size().y + 8))
	b.pressed.connect(done)
	return b


## The same with how they are at the right end: `status`, in a color by `how`, and what is not known of it.
static func row_of(of: Dictionary, name_: String, text: String, done: Callable) -> Control:
	var b := Face.row(of, name_, text, done, SIDE, TIE)
	var right := VBoxContainer.new()
	right.mouse_filter = MOUSE_FILTER_IGNORE
	right.alignment = BoxContainer.ALIGNMENT_CENTER
	right.custom_minimum_size.x = 122
	right.add_theme_constant_override("separation", -3)
	var how: String = of.get("how", "well")
	for said: Array in [[of.get("status"), Look.UNDEAD if how in ["turned", "bitten"] else NEWS if how == "apart" else Look.FAINT],
			[of.get("unknown"), NEWS]]:
		if said[0] == null or said[0] == "":
			continue
		var l := Look.label(said[0], 14, said[1])
		l.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		right.add_child(l)
	b.get_child(0).add_child(right)
	# (clear of the bar that shows how far down one is)
	var gap := Control.new()
	gap.mouse_filter = MOUSE_FILTER_IGNORE
	b.get_child(0).add_child(gap)
	return b
