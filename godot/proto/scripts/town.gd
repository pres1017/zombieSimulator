class_name Town
extends World
## The county as a place (Phase 3F). A small picture is drawn in three dimensions, looked at from
## afar without perspective, and shown large with hard pixels. What stands still comes in squares
## made by the engine's side when the camera comes near; all that moves is a few buffers a frame.

## A pixel of the picture on the screen, by quality: low, medium, high. (On the Pixel 7a 4, 3 and 2
## of its own; on a desktop screen 3, 2 and 1.)
const COARSE: Array[float] = [1.6, 1.2, 0.8]
## The close-range experiment: four treatments of the same picture (docs/phase-3f-close-look.md).
## A as it was, B larger pixels close by, C refined shapes, stuffs and light, D both.
const TREATMENTS: Array[String] = ["A", "B", "C", "D"]
## Larger pixels begin at so many pixels to the meter, and are so many times larger at the closest.
const LARGER_FROM := 13.0
const LARGER_AT_LAST := 1.9
## From this many pixels to the meter there are squares, and from this many the finer ones.
const FAR_FROM := 0.17
const NEAR_FROM := 1.0
const KEEP_NEAR := 64
const KEEP_FAR := 36
const LAMPS := 384

var rig: TownRig
var quality := 1
## Which of TREATMENTS is shown: D, since Preston chose it (25 December 2026). The others stay for now,
## to be compared with.
const CHOSEN := 3
static var treatment := CHOSEN
## D once more, to be compared with: close by, its pixels an eighth smaller (they are 5 or 6 of the phone's
## there, and a whole step fewer would be a fifth). Off unless asked for.
const SMALLER := 0.875
static var smaller := false
var _coarse := 0
## Seconds of play, for steps and shuffling.
var time := 0.0
## Seconds that a tick is on the screen.
var lasts := 1.0
var hour := 12.0
## Tools for judging the look hold the light at an hour. Never in play.
var held := -1.0
## People, undead, bodies, cars, lights, left out: as last drawn.
var counts := PackedInt32Array()
## Only the land and what is built on it: nobody, and nothing they left.
var empty := false
## Where the time of the last frame went (us): squares, the open floor, who and what is in view, marks.
var spent := PackedInt32Array([0, 0, 0, 0])
## What was drawn for the first time in the last frame: a graphics card's driver may only then make ready for it.
var firsts := PackedStringArray()
var _known := {}
var _warming: Array[Node] = []
var _first_shown := -1
var _warm_from := 0
## What has been made ready is kept, or the next run to be opened would have to begin again.
static var _made_ready: Array[Resource] = []
var shadows := true

var _view := SubViewport.new()
var _cam := Camera3D.new()
var _screen := TextureRect.new()
var _layer := CanvasLayer.new()
var _root := Node3D.new()
var _lamps := SubViewport.new()
var _lamp_mm: MultiMesh
var _figures: MultiMesh
## The figures of art/people_pack.py, as rust proto/folk.rs numbers them.
const PEOPLE: Array[String] = ["man_a", "man_b", "man_c", "woman_a", "woman_b", "woman_c", "boy", "girl"]
var _bodies: Array[MultiMesh] = []
var _cars: Array[MultiMesh] = []
## What was left on the ground: lying flat, grown wild, smoke and flames, and things by number.
var _decals: MultiMesh
var _weeds: MultiMesh
var _contacts: MultiMesh
var _puffs: MultiMesh
var _things: Array[MultiMesh] = []
## Decals, weeds, puffs, things, left out, still to be made ready: as last drawn.
var marked := PackedInt32Array()
## Each vehicle with all it has, and as from far away.
var _fine_cars: Array[ArrayMesh] = []
var _plain_cars: Array[ArrayMesh] = []
## By what it is: ground, solid, plant, figure, car, earth, network; and the shadows.
var _mats := {}
## Materials that are drawn for the first time only when they are needed: none, or everything stands still then.
var cold := []
var _far := {}
var _near := {}
var _finer := false
var _plain := false
var _network: MeshInstance3D
var _behind: MultiMeshInstance3D
## The light about those the player wants to make out, also through walls.
var _glows: MultiMesh
var glowing := 0
static var made_out: Array = []
## Whoever is followed, and how far what stands before them is opened.
var watched := Vector2.INF
## The building whose roof is off (-1: none), the floor that is seen, how many it has.
var opened := -1
var floor_ := 0
var floors := 1
var _wants := Vector2i(-1, 0)
var _again := false
var _inner := MeshInstance3D.new()
## How far the roof is off, 0 to 1.
var _off := 0.0
var _cut := 0.0
var _half := 0.0
## How much larger than life figures are drawn.
var larger := 1.0
## How far what stands before whoever is followed is thinned out, 0 to 1, and how far it should be.
var _open := 0.0
var _to_open := 0.0
var _peep := Vector2.ZERO
## Seen against the street they hang over, and fainter from farther away: or they look like its lines.
var _wire := StandardMaterial3D.new()
var _night := 0.0
var _was_lit := false
var _fall := Vector2(0.6, 0.4)
var _sun_up := 1.0


static func _array(path: String) -> Texture2DArray:
	var img := (load(path) as Texture2D).get_image()
	if img.is_compressed():
		img.decompress()
	img.convert(Image.FORMAT_RGBA8)
	var all: Array[Image] = []
	var side := img.get_width()
	for y in range(0, img.get_height(), side):
		var one := img.get_region(Rect2i(0, y, side, side))
		one.generate_mipmaps()
		all.append(one)
	var t := Texture2DArray.new()
	t.create_from_images(all)
	return t


static func _picture(path: String, plain := false) -> ImageTexture:
	var img := (load(path) as Texture2D).get_image()
	if img.is_compressed():
		img.decompress()
	img.generate_mipmaps()
	if plain: # (which is all or nothing in each color, and needs half the memory)
		img.convert(Image.FORMAT_RGBA4444)
	return ImageTexture.create_from_image(img)


func _mat(name_: String, shader := "") -> ShaderMaterial:
	var m := ShaderMaterial.new()
	m.shader = load("res://proto/shaders/%s.gdshader" % (shader if shader != "" else name_))
	_mats[name_] = m
	return m


func _all(name_: String, value: Variant) -> void:
	for m: ShaderMaterial in _mats.values():
		m.set_shader_parameter(name_, value)


## What everything is made of: as Phase 5 has it, or as before.
func skin() -> void:
	sim.stage_era(horror)
	for n: String in ["surfaces", "openings", "glass"]:
		_all(n, _array("res://proto/%s%s.png" % [n, "_era" if horror else ""]))


func _ready() -> void:
	sim.stage_up(refined())
	var c := sim.county()
	size = c.size
	towns = c.towns
	lake = c.lake
	lake_at = c.lake_at
	_layer.layer = 0
	add_child(_layer)
	_screen.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_screen.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	_screen.stretch_mode = TextureRect.STRETCH_SCALE
	_screen.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	var sm := ShaderMaterial.new()
	sm.shader = load("res://proto/shaders/screen.gdshader")
	_screen.material = sm
	_layer.add_child(_screen)

	_view.own_world_3d = true
	_view.msaa_3d = Viewport.MSAA_DISABLED
	_view.positional_shadow_atlas_size = 0
	_view.render_target_update_mode = SubViewport.UPDATE_DISABLED
	add_child(_view)
	_view.add_child(_root)
	_cam.projection = Camera3D.PROJECTION_ORTHOGONAL
	var env := Environment.new()
	env.background_mode = Environment.BG_COLOR
	env.background_color = Color(0.03, 0.04, 0.05)
	_cam.environment = env
	_view.add_child(_cam)
	_screen.texture = _view.get_texture()

	# the lamps, from above
	_lamps.size = Vector2i(LAMPS, LAMPS)
	_lamps.disable_3d = true
	_lamps.render_target_update_mode = SubViewport.UPDATE_DISABLED
	add_child(_lamps)
	var dark := ColorRect.new()
	dark.color = Color.BLACK
	dark.position = Vector2(-1e6, -1e6)
	dark.size = Vector2(2e6, 2e6)
	_lamps.add_child(dark)
	_lamp_mm = MultiMesh.new()
	_lamp_mm.use_colors = true
	_lamp_mm.mesh = QuadMesh.new()
	_lamp_mm.custom_aabb = AABB(Vector3(-1e6, -1e6, -1), Vector3(2e6, 2e6, 2))
	var li := MultiMeshInstance2D.new()
	li.multimesh = _lamp_mm
	var lm := _mat("lamp")
	li.material = lm
	_lamps.add_child(li)

	var earth := _mat("earth")
	var cover := sim.stage_cover()
	earth.set_shader_parameter("cover", ImageTexture.create_from_image(
			Image.create_from_data(cover.size.x, cover.size.y, false, Image.FORMAT_L8, cover.bytes)))
	earth.set_shader_parameter("size", size)
	var solid := _mat("solid")
	var car := _mat("car", "solid")
	car.set_shader_parameter("vehicles", true)
	_state_rows = maxi(1, ceili(c.buildings / 256.0))
	_states = ImageTexture.create_from_image(Image.create_empty(256, _state_rows, false, Image.FORMAT_RGBA8))
	var fine := "_fine" if refined() else ""
	var plants := _picture("res://proto/plants%s.png" % fine)
	var shades := _picture("res://proto/figures_shade%s.png" % fine)
	_mat("plant").set_shader_parameter("pic", plants)
	var figure := _mat("figure")
	figure.set_shader_parameter("shades", shades)
	figure.set_shader_parameter("parts", _picture("res://proto/figures_parts%s.png" % fine, true))
	var colors := sim.stage_palette()
	var pal := Image.create_empty(colors.size(), 1, false, Image.FORMAT_RGB8)
	for k in colors.size():
		pal.set_pixel(k, 0, colors[k])
	figure.set_shader_parameter("palette", ImageTexture.create_from_image(pal))
	var rooms := _mat("rooms", "solid")
	rooms.set_shader_parameter("rooms", true)
	_inner.material_override = rooms
	_inner.visible = false
	_root.add_child(_inner)
	_mat("network")
	_mat("mark").set_shader_parameter("marks", _array("res://proto/marks.png"))
	_mat("puff")
	_mat("shadow")
	_mat("plant_shadow", "sprite_shadow").set_shader_parameter("pic", plants)
	var fs := _mat("figure_shadow", "sprite_shadow")
	fs.set_shader_parameter("pic", shades)
	fs.set_shader_parameter("figures", true)
	var behind := _mat("behind")
	for n: String in ["shades", "parts", "palette"]:
		behind.set_shader_parameter(n, figure.get_shader_parameter(n))
	_mat("contact")
	_mat("contacts", "contact").set_shader_parameter("rounds", true)
	_all("refined", 1.0 if refined() else 0.0)
	for n: String in ["plant", "plant_shadow"]:
		_mats[n].set_shader_parameter("rows", 8.0 if refined() else 5.0)
	skin()
	_all("states", _states)
	_all("lamps", _lamps.get_texture())

	var plane := PlaneMesh.new()
	plane.size = size * 3.0
	var ground := MeshInstance3D.new()
	ground.mesh = plane
	ground.material_override = earth
	ground.position = Vector3(size.x / 2, 0, -size.y / 2)
	_root.add_child(ground)
	var dome := CylinderMesh.new()
	dome.top_radius = SKY
	dome.bottom_radius = dome.top_radius
	dome.height = SKY_HIGH * 2
	dome.radial_segments = 24
	dome.rings = 1
	dome.cap_bottom = false
	_sky.mesh = dome
	_sky.material_override = _mat("sky")
	_sky.custom_aabb = AABB(Vector3(-1e5, -1e5, -1e5), Vector3(2e5, 2e5, 2e5))
	_sky.visible = false
	_root.add_child(_sky)
	_wire.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	_wire.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	_network = MeshInstance3D.new()
	_network.mesh = sim.stage_roads()
	_network.material_override = _mats.network
	_root.add_child(_network)

	_figures = _movers_of(_upright(), _mats.figure, _mats.figure_shadow)
	# from close by, people are bodies (Phase 5)
	var person := _mat("person")
	var hidden := _mat("person_behind")
	_mat("person_shadow")
	var moves := ImageTexture.create_from_image(load("res://proto/people/poses.res") as Image)
	var worn := _picture("res://proto/people.png")
	for m: ShaderMaterial in [person, hidden, _mats.person_shadow]:
		m.set_shader_parameter("poses", moves)
		m.set_shader_parameter("cloth", worn)
		m.set_shader_parameter("palette", figure.get_shader_parameter("palette"))
	hidden.render_priority = -1
	for n: String in PEOPLE:
		var body: Mesh = load("res://proto/people/%s.res" % n)
		_bodies.append(_movers_of(body, person, _mats.person_shadow))
		var h := MultiMeshInstance3D.new()
		h.multimesh = _bodies[-1]
		h.material_override = hidden
		_root.add_child(h)
	# whoever stands behind something shows through it faintly: after all that stands, before all that moves
	_behind = MultiMeshInstance3D.new()
	_behind.multimesh = _figures
	_behind.material_override = behind
	_root.add_child(_behind)
	_mat("glow").set_shader_parameter("shades", shades)
	_glows = _movers_of(_upright(), _mats.glow, null)
	_mat("glow_behind").set_shader_parameter("shades", shades)
	var through := MultiMeshInstance3D.new()
	through.multimesh = _glows
	through.material_override = _mats.glow_behind
	_root.add_child(through)
	for n: String in ["glow", "glow_behind"]:
		_mats[n].render_priority = 2
	for n: String in ["earth", "solid", "rooms", "plant", "network", "sky"]:
		_mats[n].render_priority = -2
	behind.render_priority = -1
	_plain_cars = sim.stage_vehicles(false)
	_fine_cars = sim.stage_vehicles(true)
	for m in _fine_cars:
		_cars.append(_movers_of(m, car, _mats.shadow))
	for m in sim.stage_things():
		_things.append(_movers_of(m, car, _mats.shadow))
	var flat := PlaneMesh.new()
	flat.size = Vector2.ONE
	_decals = _movers_of(flat, _mats.mark, null)
	_mats.mark.render_priority = -1
	_contacts = _movers_of(flat, _mats.contacts, null)
	for n: String in ["contact", "contacts"]:
		_mats[n].render_priority = -1
	_weeds = _movers_of(_upright(), _mats.plant, _mats.plant_shadow)
	_puffs = _movers_of(_upright(), _mats.puff, null)
	_mats.puff.render_priority = 1
	_warm_up()


## A graphics card's driver makes a shader ready when something is first drawn with it, and all stands still
## until then: at the first fight seen from close by, for up to a second. So a speck of everything is drawn
## once a run is open, one thing in each picture: all in one would hold up the first by a minute on a slow device.
func _warm_up() -> void:
	var speck := Transform3D(Basis.from_scale(Vector3.ONE * 1e-4), Vector3.ZERO)
	var everywhere := AABB(Vector3(-size.x, -10, -2 * size.y), Vector3(3 * size.x, 100, 3 * size.y))
	var body := _fine_cars[0]
	var many := func(mesh: Mesh, of: Array) -> void:
		var mm := MultiMesh.new()
		mm.transform_format = MultiMesh.TRANSFORM_3D
		mm.use_colors = true
		mm.use_custom_data = true
		mm.mesh = mesh
		mm.custom_aabb = everywhere
		mm.instance_count = 1
		mm.set_instance_transform(0, speck)
		for m: String in of:
			var n := MultiMeshInstance3D.new()
			n.multimesh = mm
			n.material_override = _mats[m]
			_warming.append(n)
			_root.add_child(n)
	many.call(_upright(), ["figure", "figure_shadow", "behind", "glow", "glow_behind", "plant", "plant_shadow", "puff"])
	many.call(PlaneMesh.new(), ["mark", "contacts"])
	many.call(body, ["car", "shadow"])
	many.call(load("res://proto/people/man_a.res"), ["person", "person_behind", "person_shadow"])
	for m: Material in [_mats.solid, _mats.rooms, _mats.shadow, _mats.contact, _wire]:
		var n := MeshInstance3D.new()
		n.mesh = body
		n.material_override = m
		n.transform = speck
		n.custom_aabb = AABB(everywhere.position * 1e4, everywhere.size * 1e4)
		_warming.append(n)
		_root.add_child(n)
	var mm := MultiMesh.new()
	mm.use_colors = true
	mm.mesh = _lamp_mm.mesh
	mm.instance_count = 1
	mm.set_instance_transform_2d(0, Transform2D(0.0, Vector2.ONE * 1e-4, 0.0, Vector2.ZERO))
	mm.custom_aabb = _lamp_mm.custom_aabb
	var lamp := MultiMeshInstance2D.new()
	lamp.multimesh = mm
	lamp.material = _mats.lamp
	_warming.append(lamp)
	_lamps.add_child(lamp)
	var drawn := _warming.map(func(n: Node) -> Material:
		return n.material if n is CanvasItem else n.material_override)
	for n: Node in _warming:
		n.visible = false
	# (the ground and the roads are drawn from the start)
	cold = _mats.keys().filter(func(m: String) -> bool: return m not in ["earth", "network", "sky"] and _mats[m] not in drawn)
	if not _made_ready.is_empty():
		_warming.map(func(n: Node) -> void: n.queue_free())
		_warming.clear()
		set_process(false)


func is_warm() -> bool:
	return _warming.is_empty()


## The next speck, in place of the last one. The first comes after the first picture of the run.
func _process(_dt: float) -> void:
	if _first_shown < 0 or Engine.get_process_frames() <= _first_shown:
		return
	if not _warming.is_empty() and _warming[0].visible:
		_warming.pop_front().queue_free()
	if _warming.is_empty():
		print("ZOMSIM warm after ", Time.get_ticks_msec() - _warm_from, " ms")
		_made_ready.assign(_mats.values().map(func(m: ShaderMaterial) -> Shader: return m.shader))
		_made_ready.append(_wire)
		set_process(false)
		return
	_warming[0].visible = true
	if _warming[0] is CanvasItem: # (the lamps, drawn once by day too)
		_lamps.render_target_update_mode = SubViewport.UPDATE_ONCE
	_view.render_target_update_mode = SubViewport.UPDATE_ONCE


static func _upright() -> QuadMesh:
	return QuadMesh.new()


func _note_firsts() -> void:
	firsts.clear()
	var all := {figures = _figures, marks = _decals, weeds = _weeds, contacts = _contacts, puffs = _puffs, lamps = _lamp_mm}
	for n: String in all:
		if not _known.has(n) and all[n].visible_instance_count > 0:
			_known[n] = true
			firsts.append(n)


func _movers_of(mesh: Mesh, material: Material, shadow: Material) -> MultiMesh:
	var mm := MultiMesh.new()
	mm.transform_format = MultiMesh.TRANSFORM_3D
	mm.use_colors = true
	mm.use_custom_data = true
	mm.mesh = mesh
	mm.custom_aabb = AABB(Vector3(-size.x, -10, -2 * size.y), Vector3(3 * size.x, 100, 3 * size.y))
	for m: Material in [material, shadow]:
		if m == null:
			continue
		var n := MultiMeshInstance3D.new()
		n.multimesh = mm
		n.material_override = m
		_root.add_child(n)
		if m == shadow:
			n.add_to_group("shadow")
	return mm


# --- squares ------------------------------------------------------------------

func _wanted(near: bool, margin: float) -> Array[Vector2i]:
	var side := sim.stage_square(near)
	var s := get_viewport_rect().size / 2 * margin
	# the ground in view is a rectangle turned: go over it row by row
	var out: Array[Vector2i] = []
	var r := Rect2(rig.position, Vector2.ZERO)
	for c: Vector2 in [s, -s, Vector2(s.x, -s.y), Vector2(-s.x, s.y)]:
		r = r.expand(rig.position + rig.ground(c))
	var half := side * 0.72
	for j in range(floori(-r.end.y / side), floori(-r.position.y / side) + 1):
		for i in range(floori(r.position.x / side), floori(r.end.x / side) + 1):
			var mid := Vector2((i + 0.5) * side, -(j + 0.5) * side)
			if mid.x < -half or mid.y > half or mid.x > size.x + half or mid.y < -size.y - half:
				continue
			var d := mid - rig.position
			var k := rig.zoom.x
			if rig.bend() > 0.0:
				# (what is in view is no rectangle: from the eye on it widens)
				var a := d.dot(rig.away())
				var eye := rig.eye_away() * cos(rig.pitch())
				if a + eye > -half and a < TownRig.FARTHEST + half and absf(d.dot(rig.right())) < maxf(a + eye, 0.0) * rig.bend() * s.x * 1.12 + half:
					out.append(Vector2i(i, j))
				continue
			if absf(d.dot(rig.right())) * k < s.x + half * k and absf(d.dot(rig.away())) * k * sin(rig.pitch()) < s.y + half * k:
				out.append(Vector2i(i, j))
	out.sort_custom(func(a: Vector2i, b: Vector2i) -> bool:
		return (Vector2((a.x + 0.5) * side, -(a.y + 0.5) * side) - rig.position).length_squared() \
				< (Vector2((b.x + 0.5) * side, -(b.y + 0.5) * side) - rig.position).length_squared())
	return out


func _put(d: Dictionary) -> void:
	var node := Node3D.new()
	node.position = d.at
	var side := sim.stage_square(d.near)
	var add := func(mesh: Mesh, material: Material, shadow: bool) -> void:
		if mesh == null:
			return
		var n := MeshInstance3D.new()
		n.mesh = mesh
		n.material_override = material
		if shadow:
			n.add_to_group("shadow")
			n.extra_cull_margin = 40.0
		node.add_child(n)
	add.call(d.ground, _mats.solid, false)
	add.call(d.solid, _mats.solid, false)
	add.call(d.solid, _mats.shadow, true)
	add.call(d.dark, _mats.contact, false)
	if d.wires != null:
		var n := MeshInstance3D.new()
		n.mesh = d.wires
		n.material_override = _wire
		n.add_to_group("wire")
		node.add_child(n)
	if d.plants != null:
		var mm: MultiMesh = d.plants
		mm.mesh = _upright()
		mm.custom_aabb = AABB(Vector3(-20, 0, -side - 20), Vector3(side + 40, 30, side + 40))
		for m: Material in [_mats.plant, _mats.plant_shadow]:
			var n := MultiMeshInstance3D.new()
			n.multimesh = mm
			n.material_override = m
			if m == _mats.plant_shadow:
				n.add_to_group("shadow")
			node.add_child(n)
	_root.add_child(node)
	(_near if d.near else _far)[Vector2i(d.i, d.j)] = node


## Whether all that is in view is there.
func settled() -> bool:
	var z := rig.zoom.x
	# (marks are made ready a few at a time, also while all stands still)
	if marked.size() > 5 and marked[5] > 0:
		return false
	if _open != _to_open:
		return false
	if z < FAR_FROM:
		return true
	var near := z >= NEAR_FROM
	return _wanted(near, 1.0).all(func(k: Vector2i) -> bool: return (_near if near else _far).has(k))


## Take the roof off a building down to a floor, or put it back on (-1).
func open(b: int, floor_wanted := 0) -> void:
	_wants = Vector2i(b, floor_wanted if b >= 0 else 0)


## Everybody was let go of (another scene, or the run again): the open building is asked for anew, also
## if it is the same one.
func reopen() -> void:
	_again = true


## Takes over what it is in the middle of from another look of the same moment.
func go_on(was: Town) -> void:
	_open = was._open
	_to_open = was._to_open
	_peep = was._peep


func is_opening() -> bool:
	return _wants != Vector2i(opened, floor_) or opened >= 0 and _off < 1.0


## One building at a time: the roof goes on again before another one comes off.
func _rooms(yaw: float) -> void:
	var d := get_process_delta_time()
	if _wants.x != opened:
		_off = move_toward(_off, 0.0, d * 5.0)
		if _off == 0.0:
			opened = _wants.x
			floor_ = _wants.y
			sim.stage_open(opened, floor_)
			_inner.visible = opened >= 0
			if opened < 0:
				_inner.mesh = null
	else:
		if _wants.y != floor_ or _again:
			floor_ = _wants.y
			sim.stage_open(opened, floor_)
		_off = move_toward(_off, 1.0 if opened >= 0 else 0.0, d * 2.5)
	_again = false
	if opened >= 0:
		var got := sim.stage_inside(yaw)
		if not got.is_empty():
			_inner.mesh = got.mesh
			_inner.position = got.at
			floors = got.floors
			floor_ = got.floor
			_wants.y = floor_
			_cut = got.cut
			_half = (got.size as Vector2).length() / 2.0
	_all("opened", Vector3(opened, _cut, smoothstep(0.0, 1.0, _off)))
	rig.within = smoothstep(0.0, 1.0, _off)


func _squares() -> void:
	var z := rig.zoom.x
	var lacking := PackedInt32Array()
	for near: bool in [false, true]:
		var have: Dictionary = _near if near else _far
		var from := NEAR_FROM if near else FAR_FROM
		# (a closeness at which these are not shown wants none, but still lets go of those left over)
		var used := z >= from * 0.8 and (near or z <= NEAR_FROM * 1.6 or not _finer)
		var want: Array[Vector2i] = _wanted(near, 1.15) if used else ([] as Array[Vector2i])
		for k in want:
			if not have.has(k):
				lacking.append_array([k.x, k.y, 1 if near else 0])
		var most := KEEP_NEAR if near else KEEP_FAR
		if have.size() > maxi(most, want.size() + 8):
			var side := sim.stage_square(near)
			var far := func(k: Vector2i) -> float:
				return (Vector2((k.x + 0.5) * side, -(k.y + 0.5) * side) - rig.position).length_squared()
			var all: Array = have.keys()
			all.sort_custom(func(a: Vector2i, b: Vector2i) -> bool: return far.call(a) > far.call(b))
			for k: Vector2i in all.slice(0, have.size() - most):
				if k not in want:
					have[k].queue_free()
					have.erase(k)
					sim.stage_drop(k.x, k.y, near)
	sim.stage_want(lacking)
	# one or two a frame: each has to go to the graphics card
	for n in 2:
		var d := sim.stage_got()
		if d.is_empty():
			break
		_put(d)
	var finer := z >= NEAR_FROM and (_finer or _wanted(true, 1.0).all(func(k: Vector2i) -> bool: return _near.has(k)))
	_finer = finer
	for k: Vector2i in _near:
		_near[k].visible = finer
	for k: Vector2i in _far:
		_far[k].visible = not finer and z >= FAR_FROM
	_network.visible = z < FAR_FROM * 1.6 or (not finer and not settled())


# --- each frame ---------------------------------------------------------------

func renew() -> void:
	_states.update(Image.create_from_data(256, _state_rows, false, Image.FORMAT_RGBA8,
			sim.stage_states(256 * _state_rows)))
	moods = sim.towns()


static func pixelated() -> bool:
	return treatment & 1 != 0


static func refined() -> bool:
	return treatment & 2 != 0


## Pixels of the screen to one of the picture. Close by they grow in whole steps, and a step is taken
## back only some way after it was taken: resting near one, the picture does not change to and fro.
func _coarseness(k: float, z: float) -> float:
	var usual := maxi(1, roundi(COARSE[quality] * maxf(k, 1.6)))
	if horror:
		return maxi(1, roundi(PIXEL[quality] * maxf(k, 1.6)))
	if not pixelated():
		return usual
	var near := smoothstep(log(LARGER_FROM), log(TownRig.NEAREST), log(maxf(z, 0.001)))
	var want := usual * lerpf(1.0, LARGER_AT_LAST, near)
	if _coarse < usual or absf(want - _coarse) > 0.62:
		_coarse = maxi(usual, roundi(want))
	return _coarse * (SMALLER if smaller and _coarse > usual else 1.0)


func show_view(_view_: Rect2, _ppm: float, _share: float) -> void:
	if rig == null:
		return
	if _first_shown < 0:
		_first_shown = Engine.get_process_frames()
		_warm_from = Time.get_ticks_msec()
	var k := get_window().content_scale_factor
	var coarse := _coarseness(k, rig.zoom.x)
	var win := get_viewport_rect().size * k
	var px := Vector2i((win / coarse).ceil()) + Vector2i(2, 2)
	px += px % 2
	if _view.size != px:
		_view.size = px
	var z := rig.zoom.x
	var ppm := z * k / coarse
	var pitch := rig.pitch()
	var yaw := rig.yaw()
	var right := rig.right()
	var away := rig.away()
	# the camera goes by whole pixels of the small picture, and the large one makes up the rest:
	# or every edge would crawl
	var u := rig.position.dot(right) * ppm
	var v := rig.position.dot(away) * sin(pitch) * ppm
	var su := roundf(u)
	var sv := roundf(v)
	var mid := right * (su / ppm) + away * (sv / ppm / sin(pitch))
	var off := Vector2(su - u, v - sv) * coarse / k
	if pixelated() and z > LARGER_FROM and rig.follow.is_valid():
		off = Vector2.ZERO # (whoever is followed stands still, and the ground goes by whole pixels)
	_screen.size = Vector2(px * coarse) / k
	var g := rig.bend()
	if _screen.size.y * g < 0.0185: # (less than a degree: as good as none)
		g = 0.0
	if g > 0.0: # (with depth in it no picture can be moved by whole pixels)
		mid = rig.position
		off = Vector2.ZERO
	_screen.position = ((win / k - _screen.size) / 2 + off)
	(_screen.material as ShaderMaterial).set_shader_parameter("parts", 0.0 if is_equal_approx(coarse, roundf(coarse)) else coarse)
	var deep := px.y / ppm * 1.4 + 120.0
	_cam.size = px.y / ppm
	_cam.far = deep * 2.2
	_cam.near = 1.0
	_cam.rotation = Vector3(-pitch, yaw, 0)
	_cam.projection = Camera3D.PROJECTION_ORTHOGONAL if g <= 0.0 else Camera3D.PROJECTION_PERSPECTIVE
	if g > 0.0:
		deep = rig.eye_away()
		_cam.fov = rad_to_deg(2.0 * atan(_screen.size.y / 2 * g))
		_cam.near = maxf(0.5, deep * 0.12)
		_cam.far = deep + TownRig.FARTHEST + 160.0
	_cam.position = Vector3(mid.x, 0, mid.y) + _cam.basis.z * deep
	_airs(deep, g > 0.0)
	var t := PackedInt64Array([Time.get_ticks_usec()])
	_squares()
	t.append(Time.get_ticks_usec())
	_rooms(yaw)
	t.append(Time.get_ticks_usec())

	var r := rig.view().grow(26.0)
	sim.stage_make_out("undead" in made_out, "special" in made_out, "living" in made_out)
	counts = sim.stage_draw(r, Vector4(z, yaw, time, smoothstep(0.08, 0.62, _night)), hour, lasts, _figures, _lamp_mm, _cars, _contacts)
	glowing = sim.stage_glows(_glows)
	sim.stage_bodies(_bodies)
	t.append(Time.get_ticks_usec())
	marked = sim.stage_marks(_decals, _weeds, _puffs, _things)
	t.append(Time.get_ticks_usec())
	if empty:
		for m: MultiMesh in [_figures, _glows, _decals, _weeds, _contacts, _puffs] + _cars + _things + _bodies:
			m.visible_instance_count = 0
	for part in 4:
		spent[part] = t[part + 1] - t[part]
	_note_firsts()
	var plain := ppm < 5.0
	if plain != _plain:
		_plain = plain
		for n in _cars.size():
			_cars[n].mesh = (_plain_cars if plain else _fine_cars)[n]
	var stretch := 1.0 / maxf(cos(pitch), 0.2)
	_all("ppm", ppm)
	_all("chart", 1.0 - smoothstep(0.14, 0.34, z) if horror else 0.0)
	_all("pixel", 1.0 / ppm)
	_all("across", right)
	_all("stretch", stretch)
	_all("rise", sin(pitch))
	# (their feet on whole pixels: with large ones a walker would shimmer)
	_all("whole", 1.0 if pixelated() and z > LARGER_FROM else 0.0)
	# what stands before whoever is followed, or before an open building, is thinned out
	var about := watched
	var wide := clampf(110.0 / z, 3.2, 9.0)
	if opened >= 0 and _off > 0.0:
		about = Vector2(_inner.position.x, _inner.position.z)
		wide = _half * 1.25 + 2.0
	if about.is_finite():
		_peep = about
	_to_open = 1.0 if about.is_finite() and z > 5.0 else 0.0
	_open = move_toward(_open, _to_open, get_process_delta_time() * 3.0)
	_all("peep", Vector4(_peep.x, _peep.y, wide, _open))
	_behind.visible = z > 5.0
	_all("lift", 1.0 + (0.12 + 0.75 * _night) * (1.0 - rig.leant()))
	_all("time", time)
	_all("blink", 1.0 if fmod(time * 2.2, 1.0) < 0.5 else 0.0)
	# (small and far away people are drawn a little larger than they are, or they are lost)
	larger = clampf(1.0 + (18.0 - z) * 0.032, 1.03 if refined() else 1.12, 1.5)
	_all("larger", larger)
	var lit := _night > 0.02 and z > 0.12
	if lit:
		var s := Vector2(LAMPS, LAMPS) / r.size
		_lamps.canvas_transform = Transform2D(0, s, 0, -r.position * s)
		_lamps.render_target_update_mode = SubViewport.UPDATE_ONCE
		_all("lamps_rect", Vector4(r.position.x, r.position.y, 1.0 / r.size.x, 1.0 / r.size.y))
	else:
		_lamp_mm.visible_instance_count = 0
		if _was_lit: # (once more, without any: or the last night's lamps stay)
			_lamps.render_target_update_mode = SubViewport.UPDATE_ONCE
	_was_lit = lit
	get_tree().set_group("shadow", "visible", shadows and (_sun_up > 0.05 or refined()) and z > 0.5)
	_wire.albedo_color = Color(0.10, 0.10, 0.12, 0.55 * smoothstep(6.0, 16.0, z))
	get_tree().set_group("wire", "visible", z > 6.5)
	_view.render_target_update_mode = SubViewport.UPDATE_ONCE


## The hours of Phase 5: hour, the sun's color, the sky's, that of the air. A pale sun behind thin cloud, nights of
## indigo that streetlamps and windows stand out from.
const AIR: Array = [
	[0.0, Vector3(0.12, 0.12, 0.20), Vector3(0.285, 0.275, 0.415), Vector3(0.158, 0.134, 0.240)],
	[4.8, Vector3(0.12, 0.12, 0.20), Vector3(0.285, 0.275, 0.415), Vector3(0.158, 0.134, 0.240)],
	[6.2, Vector3(0.34, 0.21, 0.17), Vector3(0.34, 0.32, 0.41), Vector3(0.40, 0.33, 0.38)],
	[7.5, Vector3(0.50, 0.42, 0.31), Vector3(0.44, 0.45, 0.49), Vector3(0.60, 0.58, 0.56)],
	[10.0, Vector3(0.52, 0.49, 0.41), Vector3(0.47, 0.49, 0.50), Vector3(0.61, 0.63, 0.62)],
	[16.0, Vector3(0.54, 0.48, 0.36), Vector3(0.46, 0.47, 0.47), Vector3(0.62, 0.61, 0.56)],
	[18.8, Vector3(0.58, 0.36, 0.22), Vector3(0.40, 0.37, 0.43), Vector3(0.55, 0.42, 0.37)],
	[20.2, Vector3(0.24, 0.15, 0.17), Vector3(0.29, 0.25, 0.39), Vector3(0.27, 0.19, 0.30)],
	[21.3, Vector3(0.12, 0.12, 0.20), Vector3(0.285, 0.275, 0.415), Vector3(0.158, 0.134, 0.240)],
	[24.0, Vector3(0.12, 0.12, 0.20), Vector3(0.285, 0.275, 0.415), Vector3(0.158, 0.134, 0.240)]]
## Whether this is the look of Phase 5 (docs/phase-5a.md), or the one before it to compare with.
static var horror := true
## A pixel of its picture, as COARSE.
static var PIXEL: Array[float] = [1.9, 1.5, 1.15]
## The sizes to compare: what they are called, and PIXEL.
const PIXELS: Array = [["Fine", [1.45, 1.1, 1.0]], ["Medium", [1.9, 1.5, 1.15]], ["Coarse", [2.6, 2.1, 1.6]]]
## How wet what is paved is, 0 to 1. Seen only: nobody slips on it.
var wet := 0.0
## (a tool has said how wet it is)
var wet_held := false
## How the place one looks at fares, by its homes: 1 lived in, 0 all of them empty (sim-host `Scars::life`). Its light
## follows: warm where people live, gray and cold where nobody does.
var life := 1.0
## How overcast it is, how hard it rains and how thick the morning's fog is, 0 to 1. Seen only: the run knows its
## storms, and that is when it rains; cloud and fog are made up, the same for the same run and day.
var cloud := 0.0
var rain := 0.0
var fog := 0.0
## (before the first look about; and what a tool wants the sky to be)
var life_new := true
var sky_held: Array = []


static func _chance(seed_: int, n: int, what: int) -> float:
	return float(hash([seed_, n, what]) % 10007) / 10007.0


## The sky at a minute of a run, [cloud, rain, fog]; `fell`: minutes since a storm came, or less than 0.
static func sky(minute: float, fell: float, seed_: int) -> Array[float]:
	# (it changes twice a day; more days are clear than not)
	var at := minute / 720.0
	var n := floori(at)
	var over := lerpf(_chance(seed_, n, 1), _chance(seed_, n + 1, 1), smoothstep(0.0, 1.0, at - n))
	# (what is lost began on a fair day)
	over = smoothstep(0.45, 0.95, over) * 0.85 * smoothstep(1.0, 3.5, at)
	var pours := 0.0
	if fell >= 0.0:
		over = maxf(over, smoothstep(0.0, 8.0, fell) * (1.0 - smoothstep(180.0, 420.0, fell)))
		pours = smoothstep(2.0, 12.0, fell) * (1.0 - smoothstep(45.0, 110.0, fell))
	var h := fmod(minute, 1440.0) / 60.0
	var mist := smoothstep(0.55, 0.9, _chance(seed_, floori(minute / 1440.0), 2)) * smoothstep(3.5, 5.5, h) * (1.0 - smoothstep(7.5, 10.0, h))
	return [over, pours, mist]




## How wet it is at a minute of a run: after rain that fell in the run (`rain`: minutes ago, or less than 0), drying over
## most of a day, and with the dew of any clear night, less.
static func wetness(minute: float, rain: float) -> float:
	var h := fmod(minute, 1440.0) / 60.0
	var dew := 0.42 * maxf(smoothstep(20.5, 24.0, h), 1.0 - smoothstep(6.0, 9.0, h))
	return maxf(dew, 1.0 - smoothstep(420.0, 1200.0, rain) if rain >= 0.0 else 0.0)
var _haze := Color(0.1, 0.12, 0.13)
var _sky := MeshInstance3D.new()
const SKY := TownRig.FARTHEST + 90.0
const SKY_HIGH := 130.0


static func _keyed(keys: Array, h: float) -> Array:
	for k in keys.size() - 1:
		if h <= keys[k + 1][0]:
			var t := clampf((h - keys[k][0]) / (keys[k + 1][0] - keys[k][0]), 0.0, 1.0)
			return range(keys[k].size()).map(func(n: int) -> Variant: return lerp(keys[k][n], keys[k + 1][n], t))
	return keys[-1]


## What is in the air (Phase 5): how thick, its color, from where on. `deep`: m from the eye to the middle.
func _airs(deep: float, on: bool) -> void:
	var much := rig.depth() if on else 0.0
	_all("haze", Color(_haze.r, _haze.g, _haze.b, much))
	var clear := (1.0 - 0.55 * maxf(rain, fog)) * lerpf(0.82, 1.0, life) if horror else 1.0
	_all("haze_from", Vector3(deep + lerpf(16.0, 5.0, _night), lerpf(170.0, 74.0, _night) * clear, 46.0))
	_all("eye", _cam.position)
	_all("wet", wet * much if horror else 0.0)
	_all("too_near", deep * 0.42 if on else 0.0)
	_sky.position = Vector3(_cam.position.x, 0, _cam.position.z)
	# (farther than all that is looked at, or it stands before the town: from higher up the eye is farther off)
	var wide := (deep + SKY) / SKY
	_sky.scale = Vector3.ONE * wide
	# (and from over the clouds there is none: its lid would be between the eye and the town)
	_sky.visible = on and _cam.position.y < SKY_HIGH * wide * 0.95
	(_cam.environment as Environment).background_color = _haze if on else Color(0.03, 0.04, 0.05)


## By the clock: colors keyed to the hour, a low sun morning and evening, blue nights.
func set_hour(h: float) -> void:
	if held >= 0.0:
		h = held
	hour = h
	# hour, the sun's color, the sky's, how much it is night
	const KEYS: Array = [
		[0.0, Vector3(0.13, 0.16, 0.24), Vector3(0.31, 0.35, 0.54), 1.0],
		[4.8, Vector3(0.13, 0.16, 0.24), Vector3(0.31, 0.35, 0.54), 1.0],
		[6.2, Vector3(0.52, 0.32, 0.24), Vector3(0.40, 0.38, 0.50), 0.55],
		[7.3, Vector3(0.74, 0.56, 0.38), Vector3(0.44, 0.45, 0.52), 0.06],
		[9.5, Vector3(0.74, 0.68, 0.56), Vector3(0.44, 0.47, 0.52), 0.0],
		[13.0, Vector3(0.74, 0.70, 0.60), Vector3(0.46, 0.49, 0.53), 0.0],
		[17.0, Vector3(0.78, 0.64, 0.45), Vector3(0.43, 0.45, 0.51), 0.0],
		[19.0, Vector3(0.80, 0.53, 0.34), Vector3(0.44, 0.42, 0.53), 0.22],
		[20.2, Vector3(0.38, 0.24, 0.22), Vector3(0.39, 0.375, 0.54), 0.66],
		[21.3, Vector3(0.13, 0.16, 0.24), Vector3(0.32, 0.355, 0.54), 1.0],
		[24.0, Vector3(0.13, 0.16, 0.24), Vector3(0.31, 0.35, 0.54), 1.0]]
	var a: Array = KEYS[0]
	var b: Array = KEYS[1]
	for k in KEYS.size() - 1:
		if h >= KEYS[k][0]:
			a = KEYS[k]
			b = KEYS[k + 1]
	var t := clampf((h - a[0]) / (b[0] - a[0]), 0.0, 1.0)
	_night = lerpf(a[3], b[3], t)
	# the sun goes from the east by the south to the west, never lower than makes sense of a shadow
	var day := clampf((h - 6.0) / 13.8, 0.0, 1.0)
	var high := maxf(sin(day * PI) * 1.05, 0.36)
	var turn := lerpf(deg_to_rad(78), deg_to_rad(-78), day)
	var flat := Vector2(sin(turn), cos(turn)) # east, south
	var dir := Vector3(flat.x * cos(high), sin(high), flat.y * cos(high)).normalized()
	_sun_up = 1.0 - smoothstep(0.55, 0.85, _night)
	_fall = -flat * minf(cos(high) / sin(high), 2.4)
	_all("sun_dir", dir)
	_all("sun_color", a[1].lerp(b[1], t))
	_all("ambient", a[2].lerp(b[2], t))
	_all("night", _night)
	_haze = Color(0.10, 0.12, 0.13)
	if horror:
		var w: Array = _keyed(AIR, h)
		var by_day := 1.0 - _night
		var sun: Vector3 = w[1] * Vector3(0.72, 0.82, 0.98).lerp(Vector3(1.46, 1.36, 1.15), life)
		var all_round: Vector3 = w[2] * Vector3.ONE.lerp(Vector3(0.93, 0.97, 1.03).lerp(Vector3(1.20, 1.17, 1.07), life), by_day)
		_all("sun_color", sun * (1.0 - 0.62 * cloud))
		_all("ambient", all_round.lerp(Vector3.ONE * all_round.length() / sqrt(3.0), 0.5 * cloud * by_day) * (1.0 + 0.10 * cloud * by_day - 0.14 * rain))
		var v: Vector3 = w[3]
		v = v.lerp(Vector3.ONE * v.length() / sqrt(3.0) * 0.94, 0.7 * maxf(cloud, (1.0 - life) * 0.7) * by_day)
		_haze = Color(v.x, v.y, v.z)
	_all("era", 1.0 if horror else 0.0)
	_all("fall", _fall)
	var deep := 0.44 * _sun_up * (1.0 - 0.72 * cloud if horror else 1.0)
	if refined() and _sun_up <= 0.05:
		# the moon: long faint shadows, so that whatever moves in the dark moves twice
		_fall = Vector2(0.95, 0.42)
		deep = 0.26 * (1.0 - _sun_up / 0.05)
		_all("fall", _fall)
	_all("shade", Color(0.03, 0.04, 0.09, deep))
	(_screen.material as ShaderMaterial).set_shader_parameter("night", _night)
	(_screen.material as ShaderMaterial).set_shader_parameter("color", lerpf(lerpf(0.62, 1.10, life), 1.0, _night) if horror else 1.0)
	_rains()


## Rain is on the glass, not in the town: as long as it is to be made out from up here, and less with a roof off.
func _rains() -> void:
	var m := _screen.material as ShaderMaterial
	var near := smoothstep(1.2, 5.0, rig.zoom.x) if rig != null else 0.0
	m.set_shader_parameter("rain", rain * near * (0.35 if opened >= 0 else 1.0) if horror else 0.0)
	m.set_shader_parameter("falls", fmod(time, 64.0))
