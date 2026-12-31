class_name TownCard
extends Card
## The sheet of somebody one follows. Small, it has how things stand and the faces of those they
## belong to; pulled up, what they have been through; pulled up all the way, the page of lines
## (LinesPage). Of a building or a town it tells as Card does.
##
## It is told as of the moment that is seen: the story is asked for by its tick, so nothing in it is
## ahead of the picture.

## A page is wanted, of this kind ("family", "circle", "trace", "horde").
signal page_wanted(what: String)
## A place out of the story.
signal spot_wanted(at: Vector2)
## The room it takes has changed.
signal grew
## They are to be marked, or no longer (Watching): as SimHost.at numbers them.
signal mark_wanted(kind: int, id: int, name_: String)
## What they have been through is to be gone through one thing after another, beginning with this one.
signal steps_wanted(beats: Array, at: int, person: int)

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
var _faces_of := ""
var _grip := Control.new()
var _strip := ScrollContainer.new()
var _faces := HBoxContainer.new()
var _went := VBoxContainer.new()
var _tabs := HFlowContainer.new()
## Of somebody who got up: before and after, and the way to what they are now.
var _body := PanelContainer.new()
var faces: Array[Face] = []
var _pull := 0.0
var _all: VBoxContainer
var _mark := IconButton.make("mark", "Mark", func() -> void: _marks(), true)
## Whether somebody or some place is marked: (kind, id) -> bool.
var marked := Callable()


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
	_strip.custom_minimum_size.y = Face.HIGH + 20
	_faces.add_theme_constant_override("separation", 12)
	_body.add_theme_stylebox_override("panel", Look.box(Color(0.30, 0.13, 0.11, 0.55), 8, 6))
	_strip.add_child(_faces)
	_went.add_theme_constant_override("separation", 4)
	_tabs.add_theme_constant_override("h_separation", 14)
	_tabs.add_theme_constant_override("v_separation", 0)
	_mark.size_flags_vertical = SIZE_SHRINK_BEGIN
	_follow.add_sibling(_mark)
	_follow.get_parent().move_child(_mark, _follow.get_index())
	for k in 4:
		var part: Control = [_body, _went, _strip, _tabs][k]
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
				page_wanted.emit("horde" if kind == 1 else "family" if story.get("size", 1) > 1 else "circle")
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
	_body.visible = person and story.get("body") != null
	_tabs.visible = person and open_ and not story.is_empty()
	_text.visible = open_
	show_mark()
	grew.emit()


## Whom a mark is for: of one of the undead, whoever they were.
func whose() -> Vector2i:
	if kind == 1:
		return Vector2i(0, int(story.get("id", -1)))
	return Vector2i(kind, id)


## As of when their story stands there, or how the place is; or -1.
func told_to() -> int:
	return int(story.get("tick", -1)) if whose().x == 0 else super()


func show_mark() -> void:
	var w := whose()
	_mark.visible = w.x in [0, 3, 4] and w.y >= 0
	var on: bool = marked.is_valid() and marked.call(w.x, w.y)
	_mark.sign_of("marked" if on else "mark")
	_mark.tooltip_text = "Marked" if on else "Mark"


func _marks() -> void:
	var w := whose()
	mark_wanted.emit(w.x, w.y, str(story.title) if w.x == 0 and not story.is_empty() else _title.text)
	show_mark()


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
	if kind > 1 or _details or Look.era:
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
	elif Look.era:
		super.ask() # (how they are now)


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
	_title.text = told.title if kind == 0 else told.title + ", undead"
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


## The faces, under who they are: the family, and those who went through it with them.
func _people() -> void:
	var of: Array = story.people
	var parts := [of.filter(func(p: Dictionary) -> bool: return not p.mate), of.filter(func(p: Dictionary) -> bool: return p.mate)]
	var now := str(parts.map(func(all: Array) -> Array: return all.map(func(p: Dictionary) -> int: return int(p.id))))
	if now != _faces_of:
		_faces_of = now
		faces.clear()
		for c in _faces.get_children():
			_faces.remove_child(c)
			c.queue_free()
		for all: Array in parts:
			if not all.is_empty():
				_faces.add_child(_part(all))
	for k in 2:
		if not parts[k].is_empty():
			var head: Label = _faces.get_child(mini(k, _faces.get_child_count() - 1)).get_child(0)
			head.text = _family(parts[0]) if k == 0 else "Went through it together"
	var all: Array = parts[0] + parts[1]
	for k in all.size():
		faces[k].chosen = k == 0
		faces[k].show_who(all[k])


func _part(all: Array) -> Control:
	var part := VBoxContainer.new()
	part.add_theme_constant_override("separation", 2)
	part.add_child(Look.label("", 14, Look.FAINT))
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 0)
	part.add_child(row)
	for p: Dictionary in all:
		var f := Face.make(p, func(f: Face) -> void:
			if f.chosen:
				wanted.emit(kind, id)
			else:
				wanted.emit(0, int(f.who.id)))
		row.add_child(f)
		faces.append(f)
	return part


static func _family(all: Array) -> String:
	if all.size() < 2:
		return ""
	var living := all.filter(func(p: Dictionary) -> bool: return p.how not in ["dead", "turned"]).size()
	var kin := all.slice(1).any(func(p: Dictionary) -> bool: return p.tie not in ["housemate", "same home"])
	return ("Family, " if kin else "In the same home, ") + ("all alive" if living == all.size() else "none alive" if living == 0 else "%d of %d alive" % [living, all.size()])


## What became of whoever died and got up, in pictures and in words.
func _risen() -> void:
	for c in _body.get_children():
		_body.remove_child(c)
		c.queue_free()
	if story.get("body") == null:
		return
	var b: Dictionary = story.body
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 8)
	_body.add_child(row)
	var pics := Control.new()
	pics.custom_minimum_size = Vector2(Face.SIDE * 2 + 20, Face.SIDE)
	pics.size_flags_vertical = SIZE_SHRINK_CENTER
	var looks: Array = story.looks
	pics.draw.connect(func() -> void:
		Face.paint(pics, Rect2(0, 0, Face.SIDE, Face.SIDE), looks)
		Face.paint(pics, Rect2(Face.SIDE + 20, 0, Face.SIDE, Face.SIDE), looks, "turned", b.variant)
		var at := Vector2(Face.SIDE + 10, Face.SIDE / 2)
		pics.draw_colored_polygon(PackedVector2Array([at + Vector2(-4, -6), at + Vector2(5, 0), at + Vector2(-4, 6)]), Look.UNDEAD))
	row.add_child(pics)
	var says := VBoxContainer.new()
	says.size_flags_horizontal = SIZE_EXPAND_FILL
	says.add_theme_constant_override("separation", -2)
	row.add_child(says)
	var head := Look.label(b.head, 17)
	head.add_theme_font_override("font", load(TownHud.BOLD))
	var text: String = b.text + ("" if b.known_for == null else ", as " + b.known_for)
	for l: Label in [head, Look.label(text, 15, Look.FAINT)]:
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		says.add_child(l)
	if kind == 0:
		var go := Look.button("Follow", func() -> void: wanted.emit(1, int(b.z)))
		go.size_flags_vertical = SIZE_SHRINK_CENTER
		row.add_child(go)


## What became of them, whom to go on with after a death, and the pages there are.
func _choices() -> void:
	# (made anew only when they are others: a finger may be on one)
	var now := str([kind, story.id, story.went, story.whose, story.size > 1, story.ill, story.body, story.beats.is_empty(), _details])
	if now == _chosen_from:
		return
	_chosen_from = now
	_risen()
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
	if story.size > 1:
		_tabs.add_child(_link_to("Family", func() -> void:
			page_wanted.emit("family"), false))
	_tabs.add_child(_link_to("Everyone", func() -> void: page_wanted.emit("circle"), false))
	if story.body != null:
		_tabs.add_child(_link_to("As one of the undead", func() -> void: page_wanted.emit("horde"), false))
	if story.ill:
		_tabs.add_child(_link_to("Infection", func() -> void: page_wanted.emit("trace"), false))
	if not story.beats.is_empty():
		_tabs.add_child(_link_to("Step by step", func() -> void:
			steps_wanted.emit(story.beats, story.beats.size() - 1, int(story.id)), false))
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
			steps_wanted.emit(story.beats, int(p[1]), int(story.id))
		_:
			super(meta)
