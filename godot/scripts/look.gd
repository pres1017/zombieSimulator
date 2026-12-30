class_name Look
## Colors and controls that look the same everywhere.

## The controls of Phase 5: the county's own emergency desk, twenty years old (proto/art/panels_era.py).
static var era := false
const PAPER := Color(0.93, 0.91, 0.85)
const FAINT := Color(0.93, 0.91, 0.85, 0.62)
const LIVING := Color(0.93, 0.90, 0.80)
const UNDEAD := Color(0.95, 0.45, 0.36)
const GOOD := Color(0.62, 0.86, 0.62)
const LINK := "#f2c879"
static var BOLD: String:
	get: return "res://proto/fonts/VT323-Bold.tres" if era else "res://proto/fonts/BarlowCondensed-SemiBold.ttf"
const BLOOD := Color("a8301f")
const MOODS: Array[Color] = [PAPER, UNDEAD, GOOD]


static func box(color: Color, margin := 10, round := 8) -> StyleBoxFlat:
	var b := StyleBoxFlat.new()
	b.bg_color = desk(color) if era else color
	b.set_content_margin_all(margin)
	b.set_corner_radius_all(mini(round, 2) if era else round)
	b.anti_aliasing = not era
	return b


## A gray of the old controls in the green and navy of the new ones; what has a color of its own keeps it.
static func desk(c: Color) -> Color:
	if c.s > 0.42 or c.v > 0.5 or c.a == 0.0:
		return c
	return Color(c.v * 0.52, c.v * 0.92, c.v * 0.72, minf(1.0, c.a + 0.06))


## A plate of the desk (proto/ui, made by proto/art/panels_era.py): "frame", "bar", "section", "band", "key"...
static func plate(name_: String, margin := 8.0, across := -1.0) -> StyleBoxTexture:
	var b := StyleBoxTexture.new()
	b.texture = load("res://proto/ui/%s.png" % name_)
	var keep: float = {"frame": 12, "bar": 12, "section": 6, "band": 1, "page": 1, "photo": 8}.get(name_, 10)
	b.set_texture_margin_all(keep)
	if name_ in ["frame", "bar", "section", "page", "band"]: # (their grain is not to be drawn out into blocks)
		b.axis_stretch_horizontal = StyleBoxTexture.AXIS_STRETCH_MODE_TILE
		b.axis_stretch_vertical = StyleBoxTexture.AXIS_STRETCH_MODE_TILE
	b.set_content_margin_all(margin)
	if across >= 0.0:
		b.content_margin_left = across
		b.content_margin_right = across
	return b


## The looks of a key, or of one that is lit.
static func keyed(b: Control, margin := 8.0, lit := false) -> void:
	for s: String in ["normal", "hover", "pressed", "hover_pressed", "disabled"]:
		b.add_theme_stylebox_override(s, plate("key_lit" if lit else {"normal": "key", "hover": "key", "disabled": "key_off"}.get(s, "key_down"), margin))


static func theme() -> Theme:
	var t := Theme.new()
	t.default_font_size = 15
	t.set_stylebox("panel", "PanelContainer", box(Color(0.075, 0.085, 0.09, 0.88)))
	for c: String in ["Button", "OptionButton"]:
		t.set_stylebox("normal", c, box(Color(0.20, 0.225, 0.235, 0.92), 9))
		t.set_stylebox("hover", c, box(Color(0.26, 0.29, 0.30, 0.95), 9))
		t.set_stylebox("pressed", c, box(Color(0.42, 0.34, 0.19, 0.95), 9))
		t.set_stylebox("disabled", c, box(Color(0.15, 0.16, 0.17, 0.6), 9))
		t.set_stylebox("focus", c, StyleBoxEmpty.new())
		t.set_color("font_color", c, PAPER)
	if era:
		t.set_stylebox("panel", "PanelContainer", plate("frame", 12))
		for c: String in ["Button", "OptionButton"]:
			for s: String in ["normal", "hover", "pressed", "disabled"]:
				t.set_stylebox(s, c, plate({"normal": "key", "hover": "key", "disabled": "key_off"}.get(s, "key_down"), 9))
	t.set_stylebox("normal", "LineEdit", box(Color(0.13, 0.145, 0.15, 0.95), 9))
	t.set_color("font_color", "Label", PAPER)
	t.set_color("default_color", "RichTextLabel", PAPER)
	t.set_font_size("normal_font_size", "RichTextLabel", 14)
	t.set_font_size("bold_font_size", "RichTextLabel", 14)
	t.set_font_size("font_size", "PopupMenu", 17)
	t.set_constant("v_separation", "PopupMenu", 14)
	return t


static func button(text: String, done: Callable, wide := 0.0) -> Button:
	var b := Button.new()
	b.text = text
	# (a finger's breadth)
	b.custom_minimum_size = Vector2(maxf(wide, 44), 42)
	b.focus_mode = Control.FOCUS_NONE
	b.pressed.connect(done)
	return b


## The same button without its box.
static func flat(b: Button) -> Button:
	for s: String in ["normal", "hover", "pressed", "hover_pressed"]:
		var e := StyleBoxEmpty.new()
		e.content_margin_left = 0
		b.add_theme_stylebox_override(s, e)
	return b


## A bar that shows where one is, and does not ask to be pulled.
static func thin(s: ScrollContainer) -> void:
	var bar := s.get_v_scroll_bar()
	bar.add_theme_stylebox_override("scroll", StyleBoxEmpty.new())
	for g: String in ["grabber", "grabber_highlight", "grabber_pressed"]:
		bar.add_theme_stylebox_override(g, box(Color(PAPER, 0.28), 1, 1))


static func line() -> ColorRect:
	var l := ColorRect.new()
	l.color = Color(PAPER, 0.16)
	l.custom_minimum_size.y = 1
	return l


## A few words over what they head.
static func kicker(text: String) -> Label:
	var l := label(text.to_upper(), 14, Color(LINK))
	l.add_theme_color_override("font_shadow_color", Color(0, 0, 0, 0.55))
	l.add_theme_constant_override("shadow_outline_size", 6)
	return l


static func bold(text: String, size: int) -> Label:
	var l := label(text, size)
	if ResourceLoader.exists(BOLD): # (the app of 3E comes without the prototype's files)
		l.add_theme_font_override("font", load(BOLD))
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	l.add_theme_constant_override("line_spacing", -4)
	l.add_theme_color_override("font_shadow_color", Color(0, 0, 0, 0.55))
	l.add_theme_constant_override("shadow_outline_size", 10)
	return l


static func label(text: String, size := 15, color := PAPER) -> Label:
	var l := Label.new()
	l.text = text
	l.add_theme_font_size_override("font_size", size)
	l.add_theme_color_override("font_color", color)
	return l


## "57,200"
static func number(n: int) -> String:
	var s := str(absi(n))
	var k := s.length() - 3
	while k > 0:
		s = s.insert(k, ",")
		k -= 3
	return ("-" if n < 0 else "") + s


static func plain(text: String) -> String:
	return text.replace("[", "[lb]")
