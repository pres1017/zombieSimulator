class_name Past
extends PanelContainer
## What has been, one thing after another (Phase 4B): the camera goes to where it happened, the faces of
## those it is about stand where each of them was then, and under the picture is what it was. The town
## itself is as it is now, and says so: the past is told, not played again.

## The camera is to look there.
signal shows(at: Vector2)
signal wanted(kind: int, id: int)
signal closed

const PIN := 34.0

var sim: SimHost
var rig: TownRig
## Each `{head, why, know, day, hour, tick}`, with `at` where it was, or whose story it is out of.
var all: Array = []
var k := 0
## Whose, or -1.
var person := -1
## Where the faces are drawn, over the picture.
var pins := Control.new()
## The people of the story as they were then, as the story tells them; nobody until it has.
var people: Array = []

var _name := ""
var _asked := -1
var _when := Look.label("", 15, Look.FAINT)
var _head := Look.label("", 20)
var _why := Look.label("", 16, Color(0.78, 0.76, 0.70))
var _know := Look.label("", 16, Color(TownCard.KNOW))
var _back: Button
var _on: Button


func _init(host: SimHost) -> void:
	sim = host
	visible = false
	pins.visible = false
	pins.mouse_filter = MOUSE_FILTER_IGNORE
	pins.draw.connect(_draw_pins)


func _ready() -> void:
	var box := VBoxContainer.new()
	box.add_theme_constant_override("separation", 3)
	add_child(box)
	_head.add_theme_font_override("font", load(TownHud.BOLD))
	for l: Label in [_when, _head, _why, _know]:
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		box.add_child(l)
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 6)
	_back = Look.button("Earlier", func() -> void: step(-1), 84)
	_on = Look.button("Later", func() -> void: step(1), 84)
	row.add_child(_back)
	row.add_child(_on)
	var now := Look.label("The town is as it is now", 14, Look.FAINT)
	now.size_flags_horizontal = SIZE_EXPAND_FILL
	now.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	now.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	now.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	row.add_child(now)
	row.add_child(Look.button("Close", close))
	box.add_child(row)


func open(of: Array, at: int, whose := -1) -> void:
	if of.is_empty():
		return
	all = of
	person = whose
	_name = ""
	k = clampi(at, 0, all.size() - 1)
	visible = true
	pins.visible = true
	_show()


func close() -> void:
	if not visible:
		return
	visible = false
	pins.visible = false
	_asked = -1
	closed.emit()


func step(by: int) -> void:
	var to := clampi(k + by, 0, all.size() - 1)
	if to != k:
		k = to
		_show()


func _show() -> void:
	# (nobody is to stand in this as they were in the one before, and no answer about that one counts)
	people = []
	_asked = -1
	_say()
	var b: Dictionary = all[k]
	if b.get("at") != null:
		shows.emit(Vector2(b.at.x, -b.at.y))
	if person >= 0:
		# (as they were when it had just happened)
		_asked = sim.ask(JSON.stringify({"do": "story", "id": person, "tick": int(b.tick) + 1}))
	pins.queue_redraw()


func _say() -> void:
	var b: Dictionary = all[k]
	_when.text = "%s%s, %s     %d of %d" % [_name + "     " if _name != "" else "", str(b.day).to_upper(), b.hour, k + 1, all.size()]
	_head.text = Director.plain(b.head)
	var why: Array = b.get("why", [])
	_why.text = Director.plain(". ".join(why))
	_why.visible = _why.text != ""
	_know.text = Director.plain(b.get("know", ""))
	_know.visible = _know.text != ""
	_back.disabled = k == 0
	_on.disabled = k == all.size() - 1


func take(number: int, json: String) -> bool:
	if number != _asked:
		return false
	_asked = -1
	var a: Variant = JSON.parse_string(json)
	if a is Dictionary and a.has("people"):
		people = a.people
		if not people.is_empty() and _name == "":
			_name = people[0].name
			_say()
		var b: Dictionary = all[k]
		if b.get("at") == null and not people.is_empty() and people[0].get("at") != null:
			shows.emit(_place(people[0].at))
		pins.queue_redraw()
	return true


static func _place(at: Dictionary) -> Vector2:
	return Vector2(at.x, -at.y)


## Those in one place side by side, over a point on the ground; who had left the county is nowhere.
func _draw_pins() -> void:
	if rig == null:
		return
	var mid := pins.size / 2
	var by := {}
	for p: Dictionary in people:
		if p.how != "gone" and p.get("at") != null:
			by.get_or_add(_place(p.at).snapped(Vector2(4, 4)), []).append(p)
	var b: Dictionary = all[k] if k < all.size() else {}
	if by.is_empty() and b.get("at") != null:
		_point(rig.on_screen(_place(b.at)) + mid)
	for at: Vector2 in by:
		var foot := rig.on_screen(at) + mid
		var of: Array = by[at]
		var wide := of.size() * (PIN + 3.0) + 3.0
		if not Rect2(-Vector2(wide, 0), pins.size + Vector2(wide * 2, 60)).has_point(foot):
			continue
		_point(foot)
		var box := Rect2(foot - Vector2(wide / 2, PIN + 26), Vector2(wide, PIN + 6))
		pins.draw_line(foot, Vector2(foot.x, box.end.y), Color(1.0, 0.96, 0.84, 0.9), 2.0, true)
		pins.draw_rect(box, Color(0.05, 0.06, 0.07, 0.92))
		pins.draw_rect(box, Color(1.0, 0.96, 0.84, 0.75), false, 1.5)
		for n in of.size():
			var one := Rect2(box.position + Vector2(3 + n * (PIN + 3), 3), Vector2(PIN, PIN))
			Face.paint(pins, one, of[n].looks, of[n].how, of[n].get("variant"))
			if int(of[n].id) == person:
				pins.draw_rect(one, Color(Look.LINK), false, 2.0)


func _point(at: Vector2) -> void:
	pins.draw_circle(at, 5.5, Color(0.05, 0.05, 0.06, 0.85))
	pins.draw_circle(at, 3.8, Color(1.0, 0.96, 0.84))
