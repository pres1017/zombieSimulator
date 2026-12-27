class_name KeptView
extends ScrollContainer
## In the news: what has happened since one last looked, to those one keeps an eye on and to the county;
## and what one wants to be told of at once (Watching).

signal wanted(kind: int, id: int)
## The camera is to look there.
signal spot(at: Vector2)
## The county's news, to go through one after another, beginning with this one.
signal steps(all: Array, at: int)

## Of one person so much is said here; the rest is in their story.
const OF_ONE := 4

var watching: Watching
var _box := VBoxContainer.new()


func _ready() -> void:
	size_flags_vertical = SIZE_EXPAND_FILL
	horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_box.size_flags_horizontal = SIZE_EXPAND_FILL
	_box.add_theme_constant_override("separation", 2)
	add_child(_box)


func _clear() -> void:
	scroll_vertical = 0
	for c in _box.get_children():
		_box.remove_child(c)
		c.queue_free()


func _text(text: String, size_ := 16, color := Look.PAPER, bold := false) -> Label:
	var l := Look.label(text, size_, color)
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	if bold:
		l.add_theme_font_override("font", load(TownHud.BOLD))
	_box.add_child(l)
	return l


func _part(text: String) -> void:
	var l := _text(text, 15, Look.FAINT)
	l.custom_minimum_size.y = 30
	l.vertical_alignment = VERTICAL_ALIGNMENT_BOTTOM


## A line with its hour at the left, that can be touched.
func _line(hour: String, text: String, done: Callable, big := false) -> void:
	var b := Button.new()
	b.focus_mode = FOCUS_NONE
	for s: String in ["normal", "hover", "pressed"]:
		b.add_theme_stylebox_override(s, Look.box(Color(1, 1, 1, 0.0 if s == "normal" else 0.06), 2, 5))
	var row := HBoxContainer.new()
	row.mouse_filter = MOUSE_FILTER_IGNORE
	row.add_theme_constant_override("separation", 10)
	row.set_anchors_and_offsets_preset(PRESET_FULL_RECT)
	b.add_child(row)
	var t := Look.label(hour, 15, Color(TownCard.TIME))
	t.custom_minimum_size.x = 46
	t.size_flags_vertical = SIZE_SHRINK_BEGIN
	row.add_child(t)
	var l := Look.label(text, 16)
	l.size_flags_horizontal = SIZE_EXPAND_FILL
	l.size_flags_vertical = SIZE_SHRINK_BEGIN
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	if big:
		l.add_theme_font_override("font", load(TownHud.BOLD))
	row.add_child(l)
	l.minimum_size_changed.connect(func() -> void:
		b.custom_minimum_size.y = l.get_combined_minimum_size().y + 5)
	b.custom_minimum_size.y = 28
	b.pressed.connect(done)
	_box.add_child(b)


func wait() -> void:
	_clear()
	_text("...", 16, Look.FAINT)


## `said` is the answer to Watching.question.
func show_since(said: Dictionary) -> void:
	_clear()
	if said.has("error"):
		_text(said.error, 16, Look.FAINT)
		return
	if said.tick <= said.from:
		_text("Nothing yet: you have seen it all, up to %s." % _lower(said.clock), 16, Look.FAINT)
		return
	_text("From %s on: %s" % [_lower(said.clock), said.lasted], 15, Look.FAINT)
	var marked: Array = said.people + said.places
	if marked.is_empty():
		_text("Mark people and places with the ribbon on their sheet, and what happens to them is told here first.", 15, Look.FAINT)
	else:
		_part("Those you marked")
	for p: Dictionary in said.people:
		var id := int(p.id)
		_box.add_child(Face.row(p, "%s, %d" % [p.name, int(p.age)], p.state, func() -> void: wanted.emit(0, id)))
		var own: Array = said.beats.filter(func(b: Dictionary) -> bool:
			return b.all.any(func(q: float) -> bool: return int(q) == id) and b.kind != "learns")
		_beats(own, id)
	for p: Dictionary in said.places:
		var kind := int(p.kind)
		var id := int(p.id)
		_line("", p.name, func() -> void: wanted.emit(kind, id), true)
		_line("", p.state + ("" if p.was == p.state else ". Before: " + p.was.left(1).to_lower() + p.was.substr(1)), func() -> void: wanted.emit(kind, id))
		for e: Dictionary in p.events.slice(-OF_ONE):
			var who := -1 if e.who == null else int(e.who)
			_line(e.hour, e.text, func() -> void: wanted.emit(0 if who >= 0 else kind, who if who >= 0 else id))
	var c: Variant = said.get("county")
	if c == null:
		return
	_part("The county")
	var now := PackedStringArray()
	for w: Array in [["living", "alive"], ["undead", "undead"], ["dead", "dead"], ["gone", "left"]]:
		var by := int(c["is"][w[0]]) - int(c.was[w[0]])
		now.append("%s %s%s" % [Look.number(int(c["is"][w[0]])), w[1], "" if by == 0 else " (%s%s)" % ["+" if by > 0 else "\u2212", Look.number(absi(by))]])
	_text("     ".join(now), 16)
	var news_: Array = c.news
	var day := ""
	for k in range(news_.size() - 1, -1, -1):
		var n: Dictionary = news_[k]
		if n.day != day:
			day = n.day
			_part(day)
		_line(n.hour, n.text, func() -> void: steps.emit(news_, k))
	if c.more > 0:
		_text("and %d earlier" % int(c.more), 15, Look.FAINT)


static func _lower(clock: String) -> String:
	return clock.left(1).to_lower() + clock.substr(1)


func _beats(own: Array, id: int) -> void:
	if own.is_empty():
		_line("", "Nothing new", func() -> void: wanted.emit(0, id))
		return
	# (what matters most, in the order it happened)
	var most := own.filter(func(b: Dictionary) -> bool: return b.big)
	if most.size() < OF_ONE:
		most = own
	most = most.slice(-OF_ONE)
	var day := ""
	for b: Dictionary in most:
		var said: String = Director.plain(b.head)
		if b.day != day and day != "":
			said += " (%s)" % _lower(b.day)
		day = b.day
		_line(b.hour, said, func() -> void: wanted.emit(0, id), b.big)
	if own.size() > most.size():
		_line("", "and %d more in the story" % (own.size() - most.size()), func() -> void: wanted.emit(0, id))


## What to be told of.
func show_switches() -> void:
	_clear()
	_text("Of those you marked, tell me at once:" if not watching.marks.is_empty() \
			else "Mark people and places with the ribbon on their sheet. Of them, tell me at once:", 15, Look.FAINT)
	for a: Array in Watching.ALERTS:
		_switch(a[1], watching.on.get(a[0], a[3]), func(to: bool) -> void: watching.set_alert(a[0], to))
	_part("And then")
	_switch("Stop the clock", watching.stops, func(to: bool) -> void: watching.set_stops(to))


func _switch(text: String, on: bool, done: Callable) -> void:
	var b := CheckButton.new()
	b.text = text
	b.focus_mode = FOCUS_NONE
	b.custom_minimum_size.y = 40
	b.button_pressed = on
	b.toggled.connect(done)
	_box.add_child(b)


## Those that are marked, for Find: `said` is the answer to Watching.question from when each was last looked at.
static func rows(said: Dictionary, watching_: Watching, done: Callable) -> Array[Control]:
	var out: Array[Control] = []
	for m: Dictionary in watching_.marks:
		var kind: int = m.kind
		var id: int = m.id
		if kind == 0:
			for p: Dictionary in said.people:
				if int(p.id) != id:
					continue
				var new: int = said.beats.filter(func(b: Dictionary) -> bool:
					# (what happens in a tick is first told of as of the next)
					return b.tick >= m.looked and b.kind != "learns" and b.all.any(func(q: float) -> bool: return int(q) == id)).size()
				var r: Dictionary = p.duplicate()
				r.status = "%d new" % new if new > 0 else ""
				if new > 0 and r.how == "well":
					r.how = "apart" # (for its color alone: the portrait is the same)
				out.append(Face.row_of(r, "%s, %d" % [p.name, int(p.age)], p.state, func() -> void: done.call(0, id)))
		else:
			for p: Dictionary in said.places:
				if int(p.id) == id and int(p.kind) == kind:
					var b := Look.button("%s\n%s" % [p.name, p.state], func() -> void: done.call(kind, id))
					b.alignment = HORIZONTAL_ALIGNMENT_LEFT
					b.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
					out.append(b)
	return out
