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
## The look of Phase 5: from close by there is depth in the picture, one may go nearer, and the camera sinks
## towards the street. So far away the eye is, in heights of the screen upright and sideways.
const NEAREST_DEEP := 96.0
const AWAY := Vector2(1.15, 1.5)
const DEEP_FROM := 4.5
const DEEP_TO := 15.0
const PITCH_LOW := deg_to_rad(25.0)
## No ground is looked at that is farther than this, m: the haze has it.
const FARTHEST := 230.0
static var deep := true
## How far the player has tilted it, rad: down to the street, or up over the roofs.
var tilted := 0.0
const TILTS := Vector2(-0.38, 0.75)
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
## A finger is put on the picture, or the wheel turned: the camera is the player's.
signal touched
## This finger has taken the camera back: it may go on and drag, but it does not also touch what is there.
var taken := false
## Where whoever is followed was in the last frame.
var _seen := Vector2.INF
## How far they went in the last frame.
var _went := Vector2.INF
## How long that frame took, and where the camera was aimed in it.
var _took := 0.016
var _aimed := Vector2.INF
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
	if not deep:
		return lerpf(PI / 2, lerpf(PITCH, PITCH_IN, within), leant(z))
	var low := lerpf(PITCH, PITCH_LOW, smoothstep(log(DEEP_TO), log(58.0), log(z)))
	var by := clampf(low + tilted * depth(z), 0.10, 1.25)
	return lerpf(PI / 2, lerpf(by, maxf(by, PITCH_IN * 0.92), within), leant(z))


## How much of depth there is: 0 none, all is as large however far, to 1.
func depth(z := zoom.x) -> float:
	return smoothstep(log(DEEP_FROM), log(DEEP_TO), log(z)) if deep else 0.0


## One over how far away the eye is, in pixels of the screen; 0 if it is without end.
func bend(z := zoom.x) -> float:
	var s := get_viewport_rect().size
	return depth(z) / (s.y * (AWAY.x if s.y > s.x else AWAY.y))


## How far the eye is from the middle of the picture, m (only with depth).
func eye_away(z := zoom.x) -> float:
	return 1.0 / maxf(bend(z), 1e-6) / z


## Tilted by hand.
func tilt(by: float) -> void:
	tilted = clampf(tilted + by, TILTS.x, TILTS.y)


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
	var p := pitch(z)
	var g := bend(z)
	if g <= 0.0:
		return (right(z) * off.x - away(z) * off.y / sin(p)) / z
	# (above the horizon there is none: then as far as one looks)
	var den := maxf(sin(p) + off.y * g * cos(p), maxf(-off.y / z / FARTHEST, 1e-4))
	return (right(z) * off.x * sin(p) - away(z) * off.y) / den / z


## Where on the screen a place is, `high` m up; from the middle.
func on_screen(place: Vector2, high := 0.0) -> Vector2:
	var d := place - position
	var p := pitch()
	var a := d.dot(away())
	return Vector2(d.dot(right()), -a * sin(p) - high * cos(p)) * zoom.x * nearness(place, high)


## How much larger something is drawn at a place than in the middle of the picture.
func nearness(place: Vector2, high := 0.0) -> float:
	var g := bend()
	if g <= 0.0:
		return 1.0
	var p := pitch()
	return 1.0 / maxf(1.0 + ((place - position).dot(away()) * cos(p) - high * sin(p)) * zoom.x * g, 0.05)


func at_pixel(p: Vector2) -> Vector2:
	return position + ground(p - get_viewport_rect().size / 2)


## How the ground under a finger moves for each meter one goes up along the line of sight.
func up(place := position) -> Vector2:
	var p := pitch()
	if bend() <= 0.0:
		return -away() / tan(p)
	var far := eye_away()
	return (position - away() * far * cos(p) - place) / (far * sin(p))


## All the ground in view, north up.
func view() -> Rect2:
	var s := get_viewport_rect().size / 2
	var r := Rect2(position, Vector2.ZERO)
	for c: Vector2 in [s, -s, Vector2(s.x, -s.y), Vector2(-s.x, s.y)]:
		r = r.expand(position + ground(c))
	return r


func closest() -> float:
	if deep:
		return NEAREST_DEEP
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
		tilt(e.relative.y * 0.003)
	elif e is InputEventScreenDrag and turning and _fingers.size() == 1:
		# (the near side goes with the finger, and it is no touch of what is there)
		_moved = INF
		_fingers[e.index] = e.position
		spin(-e.relative.x * PER_PIXEL)
		tilt(e.relative.y * 0.003)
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
			# (a jump is none, unless the frame before went as far: a car while an hour passes in a minute)
			var by := p - _seen if _seen.is_finite() else Vector2.INF
			var goes := by.is_finite() and _went.is_finite() and by.distance_to(_went) < by.length() * 0.5
			_seen = p
			_went = by
			# where they are in this frame is not known yet: as far on as in the one before
			if goes:
				p += by * minf(delta / _took, 2.0)
			_took = maxf(delta, 0.001)
			if _aimed.is_finite() and (goes or by.length() < 1200.0 * delta):
				position += p - _aimed
			_aimed = p
			position = p if position.distance_to(p) * zoom.x < 0.5 else position.lerp(p, 1.0 - exp(-delta * 8.0))
	else:
		_seen = Vector2.INF
		_went = Vector2.INF
		_aimed = Vector2.INF
	position = position.clamp(_county.position, _county.end)
	var now := [position, zoom.x, turned, within, tilted]
	var moved := now != _was
	_was = now
	return moved


func _zoom_to(z: float) -> void:
	if _pivot.is_finite():
		# what is under the fingers stays there, though the camera leans over meanwhile
		var off := _pivot - get_viewport_rect().size / 2
		position += ground(off) - ground(off, z)
	zoom = Vector2.ONE * z


func _pan(by: Vector2, at := Vector2.INF) -> void:
	if bend() > 0.0 and at.is_finite():
		# (with depth in the picture a finger near its top moves more ground than one at its foot)
		var off := at - get_viewport_rect().size / 2
		position += (ground(off - by) - ground(off)).limit_length(by.length() / zoom.x * 5.0)
	else:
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
