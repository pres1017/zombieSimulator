class_name Face
extends Button
## Somebody's face, drawn from the same colors as their figure in the town, with how they are: together
## with the one followed or not, bitten, dead, up again, out of the county.

const SIDE := 40.0
const GRAY := Color(0.42, 0.43, 0.44)
const GONE_OFF := Color(0.60, 0.66, 0.52)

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
	f.custom_minimum_size = Vector2(58, SIDE + 36)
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
	Face.paint(self, at, who.looks, how)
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
	line.call(who.get("note", ""), at.end.y + 29, Look.UNDEAD if how == "bitten" else Look.FAINT)


static func _dice(n: int, k: int) -> float:
	return float(hash(Vector2i(n, k)) % 1000) / 1000.0


## The face itself, twelve by twelve. `looks`: body, skin, hair, what they wear, age, their number.
static func paint(on: CanvasItem, at: Rect2, looks: Variant, how := "well") -> void:
	var u := at.size.x / 12.0
	on.draw_rect(at, Color(0.13, 0.15, 0.165) if how != "dead" else Color(0.09, 0.10, 0.11))
	if looks == null:
		looks = [0, "98a088", "4a4a42", "55564f", 40, 0]
	var skin := Color(looks[1])
	var hair := Color(looks[2])
	var top := Color(looks[3])
	var body := int(looks[0])
	var age := int(looks[4])
	var n := int(looks[5])
	var eyes := Color(0.10, 0.09, 0.09)
	if how == "turned":
		skin = Color(GRAY.lerp(skin, 0.3)).lerp(GONE_OFF, 0.6)
		hair = hair.darkened(0.3)
		top = top.lerp(GRAY, 0.6).darkened(0.25)
		eyes = Color(0.75, 0.16, 0.12)
	elif how == "dead":
		var g := func(c: Color) -> Color: return Color.from_hsv(0, 0, c.get_luminance() * 0.55 + 0.03)
		skin = g.call(skin)
		hair = g.call(hair)
		top = g.call(top)
	elif how == "gone":
		on.draw_rect(at, Color(0.16, 0.21, 0.20))
	var px := func(x: float, y: float, w: float, h: float, c: Color) -> void:
		on.draw_rect(Rect2(at.position + Vector2(x, y) * u, Vector2(w, h) * u), c)
	var low := 1.0 if body == 2 else 0.0 # (a child is smaller)
	var shade := skin.darkened(0.18)
	# behind the face
	if body == 1:
		px.call(2, 2 + low, 8, 7 if _dice(n, 1) < 0.65 else 4, hair.darkened(0.12))
	px.call(5, 8, 2, 2, shade)
	px.call(3 if body == 2 else 2, 10, 6 if body == 2 else 8, 2, top)
	px.call(5, 10, 2, 0.6, skin)
	px.call(3, 3 + low, 6, 6 - low, skin)
	px.call(3, 8, 6, 1, shade if how != "dead" else skin)
	px.call(4, 8, 4, 1, skin)
	# hair
	var bald := body == 0 and age > 45 and _dice(n, 2) < 0.4
	if not bald:
		px.call(3, 2 + low, 6, 1.6, hair)
		px.call(2, 3 + low, 1, 2.4, hair)
		px.call(9, 3 + low, 1, 2.4, hair)
		var part := _dice(n, 3)
		if part < 0.35:
			px.call(3, 3.6 + low, 2, 0.8, hair)
		elif part < 0.7:
			px.call(6, 3.6 + low, 3, 0.8, hair)
	else:
		px.call(3.7, 2.3, 4.6, 0.8, skin)
		px.call(2.4, 4, 0.8, 2, hair)
		px.call(8.8, 4, 0.8, 2, hair)
	if body == 0 and age > 19 and _dice(n, 4) < 0.35:
		px.call(3, 7, 1, 2, hair)
		px.call(8, 7, 1, 2, hair)
		px.call(4, 8, 4, 1, hair)
	if how == "dead":
		px.call(4, 6.2, 1.2, 0.5, eyes)
		px.call(6.8, 6.2, 1.2, 0.5, eyes)
	else:
		px.call(4, 5.6, 1, 1.1, eyes)
		px.call(7, 5.6, 1, 1.1, eyes)
	px.call(5, 7.6, 2, 0.5, skin.darkened(0.38))


## A face at the left and what is said of them at the right, to be pressed.
static func row(of: Dictionary, name_: String, text: String, done: Callable, side := 34.0) -> Control:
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
		Face.paint(pic, Rect2(4, (pic.size.y - side) / 2, side, side), of.get("looks"), of.get("how", "well")))
	line.add_child(pic)
	var says := VBoxContainer.new()
	says.mouse_filter = MOUSE_FILTER_IGNORE
	says.alignment = BoxContainer.ALIGNMENT_CENTER
	says.size_flags_horizontal = SIZE_EXPAND_FILL
	says.add_theme_constant_override("separation", -3)
	line.add_child(says)
	says.add_child(Look.label(name_, 17))
	if text != "":
		var l := Look.label(text, 15, Look.FAINT)
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		says.add_child(l)
	# (as high as the text needs, once it is known how wide it is)
	says.minimum_size_changed.connect(func() -> void:
		b.custom_minimum_size.y = maxf(side + 12, says.get_combined_minimum_size().y + 8))
	b.pressed.connect(done)
	return b
