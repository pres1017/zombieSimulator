class_name Names
extends Control
## The towns' names over the map, each with a mark for how it fares.

var world: World
var rig: Rig
## Where the one whose card is open is.
var chosen := Vector2.INF


func _ready() -> void:
	set_anchors_and_offsets_preset(PRESET_FULL_RECT)
	theme = Look.theme()
	mouse_filter = MOUSE_FILTER_IGNORE


func _draw() -> void:
	if world == null:
		return
	var font := get_theme_default_font()
	var ppm := rig.ppm()
	var mid := size / 2
	var taken: Array[Rect2] = []
	var order := range(world.towns.size())
	order.sort_custom(func(a: int, b: int) -> bool: return world.towns[a].rank > world.towns[b].rank)
	for k: int in order:
		var t: Dictionary = world.towns[k]
		if t.rank == 0 and ppm < 0.03:
			continue
		var s: int = [12, 14, 18][t.rank]
		var at: Vector2 = (t.at - rig.position) * ppm + mid
		if ppm > 0.35:
			at.y -= t.r * ppm # over the town, not in the way
		var w := font.get_string_size(t.name, HORIZONTAL_ALIGNMENT_LEFT, -1, s)
		var box := Rect2(at - w / 2 - Vector2(12, 2), w + Vector2(20, 4))
		if not Rect2(Vector2.ZERO, size).intersects(box) or taken.any(func(o: Rect2) -> bool: return o.intersects(box)):
			continue
		taken.append(box)
		var mood: int = world.moods[k] if k < world.moods.size() else 0
		var base := at + Vector2(-w.x / 2, s * 0.35)
		draw_string_outline(font, base, t.name, HORIZONTAL_ALIGNMENT_LEFT, -1, s, 5, Color(0.05, 0.05, 0.05, 0.8))
		draw_string(font, base, t.name, HORIZONTAL_ALIGNMENT_LEFT, -1, s, Look.PAPER)
		if mood > 0:
			draw_circle(at + Vector2(-w.x / 2 - 8, 0), 4.5, Color(0.05, 0.05, 0.05, 0.8))
			draw_circle(at + Vector2(-w.x / 2 - 8, 0), 3.5, Look.MOODS[mood])
	if chosen.is_finite():
		var at := (chosen - rig.position) * ppm + mid
		draw_arc(at, 17, 0, TAU, 32, Color(0.05, 0.05, 0.05, 0.7), 5, true)
		draw_arc(at, 17, 0, TAU, 32, Color(1.0, 0.93, 0.6), 2.5, true)
	if world.lake != "" and ppm > 0.012 and ppm < 0.4:
		var at: Vector2 = (world.lake_at - rig.position) * ppm + mid
		draw_string(font, at - Vector2(70, 0), world.lake, HORIZONTAL_ALIGNMENT_CENTER, 140, 12, Color(0.75, 0.87, 0.93, 0.8))
	# how long a stretch on the screen is
	var m := 100.0 / ppm
	var step := pow(10, floorf(log(m) / log(10)))
	step *= 5 if m / step >= 5 else 2 if m / step >= 2 else 1
	var right := Vector2(size.x - 14, size.y - 64)
	draw_line(right, right - Vector2(step * ppm, 0), Look.FAINT, 2)
	var said := "%d km" % (step / 1000) if step >= 1000 else "%d m" % step
	draw_string(font, right - Vector2(120, 6), said, HORIZONTAL_ALIGNMENT_RIGHT, 120, 11, Look.FAINT)
