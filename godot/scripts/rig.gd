class_name Rig
extends Camera2D
## The camera: drag, wheel, pinch, going along with someone, and back to the whole county.

signal tapped(place: Vector2, reach: float)
## The player took hold of the map.
signal held

const CLOSEST := 14.0
## A finger moves this much and it is still a tap, pixels; and how far from it things are touched.
const STILL := 12.0
const REACH := 22.0

## How far from the middle of the screen, pixels, whatever is looked at is put: clear of a panel.
var lean := Vector2.ZERO
## What to go along with: gives a place, or one that is not finite.
var follow := Callable()

var _county := Rect2(0, 0, 1, 1)
var _goal := 1.0
## Where on the screen the zoom keeps the map still.
var _pivot := Vector2.INF
var _fingers := {}
var _moved := 0.0
var _down_at := Vector2.INF
var _was := [Vector2.INF, 0.0]


func start(size: Vector2) -> void:
	_county = Rect2(0, -size.y, size.x, size.y)
	ignore_rotation = true
	overview(true)


## The closest it goes, pixels to the meter.
func closest() -> float:
	return CLOSEST


func widest() -> float:
	var v := get_viewport_rect().size
	return minf(v.x / _county.size.x, v.y / _county.size.y) * 0.95


func overview(at_once := false) -> void:
	follow = Callable()
	go(_county.get_center(), widest(), at_once)


## Look at a place this closely (pixels to the meter).
func go(place: Vector2, ppm: float, at_once := false) -> void:
	_goal = clampf(ppm, widest() * 0.8, closest())
	_pivot = Vector2.INF
	position = place + (lean / _goal if ppm > widest() else Vector2.ZERO)
	if at_once:
		zoom = Vector2.ONE * _goal
	force_update_scroll()


func ppm() -> float:
	return zoom.x


func view() -> Rect2:
	var s := get_viewport_rect().size / zoom.x
	return Rect2(position - s / 2, s)


## Whether it shows another part than at the last step.
func step(delta: float) -> bool:
	if absf(_goal / zoom.x - 1.0) > 0.001:
		_zoom_to(zoom.x * pow(_goal / zoom.x, 1.0 - exp(-delta * 12.0)))
	elif zoom.x != _goal:
		_zoom_to(_goal)
	if follow.is_valid():
		var p: Vector2 = follow.call()
		if p.is_finite():
			p += lean / zoom.x
			position = p if position.distance_to(p) * zoom.x < 1.0 else position.lerp(p, 1.0 - exp(-delta * 8.0))
	position = position.clamp(_county.position, _county.end)
	var now := [position, zoom.x]
	var moved := now != _was
	_was = now
	return moved


func _zoom_to(z: float) -> void:
	if _pivot.is_finite():
		var off := _pivot - get_viewport_rect().size / 2
		position += off / zoom.x - off / z
	zoom = Vector2.ONE * z


func _pan(by: Vector2, _at := Vector2.INF) -> void:
	position -= by / zoom.x
	if follow.is_valid() and _moved > STILL:
		follow = Callable()
		held.emit()


func _unhandled_input(e: InputEvent) -> void:
	# (a finger also comes as a mouse, for the buttons: not here)
	if e is InputEventMouse and e.device == InputEvent.DEVICE_ID_EMULATION:
		return
	if e is InputEventMouseButton:
		if e.button_index == MOUSE_BUTTON_WHEEL_UP or e.button_index == MOUSE_BUTTON_WHEEL_DOWN:
			if e.pressed:
				var by := 1.25 if e.button_index == MOUSE_BUTTON_WHEEL_UP else 0.8
				_goal = clampf(_goal * by, widest() * 0.8, closest())
				_pivot = Vector2.INF if follow.is_valid() else e.position
		elif e.button_index == MOUSE_BUTTON_LEFT:
			_press(e.position, e.pressed)
	elif e is InputEventMouseMotion and _down_at.is_finite() and e.button_mask & MOUSE_BUTTON_MASK_LEFT:
		_moved += e.relative.length()
		_pan(e.relative, e.position)
	elif e is InputEventScreenTouch:
		if e.pressed:
			_fingers[e.index] = e.position
			if _fingers.size() == 1:
				_press(e.position, true)
			else:
				_moved = INF
		else:
			if _fingers.size() == 1:
				_press(e.position, false)
			_fingers.erase(e.index)
	elif e is InputEventScreenDrag and _fingers.has(e.index):
		if _fingers.size() == 1:
			_moved += e.relative.length()
			_pan(e.relative, e.position)
		elif _fingers.size() == 2:
			var other: Vector2
			for k in _fingers:
				if k != e.index:
					other = _fingers[k]
			var from: Vector2 = _fingers[e.index]
			var by: float = maxf(e.position.distance_to(other), 1.0) / maxf(from.distance_to(other), 1.0)
			_pivot = (e.position + other) / 2
			_goal = clampf(zoom.x * by, widest() * 0.8, closest())
			_zoom_to(_goal)
			_pan(e.relative / 2, _pivot)
		_fingers[e.index] = e.position


func _press(at: Vector2, down: bool) -> void:
	if down:
		_moved = 0.0
		_down_at = at
	elif _down_at.is_finite():
		_down_at = Vector2.INF
		if _moved <= STILL:
			var place := position + (at - get_viewport_rect().size / 2) / zoom.x
			tapped.emit(place, REACH / zoom.x)


## A window that lost sight never hears the finger lifted.
func let_go() -> void:
	_fingers.clear()
	_down_at = Vector2.INF
