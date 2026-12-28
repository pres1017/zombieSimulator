class_name Backdrop
extends Control
## A crossroads in the county, behind a page: in the evening before anybody knows, or, where the page lies
## over the town itself, as it is now. It goes dark downward, where the page is read, and all of it once
## one reads on.

const DARK := Color("07080c")
## So wide the pictures are, m of ground from side to side.
const ACROSS := 84.4
## Where each county's crossing is, m (north up), and its picture.
const CROSSINGS := {
	"small": Vector2(9950.3, 12000.7),
	"navarro_east": Vector2(15871.7, 21839.7),
	"navarro": Vector2(41606.2, 33662.7),
}

## From where on it is dark enough to read on, as a share of the height.
var low := 0.52
## How far one has read on, 0 to 1.
var depth := 0.0:
	set(x):
		if x != depth:
			depth = x
			queue_redraw()
var _picture: Texture2D
var _was: Texture2D
var _new := 1.0


func _init() -> void:
	mouse_filter = MOUSE_FILTER_IGNORE
	set_anchors_preset(PRESET_FULL_RECT)
	resized.connect(queue_redraw)


## The evening it begins, in this county; "" for none.
func show_county(key: String) -> void:
	var path := "res://proto/crossings/%s.jpg" % key
	var p: Texture2D = load(path) if key != "" and ResourceLoader.exists(path) else null
	if p == _picture:
		return
	_was = _picture
	_picture = p
	_new = 0.0 if _was != null and p != null else 1.0
	queue_redraw()


func _process(dt: float) -> void:
	if _new < 1.0:
		_new = minf(_new + dt * 2.5, 1.0)
		queue_redraw()


## The square the picture fills: the crossing is in the middle of it.
static func square(of: Vector2) -> Rect2:
	var wide := maxf(of.x, of.y * 0.62)
	return Rect2(Vector2(of.x / 2 - wide / 2, minf(0.0, of.y * 0.42 - wide / 2)), Vector2.ONE * wide)


func _draw() -> void:
	var r := square(size)
	if _was != null and _new < 1.0:
		draw_texture_rect(_was, r, false)
	if _picture != null:
		draw_texture_rect(_picture, r, false, Color(1, 1, 1, _new))
	var at := [0.0, low * 0.3, low * 0.62, low, 1.0]
	var dark := [0.55, 0.05, 0.12, 0.95, 1.0]
	for k in 4:
		var a := Color(DARK, lerpf(dark[k], 1.0, depth * 0.94))
		var b := Color(DARK, lerpf(dark[k + 1], 1.0, depth * 0.94))
		var y: float = at[k] * size.y
		var z: float = at[k + 1] * size.y
		draw_polygon([Vector2(0, y), Vector2(size.x, y), Vector2(size.x, z), Vector2(0, z)], [a, a, b, b])
