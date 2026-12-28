class_name TownRig
extends Rig
## The camera of the prototype. From far away it looks straight down with north up, as a map does;
## coming nearer it leans over and turns, until it looks at streets from a rooftop. `position` stays
## the ground in the middle of the screen, `zoom` the pixels to a meter across it.

const PITCH := deg_to_rad(38.0)
## Into an open building it looks from higher up, or its walls would hide the half of every room.
const PITCH_IN := deg_to_rad(53.0)
const YAW := deg_to_rad(-34.0)
const NEAREST := 46.0
## Not quite so near, as goes with the look that was chosen (docs/phase-3f-close-look.md).
const HELD_BACK := 0.85
static var held_back := true
## Between these it leans over, pixels to the meter.
const FLAT_TO := 0.07
const LEANT_FROM := 0.55


## Whether a building is open, by degrees: 0 to 1.
var within := 0.0
## How far it was turned by hand, radians: everything has a far side.
var turned := 0.0
var _turn_to := 0.0
## A key held down turns it so fast, rad/s, and a pixel of a drag so far.
const SPIN := 1.9
const PER_PIXEL := 0.0055
## A finger that rests so long, s, turns the view from there on. Two fingers do once they have turned so far, rad.
const RESTS := 0.35
const TWISTS := 0.12
## The finger on the picture has rested: what it does now turns the view.
var turning := false
var _rested := 0.0
var _twist := 0.0
## The view is being turned by a finger that rested.
signal turns
## A finger is put on the picture, or the wheel turned: the camera is the player's.
signal touched
## This finger has taken the camera back: it may go on and drag, but it does not also touch what is there.
var taken := false
## Where whoever is followed was in the last frame.
var _seen := Vector2.INF
var _slow := false


## A quarter turn, to see what the houses hide.
func turn(by := 1, at_once := false) -> void:
	_turn_to += by * PI / 2
	if at_once:
		turned = _turn_to


## Turned by so much, by hand: what is at `pivot` on the screen stays there.
func spin(by: float, pivot := Vector2.INF) -> void:
	if leant() < 0.05:
		return # (the map of the county has north up)
	var off := pivot - get_viewport_rect().size / 2 if pivot.is_finite() else Vector2.ZERO
	var was := ground(off)
	turned += by
	_turn_to = turned
	position += was - ground(off)


## This way round, at once.
func face(angle: float) -> void:
	_turn_to = angle
	turned = angle


## 0 straight down to 1 leant over.
func leant(z := zoom.x) -> float:
	return smoothstep(log(FLAT_TO), log(LEANT_FROM), log(z))


func pitch(z := zoom.x) -> float:
	return lerpf(PI / 2, lerpf(PITCH, PITCH_IN, within), leant(z))


## Counterclockwise from north.
func yaw(z := zoom.x) -> float:
	return (YAW + wrapf(turned, -PI, PI)) * leant(z)


## To the right on the screen, and away from the camera, both along the ground (y is south).
func right(z := zoom.x) -> Vector2:
	return Vector2(cos(yaw(z)), -sin(yaw(z)))


func away(z := zoom.x) -> Vector2:
	return Vector2(-sin(yaw(z)), -cos(yaw(z)))


## The ground at so many pixels from the middle of the screen.
func ground(off: Vector2, z := zoom.x) -> Vector2:
	return (right(z) * off.x - away(z) * off.y / sin(pitch(z))) / z


## Where on the screen a place is, `high` m up; from the middle.
func on_screen(place: Vector2, high := 0.0) -> Vector2:
	var d := place - position
	return Vector2(d.dot(right()), -d.dot(away()) * sin(pitch()) - high * cos(pitch())) * zoom.x


func at_pixel(p: Vector2) -> Vector2:
	return position + ground(p - get_viewport_rect().size / 2)


## How the ground under a finger moves for each meter one goes up along the line of sight.
func up() -> Vector2:
	return -away() / tan(pitch())


## All the ground in view, north up.
func view() -> Rect2:
	var s := get_viewport_rect().size / 2
	var r := Rect2(position, Vector2.ZERO)
	for c: Vector2 in [s, -s, Vector2(s.x, -s.y), Vector2(-s.x, s.y)]:
		r = r.expand(position + ground(c))
	return r


func closest() -> float:
	return NEAREST * (HELD_BACK if held_back else 1.0)


## Whether the closest is a little less close.
func hold(on: bool) -> void:
	var at_it := _goal >= closest() * 0.999
	held_back = on
	_goal = closest() if at_it else minf(_goal, closest())
	_pivot = Vector2.INF


func go(place: Vector2, ppm_: float, at_once := false) -> void:
	_slow = false
	_goal = clampf(ppm_, widest() * 0.8, closest())
	_pivot = Vector2.INF
	position = place + (ground(lean, _goal) if ppm_ > widest() else Vector2.ZERO)
	if at_once:
		zoom = Vector2.ONE * _goal
	force_update_scroll()


## Nearer or farther, slowly, and looking at the same.
func lens(ppm_: float) -> void:
	_slow = true
	_goal = clampf(ppm_, widest() * 0.8, closest())
	_pivot = Vector2.INF


func _unhandled_input(e: InputEvent) -> void:
	if (e is InputEventMouseButton or e is InputEventScreenTouch) and e.pressed and e.device != InputEvent.DEVICE_ID_EMULATION:
		if _fingers.is_empty():
			taken = false
		touched.emit()
	if e is InputEventScreenTouch:
		turning = false
		_rested = 0.0
		_twist = 0.0
	if e is InputEventMouseMotion and e.device != InputEvent.DEVICE_ID_EMULATION and e.button_mask & MOUSE_BUTTON_MASK_RIGHT:
		spin(-e.relative.x * PER_PIXEL)
	elif e is InputEventScreenDrag and turning and _fingers.size() == 1:
		# (the near side goes with the finger, and it is no touch of what is there)
		_moved = INF
		_fingers[e.index] = e.position
		spin(-e.relative.x * PER_PIXEL)
	elif e is InputEventScreenDrag and _fingers.size() == 2 and _fingers.has(e.index):
		var from: Vector2 = _fingers[e.index]
		super(e)
		for k: int in _fingers:
			if k != e.index:
				var other: Vector2 = _fingers[k]
				var by := (from - other).angle_to(e.position - other)
				_twist += by
				if absf(_twist) > TWISTS:
					_twist = signf(_twist) * TAU # (from now on, whichever way)
					spin(by, Vector2.INF if follow.is_valid() else (e.position + other) / 2)
	else:
		super(e)


## Q and E held down, and a finger that rests.
func _by_hand(delta: float) -> void:
	if not get_viewport().gui_get_focus_owner() is LineEdit:
		var by := float(Input.is_physical_key_pressed(KEY_Q)) - float(Input.is_physical_key_pressed(KEY_E))
		if by != 0.0:
			spin(by * SPIN * delta)
	if _fingers.size() == 1 and not turning and _moved <= STILL and not taken and leant() >= 0.05:
		_rested += delta
		if _rested >= RESTS:
			turning = true
			turns.emit()


func let_go() -> void:
	turning = false
	super()


func step(delta: float) -> bool:
	_by_hand(minf(delta, 0.1))
	if absf(_goal / zoom.x - 1.0) > 0.001:
		_zoom_to(zoom.x * pow(_goal / zoom.x, 1.0 - exp(-delta * (0.55 if _slow else 9.0))))
	elif zoom.x != _goal:
		_zoom_to(_goal)
	if turned != _turn_to:
		turned = _turn_to if absf(_turn_to - turned) < 0.004 else lerpf(turned, _turn_to, 1.0 - exp(-delta * 7.0))
	if follow.is_valid():
		var p: Vector2 = follow.call()
		if p.is_finite():
			p += ground(lean)
			# as fast as they go, however fast that is; what is left between closes softly
			if _seen.is_finite() and p.distance_to(_seen) < 1200.0 * delta:
				position += p - _seen
			_seen = p
			position = p if position.distance_to(p) * zoom.x < 0.5 else position.lerp(p, 1.0 - exp(-delta * 8.0))
	else:
		_seen = Vector2.INF
	position = position.clamp(_county.position, _county.end)
	var now := [position, zoom.x, turned, within]
	var moved := now != _was
	_was = now
	return moved


func _zoom_to(z: float) -> void:
	if _pivot.is_finite():
		# what is under the fingers stays there, though the camera leans over meanwhile
		var off := _pivot - get_viewport_rect().size / 2
		position += ground(off) - ground(off, z)
	zoom = Vector2.ONE * z


func _pan(by: Vector2) -> void:
	position -= ground(by)
	if follow.is_valid() and _moved > STILL:
		follow = Callable()
		held.emit()


func _press(at: Vector2, down: bool) -> void:
	if down:
		_moved = 0.0
		_down_at = at
	elif _down_at.is_finite():
		_down_at = Vector2.INF
		if _moved <= STILL and not taken:
			tapped.emit(at_pixel(at), REACH / zoom.x)
