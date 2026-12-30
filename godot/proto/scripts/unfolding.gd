class_name Unfolding
extends Sheet
## What the eye button opens: what is going on right now and is not over, a few people at a time. One of them is
## touched, and the camera stays with them; or the camera is left to choose. The engine says who (`{"do":"unfolding"}`),
## from what has happened up to the moment that is seen.

## With whom the camera is to go: somebody the player has chosen, or -1, whom it finds itself.
signal chosen(person: int)

## So many at a time, and so often it is asked anew while it is open, s.
const SHOWN := 5
const ANEW := 3.0

## Who is in the list, in the order they stand there.
var ids: Array[int] = []
## All that the engine said was going on, when it was last asked.
var heard: Array = []

var _host: SimHost
var _in := ScrollContainer.new()
var _all := VBoxContainer.new()
var _asked := -1
var _tick := -1
var _next := 0.0
## Whoever was on the sheet when this was opened: the camera can stay with them.
var _whose := -1
var _name := ""
## What stands there: written anew only when it is another.
var _stands := ""


func _init(host: SimHost) -> void:
	super("Unfolding now")
	_host = host
	text.visible = false
	_in.size_flags_vertical = SIZE_EXPAND_FILL
	_in.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_all.size_flags_horizontal = SIZE_EXPAND_FILL
	_all.add_theme_constant_override("separation", 2)
	_in.add_child(_all)
	text.get_parent().add_child(_in)


## Opened at `tick`, with somebody on the sheet or nobody (-1).
func begin(tick: int, whose := -1, name_ := "") -> void:
	_whose = whose
	_name = name_
	ids = []
	_tick = -1
	_stands = ""
	_fill([])
	look(tick)


## Asks how it is at `tick`, unless that is known.
func look(tick: int) -> void:
	if tick == _tick or _asked >= 0:
		return
	_tick = tick
	_next = ANEW
	_asked = _host.ask(JSON.stringify({"do": "unfolding", "tick": maxi(tick, 0)}))


## While it is open and time goes on it is kept up, but not so that a line moves away under a finger.
func keep_up(tick: int, delta: float) -> void:
	_next -= delta
	if visible and _next <= 0.0:
		look(tick)


func take(number: int, json: String) -> bool:
	if number != _asked:
		return false
	_asked = -1
	var a: Variant = JSON.parse_string(json)
	if visible and a is Dictionary and a.has("all"):
		heard = a.all
		var of := kept(ids, a.all)
		var stands := str(of.map(func(x: Dictionary) -> Array: return [x.id, x.kind, x.text, x.more]))
		# (nor while a finger is down: what it is on would be gone before it is lifted)
		if stands != _stands and not Input.is_mouse_button_pressed(MOUSE_BUTTON_LEFT):
			_stands = stands
			_fill(of)
	return true


## Whoever is in the list and still in the midst of it keeps their place; who is not makes room for somebody new.
static func kept(was: Array[int], all: Array) -> Array:
	var by := {}
	for x: Dictionary in all:
		by[int(x.id)] = x
	var free := all.filter(func(x: Dictionary) -> bool: return int(x.id) not in was)
	var out: Array = []
	for id in was:
		if by.has(id):
			out.append(by[id])
		elif not free.is_empty():
			out.append(free.pop_front())
	while out.size() < SHOWN and not free.is_empty():
		out.append(free.pop_front())
	return out.slice(0, SHOWN)


func _fill(of: Array) -> void:
	for c in _all.get_children():
		_all.remove_child(c)
		c.queue_free()
	if _whose >= 0:
		_all.add_child(Look.button("Stay with %s" % _name, func() -> void: _go(_whose)))
	var b := Look.button("Let the camera choose", func() -> void: _go(-1))
	for s: Array in [["normal", "6b5128"], ["hover", "7a5d2e"], ["pressed", "5a4421"]]:
		b.add_theme_stylebox_override(s[0], Look.box(Color(s[1]), 8, 10))
	if Look.era:
		Look.keyed(b, 8, true)
	_all.add_child(b)
	ids.clear()
	for x: Dictionary in of:
		var id := int(x.id)
		ids.append(id)
		x.how = "bitten" if x.kind == "ill" else "gone" if x.kind == "out" else "well"
		var more: String = ". " + x.more if x.more != "" else ""
		_all.add_child(Face.row(x, "%s, %d" % [x.name, int(x.age)], x.text + more, func() -> void: _go(id)))
	if of.is_empty() and _asked < 0 and _tick >= 0:
		var l := Look.label("Nothing out of the ordinary is going on that anybody could tell of.", 16, Look.FAINT)
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		_all.add_child(l)


func _go(p: int) -> void:
	close()
	chosen.emit(p)
