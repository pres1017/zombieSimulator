class_name EraCard
extends TownCard
## The sheet of Phase 5: small, a plate at the foot of the picture with a photograph, a name and how they are;
## pulled up, their file. It keeps apart who they are, how their body is, what they do, what they know, and what only
## whoever watches knows. All that TownCard has is in it too: the family, the whole story, what became of them.

const FINE := Color(0.56, 0.84, 0.42)
const CARE := Color(0.96, 0.68, 0.20)
const BAD := Color(0.94, 0.33, 0.24)
const FLAT := Color(0.60, 0.62, 0.58)
## What only the one who watches knows.
const ONLY := Color(0.52, 0.78, 0.86)

## So much of the small plate, at its right, is for the pause and the pace.
var keep_free := 0.0
var _small := HBoxContainer.new()
var _small_name := Look.label("", 21)
var _small_state := Look.label("", 18)
var _small_doing := Look.label("", 16, Look.FAINT)
var _file := VBoxContainer.new()
var _roll := ScrollContainer.new()
var _pics: Array[Control] = []
var _rim := Look.plate("photo")
var _name := Look.label("", 27)
var _who := Look.label("", 18, Look.PAPER)
var _state := Look.label("", 21)
var _pulse := Control.new()
var _now := RichTextLabel.new()
var _knows := RichTextLabel.new()
var _only := RichTextLabel.new()
var _heads := {}
var _parts := {}
var _head_row: Control
var _foot := HBoxContainer.new()
var _beat := 0.0
var _how := ["", FINE, "well"]


func _ready() -> void:
	super()
	_head_row = _title.get_parent().get_parent()
	for l: Label in [_small_name, _name]:
		l.add_theme_font_override("font", load(TownHud.BOLD))
	for l: Label in [_small_name, _small_state, _small_doing]:
		l.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		l.mouse_filter = MOUSE_FILTER_IGNORE
	_small.add_theme_constant_override("separation", 9)
	_small.add_child(_photo(50))
	var says := VBoxContainer.new()
	says.size_flags_horizontal = SIZE_EXPAND_FILL
	says.alignment = BoxContainer.ALIGNMENT_CENTER
	says.mouse_filter = MOUSE_FILTER_IGNORE
	says.add_theme_constant_override("separation", -6)
	for l: Label in [_small_name, _small_state, _small_doing]:
		says.add_child(l)
	_small.add_child(says)
	_small.gui_input.connect(_pulled)
	_all.add_child(_small)
	_all.move_child(_small, 1)

	_file.add_theme_constant_override("separation", 7)
	_file.size_flags_horizontal = SIZE_EXPAND_FILL
	_roll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_roll.size_flags_vertical = SIZE_EXPAND_FILL
	_roll.add_child(_file)
	_all.add_child(_roll)
	Look.thin(_roll)
	var top := HBoxContainer.new()
	top.add_theme_constant_override("separation", 6)
	_file.add_child(top)
	top.add_child(_photo(112))
	var id_ := PanelContainer.new()
	id_.add_theme_stylebox_override("panel", Look.plate("frame", 12))
	id_.size_flags_horizontal = SIZE_EXPAND_FILL
	top.add_child(id_)
	var lines := VBoxContainer.new()
	lines.add_theme_constant_override("separation", 0)
	id_.add_child(lines)
	for l: Label in [_name, _who]:
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		lines.add_child(l)
	var rule := ColorRect.new()
	rule.color = Color(Look.PAPER, 0.7)
	rule.custom_minimum_size.y = 1
	lines.add_child(rule)
	var state := HBoxContainer.new()
	state.add_theme_constant_override("separation", 10)
	_pulse.custom_minimum_size = Vector2(70, 32)
	_pulse.draw.connect(_draw_pulse)
	state.add_child(_pulse)
	state.add_child(_state)
	lines.add_child(state)
	for t: RichTextLabel in [_now, _knows, _only]:
		t.bbcode_enabled = true
		t.fit_content = true
		t.meta_underlined = false
		t.scroll_active = false
		t.mouse_filter = MOUSE_FILTER_PASS
		t.meta_clicked.connect(_link)
	_text.mouse_filter = MOUSE_FILTER_PASS
	_went.reparent(_file)
	_body.reparent(_file)
	_section("now", "RIGHT NOW", _now)
	_section("theirs", "THEIR PEOPLE", _strip)
	var events := VBoxContainer.new()
	_tabs.reparent(events)
	_section("events", "WHAT HAPPENED", events)
	_section("knows", "WHAT THEY KNOW", _knows)
	_section("only", "WHAT ONLY YOU KNOW", _only, ONLY)
	_text.reparent(events)
	events.move_child(_text, 0)
	# at the foot, under a thumb
	_foot.add_theme_constant_override("separation", 6)
	_mark.reparent(_foot)
	_follow.reparent(_foot)
	_follow.size_flags_horizontal = SIZE_EXPAND_FILL
	_follow.size_flags_vertical = SIZE_FILL
	_follow.custom_minimum_size.y = 52
	_follow.add_theme_font_size_override("font_size", 25)
	_mark.custom_minimum_size = Vector2(52, 52)
	Look.keyed(_mark, 0)
	var shut := Look.button("Close", close_card)
	shut.custom_minimum_size = Vector2(76, 52)
	_foot.add_child(shut)
	_all.add_child(_foot)
	_all.add_theme_constant_override("separation", 5)
	_lay()


## The photograph of whoever it is, in its frame.
func _photo(side: float) -> Control:
	var pic := Control.new()
	pic.custom_minimum_size = Vector2(side + 10, side + 10)
	pic.size_flags_vertical = SIZE_SHRINK_BEGIN
	pic.mouse_filter = MOUSE_FILTER_IGNORE
	pic.draw.connect(func() -> void:
		if not story.is_empty():
			Face.paint(pic, Rect2(5, 5, side, side), story.looks, _how[2], story.body.variant if _how[2] == "turned" and story.get("body") != null else null)
		pic.draw_style_box(_rim, Rect2(Vector2.ZERO, pic.custom_minimum_size)))
	_pics.append(pic)
	return pic


## A part of the file under a head of its own.
func _section(name_: String, head: String, of: Control, hue := Look.PAPER) -> void:
	var all := PanelContainer.new()
	all.add_theme_stylebox_override("panel", Look.plate("section", 3))
	var rows := VBoxContainer.new()
	rows.add_theme_constant_override("separation", 0)
	all.add_child(rows)
	var band := PanelContainer.new()
	band.add_theme_stylebox_override("panel", Look.plate("band", 1, 9))
	var l := Look.label(head, 19, hue)
	band.add_child(l)
	rows.add_child(band)
	var room := MarginContainer.new()
	for s: String in ["left", "right"]:
		room.add_theme_constant_override("margin_" + s, 9)
	for s: String in ["top", "bottom"]:
		room.add_theme_constant_override("margin_" + s, 5)
	if of.get_parent() != null:
		of.reparent(room)
	else:
		room.add_child(of)
	rows.add_child(room)
	_file.add_child(all)
	_heads[name_] = l
	_parts[name_] = all


func _lay() -> void:
	super()
	if _foot.get_parent() == null:
		return
	var person := kind <= 1
	var open_ := pulled > 0 or wide and pulled >= 0
	# (a place keeps the sheet it had)
	var here: Node = _all if not person else _heads.events.get_parent().get_parent().get_child(1).get_child(0)
	if _text.get_parent() != here:
		_text.reparent(here)
		here.move_child(_text, 3 if not person else 0)
	_text.fit_content = person
	_text.scroll_active = not person
	_text.size_flags_vertical = SIZE_SHRINK_BEGIN if person else SIZE_EXPAND_FILL
	_text.visible = not person or open_
	_all.get_child(0).visible = not wide and (open_ or not person) # (the grip)
	_head_row.visible = not person # (the head of a place)
	_small.visible = person and not open_
	_roll.visible = person and open_
	_foot.visible = open_ or not person
	_follow.visible = person
	_strip.visible = person and not story.is_empty() and story.people.size() > 1
	_parts.theirs.visible = _strip.visible
	(_small.get_child(1) as Control).custom_minimum_size.x = 0
	add_theme_stylebox_override("panel", Look.plate("page", 7) if person and open_ else Look.plate("frame", 4 if person else 11))
	grew.emit()
	grew.emit.call_deferred() # (how high it has to be is known a moment later)


func _pulled(e: InputEvent) -> void:
	super(e)
	if e is InputEventMouseButton:
		accept_event()


func tall(room: float) -> float:
	if kind > 1:
		return room * 0.40
	return room if pulled > 0 else 66.0


func _fresh() -> void:
	super()
	_roll.scroll_vertical = 0
	_how = ["", FINE, "well"]
	for l: Label in [_small_name, _small_state, _small_doing, _name, _who, _state]:
		l.text = ""


func set_following(on: bool) -> void:
	super(on)
	_follow.text = "FOLLOWING" if on else "FOLLOW"
	Look.keyed(_follow, 6, on)


## How they are, in one word, its color, and how they look on the photograph.
func _condition() -> Array:
	var me: Dictionary = story.people[0]
	match str(me.how):
		"turned":
			return ["UNDEAD", BAD, "turned"]
		"dead":
			return ["DEAD", FLAT, "dead"]
		"gone":
			return ["OUT OF THE COUNTY", Look.PAPER, "well"]
	var body := _line("Body")
	if me.how == "bitten":
		return ["%s, INFECTED" % str(me.note).to_upper(), BAD, "bitten"]
	for w: String in ["lost", "wound", "hurt"]:
		if w in body:
			return ["WOUNDED", CARE, "hurt"]
	for w: String in ["starving", "badly dehydrated"]:
		if w in body:
			return [w.to_upper().replace("BADLY ", ""), CARE, "well"]
	if "terrified" in body:
		return ["TERRIFIED", CARE, "well"]
	for w: String in ["hungry", "thirsty"]:
		if w in body:
			return [w.to_upper(), Color(0.80, 0.80, 0.38), "well"]
	return ["UNHURT", FINE, "well"]


func _line(what: String) -> String:
	if not shown.is_empty() and shown.has("lines") and shown.get("kind") == "person":
		for l: Array in _lines():
			if l[0] == what:
				return l[1]
	return ""


func _tell(told: Dictionary) -> void:
	super(told)
	_fill()


func _write() -> void:
	if kind > 1 or _details:
		super()
	if kind <= 1:
		_fill()


## All of the file but the story.
func _fill() -> void:
	if story.is_empty() or _foot.get_parent() == null:
		return
	var previous: String = _how[2]
	_how = _condition()
	if previous != _how[2]:
		_pulse.queue_redraw()
	var first: String = story.people[0].first
	_small_name.text = str(story.title).to_upper()
	_name.text = _small_name.text
	_who.text = str(story.sub).replace(", ", " / ").to_upper()
	for l: Label in [_small_state, _state]:
		l.text = _how[0]
		l.add_theme_color_override("font_color", _how[1])
	var doing := _line("Doing")
	_small_doing.text = doing if doing != "" else str(story.state)
	for p in _pics:
		p.queue_redraw()
	var alive: bool = story.people[0].how not in ["dead", "turned", "gone"]
	var t := PackedStringArray()
	for l: Array in [["Where" if alive else "Last seen", "Place" if alive else "Last seen"], ["Doing", "Doing"], ["Body", "Body"], ["With", "With"], ["Home", "Home"], ["Work", "Work"], ["School", "School"]]:
		var says := _line(l[0])
		if says != "":
			t.append("[cell padding=0,1,14,1][color=%s]%s[/color][/cell][cell expand=1 padding=0,1,0,1]%s[/cell]" % [TIME, l[1], Look.plain(says.left(1).to_upper() + says.substr(1))])
	_put(_now, "%s\n[table=2]%s[/table]" % [Look.plain(str(story.state)), "".join(t)] if not t.is_empty() else Look.plain(str(story.state)))
	_heads.now.text = "RIGHT NOW" if alive else "HOW IT ENDED" if story.people[0].how != "gone" else "AWAY"
	_heads.theirs.text = "%s PEOPLE" % str(story.whose).to_upper()
	_heads.knows.text = "WHAT %s KNOWS" % first.to_upper() if alive else "WHAT %s KNEW" % first.to_upper()
	# what they themselves know, or believe
	t = []
	var of := _line("Outbreak")
	if of != "":
		t.append(of + ".")
	var said := _seen() if shown.get("kind") == "person" else {}
	for p: Dictionary in said.get("people", []):
		if p.note not in ["", "with them"]:
			t.append("[url=person:%d][color=%s]%s[/color][/url], %s: %s." % [p.id, NAME, Look.plain(p.name), p.tie, Look.plain(p.note)])
	_put(_knows, "\n".join(t))
	_parts.knows.visible = not t.is_empty()
	# and what they do not
	t = []
	for p: Dictionary in story.people:
		if p.get("unknown", false):
			t.append("[url=person:%d][color=%s]%s[/color][/url] is dead. %s does not know." % [p.id, NAME, Look.plain(p.name), first])
	var seen := {}
	for k in range(story.beats.size() - 1, -1, -1):
		var b: Dictionary = story.beats[k]
		# (what they have been told since is in their story, and no secret)
		if b.kind != "news" and b.know != "" and not seen.has(b.know) and seen.size() < 3:
			seen[b.know] = true
			t.append("%s\n[color=%s]%s.[/color]" % [linked(b.head), TIME, linked(b.know, KNOW)])
	_put(_only, "\n".join(t))
	_parts.only.visible = not t.is_empty()


func _put(of: RichTextLabel, text: String) -> void:
	if of.text != text:
		of.text = text


func _process(d: float) -> void:
	if not visible or not _roll.visible or _how[2] in ["dead", "turned"]:
		return
	var was := int(_beat * 14.0)
	_beat += d * {FINE: 0.8, CARE: 1.35, BAD: 1.9}.get(_how[1], 0.8)
	if int(_beat * 14.0) != was:
		_pulse.queue_redraw()


func _draw_pulse() -> void:
	var c: Color = _how[1]
	var n := 34
	var mid := _pulse.size.y / 2 + 2
	if _how[2] in ["dead", "turned"]:
		_pulse.draw_line(Vector2(0, mid), Vector2(n * 2, mid), c, 2.0)
		return
	var head := int(_beat * 14.0) % n
	var last := Vector2(0, mid)
	for k in n:
		var x := k * 2.0 + 2.0
		var at := k % 17
		var up: float = {5: -3.0, 7: 3.0, 8: -13.0, 9: 9.0, 10: -2.0, 13: -4.0}.get(at, 0.0)
		var p := Vector2(x, mid + up)
		var old := float((head - k + n) % n) / n
		_pulse.draw_line(last, p, Color(c, 1.0 - 0.75 * old), 2.0)
		last = p
