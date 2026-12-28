class_name ReportPage
extends PanelContainer
## What came of it all (sim-host `story::report`), from the whole county down to those the player followed,
## and at the end how it spread and where it began. It can be read at any time: what is still going on is
## told as of now, and what one had asked not to be told is kept back until one closes the book.

signal wanted(kind: int, id: int)
signal closed
signal details_wanted
## To see the county from the first hour to now.
signal playback_wanted(turns: Array, book_closed: bool)
## It is open, over the crossing that a run is begun at, or it is not.
signal shown(on: bool)

const ALIVE := Color("c98f2e")
const OUT := Color("12a091")
const DEAD_ := Color("c5533f")
const BACK := Color("0d0f12")
## So many towns are told of before one asks for the rest.
const TOWNS := 5
## Of a long chain, so many at either end.
const ENDS := 4
const PLACES: Array[String] = ["emergency_room", "closed_doors", "one_shift", "county_line", "patient_zero"]

var sim: SimHost
var told := {}
var where := ""
var followed: Array = []

var _asked := -1
var _book_closed := false
var _all_towns := false
var _scroll := ScrollContainer.new()
var _body := VBoxContainer.new()
## The town itself shows through at the top.
var _town := Backdrop.new()
## What the place that shows is called.
var place := "The same crossing"


func _init(host: SimHost) -> void:
	sim = host
	visible = false


func _ready() -> void:
	add_theme_stylebox_override("panel", StyleBoxEmpty.new())
	add_child(_town)
	_town.low = 0.47
	Look.thin(_scroll)
	_scroll.get_v_scroll_bar().value_changed.connect(func(y: float) -> void: _town.depth = clampf(y / 260.0, 0.0, 1.0))
	_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	add_child(_scroll)
	var in_ := MarginContainer.new()
	in_.size_flags_horizontal = SIZE_EXPAND_FILL
	_scroll.add_child(in_)
	in_.add_child(_body)
	_body.add_theme_constant_override("separation", 5)
	resized.connect(func() -> void:
		# (a page of a book, and no wider)
		var side := maxf(16.0, (size.x - 620.0) / 2)
		in_.add_theme_constant_override("margin_left", side)
		in_.add_theme_constant_override("margin_right", side)
		in_.add_theme_constant_override("margin_top", 18)
		in_.add_theme_constant_override("margin_bottom", 40))


## `name_`: what the county is called; `people`: those the player followed.
func open(name_: String, people: Array) -> void:
	where = name_
	followed = people
	told = {}
	_all_towns = false
	_book_closed = false
	reveal(true)
	_clear()
	_say("Looking through the record", 17, Look.FAINT)
	_ask()


func reveal(on: bool) -> void:
	if on != visible:
		visible = on
		shown.emit(on)


func close() -> void:
	reveal(false)
	closed.emit()


func _ask() -> void:
	_asked = sim.ask(JSON.stringify({"do": "report", "name": where, "people": followed, "closed": _book_closed}))


func take(number: int, json: String) -> bool:
	if number != _asked:
		return false
	_asked = -1
	var said: Variant = JSON.parse_string(json)
	if not said is Dictionary or said.has("error"):
		_clear()
		_say("There is nothing to tell yet.", 17, Look.FAINT)
		_foot()
		return true
	told = said
	if visible:
		_show()
	return true


func _clear() -> void:
	for c in _body.get_children():
		_body.remove_child(c)
		c.queue_free()


func _say(text: String, large := 16, color := Look.PAPER, bold := false) -> Label:
	var l := Look.label(text, large, color)
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	if bold:
		l.add_theme_font_override("font", load(TownHud.BOLD))
	_body.add_child(l)
	return l


func _gap(high: float) -> void:
	var g := Control.new()
	g.custom_minimum_size.y = high
	_body.add_child(g)


func _heading(text: String, more := "") -> void:
	_gap(16)
	var line := ColorRect.new()
	line.color = Color(1, 1, 1, 0.13)
	line.custom_minimum_size.y = 1
	_body.add_child(line)
	_gap(2)
	_say(text, 21, Look.PAPER, true)
	if more != "":
		_say(more, 16, Look.FAINT)


func _link(text: String, done: Callable) -> void:
	var b := TownCard._link_to(text, done, false)
	b.size_flags_horizontal = SIZE_SHRINK_BEGIN
	_body.add_child(b)


## "A, B and C"
static func _join(all: Array) -> String:
	return all[0] if all.size() == 1 else "%s and %s" % [", ".join(all.slice(0, -1)), all[-1]] if not all.is_empty() else ""


static func _n(x: float) -> String:
	return Look.number(int(x))


static func _how(p: Dictionary) -> String:
	return "dead" if p.get("dead", false) else p.get("how", "well") if p.get("how") != "alive" else "well"


func _row(p: Dictionary, text: String) -> void:
	_body.add_child(Face.row(p.merged({"how": _how(p)}, true), "%s, %d" % [p.name, int(p.age)], text, func() -> void: wanted.emit(0, int(p.id)), 44.0))


func _show() -> void:
	var at := _scroll.scroll_vertical
	_clear()
	var top := HBoxContainer.new()
	_body.add_child(top)
	var kicker := Look.kicker("The closing report" if told.outcome != "open" or _book_closed else "The report so far")
	kicker.size_flags_horizontal = SIZE_EXPAND_FILL
	kicker.size_flags_vertical = SIZE_SHRINK_CENTER
	top.add_child(kicker)
	top.add_child(TownCard._link_to("Close", close, false))
	_gap(maxf(size.y * 0.36 - 60.0, 90.0))
	_body.add_child(Look.kicker("%s, %s" % [place, told.clock.get_slice(",", 0)]))
	_county()
	_people()
	_headlines()
	_towns()
	_homes()
	_turns()
	_spread()
	_foot()
	(func() -> void: _scroll.scroll_vertical = at).call_deferred()


func _county() -> void:
	var first: Dictionary = told.headlines[0]
	_body.add_child(Look.bold(first.head, 40))
	_say(first.text, 18)
	_gap(6)
	var c: Dictionary = told.county
	var bar := Fates.new()
	bar.custom_minimum_size.y = 16
	bar.of = [c.living, c.gone, c.dead]
	_body.add_child(bar)
	var key := HFlowContainer.new()
	key.add_theme_constant_override("h_separation", 18)
	_body.add_child(key)
	for k: Array in [["alive here", c.living, ALIVE], ["got out", c.gone, OUT], ["dead", c.dead, DEAD_]]:
		var one := HBoxContainer.new()
		var dot := ColorRect.new()
		dot.color = k[2]
		dot.custom_minimum_size = Vector2(11, 11)
		dot.size_flags_vertical = SIZE_SHRINK_CENTER
		one.add_child(dot)
		one.add_child(Look.label("%s %s" % [_n(k[1]), k[0]], 17))
		key.add_child(one)
	if told.days.size() > 2 and told.days.any(func(d: Dictionary) -> bool: return d.undead > 1):
		_gap(10)
		_say("The undead in the county, day by day", 16, Look.FAINT)
		var v := Curve_.new()
		v.days = told.days
		v.custom_minimum_size.y = 128
		_body.add_child(v)
	if told.told:
		_gap(6)
		var b := Look.button("Play the county back", func() -> void: playback_wanted.emit(told.turns, _book_closed))
		b.custom_minimum_size.y = 48
		_body.add_child(b)


func _people() -> void:
	_heading("Those you followed")
	if told.people.is_empty():
		_say("Nobody in particular. Mark somebody on their sheet, or stay with them for a while, and what became of them is told here.", 16, Look.FAINT)
	for p: Dictionary in told.people:
		var text: String = p.state.left(1).to_upper() + p.state.substr(1)
		text += _infection(p)
		var f: Dictionary = p.family
		if f.n > 1 and not (f.dead == 0 and "whole family" in p.state):
			text += ". " + ("All %d of the family are alive" % f.n if f.dead == 0 else "All %d of the family are dead" % f.n if f.dead == f.n else "%d of the family of %d %s dead" % [f.dead, f.n, "is" if f.dead == 1 else "are"])
		_row(p, text)


## From whom it came to somebody, back to where it began, and to how many it went on.
static func _infection(p: Dictionary) -> String:
	var back: Array = p.get("chain", [])
	var on := _n(p.get("reached", 0))
	var first: bool = p.get("first", false) # (or how it reached the last of them is not in the record)
	match back.size():
		0:
			return ""
		1:
			return (". One of the first cases" if first else ". How it reached them is not in the record") + ("" if on == "0" else ": it went on to %s more" % on)
		2:
			return ". They had it from %s%s" % [back[1].name, ", one of the first" if first else ""] + ("" if on == "0" else ", and it went on to %s more" % on)
	return ". They had it from %s. %s %s and went through %d others" % [back[1].name, "It began with" if first else "The record traces it to", back[-1].name, back.size() - 2] + ("" if on == "0" else ". From them it went on to %s more" % on)


func _headlines() -> void:
	if told.headlines.size() < 2:
		return
	_heading("What will be remembered")
	for h: Dictionary in told.headlines.slice(1):
		_gap(4)
		_say(h.head, 19, Look.PAPER, true)
		_say(h.text, 16, Look.FAINT)
		if h.people.is_empty():
			continue
		var faces := HFlowContainer.new()
		_body.add_child(faces)
		for p: Dictionary in h.people:
			var of: Dictionary = p.merged({"first": p.name.get_slice(" ", 0), "note": str(int(p.age)), "how": _how(p)}, true)
			faces.add_child(Face.make(of, func(f: Face) -> void: wanted.emit(0, int(f.who.id))))


func _towns() -> void:
	if told.towns.is_empty():
		return
	_heading("Town by town", "Those who lived there, and how it stands now")
	var all: Array = told.towns.duplicate()
	all.sort_custom(func(a: Dictionary, b: Dictionary) -> bool: return a.people > b.people)
	for t: Dictionary in all if _all_towns else all.slice(0, TOWNS):
		_gap(3)
		var row := HBoxContainer.new()
		var name_ := Look.label(t.name, 18)
		name_.size_flags_horizontal = SIZE_EXPAND_FILL
		row.add_child(name_)
		row.add_child(Look.label(t.word, 16, Look.UNDEAD if t.undead > 0 else Look.FAINT))
		_body.add_child(row)
		var bar := Fates.new()
		bar.custom_minimum_size.y = 8
		bar.of = [t.living, t.gone, t.dead]
		_body.add_child(bar)
		_say("%s alive, %s got out, %s dead" % [_n(t.living), _n(t.gone), _n(t.dead)], 15, Look.FAINT)
	if all.size() > TOWNS and not _all_towns:
		_link("%d smaller places" % (all.size() - TOWNS), func() -> void:
			_all_towns = true
			_show())


func _homes() -> void:
	var h: Dictionary = told.homes
	_heading("Households", "Of those of two or more")
	for k: Array in [[h.whole, "lost nobody"], [h.broken, "lost somebody"], [h.none, "are no more"]]:
		var row := HBoxContainer.new()
		var n := Look.label(_n(k[0]), 20)
		n.add_theme_font_override("font", load(TownHud.BOLD))
		n.custom_minimum_size.x = 66
		n.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
		row.add_child(n)
		row.add_child(Look.label(k[1] if k[0] != 1 else k[1].replace("are no", "is no"), 17))
		_body.add_child(row)
	if h.bereaved > 0:
		_say("%s %s without somebody they lived with." % [_n(h.bereaved), "goes on" if h.bereaved == 1 else "go on"], 16, Look.FAINT)
	if h.orphans.is_empty():
		return
	_gap(6)
	_say("Children who lost every grown-up of theirs", 18, Look.PAPER, true)
	var kept: Array = h.orphans.filter(func(p: Dictionary) -> bool: return p.with != null)
	for p: Dictionary in kept.slice(0, 8):
		_row(p, "Lives with %s for good" % p.with.name)
	if kept.size() > 8:
		_say("and %d more who have a new home" % (kept.size() - 8), 16, Look.FAINT)
	var none: Array = h.orphans.filter(func(p: Dictionary) -> bool: return p.with == null)
	if not none.is_empty():
		_say("%s with nobody of their own yet:" % ("One is" if none.size() == 1 else "%d are" % none.size()), 16, Look.FAINT)
		var faces := HFlowContainer.new()
		_body.add_child(faces)
		for p: Dictionary in none.slice(0, 12):
			faces.add_child(Face.make(p.merged({"first": p.name.get_slice(" ", 0), "note": str(int(p.age)), "how": "well"}, true), func(f: Face) -> void: wanted.emit(0, int(f.who.id))))
		if none.size() > 12:
			_say("and %d more" % (none.size() - 12), 16, Look.FAINT)


func _turns() -> void:
	_heading("How it went")
	var day := ""
	for t: Dictionary in told.turns:
		if t.day != day:
			day = t.day
			_gap(4)
			_say(day.to_upper(), 14, Look.FAINT)
		var row := HBoxContainer.new()
		row.add_theme_constant_override("separation", 12)
		var hour := Look.label(t.hour, 16, Look.FAINT)
		hour.size_flags_vertical = SIZE_SHRINK_BEGIN
		hour.custom_minimum_size.x = 42
		row.add_child(hour)
		var l := Look.label(t.text, 17)
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		l.size_flags_horizontal = SIZE_EXPAND_FILL
		row.add_child(l)
		_body.add_child(row)


func _spread() -> void:
	_heading("How it spread")
	if not told.told:
		_say("You asked not to be told how it began, and it is not over. To close the book tells you. You can play the county back then, too. The simulation stays, and you can go on.", 16, Look.FAINT)
		_body.add_child(Look.button("Close the book", func() -> void:
			_book_closed = true
			_ask()))
		return
	if told.has("began"):
		var b: Dictionary = told.began
		for k: PackedStringArray in sim.beginnings():
			if k[0] == b.origin:
				_say(k[1], 19, Look.PAPER, true)
		_say(b.text, 17)
		for p: Dictionary in b.people.slice(0, 3 if b.people.size() > 4 else 4):
			_row(p, "Nobody had it from them" if p.reached == 0 else "%s had it from them, or from those they gave it to" % _n(p.reached))
		if b.people.size() > 4:
			_say("and %d more" % (b.people.size() - 3), 16, Look.FAINT)
	var s: Dictionary = told.spread
	if s.had_it < 2:
		return
	_gap(8)
	_say("From hand to hand", 18, Look.PAPER, true)
	_say("%s had it in all. How many were the first, how many had it from those, and so on:" % _n(s.had_it), 16, Look.FAINT)
	var c := Columns.new()
	c.of = s.generations
	c.custom_minimum_size.y = 118
	_body.add_child(c)
	var chain: Array = s.longest
	if chain.size() > 2:
		_gap(8)
		_say("The longest way it went", 18, Look.PAPER, true)
		for k in chain.size():
			if chain.size() > 2 * ENDS + 1 and k == ENDS:
				_say("then %d more" % (chain.size() - 2 * ENDS), 16, Look.FAINT)
			if chain.size() > 2 * ENDS + 1 and k >= ENDS and k < chain.size() - ENDS:
				continue
			_row(chain[k], "%s. %s" % [chain[k].clock, chain[k].text])
			if k > 0 and (chain.size() <= 2 * ENDS + 1 or k != chain.size() - ENDS):
				var r: Control = _body.get_child(-1)
				r.draw.connect(func() -> void: r.draw_line(Vector2(30, -9), Vector2(30, 5), Look.UNDEAD, 2.0))


func _foot() -> void:
	_gap(22)
	_body.add_child(Look.button("About this simulation", func() -> void: details_wanted.emit()))
	_body.add_child(Look.button("Back to the county", close))


## Alive, got out, dead: all of them side by side.
class Fates:
	extends Control
	var of: Array

	func _draw() -> void:
		var all: float = maxf(of[0] + of[1] + of[2], 1.0)
		var shown := of.filter(func(x: float) -> bool: return x > 0).size()
		var room := size.x - 2.0 * maxi(shown - 1, 0)
		var x := 0.0
		for k in 3:
			if of[k] <= 0:
				continue
			var wide := maxf(room * of[k] / all, 2.0)
			draw_rect(Rect2(x, 0, minf(wide, size.x - x), size.y), [ALIVE, OUT, DEAD_][k])
			x += wide + 2.0


## The undead by day. Touched, it tells of a day.
class Curve_:
	extends Control
	const FOOT := 20.0
	var days: Array
	var _on := -1

	func _at(k: int, most: float) -> Vector2:
		var from: float = days[0].tick
		var span: float = maxf(days[-1].tick - from, 1.0)
		return Vector2(4 + (size.x - 8) * (days[k].tick - from) / span, size.y - FOOT - (size.y - FOOT - 24) * days[k].undead / most)

	func _gui_input(e: InputEvent) -> void:
		if e is InputEventMouseMotion or e is InputEventMouseButton and e.pressed:
			var best := INF
			for k in days.size():
				var far := absf(_at(k, 1.0).x - e.position.x)
				if far < best:
					best = far
					_on = k
			queue_redraw()

	func _notification(what: int) -> void:
		if what == NOTIFICATION_MOUSE_EXIT:
			_on = -1
			queue_redraw()

	func _draw() -> void:
		var font: Font = load(TownHud.FONT)
		var top := 0
		for k in days.size():
			if days[k].undead > days[top].undead:
				top = k
		var most := maxf(days[top].undead, 1.0)
		var foot := size.y - FOOT
		draw_line(Vector2(0, foot), Vector2(size.x, foot), Color(1, 1, 1, 0.2), 1.0)
		var line := PackedVector2Array()
		for k in days.size():
			line.append(_at(k, most))
		draw_polyline(line, Look.UNDEAD, 2.0, true)
		var on := _on if _on >= 0 else top
		var at := line[on]
		if _on >= 0:
			draw_line(Vector2(at.x, 18), Vector2(at.x, foot), Color(1, 1, 1, 0.25), 1.0)
		draw_circle(at, 6.0, BACK)
		draw_circle(at, 4.0, Look.UNDEAD)
		var says := "%s: %s" % [days[on].day, Look.number(int(days[on].undead))]
		var wide := font.get_string_size(says, HORIZONTAL_ALIGNMENT_LEFT, -1, 16).x
		draw_string(font, Vector2(clampf(at.x - wide / 2, 0, size.x - wide), maxf(at.y - 10, 14)), says, HORIZONTAL_ALIGNMENT_LEFT, -1, 16, Look.PAPER)
		draw_string(font, Vector2(0, size.y - 3), days[0].day, HORIZONTAL_ALIGNMENT_LEFT, -1, 14, Look.FAINT)
		draw_string(font, Vector2(0, size.y - 3), days[-1].day, HORIZONTAL_ALIGNMENT_RIGHT, size.x, 14, Look.FAINT)


## How many had it at first hand, at second, and so on.
class Columns:
	extends Control
	var of: Array

	func _draw() -> void:
		var font: Font = load(TownHud.FONT)
		var most := 1.0
		for x: float in of:
			most = maxf(most, x)
		var foot := size.y - 20.0
		var step := minf(size.x / of.size(), 44.0)
		var many := step < 30.0
		var told_most := false
		for k in of.size():
			var high := maxf((foot - 20.0) * of[k] / most, 1.5)
			var x := k * step
			draw_rect(Rect2(x, foot - high, step - 2.0, high), DEAD_)
			var peak: bool = of[k] == most and not told_most
			if not many or k == 0 or peak:
				told_most = told_most or peak
				draw_string(font, Vector2(x - 8, foot - high - 4), Look.number(int(of[k])), HORIZONTAL_ALIGNMENT_CENTER, step + 14, 15, Look.PAPER)
		draw_string(font, Vector2(0, size.y - 3), "first", HORIZONTAL_ALIGNMENT_LEFT, -1, 14, Look.FAINT)
		if of.size() > 2:
			draw_string(font, Vector2(0, size.y - 3), "after %d others" % (of.size() - 1), HORIZONTAL_ALIGNMENT_RIGHT, maxf(step * of.size() - 2, 150), 14, Look.FAINT)
