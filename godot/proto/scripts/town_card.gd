class_name TownCard
extends Card
## The sheet of somebody one follows. Small, it has how things stand and the faces of those they
## belong to; pulled up, what they have been through; pulled up all the way, the page of lines
## (LinesPage). Of a building or a town it tells as Card does.
##
## It is told as of the moment that is seen: the story is asked for by its tick, so nothing in it is
## ahead of the picture.

## The page of lines is wanted, of this kind ("family", "company", "trace", "horde").
signal page_wanted(what: String)
## A place out of the story.
signal spot_wanted(at: Vector2)
## The room it takes has changed.
signal grew

const TIME := "#a9a493"
const KNOW := "#9fc3d6"
const NAME := "#f4e2b8"

## How far it is pulled up: 0 small, 1 the story.
var pulled := 0
var story := {}
## At the side of a wide screen it is always open.
var wide := false

var _details := false
var _story_asked := -1
var _story_at := -1
var _story_from := 0
var _due := 0
var _written_as := ""
var _chosen_from := ""
var _grip := Control.new()
var _strip := ScrollContainer.new()
var _faces := HBoxContainer.new()
var _went := VBoxContainer.new()
var _tabs := HBoxContainer.new()
var _pull := 0.0
var _all: VBoxContainer


func _ready() -> void:
	super()
	_all = get_child(0)
	_all.add_theme_constant_override("separation", 6)
	_title.add_theme_font_override("font", load(TownHud.BOLD))
	_title.add_theme_font_size_override("font_size", 23)
	_sub.add_theme_font_size_override("font_size", 16)
	_grip.custom_minimum_size.y = 12
	_grip.mouse_default_cursor_shape = CURSOR_VSIZE
	_grip.draw.connect(func() -> void:
		_grip.draw_rect(Rect2(_grip.size.x / 2 - 19, 2, 38, 4), Color(Look.PAPER, 0.42)))
	_all.add_child(_grip)
	_all.move_child(_grip, 0)
	# (all of the upper part can be pulled, not only the small bar)
	_all.get_child(1).gui_input.connect(_pulled)
	_grip.gui_input.connect(_pulled)
	_strip.vertical_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_strip.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_SHOW_NEVER
	_strip.custom_minimum_size.y = Face.SIDE + 37
	_faces.add_theme_constant_override("separation", 2)
	_strip.add_child(_faces)
	_went.add_theme_constant_override("separation", 4)
	_tabs.add_theme_constant_override("separation", 14)
	for k in 3:
		var part: Control = [_went, _strip, _tabs][k]
		_all.add_child(part)
		_all.move_child(part, 2 + k)
	_text.add_theme_constant_override("line_separation", 1)


func _pulled(e: InputEvent) -> void:
	if wide:
		return
	if e is InputEventMouseButton and e.button_index == MOUSE_BUTTON_LEFT:
		if e.pressed:
			_pull = 0.0
		elif absf(_pull) < 8.0:
			pull(1 - pulled if kind <= 1 else pulled)
		elif _pull < -24.0:
			if pulled == 1 and kind <= 1:
				page_wanted.emit("family" if kind == 0 else "horde")
			pull(1)
		elif _pull > 24.0:
			if pulled == 0 or kind > 1:
				close_card()
			else:
				pull(0)
	elif e is InputEventMouseMotion and e.button_mask & MOUSE_BUTTON_MASK_LEFT:
		_pull += e.relative.y


func pull(to: int) -> void:
	pulled = to
	_lay()


## What of it there is room for.
func _lay() -> void:
	var person := kind <= 1
	var open_ := wide or pulled > 0 or not person
	_grip.visible = not wide
	_strip.visible = person and not story.is_empty() and story.people.size() > 1
	_went.visible = person and _went.get_child_count() > 0
	_tabs.visible = person and open_ and not story.is_empty()
	_text.visible = open_
	grew.emit()


## How high it is to be on an upright screen.
func tall(room: float) -> float:
	if kind > 1:
		return room * 0.36
	return get_combined_minimum_size().y if pulled == 0 else room * 0.56


func _fresh() -> void:
	super()
	story = {}
	_written_as = ""
	_chosen_from = ""
	_details = false
	_text.text = ""
	_due = 0
	_strip.scroll_horizontal = 0


func ask() -> void:
	if kind > 1 or _details:
		super()
	if kind <= 1 and kind >= 0:
		_story_from = Time.get_ticks_msec()
		_story_at = _tick
		var q := {"do": "story", "id" if kind == 0 else "undead": id}
		if _tick >= 0:
			q.tick = _tick
		_story_asked = sim.ask(JSON.stringify(q))


## (a story is asked for when the picture has come to it, not when the engine has)
func renew() -> void:
	if kind > 1 or _details:
		ask()


func keep_up(tick: int, going: int, on_floor := -1) -> void:
	super(tick, going, on_floor)
	var now := Time.get_ticks_msec()
	if kind >= 0 and kind <= 1 and visible and tick != _story_at and _story_asked < 0 and now >= _due:
		ask()


func take(number: int, json: String) -> bool:
	if number == _story_asked and kind >= 0:
		_story_asked = -1
		# (a long past takes a while to read: not at the cost of the run)
		_due = Time.get_ticks_msec() + maxi(600, (Time.get_ticks_msec() - _story_from) * 6)
		var told: Dictionary = JSON.parse_string(json)
		visible = true
		if told.has("error"):
			_title.text = "One of the undead" if kind == 1 else "Nothing to tell"
			_sub.text = told.error
			story = {}
			_lay()
			return true
		if told.get("undead") != null and kind == 1 or kind == 0:
			_tell(told)
		return true
	return super(number, json)


func _head() -> void:
	if kind > 1:
		super()
		_follow.visible = false
		_lay()


func set_following(on: bool) -> void:
	super(on)
	_follow.text = "Following" if on else "Follow"


func _tell(told: Dictionary) -> void:
	story = told
	_title.text = told.title if kind == 0 else "What had been " + told.title
	_sub.text = "%s. %s" % [told.sub, told.state] if told.sub != "" else str(told.state)
	_follow.visible = true
	_people()
	_choices()
	if not _details:
		var says := _story()
		if says != _written_as:
			_written_as = says
			var at := _text.get_v_scroll_bar().value
			_text.text = says
			_text.get_v_scroll_bar().set_value.call_deferred(at)
	_lay()


func _people() -> void:
	var of: Array = story.people
	while _faces.get_child_count() > of.size():
		var last := _faces.get_child(-1)
		_faces.remove_child(last)
		last.queue_free()
	for k in of.size():
		var p: Dictionary = of[k]
		if k >= _faces.get_child_count():
			_faces.add_child(Face.make(p, func(f: Face) -> void:
				if f.chosen:
					wanted.emit(kind, id)
				else:
					wanted.emit(0, int(f.who.id))))
		var f: Face = _faces.get_child(k)
		f.chosen = k == 0
		f.show_who(p)


## Whom to go on with after a death, and the pages there are.
func _choices() -> void:
	# (made anew only when they are others: a finger may be on one)
	var now := str([kind, story.id, story.went, story.whose, story.size > 1, story.company == 0, story.ill, story.get("up", true), _details])
	if now == _chosen_from:
		return
	_chosen_from = now
	for c in _went.get_children() + _tabs.get_children():
		c.get_parent().remove_child(c)
		c.queue_free()
	var went: Array = story.went if kind == 0 else []
	if not went.is_empty():
		var row := HFlowContainer.new()
		row.add_child(Look.label("Go on with", 16, Look.FAINT))
		for w: Dictionary in went:
			row.add_child(_link_to(w.text, func() -> void: wanted.emit(int(w.kind), int(w.id)), false))
		_went.add_child(row)
	_tabs.add_child(_link_to("%s story" % str(story.whose).capitalize(), func() -> void: _turn_to(false), not _details))
	_tabs.add_child(_link_to("Side by side", func() -> void:
		page_wanted.emit("family" if story.size > 1 or story.company == 0 else "company"), false))
	if kind == 1 and story.get("up", true):
		_tabs.add_child(_link_to("The crowd", func() -> void: page_wanted.emit("horde"), false))
	if story.ill:
		_tabs.add_child(_link_to("Infection", func() -> void: page_wanted.emit("trace"), false))
	_tabs.add_child(_link_to("Details", func() -> void: _turn_to(true), _details))
	# (how high a row that wraps is, is known a frame later)
	await get_tree().process_frame
	await get_tree().process_frame
	grew.emit()


static func _link_to(text: String, done: Callable, on: bool) -> Button:
	var b := Look.button(text, done)
	b.custom_minimum_size = Vector2(0, 36)
	for s: String in ["normal", "hover", "pressed"]:
		var box := Look.box(Color.TRANSPARENT, 2, 0)
		if on:
			box.border_width_bottom = 2
			box.border_color = Color(Look.LINK)
		b.add_theme_stylebox_override(s, box)
	b.add_theme_color_override("font_color", Look.PAPER if on else Color(Look.LINK))
	return b


func _turn_to(details: bool) -> void:
	_details = details
	_written_as = ""
	_text.text = ""
	_text.scroll_to_line(0)
	shown = {}
	next = {}
	ask()


# --- the story ----------------------------------------------------------------

## `<7|Ada>` and `<b12|a house in Drane>` as links.
static func linked(text: String, color := NAME) -> String:
	var out := ""
	var rest := Look.plain(text)
	while true:
		var a := rest.find("<")
		var b := rest.find(">", a)
		if a < 0 or b < 0:
			return out + rest
		var l := rest.substr(a + 1, b - a - 1).split("|")
		var to := "building:" + l[0].substr(1) if l[0].begins_with("b") else "person:" + l[0]
		out += rest.substr(0, a)
		# (places are left in the color of the text: they can be touched all the same)
		out += "[url=%s]%s[/url]" % [to, l[1] if l[0].begins_with("b") else "[color=%s]%s[/color]" % [color, l[1]]]
		rest = rest.substr(b + 1)
	return out


## The newest first. Each: the time, what happened, why, and who does not know.
func _story() -> String:
	var t := PackedStringArray()
	var day := ""
	var beats: Array = story.beats
	for k in range(beats.size() - 1, -1, -1):
		var b: Dictionary = beats[k]
		if b.day != day:
			if day != "":
				t.append("[/table]\n")
			day = b.day
			t.append("[color=%s][font_size=14]%s[/font_size][/color]\n[table=2]" % [TIME, day.to_upper()])
		var said := linked(b.head, NAME)
		if b.big:
			said = "[b]%s[/b]" % said
		var why: Array = b.why
		if not why.is_empty():
			said += "\n[color=#c3beaf]%s[/color]" % linked(". ".join(why) + ".", "#e3d6b4")
		if b.know != "":
			said += "\n[color=%s]%s.[/color]" % [KNOW, linked(b.know, KNOW)]
		var more := PackedStringArray()
		if b.get("trace") != null:
			more.append("[url=trace:%d][color=%s]Where it came from[/color][/url]" % [int(b.trace), Look.LINK])
		if b.big and b.get("at") != null:
			more.append("[url=beat:%d][color=%s]Show the place[/color][/url]" % [k, Look.LINK])
		if not more.is_empty():
			said += "\n" + "   ".join(more)
		t.append("[cell padding=0,3,12,7][color=%s]%s[/color][/cell][cell expand=1 padding=0,3,4,7]%s[/cell]" % [TIME, b.hour, said])
	if day != "":
		t.append("[/table]")
	if story.more > 0:
		t.append("\n[color=%s]and %d earlier[/color]" % [TIME, int(story.more)])
	return "".join(t)


func _link(meta: Variant) -> void:
	var p := str(meta).split(":")
	match p[0]:
		"trace":
			page_wanted.emit("trace:" + p[1])
		"beat":
			var at: Dictionary = story.beats[int(p[1])].at
			spot_wanted.emit(Vector2(at.x, -at.y))
		_:
			super(meta)
