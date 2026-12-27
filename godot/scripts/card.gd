class_name Card
extends PanelContainer
## Who or what was touched: what the engine's side tells of it (sim-host `card`), as text with
## links to others. Asked again while the run goes on.

signal closed
signal followed(on: bool)
signal wanted(kind: int, id: int)

## As SimHost.at numbers them.
const KINDS: Array[String] = ["person", "undead", "car", "building", "town"]

var sim: SimHost
var kind := -1
var id := -1
var shown := {}
## What there is to tell once the picture has come as far (see `keep_up`).
var next := {}
## The floor of a building that one looks at; -1 for none.
var floor_ := -1

## How long the last answer took, seconds.
var took := 0.0

var _asked := -1
var _tick := -1
var _going := 2
var _asked_at := 0
var _title := Look.label("", 19)
var _sub := Look.label("", 13, Look.FAINT)
var _text := RichTextLabel.new()
var _follow: Button


func _init(host: SimHost) -> void:
	sim = host
	visible = false


func _ready() -> void:
	var all := VBoxContainer.new()
	add_child(all)
	var head := HBoxContainer.new()
	all.add_child(head)
	var names := VBoxContainer.new()
	names.size_flags_horizontal = SIZE_EXPAND_FILL
	head.add_child(names)
	for l: Label in [_title, _sub]:
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		names.add_child(l)
	_follow = Look.button("Follow", func() -> void: followed.emit(_follow.button_pressed))
	_follow.toggle_mode = true
	_follow.size_flags_vertical = SIZE_SHRINK_BEGIN
	head.add_child(_follow)
	var close := Look.button("X", close_card)
	close.size_flags_vertical = SIZE_SHRINK_BEGIN
	head.add_child(close)
	_text.bbcode_enabled = true
	_text.size_flags_vertical = SIZE_EXPAND_FILL
	_text.scroll_active = true
	_text.meta_underlined = false
	_text.meta_clicked.connect(_link)
	all.add_child(_text)


func open(what: int, which: int) -> void:
	if what != kind or which != id:
		_fresh()
		shown = {}
		next = {}
	kind = what
	id = which
	ask()


## Somebody else is to be shown.
func _fresh() -> void:
	_text.scroll_to_line(0)


func ask() -> void:
	if kind >= 0:
		_asked_at = Time.get_ticks_msec()
		_asked = sim.ask(JSON.stringify({"do": KINDS[kind], "id": id, "tick": maxi(_tick, 0)}))


func close_card() -> void:
	kind = -1
	visible = false
	closed.emit()


func set_following(on: bool) -> void:
	_follow.set_pressed_no_signal(on)


## Whether the answer was this card's.
func take(number: int, json: String) -> bool:
	if number != _asked or kind < 0:
		return false
	took = (Time.get_ticks_msec() - _asked_at) / 1000.0
	next = JSON.parse_string(json)
	visible = true
	if next.has("error") or next.get("tick", -1) <= _tick or shown.is_empty() or _ahead():
		_show(next)
	return true


## The picture is at this tick, or on the way from it to the next; and whoever this is about is still
## where they were (0), on the way (1) or already where the next tick has them (2). What the engine
## tells of the next tick waits until it is there to be seen.
func keep_up(tick: int, going: int, on_floor := -1) -> void:
	if tick == _tick and going == _going and on_floor == floor_:
		return
	_tick = tick
	_going = going
	floor_ = on_floor
	if not next.is_empty() and next.get("tick", -1) <= tick:
		_show(next)
	elif not shown.is_empty() and not shown.has("error"):
		_write()


func _show(what: Dictionary) -> void:
	shown = what
	if next.get("tick", -1) == what.get("tick", -1) and what.get("tick", -1) <= _tick:
		next = {}
	if shown.has("error"):
		_title.text = "Nothing to tell"
		_sub.text = shown.error
		_text.text = ""
		return
	_head()
	_write()


func _head() -> void:
	_title.text = shown.title
	_sub.text = shown.sub
	_follow.visible = kind <= 1


## The run went on: what is told is to be told anew.
func renew() -> void:
	ask()


func _write() -> void:
	var at := _text.get_v_scroll_bar().value
	_text.text = _written()
	_text.get_v_scroll_bar().set_value.call_deferred(at)


## Whether this is of a step that is still being played.
func _ahead() -> bool:
	return shown.get("tick", -1) > _tick


## What of it is so at the tick the picture is at: opened in the middle of a step, a card has that beside
## what the step leads to.
func _seen() -> Dictionary:
	return shown.get("seen", shown) if _ahead() else shown


## As of which tick what stands on it is so, or -1: it may be of a tick before the picture's, for a card is
## not told anew at every step.
func told_to() -> int:
	return int(_seen().get("tick", -1))


## The lines at the top, as true as what is seen of them.
func _lines() -> Array:
	var lines: Array = _seen().lines
	# (what comes: held back until now, or opened in the middle of a step)
	var to: Dictionary = shown if _ahead() else next
	# (what somebody does after something happened to them would tell of it)
	if kind > 1 or to.is_empty() or to.get("befell", false):
		return lines
	var all := []
	for l: Array in lines:
		var says: String = l[1]
		if l[0] == "Where" and _going == 1:
			says = "on the way"
		elif l[0] in ["Where", "Doing"] and _going > 0:
			for n: Array in to.lines:
				if n[0] == l[0]:
					says = n[1]
		all.append([l[0], says])
	return all


func _written() -> String:
	var t := PackedStringArray()
	var seen := _seen()
	for l: Array in _lines():
		t.append("[color=#a9a493]%s[/color]  %s" % [l[0], Look.plain(l[1])])
	if not seen.get("rooms", []).is_empty():
		t.append("\n[b]Rooms[/b]")
		for r: Dictionary in seen.rooms:
			t.append(_room(r))
	if not seen.people.is_empty():
		t.append("\n[b]People[/b]")
		for p: Dictionary in seen.people:
			var tie: String = p.get("tie", "")
			var note: String = p.get("note", "")
			t.append("[url=%s:%d][color=%s]%s[/color][/url]%s%s" % [p.kind, p.id, Look.LINK, Look.plain(p.name),
					", " + tie if tie != "" else "", "  [color=#a9a493]%s[/color]" % Look.plain(note) if note != "" else ""])
	var events: Array = seen.events
	if not events.is_empty():
		t.append("\n[b]What happened[/b]  [color=#a9a493]newest first[/color]")
		var last := ""
		for k in range(events.size() - 1, -1, -1):
			var e: Dictionary = events[k]
			if e.clock != last:
				t.append("[color=#a9a493]%s[/color]" % e.clock)
				last = e.clock
			t.append(("[b]%s[/b]" if e.big else "%s") % Look.plain(e.text))
		if seen.get("more", 0) > 0:
			t.append("[color=#a9a493]and %d earlier[/color]" % seen.more)
	var been: Array = seen.get("been", [])
	if not been.is_empty():
		t.append("\n[b]Where they have been[/b]")
		for k in range(been.size() - 1, -1, -1):
			t.append("[color=#a9a493]%s[/color]  %s" % [been[k].clock, Look.plain(been[k].text)])
	return "\n".join(t)


## A room, and who is in it; those of the floor that one looks at stand out.
func _room(r: Dictionary) -> String:
	var who: Array = r.people.map(func(p: Dictionary) -> String:
		return "[url=person:%d][color=%s]%s[/color][/url]" % [p.id, Look.LINK, Look.plain(p.name)])
	if r.crowd > r.people.size():
		who.append("%d more" % (r.crowd - r.people.size()))
	var said := ", ".join(who)
	if r.undead > 0:
		said += "%s[color=#f2735c]%d undead[/color]" % ["; " if said != "" else "", r.undead]
	if r.shut:
		said += "  [color=#a9a493]hiding, the door shut[/color]"
	var here: bool = floor_ >= 0 and int(r.floor) == floor_
	return ("[b]%s[/b]  %s" if here else "[color=#a9a493]%s[/color]  %s") % [Look.plain(r.name), said if said != "" else "[color=#6f6c62]empty[/color]"]


func _link(meta: Variant) -> void:
	var p := str(meta).split(":")
	wanted.emit(KINDS.find(p[0]), int(p[1]))
