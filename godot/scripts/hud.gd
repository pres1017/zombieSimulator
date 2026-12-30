class_name Hud
extends Control
## What lies over the map: the day and the counts, the controls, the news, and at the side (or
## below, on an upright screen) one panel at a time.

signal menu
signal play_pressed
signal speed_pressed
signal save_pressed
signal overview
signal wanted(kind: int, id: int)
signal place_wanted(at: Vector2)
signal dev_toggled(on: bool)
## (`both`: the same moment in the look of now and in the one before it)
signal bench_wanted(both: bool)

const LINES := 200

var sim: SimHost
var card: Card
var news := Sheet.new("News")
var find := Sheet.new("Find someone", "A name")
var device := Sheet.new("Developer")
var device_text := Callable()
var device_samples := Callable()

var _clock := Look.label("", 18)
var _counts := RichTextLabel.new()
var _play: Button
var _speed: Button
var _ticker := RichTextLabel.new()
var _notice := Look.label("", 14)
var _notice_box := PanelContainer.new()
var _menu := Look.button("Menu", func() -> void: menu.emit())
var _top := PanelContainer.new()
var _bottom := HFlowContainer.new()
var _said: Array[Dictionary] = []
var _asked := -1
var _dev := false
var _notice_until := 0.0
var _foot := 0.0


func _init(host: SimHost) -> void:
	sim = host
	card = make_card()


func make_card() -> Card:
	return Card.new(sim)


func _ready() -> void:
	set_anchors_and_offsets_preset(PRESET_FULL_RECT)
	theme = Look.theme()
	mouse_filter = MOUSE_FILTER_IGNORE
	var bar := HFlowContainer.new()
	bar.add_theme_constant_override("h_separation", 14)
	_top.add_child(bar)
	add_child(_top)
	bar.add_child(_clock)
	_counts.bbcode_enabled = true
	_counts.fit_content = true
	_counts.autowrap_mode = TextServer.AUTOWRAP_OFF
	_counts.size_flags_vertical = SIZE_SHRINK_CENTER
	_counts.mouse_filter = MOUSE_FILTER_IGNORE
	bar.add_child(_counts)
	add_child(_menu)

	_ticker.bbcode_enabled = true
	_ticker.scroll_active = false
	_ticker.fit_content = true
	_ticker.meta_underlined = false
	_ticker.mouse_filter = MOUSE_FILTER_IGNORE
	_ticker.add_theme_constant_override("outline_size", 5)
	_ticker.add_theme_color_override("font_outline_color", Color(0.05, 0.05, 0.05, 0.85))
	add_child(_ticker)

	add_child(_bottom)
	_play = Look.button("Play", func() -> void: play_pressed.emit(), 72)
	_speed = Look.button("", func() -> void: speed_pressed.emit(), 72)
	_bottom.add_child(_play)
	_bottom.add_child(_speed)
	_bottom.add_child(Look.button("County", func() -> void: overview.emit()))
	_bottom.add_child(Look.button("Find", func() -> void: show_panel(find)))
	_bottom.add_child(Look.button("News", func() -> void: show_panel(news)))
	_bottom.add_child(Look.button("Save", func() -> void: save_pressed.emit()))

	for p: Control in panels():
		add_child(p)
	news.linked.connect(_news_link)
	find.linked.connect(func(m: String) -> void: wanted.emit(0, int(m)))
	find.typed.connect(_look_for)
	var dev := CheckButton.new()
	dev.text = "Show what nobody knows"
	dev.focus_mode = FOCUS_NONE
	dev.toggled.connect(func(on: bool) -> void: dev_toggled.emit(on))
	device.buttons.add_child(dev)
	device.buttons.add_child(Look.button("Measure drawing", func() -> void: bench_wanted.emit(false)))
	device.buttons.add_child(Look.button("Copy report", func() -> void:
		DisplayServer.clipboard_set(device_text.call() + "\n\n" + device_samples.call())
		notice("Copied")))
	_notice_box.add_child(_notice)
	_notice_box.mouse_filter = MOUSE_FILTER_IGNORE # (it lies over the map: it must not take touches)
	_notice.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_notice_box.visible = false
	add_child(_notice_box)
	resized.connect(arrange)
	arrange()


func arrange() -> void:
	# clear of a camera's hole and of rounded corners
	var safe := Rect2(Vector2.ZERO, size)
	if OS.has_feature("mobile"):
		var k := get_window().content_scale_factor
		var r := DisplayServer.get_display_safe_area()
		safe = safe.intersection(Rect2(Vector2(r.position) / k, Vector2(r.size) / k))
		if safe.size.x < 100:
			safe = Rect2(Vector2.ZERO, size)
	safe = safe.grow(-8)
	var wide := safe.size.x > 640
	var panel := Rect2(safe.end.x - 340, safe.position.y, 340, safe.size.y - 60) if wide \
			else Rect2(safe.position.x, safe.position.y + safe.size.y * 0.5, safe.size.x, safe.size.y * 0.5 - 60)
	for p: Control in panels():
		p.position = panel.position
		p.size = panel.size
	_top.position = safe.position
	_top.size = Vector2((safe.size.x - 410) if wide else safe.size.x - 60, 0)
	_menu.position = Vector2(_top.position.x + _top.size.x + 6, safe.position.y)
	_bottom.size = Vector2(safe.size.x, 44)
	_bottom.position = Vector2(safe.position.x, safe.end.y - 44)
	_ticker.size.x = (safe.size.x - 360) if wide else safe.size.x - 70
	_ticker.position.x = safe.position.x + 4
	_foot = safe.end.y - 52
	_notice_box.position = Vector2(safe.position.x, safe.position.y + (52 if wide else 78))
	# (wrapped text asks for its height by the width it has: that comes first)
	_notice.custom_minimum_size.x = minf(safe.size.x, 420) - 20
	_notice.size.x = _notice.custom_minimum_size.x
	_notice_box.size = Vector2(minf(safe.size.x, 420), 0)


## What lies over the map, one of them at a time.
func panels() -> Array[Control]:
	return [card, news, find, device]


func show_panel(p: Control) -> void:
	for o: Control in panels():
		if o != p and o.visible:
			if o == card:
				card.close_card()
			o.visible = false
	if p == null or p == card:
		return
	p.visible = not p.visible
	if p == find and find.visible and find.field.text == "":
		_look_for("")
	if p == news:
		_write_news()


## Close whatever is open. False if nothing was.
func back() -> bool:
	for o: Control in panels():
		if o.visible:
			show_panel(null)
			return true
	return false


func said() -> String:
	return _notice.text if _notice_box.visible else ""


## How much of the middle a panel takes: to the right, or below.
func covered() -> Vector2:
	if not panels().any(func(o: Control) -> bool: return o.visible):
		return Vector2.ZERO
	return Vector2(174, 0) if size.x > 656 else Vector2(0, size.y / 4)


func notice(text: String, seconds := 5.0) -> void:
	_notice.text = text
	_notice_box.visible = true
	_notice_box.reset_size()
	arrange()
	_notice_until = Time.get_ticks_msec() + seconds * 1000.0


func _process(_d: float) -> void:
	# on an upright screen a panel lies where the news go by
	var open: bool = panels().any(func(o: Control) -> bool: return o.visible)
	_ticker.visible = not (open and size.x <= 656)
	_ticker.position.y = _foot - _ticker.size.y
	if _notice_box.visible and Time.get_ticks_msec() > _notice_until:
		_notice_box.visible = false


func set_time(minute: float) -> void:
	_clock.text = Hud.clock(minute)


static func clock(minute: float) -> String:
	var m := int(minute)
	return "Day %d, %02d:%02d" % [m / 1440, m % 1440 / 60, m % 60]


func set_counts(c: Dictionary) -> void:
	var t := "Living [b]%s[/b]   Undead [color=#f2735c][b]%s[/b][/color]   Dead [b]%s[/b]" % [
			Look.number(c.living), Look.number(c.undead), Look.number(c.dead)]
	if c.gone > 0:
		t += "   Left [b]%s[/b]" % Look.number(c.gone)
	if c.has("infected"):
		t += "   [color=#f26bb8]Infected [b]%s[/b][/color]" % Look.number(c.infected)
	_counts.text = t


func set_playing(on: bool, speed: String) -> void:
	_play.text = "Pause" if on else "Play"
	_speed.text = speed


func tell(all: Array) -> void:
	if all.is_empty():
		return
	_said.append_array(all)
	# a stranger's news go first
	var k := 0
	while _said.size() > LINES and k < _said.size():
		if _said[k].county:
			k += 1
		else:
			_said.remove_at(k)
	_said = _said.slice(maxi(0, _said.size() - LINES))
	var last := _said.slice(maxi(0, _said.size() - 3))
	_ticker.text = "\n".join(last.map(func(n: Dictionary) -> String: return Look.plain(n.text)))
	if news.visible:
		_write_news()


func forget() -> void:
	_said.clear()
	_ticker.text = ""


func _write_news() -> void:
	var t := PackedStringArray()
	var at := -1
	for k in range(_said.size() - 1, -1, -1):
		var n := _said[k]
		if n.tick != at:
			at = n.tick
			t.append("[color=#a9a493]%s[/color]" % n.clock)
		var line := Look.plain(n.text)
		if n.at.is_finite() or n.person >= 0:
			line = "[url=%d]%s[/url]" % [k, line]
		t.append("[b]%s[/b]" % line if n.county else line)
	news.text.text = "\n".join(t) if not t.is_empty() else "Nothing has happened yet."


func _news_link(m: String) -> void:
	var n := _said[int(m)] if int(m) < _said.size() else {}
	if n.is_empty():
		return
	if n.at.is_finite():
		place_wanted.emit(n.at)
	if n.person >= 0:
		wanted.emit(0, n.person)


func _look_for(name_: String) -> void:
	_asked = sim.ask('{"do":"suggest"}') if name_.strip_edges() == "" \
			else sim.ask(JSON.stringify({"do": "find", "name": name_, "tick": maxi(card._tick, 0)}))


## Whether the answer was for the search.
func take(number: int, json: String) -> bool:
	if number != _asked:
		return false
	var t := PackedStringArray()
	var all: Variant = JSON.parse_string(json)
	if all is Array:
		if find.field.text.strip_edges() == "":
			t.append("[color=#a9a493]Some families to follow:[/color]\n")
		for p: Dictionary in all:
			t.append("[url=%d][color=%s]%s[/color][/url], %d%s" % [p.id, Look.LINK, Look.plain(p.name), p.age,
					"" if p.alive else "  [color=#f2735c]dead[/color]"])
			var with: Array = p.get("family", []).filter(func(n: String) -> bool: return n != p.name)
			t.append("[color=#a9a493]%s%s[/color]" % [Look.plain(p.home), "\nwith " + Look.plain(", ".join(with)) if with else ""])
		if all.is_empty():
			t.append("Nobody of that name.")
	find.text.text = "\n".join(t)
	return true
