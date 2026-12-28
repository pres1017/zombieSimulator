class_name LinesPage
extends PanelContainer
## A whole page: everybody someone has to do with, by what they are to them; the days of several people as
## lines that run together and part; a crowd of the undead, who they were and how they came together; or the
## way an infection went. It is told as of the moment that is
## seen, as the sheet is (TownCard).

signal wanted(kind: int, id: int)
## Another one is to be put beside these: whom, is asked for in Find.
signal picking
signal closed

## With the one it is about, with others or alone, and up again.
const WITH := Color(0.95, 0.78, 0.47)
const APART := Color(0.60, 0.72, 0.80)
const UP := Color(0.66, 0.27, 0.22)
const NEWS := Color(0.55, 0.74, 0.84)
## Where the times end and the lines begin.
const LEFT := 52.0

var sim: SimHost
## The one it is about, as SimHost.at numbers them, and what of them is shown.
var kind := 0
var id := -1
var what := ""
## Those put side by side by hand.
var these: Array[int] = []
var told := {}
## Whoever one of the undead was; and what there is to be told of them.
var person := -1
var alone := false
var ill := true
## What they are now, among the undead, if they are still about.
var undead := -1
var up := true

var _tick := -1
var _asked := -1
var _asked_at := -1
var _from := 0
var _due := 0
var _marked := -1
var _title := Look.label("", 24)
var _sub := Look.label("", 16, Look.FAINT)
var _kinds := HFlowContainer.new()
var _faces := HBoxContainer.new()
var _faces_in := ScrollContainer.new()
var _focus := HFlowContainer.new()
var _scroll := ScrollContainer.new()
var _body := VBoxContainer.new()
var _written := ""


func _init(host: SimHost) -> void:
	sim = host
	visible = false


func _ready() -> void:
	var all := VBoxContainer.new()
	add_child(all)
	var head := HBoxContainer.new()
	all.add_child(head)
	var names := VBoxContainer.new()
	names.add_theme_constant_override("separation", -2)
	names.size_flags_horizontal = SIZE_EXPAND_FILL
	head.add_child(names)
	_title.add_theme_font_override("font", load(TownHud.BOLD))
	for l: Label in [_title, _sub]:
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		names.add_child(l)
	var close_ := TownCard._link_to("Close", close, false)
	close_.size_flags_vertical = SIZE_SHRINK_BEGIN
	head.add_child(close_)
	_kinds.add_theme_constant_override("h_separation", 16)
	all.add_child(_kinds)
	_faces_in.vertical_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_faces_in.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_SHOW_NEVER
	_faces_in.custom_minimum_size.y = Face.HIGH
	_faces_in.add_child(_faces)
	_faces.add_theme_constant_override("separation", 0)
	all.add_child(_faces_in)
	_focus.add_theme_constant_override("h_separation", 14)
	all.add_child(_focus)
	_scroll.size_flags_vertical = SIZE_EXPAND_FILL
	_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	all.add_child(_scroll)
	_body.size_flags_horizontal = SIZE_EXPAND_FILL
	_body.add_theme_constant_override("separation", 2)
	_scroll.add_child(_body)
	_scroll.resized.connect(func() -> void:
		_written = ""
		if visible and not told.is_empty():
			_show())


## `of`: "family", "circle", "company", "these", "trace" (of another with "trace:7"), "horde" (who they
## were), "grew" (how they came together).
func open(kind_: int, id_: int, of: String) -> void:
	if of.begins_with("trace:"):
		kind_ = 0
		id_ = int(of.get_slice(":", 1))
		of = "trace"
	if kind_ != kind or id_ != id or of != what:
		_scroll.scroll_vertical = 0
		_marked = -1
		told = {}
		_written = ""
	if of == "these" and these.is_empty():
		these = [id_ if kind_ == 0 else person]
	kind = kind_
	id = id_
	if kind == 1:
		undead = id
	what = of
	visible = true
	ask()


func close() -> void:
	visible = false
	what = ""
	these = []
	closed.emit()


## One more beside those that are there.
func add(p: int) -> void:
	if what != "these":
		these = [_person()]
	if p not in these:
		these.append(p)
	open(kind, id, "these")


func ask() -> void:
	# (one of the undead has a number of its own as such: only the crowd is asked for by that)
	var crowd := what in ["horde", "grew"]
	var q := {"do": "horde" if crowd else what, "id": undead if crowd else _person()}
	match what:
		"family", "company":
			q = {"do": "lines", "of": what, "id": _person()}
		"these":
			q = {"do": "lines", "of": these}
	if _tick >= 0:
		q.tick = _tick
	_from = Time.get_ticks_msec()
	_asked_at = _tick
	_asked = sim.ask(JSON.stringify(q))


func _person() -> int:
	return id if kind == 0 else person


func keep_up(tick: int) -> void:
	_tick = tick
	if visible and tick != _asked_at and _asked < 0 and Time.get_ticks_msec() >= _due:
		ask()


func take(number: int, json: String) -> bool:
	if number != _asked:
		return false
	_asked = -1
	_due = Time.get_ticks_msec() + maxi(1000, (Time.get_ticks_msec() - _from) * 6)
	var said: Dictionary = JSON.parse_string(json)
	if said.has("error"):
		_title.text = "Nothing to tell"
		_sub.text = said.error
		return true
	told = said
	if visible:
		_show()
	return true


func _show() -> void:
	match what:
		"trace":
			_title.text = "How the infection went"
			_sub.text = "%s, up to %s" % [told.title, _clock().to_lower()]
		"horde", "grew":
			var where: String = told.get("where", "")
			_title.text = "%s undead together" % Look.number(int(told.n)) if told.n > 1 else "Alone among the undead"
			_sub.text = "%s. As of %s" % [where.left(1).to_upper() + where.substr(1), _lower(told.clock)]
		"circle":
			_title.text = told.title
			_sub.text = "%s. %s. As of %s" % [told.sub.left(1).to_upper() + told.sub.substr(1), told.state, _lower(told.clock)]
		_:
			_title.text = told.title
			_sub.text = "%s. As of %s%s" % [told.state, told.clock[0].to_lower() + told.clock.substr(1),
					". %d more are not shown" % told.more if told.more > 0 else ""]
	_kinds_of()
	_people()
	_mark()
	var same := str(told.get("rows", told.get("each", told.get("back", told.get("groups", 0))))) + str(told.get("on", "")) + str(_marked)
	if same == _written:
		return
	_written = same
	var at := _scroll.scroll_vertical
	for c in _body.get_children():
		_body.remove_child(c)
		c.queue_free()
	match what:
		"trace":
			_trace()
		"circle":
			_circle()
		"horde":
			_horde()
		"grew":
			_grew()
		_:
			_lines()
	(func() -> void: _scroll.scroll_vertical = at).call_deferred()


static func _lower(clock: String) -> String:
	return clock.left(1).to_lower() + clock.substr(1)


func _clock() -> String:
	return Hud.clock(sim.minute())


func _kinds_of() -> void:
	for c in _kinds.get_children():
		_kinds.remove_child(c)
		c.queue_free()
	var all := [["family", "Family"], ["circle", "Everyone"], ["these", "Compare"], ["trace", "Infection"]]
	if undead >= 0 and up:
		all.append(["horde", "As one of the undead"])
	if what in ["horde", "grew"]:
		all = [["horde", "Who they were"], ["grew", "How they met"], ["trace", "Infection"]]
	for k: Array in all:
		if k[0] != what and (k[0] == "family" and alone or k[0] == "trace" and not ill):
			continue
		_kinds.add_child(TownCard._link_to(k[1], func() -> void: open(kind, id, k[0]), what == k[0]))


# --- whose lines they are -------------------------------------------------------

func _people() -> void:
	for c in _faces.get_children():
		_faces.remove_child(c)
		c.queue_free()
	var lanes: Array = told.get("lanes", [])
	_faces_in.visible = not lanes.is_empty()
	if lanes.is_empty():
		return
	for l: Dictionary in lanes:
		var f := Face.make(l, func(g: Face) -> void:
			_marked = -1 if _marked == int(g.who.id) else int(g.who.id)
			_show())
		f.chosen = int(l.id) == (_marked if _marked >= 0 else int(told.id))
		f.custom_minimum_size.x = clampf((size.x - 24.0) / (lanes.size() + (1 if what == "these" else 0)), 46.0, 74.0)
		_faces.add_child(f)
	if what == "these" and lanes.size() < 8:
		var more := Button.new()
		more.focus_mode = FOCUS_NONE
		more.text = "+"
		more.tooltip_text = "Put someone beside them"
		more.add_theme_font_size_override("font_size", 26)
		more.custom_minimum_size = Vector2(Face.SIDE, Face.SIDE)
		more.size_flags_vertical = SIZE_SHRINK_BEGIN
		more.pressed.connect(func() -> void: picking.emit())
		_faces.add_child(more)


## The one whose line was touched: who that is, and the way to them.
func _mark() -> void:
	for c in _focus.get_children():
		_focus.remove_child(c)
		c.queue_free()
	var lanes: Array = told.get("lanes", []).filter(func(l: Dictionary) -> bool: return int(l.id) == _marked)
	_focus.visible = not lanes.is_empty()
	if lanes.is_empty():
		return
	var l: Dictionary = lanes[0]
	var how: String = {"well": "", "apart": "", "turned": ", up again"}.get(l.how, ", " + (l.note if l.note != "" else str(l.how)))
	var says := Look.label("%s, %d%s%s" % [l.name, int(l.age), ", " + l.tie if l.tie != "" else "", how], 16)
	says.size_flags_vertical = SIZE_SHRINK_CENTER
	_focus.add_child(says)
	_focus.add_child(TownCard._link_to("Follow", func() -> void: wanted.emit(0, int(l.id)), false))
	if what == "these" and these.size() > 1:
		_focus.add_child(TownCard._link_to("Take away", func() -> void:
			these.erase(int(l.id))
			_marked = -1
			ask(), false))


# --- lines side by side ----------------------------------------------------------

func _lines() -> void:
	if told.rows.is_empty():
		_body.add_child(Look.label("Nothing that parted them or befell them so far.", 16, Look.FAINT))
		return
	var v := LinesView.new()
	v.page = self
	v.custom_minimum_size.x = _scroll.size.x - 8
	_body.add_child(v)
	v.lay(told, _marked)


class LinesView:
	extends Control
	const NEAR := 7.0

	var page: LinesPage
	var _rows: Array
	var _lanes: Array
	var _ids: Array[int] = []
	## Where each line is after each row (NAN where there is none), and how high the rows are.
	var _x: Array[PackedFloat32Array] = []
	var _y := PackedFloat32Array()
	var _homes := PackedFloat32Array()
	var _marked := -1
	var _whose := -1
	var _wide := 0.0
	var _end := 0.0

	func lay(told: Dictionary, marked: int) -> void:
		_rows = told.rows
		_lanes = told.lanes
		_marked = marked
		_whose = int(told.id)
		var n := _lanes.size()
		for l: Dictionary in _lanes:
			_ids.append(int(l.id))
		_wide = clampf(n * 21.0 + 6.0, 40.0, custom_minimum_size.x * 0.36)
		for k in n:
			_homes.append(LEFT + 8 + (_wide - 16) * (k + 0.5) / n)
		var to := LEFT + _wide + 8.0
		var y := 40.0
		var day := ""
		var before := -1.0
		var hour := ""
		var tick := -1.0
		for r: Dictionary in _rows:
			if before >= 0.0: # (a long while without a word is seen as one)
				y += minf(26.0, 5.0 * log(1.0 + (r.tick - before) / 12.0) / log(2.0))
			before = r.tick
			if r.day != day:
				y += 20.0 if day != "" else 4.0
				_label(Vector2(0, y - 8), r.day.to_upper(), 13)
				y += 12.0
				day = r.day
			if r.hour != hour or r.tick != tick:
				_label(Vector2(0, y), r.hour, 15)
			hour = r.hour
			tick = r.tick
			var t := RichTextLabel.new()
			t.bbcode_enabled = true
			t.fit_content = true
			t.scroll_active = false
			t.meta_underlined = false
			t.mouse_filter = MOUSE_FILTER_PASS
			t.position = Vector2(to, y)
			t.size = Vector2(custom_minimum_size.x - to, 0)
			t.custom_minimum_size.x = t.size.x
			t.add_theme_font_size_override("normal_font_size", 16)
			t.add_theme_font_size_override("bold_font_size", 16)
			var head := TownCard.linked(r.head)
			if r.kind in ["death", "fell", "start", "parted", "gone"]:
				head = "[b]%s[/b]" % head
			t.text = head + ("\n[color=%s]%s[/color]" % [TownCard.KNOW, TownCard.linked(r.note, TownCard.KNOW)] if r.note != "" else "")
			t.meta_clicked.connect(func(m: Variant) -> void:
				var p := str(m).split(":")
				page.wanted.emit(Card.KINDS.find(p[0]), int(p[1])))
			add_child(t)
			_y.append(y + 11.0)
			_x.append(_places(r))
			y += maxf(float(t.get_content_height()), 24.0) + 10.0
		_end = y + 26.0
		_label(Vector2(0, y + 14.0), "now", 15)
		custom_minimum_size.y = _end + 20.0

	func _label(at: Vector2, text: String, size_: int) -> void:
		var l := Look.label(text, size_, Look.FAINT)
		l.position = at
		add_child(l)

	## Lines of those who are together run close, each group about where its own places are.
	func _places(r: Dictionary) -> PackedFloat32Array:
		var out := PackedFloat32Array()
		out.resize(_ids.size())
		out.fill(NAN)
		var groups := []
		for s: Array in r.sides:
			var of: Array = s.map(func(p: float) -> int: return _ids.find(int(p)))
			of.sort()
			var mid := 0.0
			for k: int in of:
				mid += _homes[k] / of.size()
			groups.append([mid, of])
		groups.sort_custom(func(a: Array, b: Array) -> bool: return a[0] < b[0])
		# (not over one another: from the left, then back from the right)
		var gap := 15.0
		var least := LEFT + 6.0
		for g: Array in groups:
			var half: float = (g[1].size() - 1) * NEAR / 2
			g[0] = maxf(g[0], least + half)
			least = g[0] + half + gap
		var most := LEFT + _wide
		for k in range(groups.size() - 1, -1, -1):
			var half: float = (groups[k][1].size() - 1) * NEAR / 2
			groups[k][0] = minf(groups[k][0], most - half)
			most = groups[k][0] - half - gap
		for g: Array in groups:
			for k in g[1].size():
				out[g[1][k]] = g[0] + (k - (g[1].size() - 1) / 2.0) * NEAR
		return out

	func _hue(row: int, lane: int) -> Color:
		var r: Dictionary = _rows[row]
		var p := _ids[lane]
		if r.up.any(func(q: float) -> bool: return int(q) == p):
			return UP
		for s: Array in r.sides:
			if s.any(func(q: float) -> bool: return int(q) == p):
				return WITH if s.any(func(q: float) -> bool: return int(q) == _whose) else APART
		return APART

	func _draw() -> void:
		for k in _ids.size():
			var strong := _marked < 0 or _marked == _ids[k]
			var thick := (4.0 if _marked == _ids[k] else 3.0)
			# from their face down to where it begins
			var x := _x[0][k]
			var face := page.face_at(k) - global_position.x
			if is_finite(x):
				_curve(Vector2(face, 0), Vector2(x, _y[0]), _shade(_hue(0, k), strong), thick * 0.6)
			for j in _rows.size():
				var from := _x[j][k]
				if not is_finite(from):
					continue
				var y0 := _y[j]
				var y1: float = _y[j + 1] if j + 1 < _rows.size() else _end
				var hue := _shade(_hue(j, k), strong)
				var was: float = _x[j - 1][k] if j > 0 else from
				if is_finite(was) and absf(was - from) > 0.5:
					var bend := minf(24.0, (y1 - y0) * 0.8)
					_curve(Vector2(was, y0), Vector2(from, y0 + bend), hue, thick)
					y0 += bend
				draw_line(Vector2(from, y0 - 0.5), Vector2(from, y1 + 0.5), hue, thick, true)
		for j in _rows.size():
			_events(j)

	func _shade(c: Color, strong: bool) -> Color:
		return c if strong else Color(c.lerp(Color(0.10, 0.11, 0.12), 0.68), 1.0)

	func _curve(a: Vector2, b: Vector2, c: Color, thick: float) -> void:
		var all := PackedVector2Array()
		for k in 13:
			var t := k / 12.0
			all.append(Vector2(lerpf(a.x, b.x, smoothstep(0.0, 1.0, t)), lerpf(a.y, b.y, t)))
		draw_polyline(all, c, thick, true)

	## Where a line is when something befalls it: after it, or where it was if that ended it.
	func _at(row: int, p: int) -> Vector2:
		var k := _ids.find(p)
		if k < 0:
			return Vector2.INF
		var x: float = _x[row - 1][k] if row > 0 and is_finite(_x[row - 1][k]) else _x[row][k]
		return Vector2(x, _y[row]) if is_finite(x) else Vector2.INF

	func _events(j: int) -> void:
		var r: Dictionary = _rows[j]
		var by := _at(j, int(r.by)) if r.by != null else Vector2.INF
		for q: float in r.who:
			var at := _at(j, int(q))
			if not at.is_finite():
				continue
			if by.is_finite() and absf(by.x - at.x) > 1.0 and r.kind in ["news", "bitten", "rescue"]:
				draw_dashed_line(by, at, {"news": NEWS, "rescue": Look.GOOD}.get(r.kind, Look.UNDEAD), 2.0, 4.0)
			match r.kind:
				"bitten":
					draw_circle(at, 5.0, Color(0.07, 0.08, 0.09))
					draw_circle(at, 3.8, Look.UNDEAD)
				"death", "fell":
					for d: Vector2 in [Vector2(5, 5), Vector2(5, -5)]:
						draw_line(at - d, at + d, Color(0.07, 0.08, 0.09), 5.0, true)
						draw_line(at - d, at + d, Look.UNDEAD, 2.4, true)
				"gone":
					draw_circle(at, 5.0, Color(0.07, 0.08, 0.09))
					draw_arc(at, 4.2, 0, TAU, 20, Look.GOOD, 2.0, true)
				"news":
					draw_circle(at, 3.0, NEWS)
				"rescue":
					draw_circle(at, 5.0, Color(0.07, 0.08, 0.09))
					draw_circle(at, 3.8, Look.GOOD)


## The middle of a face at the top.
func face_at(k: int) -> float:
	var f: Control = _faces.get_child(k)
	return f.global_position.x + f.size.x / 2 if f.size.x > 0.0 else _faces_in.global_position.x + (k + 0.5) * f.custom_minimum_size.x


# --- everybody somebody has to do with ---------------------------------------------

func _heading(text: String, more := "") -> void:
	var line := ColorRect.new()
	line.color = Color(1, 1, 1, 0.11)
	line.custom_minimum_size.y = 1
	var gap := Control.new()
	gap.custom_minimum_size.y = 6
	_body.add_child(gap)
	_body.add_child(line)
	var row := HFlowContainer.new()
	row.add_theme_constant_override("h_separation", 9)
	_body.add_child(row)
	var l := Look.label(text, 18)
	l.add_theme_font_override("font", load(TownHud.BOLD))
	row.add_child(l)
	if more != "":
		row.add_child(Look.label(more, 16, Look.FAINT))


func _circle() -> void:
	if told.groups.is_empty():
		_note("Nobody that the record tells of.")
	for g: Dictionary in told.groups:
		_heading(g.head, g.note)
		for p: Dictionary in g.rows:
			_body.add_child(Face.row_of(p, "%s, %d" % [p.name, int(p.age)], p["is"], func() -> void: wanted.emit(0, int(p.id))))
		if g.more > 0:
			_note("and %s more%s" % [Look.number(int(g.more)), " from there" if g.kind == "work" else ""])
		if g.kind == "met":
			var beside := TownCard._link_to("Their days side by side", func() -> void: open(kind, id, "company"), false)
			beside.size_flags_horizontal = SIZE_SHRINK_BEGIN
			_body.add_child(beside)


# --- the way of an infection -------------------------------------------------------

func _note(text: String) -> void:
	var l := Look.label(text, 16, Look.FAINT)
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_body.add_child(l)


func _trace() -> void:
	if told.back.is_empty() and told.on.is_empty():
		_note("%s is not known to carry an infection." % told.title)
		return
	_note("Where it came from")
	var back: Array = told.back.duplicate()
	back.reverse()
	if back.is_empty():
		_note("Not in the record")
	for k in back.size():
		_body.add_child(_carrier(back[k], k > 0))
	var on: Array = told.on
	if on.is_empty():
		_note("\nIt is not known to have gone on from there.")
		return
	var n := int(told.reached)
	var up := int(told.turned)
	var far: bool = on.size() < n or not told.whole
	_note("\nWhere it went%s%s" % [": %s%s people in all" % ["" if told.whole else "at least ", Look.number(n)] if far else "",
			"" if up == 0 else (", and %s got up again" % ("all" if n > 1 else "it") if up == n else ", and %s got up again" % Look.number(up)) if far else ""])
	for p: Dictionary in on:
		var c := _carrier(p, false)
		var in_ := MarginContainer.new()
		in_.add_theme_constant_override("margin_left", 26)
		in_.add_child(c)
		_body.add_child(in_)


func _carrier(p: Dictionary, joined: bool) -> Control:
	var text: String = p.text
	if p.clock != "":
		text = "%s. %s" % [p.clock, text]
	var r := Face.row(p, "%s, %d" % [p.name, int(p.age)], text, func() -> void: wanted.emit(0, int(p.id)))
	if joined:
		r.draw.connect(func() -> void: r.draw_line(Vector2(25, -8), Vector2(25, 6), Look.UNDEAD, 2.0))
	return r


## "her son" as "Son".
static func _bare(tie: String) -> String:
	return tie.get_slice(" ", tie.get_slice_count(" ") - 1).capitalize()


# --- a crowd of the undead -----------------------------------------------------------

## By what they had in common, and what each of them was.
func _horde() -> void:
	if told.each.size() < 2:
		_note("\nIt is with none of the others now.")
	var rare := {}
	for p: Dictionary in told.each:
		if p.get("known_for") != null:
			rare[p.known_for] = rare.get(p.known_for, 0) + 1
	for k: String in rare:
		var kind_ := k.get_slice(":", 0).trim_prefix("a ")
		_note("%s%s:%s" % [kind_.capitalize(), " (%d of them)" % rare[k] if rare[k] > 1 else "", k.get_slice(":", 1)])
	for g: Dictionary in told.bonds:
		_heading(g.head, str(g.who.size()) if g.who.size() > 2 else "")
		var two := GridContainer.new()
		two.columns = 2
		_body.add_child(two)
		for w: Dictionary in g.who.slice(0, 24):
			var p: Dictionary = told.each[int(w.at)].merged({"how": "turned"})
			var says: String = w["is"].left(1).to_upper() + w["is"].substr(1)
			if p.get("variant") != null:
				says += ", now a " + p.variant
			var r := Face.row(p, "%s%s" % [p.name, ", %d" % int(p.age) if p.age != null else ""], says,
					func() -> void: wanted.emit(1, int(p.z)), 42.0, Face.TIE)
			r.size_flags_horizontal = SIZE_EXPAND_FILL
			two.add_child(r)
		if g.who.size() > 24:
			_note("and %d more" % (g.who.size() - 24))


func _grew() -> void:
	if told.each.is_empty():
		_note("\nIt is with none of the others now.")
		return
	var v := HordeView.new()
	v.custom_minimum_size = Vector2(_scroll.size.x - 8, 0)
	_body.add_child(v)
	v.lay(told)
	_heading("How each came to it")
	for p: Dictionary in told.each.slice(0, 60):
		var text: String = "Up since " + p.up_clock[0].to_lower() + p.up_clock.substr(1)
		if p.get("rose") != null:
			text += ", %s" % p.rose
		if p.get("tie") != null:
			text += ". %s of one of the others, who %s them" % [_bare(p.tie), "scratched" if p.by_scratch else "bit"]
		elif p.by != null:
			text += ". %s by one of the others" % ("Scratched" if p.by_scratch else "Bitten")
		for way: Array in [["Bit", int(p.bit)], ["Scratched", int(p.scratched)]]:
			if way[1] > 0:
				text += ". %s %s of them" % [way[0], "one" if way[1] == 1 else str(way[1])]
		var of: Dictionary = p.duplicate()
		of.how = "turned"
		if p.get("variant") != null:
			text = "Up as a %s. %s" % [p.variant, text]
		_body.add_child(Face.row(of, "%s%s" % [p.name, ", %d" % int(p.age) if p.age != null else ""], text,
				func() -> void: wanted.emit(1, int(p.z))))
	if told.each.size() > 60:
		_note("and %d more" % (told.each.size() - 60))


## Each of them a thin line from where they got up, all running together into the crowd.
class HordeView:
	extends Control
	const HIGH := 420.0

	var _each: Array
	var _when: Array = []
	var _y := {}
	var _up_x := PackedFloat32Array()

	func lay(told: Dictionary) -> void:
		_each = told.each
		var ticks := {}
		for p: Dictionary in _each:
			ticks[int(p.up)] = true
			ticks[int(p.since)] = true
		_when = ticks.keys()
		_when.sort()
		var first: int = _when[0]
		var all := maxf(float(_when[-1] - first), 1.0)
		var high := clampf(120.0 + _when.size() * 9.0, 160.0, HIGH)
		# (half by the time, half one after another: what happens within an hour is seen beside days)
		for k in _when.size():
			var t: int = _when[k]
			_y[t] = 14.0 + high * (0.4 * (t - first) / all + 0.6 * k / maxf(_when.size() - 1, 1.0))
		var wide := custom_minimum_size.x - LEFT - 96.0
		for k in _each.size():
			# (neighbors in time are not neighbors here, or they would all lean one way)
			_up_x.append(LEFT + 12.0 + wide * fmod(0.5 + k * 0.618034, 1.0))
		custom_minimum_size.y = high + 60.0
		var last := -99.0
		var day := ""
		for p: Dictionary in _each:
			var y: float = _y[int(p.up)]
			var c: PackedStringArray = p.up_clock.split(", ")
			if y - last > 19.0:
				_label(Vector2(0, y - 10), c[0] if c[0] != day else c[1], c[0] != day)
				day = c[0]
				last = y
		last = -99.0
		for g: Array in told.grew:
			var y: float = _y[int(g[0])]
			if y - last > 19.0 or g == told.grew[-1]:
				_label(Vector2(custom_minimum_size.x - 84, maxf(y, last + 17.0) - 10), "%s  %d" % [g[1].get_slice(", ", 1), int(g[2])], false)
				last = maxf(y, last + 17.0)

	func _label(at: Vector2, text: String, strong: bool) -> void:
		var l := Look.label(text, 15, Look.PAPER if strong else Look.FAINT)
		l.position = at
		add_child(l)

	func _draw() -> void:
		var mid := LEFT + 12.0 + (custom_minimum_size.x - LEFT - 96.0) / 2.0
		var foot := custom_minimum_size.y - 20.0
		var n := _each.size()
		var step := minf(3.0, 90.0 / n)
		for k in n:
			var p: Dictionary = _each[k]
			var x := _up_x[k]
			var y0: float = _y[int(p.up)]
			var y1: float = maxf(_y[int(p.since)], y0)
			var to := mid + (k - (n - 1) / 2.0) * step
			var c := Color(UP.lerp(Look.UNDEAD, 0.25 + 0.5 * fmod(k * 0.37, 1.0)), 0.85)
			var line := PackedVector2Array([Vector2(x, y0)])
			for j in 13:
				var t := j / 12.0
				line.append(Vector2(lerpf(x, to, smoothstep(0.0, 1.0, t)), lerpf(maxf(y0, y1 - 46.0), y1 + 6.0, t)))
			line.append(Vector2(to, foot))
			draw_polyline(line, c, 1.5, true)
			draw_circle(Vector2(x, y0), 3.0, Look.UNDEAD if p.by == null else WITH)
