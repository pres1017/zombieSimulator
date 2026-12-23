class_name World
extends Node2D
## The county as it is drawn. One unit is a meter, north is up. What stands still is made once, in
## squares; all that moves is one buffer, written by the engine's side each frame (SimHost.draw).

## Seen between nothing and this many pixels to the meter: no buildings.
const BUILDINGS_FROM := 0.045

var sim: SimHost
var size := Vector2.ONE
var towns: Array = []
var lake := ""
var lake_at := Vector2.ZERO
var moods := PackedByteArray()

var _materials: Array[ShaderMaterial] = []
var _still := Node2D.new()
var _houses := Node2D.new()
var _movers := MultiMeshInstance2D.new()
var _states: ImageTexture
var _state_rows := 0


static func _material(shader: String) -> ShaderMaterial:
	var m := ShaderMaterial.new()
	m.shader = load("res://shaders/%s.gdshader" % shader)
	return m


func _init(host: SimHost) -> void:
	sim = host


func _ready() -> void:
	var c := sim.county()
	size = c.size
	towns = c.towns
	lake = c.lake
	lake_at = c.lake_at
	add_child(_still)

	var ground := ColorRect.new()
	ground.size = size
	ground.position = Vector2(0, -size.y)
	ground.mouse_filter = Control.MOUSE_FILTER_IGNORE
	var gm := _material("ground")
	gm.set_shader_parameter("size", size)
	var water := Image.create_from_data(c.water_size.x, c.water_size.y, false, Image.FORMAT_L8, sim.water())
	gm.set_shader_parameter("water", ImageTexture.create_from_image(water))
	ground.material = gm
	_still.add_child(ground)

	var road := _material("road")
	_tiles(sim.road_tiles(false), road, _still)
	_tiles(sim.road_tiles(true), road, _still)

	var house := _material("building")
	_state_rows = maxi(1, ceili(c.buildings / 256.0))
	var none := Image.create_empty(256, _state_rows, false, Image.FORMAT_RGBA8)
	_states = ImageTexture.create_from_image(none)
	house.set_shader_parameter("states", _states)
	add_child(_houses)
	_tiles(sim.building_tiles(), house, _houses)

	var mm := MultiMesh.new()
	mm.use_colors = true
	mm.use_custom_data = true
	mm.mesh = QuadMesh.new()
	mm.custom_aabb = AABB(Vector3(-size.x, -2 * size.y, -1), Vector3(3 * size.x, 3 * size.y, 2))
	_movers.multimesh = mm
	var figure := _material("figure")
	_movers.material = figure
	add_child(_movers)
	_materials = [gm, road, house, figure]


func _tiles(all: Array, material: ShaderMaterial, to: Node2D) -> void:
	var quad := QuadMesh.new()
	for mm: MultiMesh in all:
		mm.mesh = quad
		var n := MultiMeshInstance2D.new()
		n.multimesh = mm
		n.material = material
		to.add_child(n)


## After a new snapshot was taken.
func renew() -> void:
	var img := Image.create_from_data(256, _state_rows, false, Image.FORMAT_RGBA8,
			sim.building_states(256 * _state_rows))
	_states.update(img)
	moods = sim.towns()


func show_view(view: Rect2, ppm: float, share: float) -> void:
	_houses.visible = ppm >= BUILDINGS_FROM
	for m in _materials:
		m.set_shader_parameter("ppm", ppm)
	sim.draw(view, ppm, share, _movers.multimesh)


## By the clock: dark from about 20:30 to 6:00.
func set_hour(h: float) -> void:
	var night := smoothstep(19.3, 21.0, h) + 1.0 - smoothstep(5.2, 6.8, h)
	var dusk := maxf(1.0 - absf(h - 19.6) / 1.2, 1.0 - absf(h - 6.4) / 1.2)
	for m in _materials:
		m.set_shader_parameter("night", clampf(night, 0.0, 1.0))
		m.set_shader_parameter("dusk", clampf(dusk, 0.0, 1.0))
