class_name TownNames
extends Names
## Names of towns from far away, and over whoever was chosen a small mark that can be seen from
## anywhere. From close by there are no names: there one looks at the place itself.

const CHROME := Color(0.055, 0.065, 0.075, 0.86)

## Of the chosen: x, how high, z, the building they are in (or less than 0).
var mark := Vector4(NAN, 0, 0, 0)
## The picture they are drawn with (less than 0 if as a dot or not at all) and their size; and how much
## larger than life figures are drawn.
var portrait := Vector2(-1, 1)
var larger := 1.0
## A picture of the figures' sheet: 48 by 64 pixels, 30 to the meter, the feet 14 from below.
const CELL := Vector2i(48, 64)
const TO_METER := 30.0
const FEET := 14.0
var _parts: Image
var _heads := {}
## From their feet to the top of their head as drawn now, pixels; it follows softly, steps do not shake it.
var _head := Vector2.INF


func _draw() -> void:
	var r := rig as TownRig
	var font: Font = load(TownHud.BOLD)
	var ppm := r.ppm()
	var mid := size / 2
	var taken: Array[Rect2] = []
	var fade := 1.0 - smoothstep(0.35, 0.8, ppm)
	if fade > 0.0:
		var order := range(world.towns.size())
		order.sort_custom(func(a: int, b: int) -> bool: return world.towns[a].rank > world.towns[b].rank)
		for k: int in order:
			var t: Dictionary = world.towns[k]
			if t.rank == 0 and ppm < 0.03:
				continue
			var s: int = [15, 19, 26][t.rank]
			var at := r.on_screen(t.at) + mid
			at.y -= minf(t.r * ppm * 0.5, 60.0) + 10.0
			var w := font.get_string_size(t.name, HORIZONTAL_ALIGNMENT_LEFT, -1, s)
			var box := Rect2(at - w / 2 - Vector2(12, 2), w + Vector2(20, 4))
			if not Rect2(Vector2.ZERO, size).intersects(box) or taken.any(func(o: Rect2) -> bool: return o.intersects(box)):
				continue
			taken.append(box)
			var mood: int = world.moods[k] if k < world.moods.size() else 0
			var base := at + Vector2(-w.x / 2, s * 0.35)
			draw_string_outline(font, base, t.name, HORIZONTAL_ALIGNMENT_LEFT, -1, s, 6, Color(0.05, 0.05, 0.05, 0.8 * fade))
			draw_string(font, base, t.name, HORIZONTAL_ALIGNMENT_LEFT, -1, s, Color(Look.PAPER, fade))
			if mood > 0:
				draw_circle(at + Vector2(-w.x / 2 - 9, 1), 4.5, Color(0.05, 0.05, 0.05, 0.8 * fade))
				draw_circle(at + Vector2(-w.x / 2 - 9, 1), 3.2, Color(Look.MOODS[mood], fade))
	if world.lake != "" and ppm > 0.012 and ppm < 0.2:
		var at := r.on_screen(world.lake_at) + mid
		draw_string(font, at - Vector2(90, 0), world.lake, HORIZONTAL_ALIGNMENT_CENTER, 180, 15, Color(0.75, 0.87, 0.93, 0.8))
	if is_finite(mark.x):
		_diamond(_top(r) + mid, mark.w != -1.0)


## The top of whoever is chosen, from the middle of the screen: of their head if they are drawn as a figure.
func _top(r: TownRig) -> Vector2:
	var place := Vector2(mark.x, mark.z)
	if portrait.x < 0.0:
		_head = Vector2.INF
		return r.on_screen(place, mark.y)
	var to := _crown(int(portrait.x)) * portrait.y * larger * r.ppm()
	var near := _head.is_finite() and _head.distance_to(to) < 60.0
	_head = _head.lerp(to, 1.0 - exp(-get_process_delta_time() * 10.0)) if near else to
	return r.on_screen(place, maxf(mark.y - 1.8, 0.0)) + _head


## Where the top of the head is in a picture, m from the feet, down the screen.
func _crown(cell: int) -> Vector2:
	if not _heads.has(cell):
		if _parts == null:
			_parts = (load("res://proto/figures_parts.png") as Texture2D).get_image()
			if _parts.is_compressed():
				_parts.decompress()
		var from := Vector2i(cell % 32, cell / 32) * CELL
		var top := -1
		var sum := Vector2.ZERO # (of the hair, in its uppermost rows)
		for y in CELL.y:
			for x in CELL.x:
				if (top < 0 or y < top + 6) and _parts.get_pixel(from.x + x, from.y + y).g > 0.5:
					top = y if top < 0 else top
					sum += Vector2(x + 0.5, 1.0)
		_heads[cell] = Vector2(sum.x / sum.y - CELL.x / 2.0, top - (CELL.y - FEET)) / TO_METER if top >= 0 else Vector2(0, -1.7)
	return _heads[cell]


## Open where they are to be seen, filled where they are indoors; at the edge if out of sight.
func _diamond(at: Vector2, inside: bool) -> void:
	var room := Rect2(Vector2(18, 70), size - Vector2(36, 150))
	var there := at - Vector2(0, 13)
	var p := there.clamp(room.position, room.end)
	var s := 8.0 if p == there else 6.0
	var c := PackedVector2Array([p + Vector2(0, -s), p + Vector2(s, 0), p + Vector2(0, s), p + Vector2(-s, 0), p + Vector2(0, -s)])
	draw_polyline(c, Color(0.05, 0.05, 0.06, 0.85), 6.0, true)
	if inside:
		draw_colored_polygon(c.slice(0, 4), Color(1.0, 0.96, 0.84, 0.9))
	draw_polyline(c, Color(1.0, 0.96, 0.84), 2.0, true)
