class_name EraHud
extends TownHud
## The controls of Phase 5: the desk of a county's emergency office, twenty years old. At the top the county, the day
## and the hour; at the foot four keys, WATCH, PEOPLE, MAP and LOG, and over them a plate with whoever is followed, the
## pause and the pace. On a screen that lies on its side the keys are at the left. The town has the rest.
##
## Everything TownHud can do it does too: it is the same controls, laid out anew.

const VIEWS := ["watch", "people", "map", "log"]
const BAR := 36.0
const KEYS := 64.0
const RAIL := 76.0
const PLATE := 66.0
const PILL := 176.0

var _bar := Panel.new()
var _where := Look.label("", 21)
var _keys_back := Panel.new()
var _keys: Array[Button] = []
## Where the name of whoever is followed would be, while it is nobody.
var _idle := PanelContainer.new()
var _side := VBoxContainer.new()
var _hide := IconButton.make("hide", "Only the picture", func() -> void: quiet(not _quiet))
## Nothing but the picture and what is said under it.
var _quiet := false
## The pause, in the bar, while a page has the place of the other.
var _stop := IconButton.make("play", "Pause", func() -> void: play_pressed.emit(), true)
var _lit := -1
## Where one was before the map.
var _was: Array = []


func make_card() -> Card:
	return EraCard.new(sim)


func _ready() -> void:
	for p: Control in [_bar, _keys_back]:
		p.mouse_filter = MOUSE_FILTER_STOP
		add_child(p)
	super()
	texture_filter = TEXTURE_FILTER_NEAREST
	_bar.add_theme_stylebox_override("panel", Look.plate("bar", 6))
	_keys_back.add_theme_stylebox_override("panel", Look.plate("bar", 6))
	move_child(_bar, 1)
	move_child(_keys_back, 2)
	_where.text = place.to_upper()
	_where.mouse_filter = MOUSE_FILTER_IGNORE
	_where.clip_text = true
	add_child(_where)
	move_child(_where, _bar.get_index() + 1)
	for s: String in ["normal", "hover", "pressed"]:
		_chip.add_theme_stylebox_override(s, StyleBoxEmpty.new())
	_chip.add_theme_font_override("font", load(FONT))
	_chip.alignment = HORIZONTAL_ALIGNMENT_RIGHT
	for s: String in ["normal", "hover", "pressed"]:
		_more.add_theme_stylebox_override(s, StyleBoxEmpty.new())
	add_child(_stop)
	move_child(_stop, _where.get_index() + 1)
	for k in 4:
		var b := Button.new()
		b.focus_mode = FOCUS_NONE
		b.tooltip_text = ["Watch", "People", "Map", "Log"][k]
		b.pressed.connect(func() -> void: view(VIEWS[k]))
		var sign_ := IconButton.make(["camera", "people", "map", "log"][k], "", func() -> void: pass, true)
		sign_.mouse_filter = MOUSE_FILTER_IGNORE
		sign_.custom_minimum_size = Vector2(30, 24)
		for s: String in ["normal", "hover", "pressed"]:
			sign_.add_theme_stylebox_override(s, StyleBoxEmpty.new())
		var l := Look.label(VIEWS[k].to_upper(), 17)
		l.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
		l.mouse_filter = MOUSE_FILTER_IGNORE
		var both := VBoxContainer.new()
		both.mouse_filter = MOUSE_FILTER_IGNORE
		both.alignment = BoxContainer.ALIGNMENT_CENTER
		both.add_theme_constant_override("separation", -1)
		both.set_anchors_and_offsets_preset(PRESET_FULL_RECT)
		both.add_child(sign_)
		both.add_child(l)
		b.add_child(both)
		_keys_back.add_child(b)
		_keys.append(b)
	_idle.add_theme_stylebox_override("panel", Look.plate("frame", 8, 12))
	var none := Look.button("NO ONE FOLLOWED\nTap a person", show_unfolding)
	none.alignment = HORIZONTAL_ALIGNMENT_LEFT
	none.clip_text = true
	none.add_theme_constant_override("line_spacing", -4)
	none.add_theme_font_size_override("font_size", 17)
	none.add_theme_color_override("font_color", Look.FAINT)
	for s: String in ["normal", "hover", "pressed"]:
		none.add_theme_stylebox_override(s, StyleBoxEmpty.new())
	_idle.add_child(none)
	add_child(_idle)
	move_child(_idle, _pill.get_index())
	_pill.add_theme_stylebox_override("panel", Look.plate("key", 3))
	for b: Control in _pill.get_child(0).get_children():
		b.custom_minimum_size.x = {2: 60.0, 1: 40.0}.get(b.get_index(), 34.0)
	_pace.add_theme_font_size_override("font_size", 17)
	# the keys at the side, one above the other
	_side.add_theme_constant_override("separation", 4)
	add_child(_side)
	move_child(_side, _pill.get_index())
	for b: Control in [_watch, _glow, _right.get_child(0), _hide]:
		if b.get_parent() != null:
			b.reparent(_side)
		else:
			_side.add_child(b)
		b.custom_minimum_size = Vector2(44, 44)
	_ticker.add_theme_stylebox_override("normal", Look.box(Color(0, 0, 0, 0), 4, 0))
	_ticker.add_theme_constant_override("outline_size", 8)
	_ticker.add_theme_color_override("font_outline_color", Color(0.02, 0.03, 0.03, 0.92))
	_ticker.add_theme_font_size_override("normal_font_size", 20)
	for p: PanelContainer in [_alert, _over]:
		p.add_theme_stylebox_override("panel", Look.plate("frame", 12))
	page.add_theme_stylebox_override("panel", Look.plate("frame", 12))
	# (over the controls, not under them: these have the whole room)
	for p: Control in panels() + ([page, find] as Array[Control]):
		if p != card:
			move_child(p, _alert.get_index() - 1)
	move_child(_pill, card.get_index())
	_light()
	arrange()
	for b: Node in find_children("*", "BaseButton", true, false):
		_clicks(b)
	get_tree().node_added.connect(_clicks)


## Every key can be heard.
func _clicks(b: Node) -> void:
	if b is BaseButton and is_ancestor_of(b) and not (b as BaseButton).pressed.is_connected(_click):
		(b as BaseButton).pressed.connect(_click)


func _click() -> void:
	if ears != null:
		ears.desk("key", 0.35)


func alarm(a: Dictionary) -> void:
	super(a)
	if ears != null:
		ears.desk("alert", 0.45)


func lying() -> bool:
	return size.x > 656


# --- the four views -------------------------------------------------------------

## Which of them it is now.
func seen() -> String:
	if news.visible:
		return "log"
	if find.visible or page.visible or card.visible and card.kind <= 1 and ((card as TownCard).pulled > 0):
		return "people"
	return "map" if steps.rig != null and steps.rig.ppm() < World.BUILDINGS_FROM or _on_map() else "watch"


var rig_: Rig
var ears: Ears


func _on_map() -> bool:
	return rig_ != null and rig_.ppm() < 0.3


func view(which: String) -> void:
	var c := card as TownCard
	var now := seen()
	if which != "people" or now == "people":
		if page.visible:
			page.close()
		find.visible = false
		_picking = false
	if which != "log":
		news.visible = false
	if c.visible and c.kind <= 1:
		c.pull(0)
	unfolding.visible = false
	match which:
		"people":
			if now == "people":
				view("watch") # (the same key puts it away)
			elif c.visible and c.kind <= 1:
				c.pull(1)
			else:
				show_panel(find)
		"log":
			if now != "log":
				var kept := c.visible and c.kind <= 1
				news.visible = true
				_write_news()
				if not kept and c.visible:
					c.close_card()
		"map":
			if _on_map():
				view("watch")
			else:
				_was = [rig_.position, rig_.ppm()] if rig_ != null else []
				overview.emit()
		"watch":
			if _on_map():
				if c.visible and c.kind <= 1:
					wanted.emit(c.kind, c.id)
				elif not _was.is_empty():
					rig_.go(_was[0], _was[1])
	_light()
	arrange()


func _light() -> void:
	var now := VIEWS.find(seen())
	if now == _lit:
		return
	_lit = now
	for k in 4:
		Look.keyed(_keys[k], 0, k == now)
		var hue := Color(0.86, 0.98, 0.66) if k == now else Look.PAPER
		(_keys[k].get_child(0).get_child(0) as IconButton).hue = hue
		(_keys[k].get_child(0).get_child(0) as IconButton).queue_redraw()
		(_keys[k].get_child(0).get_child(1) as Label).add_theme_color_override("font_color", hue)


## Everything away but the picture, and back.
func quiet(on: bool) -> void:
	if on:
		view("watch")
		if card.visible and card.kind > 1:
			card.close_card()
	_quiet = on
	for b: Control in [_watch, _glow, _side.get_child(2)]:
		b.visible = not on
	_hide.sign_of("show" if on else "hide")
	_hide.modulate.a = 0.45 if on else 1.0
	if on:
		_stats.visible = false
		_lights.visible = false
	arrange()


func back() -> bool:
	if _quiet:
		quiet(false)
		return true
	if card.visible and card.kind <= 1 and (card as TownCard).pulled > 0 and not (page.visible or find.visible or news.visible or steps.visible or report.visible or playback.visible or _over.visible or _alone):
		(card as TownCard).pull(0)
		return true
	return super()


# --- where everything is --------------------------------------------------------

func arrange() -> void:
	super()
	if _side.get_parent() == null or _keys.size() < 4:
		return
	var flat := lying()
	var at := _top.position
	var end := Vector2(_bottom.position.x + _bottom.size.x, _bottom.position.y + 44)
	# (the frames go to the edges of what can be used: the picture lies under them, not beside)
	at -= Vector2(5, 5)
	end += Vector2(5, 5)
	var mine := _pill.visible # (the controls are there)
	for c: Control in [_bar, _where, _keys_back]:
		c.visible = not _quiet and (mine or c != _keys_back) and not report.visible and not playback.visible
	_chip.visible = (mine or _alone) and not _quiet
	_more.visible = mine and not _quiet
	_side.visible = mine
	_left.visible = false
	_right.visible = false
	var left := at.x + (RAIL + 2 if flat and mine and not _quiet else 0.0)
	var foot := end.y - (0.0 if flat or not mine or _quiet else KEYS + 2)
	_bar.position = Vector2(left, at.y)
	_bar.size = Vector2(end.x - left, BAR)
	_more.position = Vector2(end.x - 44, at.y - 4)
	_where.position = Vector2(left + 14, at.y + 5)
	_chip.reset_size()
	_chip.position = Vector2(end.x - 44 - _chip.size.x + (0.0 if mine else 34.0), at.y - 2)
	_where.size = Vector2(maxf(0.0, _chip.position.x - _where.position.x), 26)
	_stats.position = Vector2(end.x - _stats.size.x, at.y + BAR + 4)
	if flat:
		_keys_back.position = at
		_keys_back.size = Vector2(RAIL, end.y - at.y)
	else:
		_keys_back.position = Vector2(at.x, end.y - KEYS)
		_keys_back.size = Vector2(end.x - at.x, KEYS)
	var room := (_keys_back.size - Vector2(12, 12)) / (Vector2(1, 4) if flat else Vector2(4, 1))
	for k in 4:
		_keys[k].position = Vector2(6, 6) + room * (Vector2(0, k) if flat else Vector2(k, 0)) + Vector2(1, 1)
		_keys[k].size = room - Vector2(2, 2)
	# the plate of whoever is followed
	var c := card as EraCard
	var side_w := 392.0
	var wide := end.x - left if not flat else minf(440.0, (end.x - left) * 0.55) if not _aside() else end.x - left - side_w - 3
	var plate := Rect2(left, foot - PLATE, wide, PLATE)
	var person := c.visible and c.kind <= 1
	_idle.visible = mine and not _quiet and not person
	_idle.position = plate.position
	_idle.size = plate.size
	_pill.visible = mine
	_pill.modulate.a = 0.0 if _quiet else 1.0
	_pill.reset_size()
	_pill.position = Vector2(plate.end.x - _pill.size.x - 9, plate.position.y + (PLATE - _pill.size.y) / 2)
	if _quiet:
		_pill.position.y += 3000
	(c._small.get_child(1) as Control).size_flags_horizontal = SIZE_EXPAND_FILL
	c.keep_free = _pill.size.x
	var full := Rect2(left, at.y + BAR + 2, end.x - left, foot - at.y - BAR - 4) if not flat \
			else Rect2(end.x - side_w, at.y + BAR + 2, side_w, end.y - at.y - BAR - 2)
	c.wide = false
	for p: Control in panels():
		if p == card and person and c.pulled == 0:
			p.position = plate.position + Vector2(0, 3000 if _quiet else 0)
			p.size = Vector2(plate.size.x, PLATE)
		elif p == card and _quiet:
			p.position.y = size.y + 3000
		elif p == card and not person and not flat:
			p.size = Vector2(full.size.x, full.size.y * 0.40)
			p.position = Vector2(full.position.x, plate.position.y - 3 - p.size.y)
		elif p == unfolding and not flat:
			p.size = Vector2(full.size.x, full.size.y * 0.56)
			p.position = Vector2(full.position.x, plate.position.y - 3 - p.size.y)
		else:
			p.position = full.position
			p.size = full.size
	page.position = full.position if not flat else Vector2(maxf(left, end.x - 560), full.position.y)
	page.size = Vector2(end.x - page.position.x, full.size.y)
	# (an open file has the plate's place on an upright screen: the clock can be stopped from it all the same)
	var covers := not flat and _whole()
	if covers:
		_idle.visible = false
	_pill.z_index = 0
	if covers:
		_pill.position = Vector2(end.x - _pill.size.x - 9, full.end.y - _pill.size.y - 8)
		_pill.modulate.a = 0.0
		_pill.position.y += 3000
	_stop.visible = mine and not _quiet and covers
	_stop.position = Vector2(end.x - 84, at.y - 4)
	if covers:
		_chip.position.x -= 38
		_where.size.x = maxf(0.0, _chip.position.x - _where.position.x)
	var edge_ := end.x - 4.0 - (side_w + 2 if flat and _aside() else 0.0)
	_side.queue_sort() # (what lies in it was moved with the others)
	_side.reset_size()
	_side.position = Vector2(edge_ - 44, (plate.position.y if not flat or _aside() else end.y) - 10 - _side.size.y)
	_side.visible = _side.visible and not covers
	_lights.position = Vector2(_side.position.x - 6 - _lights.size.x, _side.position.y)
	_floors.position = Vector2(left + 4, full.position.y + full.size.y * 0.30)
	_looks.position = Vector2(end.x - _looks.size.x, at.y + BAR + 4)
	_cast.position = Vector2(at.x + 4, at.y + BAR + 4)
	_alert.position = Vector2(left + 2, at.y + BAR + 4 + (50 if _alone else 0)) + Vector2(-3000 if steps.visible else 0, 0)
	_skip.position = Vector2((left + end.x - _skip.size.x) / 2, plate.position.y - 52) + Vector2(-3000 if steps.visible or _alone or covers else 0, 0)
	_over.position = Vector2((left + end.x - _over.size.x) / 2, plate.position.y - 8 - _over.size.y)
	_foot = plate.position.y - 6
	if person and c.pulled == 0 and not flat or _quiet:
		_foot = (plate.position.y if not _quiet else end.y - 10) - 6
	_middle = Vector2(left, edge_ - 52)
	_fit()


var _middle := Vector2.ZERO


## Whether something has the whole of an upright screen between the bar and the keys.
func _whole() -> bool:
	return find.visible or news.visible or device.visible or page.visible or card.visible and card.kind <= 1 and (card as TownCard).pulled > 0


## Whether something is at the right of a screen that lies on its side.
func _aside() -> bool:
	return _whole() or unfolding.visible or card.visible and card.kind > 1


func covered() -> Vector2:
	if _alone or _quiet:
		return Vector2.ZERO
	if _staged.visible or steps.visible or playback.visible:
		return super()
	if lying():
		return Vector2((196.0 if _aside() else 0.0) - (0.0 if _aside() else RAIL / 2), 0)
	if card.visible and card.kind > 1:
		return Vector2(0, (card.size.y + PLATE + KEYS) / 2)
	if unfolding.visible:
		return Vector2(0, (unfolding.size.y + PLATE + KEYS) / 2)
	return Vector2(0, (KEYS + PLATE - BAR) / 2)


func show_panel(p: Control) -> void:
	super(p)
	arrange()


func set_playing(on: bool, speed: String) -> void:
	super(on, speed)
	_stop.sign_of(_go.icon_name)


func _process(d: float) -> void:
	super(d)
	_light()
	_ticker.visible = not (_whole() and not lying())
	_ticker.position = Vector2(_middle.x + (_middle.y - _middle.x - _ticker.size.x) / 2, _foot - _ticker.size.y)


## In the middle, as what is said in a film.
func _fit() -> void:
	super()
	var most := maxf(120.0, _middle.y - _middle.x - 12)
	var line := (load(FONT) as Font).get_string_size(_ticker.get_parsed_text(), HORIZONTAL_ALIGNMENT_LEFT, -1, 20).x + 14.0
	_ticker.autowrap_mode = TextServer.AUTOWRAP_OFF if line <= most else TextServer.AUTOWRAP_WORD_SMART
	_ticker.size = Vector2(minf(line, most), 0)


func tell(all: Array) -> void:
	super(all)
	if _ticker.text != "" and not _ticker.text.begins_with("[center]"):
		_ticker.text = "[center]%s[/center]" % _ticker.text
		_fit()
