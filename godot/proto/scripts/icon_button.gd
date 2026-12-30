class_name IconButton
extends Button
## A round button with a drawn sign, a finger wide.

var icon_name := ""


static func make(name_: String, tip: String, done: Callable, bare := false) -> IconButton:
	var b := IconButton.new()
	b.icon_name = name_
	b.tooltip_text = tip
	b.custom_minimum_size = Vector2(44, 44)
	b.focus_mode = Control.FOCUS_NONE
	b.pressed.connect(done)
	for s: String in ["normal", "hover", "pressed"]:
		var box := Look.box(TownNames.CHROME if s == "normal" else Color(0.16, 0.18, 0.19, 0.92), 0, 22)
		if bare:
			box.bg_color.a = 0.0 if s == "normal" else 0.5
		else:
			TownHud.edge(box)
		b.add_theme_stylebox_override(s, box)
	return b


func sign_of(name_: String) -> void:
	icon_name = name_
	queue_redraw()


func _draw() -> void:
	var m := size / 2
	var c := Look.PAPER
	var tri := func(x: float) -> void:
		draw_colored_polygon(PackedVector2Array([m + Vector2(x - 4, -7), m + Vector2(x + 6, 0), m + Vector2(x - 4, 7)]), c)
	match icon_name:
		"play":
			tri.call(0.0)
		"pause":
			for x: float in [-5, 2]:
				draw_rect(Rect2(m + Vector2(x, -7), Vector2(4, 14)), c)
		"faster":
			tri.call(-5.0)
			tri.call(4.0)
		"slower":
			for x: float in [-4, 5]:
				draw_colored_polygon(PackedVector2Array([m + Vector2(x + 4, -7), m + Vector2(x - 6, 0), m + Vector2(x + 4, 7)]), c)
		"find":
			draw_arc(m + Vector2(-2, -2), 6.0, 0, TAU, 24, c, 2.0, true)
			draw_line(m + Vector2(3, 3), m + Vector2(8, 8), c, 2.5, true)
		"news":
			for k in 3:
				draw_line(m + Vector2(-7, -5 + k * 5), m + Vector2(7 if k < 2 else 2, -5 + k * 5), c, 2.0, true)
		"turn":
			draw_arc(m, 7.5, deg_to_rad(-40), deg_to_rad(215), 24, c, 2.0, true)
			draw_colored_polygon(PackedVector2Array([m + Vector2(-11.5, -2), m + Vector2(-1.5, -4.5), m + Vector2(-8.5, -11)]), c)
		"county": # a map, folded
			for x: float in [-9, -3, 3]:
				var up := 2.5 if x == -3 else 0.0
				var on := 2.5 - up
				draw_polyline(PackedVector2Array([m + Vector2(x, -8 + up), m + Vector2(x + 6, -8 + on), m + Vector2(x + 6, 6 + on),
						m + Vector2(x, 6 + up), m + Vector2(x, -8 + up)]), c, 1.6, true)
		"watch": # an eye
			for up: float in [-1.0, 1.0]:
				var line := PackedVector2Array()
				for k in 13:
					var x := -10.0 + k * 20.0 / 12.0
					line.append(m + Vector2(x, up * 6.0 * (1.0 - x * x / 100.0)))
				draw_polyline(line, c, 1.8, true)
			draw_circle(m, 2.8, c)
		"glow", "glowing": # somebody with a light about them
			var lit := Color(1.0, 0.84, 0.16) if icon_name == "glowing" else c
			draw_circle(m + Vector2(0, -3.5), 2.6, lit)
			draw_colored_polygon(PackedVector2Array([m + Vector2(-3.6, 7), m + Vector2(-2.6, 0.5), m + Vector2(2.6, 0.5), m + Vector2(3.6, 7)]), lit)
			for k in 7:
				var on := Vector2.from_angle(PI + k * PI / 6.0)
				draw_line(m + Vector2(0, -1) + on * 8.0, m + Vector2(0, -1) + on * 11.0, lit, 1.6, true)
		"mark", "marked": # a ribbon
			var c_ := PackedVector2Array([m + Vector2(-5, -8), m + Vector2(5, -8), m + Vector2(5, 8), m + Vector2(0, 3.5), m + Vector2(-5, 8)])
			if icon_name == "marked":
				draw_colored_polygon(c_, Color(Look.LINK))
			c_.append(c_[0])
			draw_polyline(c_, Color(Look.LINK) if icon_name == "marked" else c, 1.8, true)
		"menu":
			for x: float in [-6, 0, 6]:
				draw_circle(m + Vector2(x, 0), 2.0, c)
