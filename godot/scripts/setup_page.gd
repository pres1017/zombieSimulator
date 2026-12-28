class_name SetupPage
extends VBoxContainer
## What a new run is to be: where, how bad, how it begins; and, folded away, the numbers behind that, and
## the seed. A named outbreak is where the numbers begin: whoever moves one has an outbreak of their own.

signal begin(county: String, rules: Dictionary, seed_value: int)
signal back
## Another county is looked at.
signal county_shown(key: String)

## Chances and shares go to a hundred percent, but the shares that matter are of one in a hundred: a slider's
## first half goes to an eighth.
const BEND := 3.0

var sim: SimHost
## What was chosen last, to begin from again.
var chosen := {}

var _county := OptionButton.new()
var _how := Strip.new()
var _starts := OptionButton.new()
var _morning := CheckButton.new()
var _name := Look.label("", 14, Color(Look.LINK))
var _reset: Button
var _fine := VBoxContainer.new()
var _more := VBoxContainer.new()
var _besides := _say("")
## What begins it, and what is in the way of that: for whoever shows the page to keep in sight under it.
var foot := VBoxContainer.new()
var _when := Look.kicker("")
var _sky := Control.new()
var _wrong := Look.label("", 14, Look.UNDEAD)
var _go: Button
var _specials := CheckButton.new()
var _rest := Look.label("", 14, Look.FAINT)
var _seed := LineEdit.new()
var _shares := VBoxContainer.new()
## By rule: the slider, the field with its number, and whether the slider is bent.
var _sliders := {}
var _counties: Array
var _severities: Array
var _beginnings: Array
## As the engine reads them (sim.rules).
var _rules := {}
var _quiet := false


func _init(host: SimHost, last: Dictionary) -> void:
	sim = host
	chosen = last
	_counties = sim.counties()
	_severities = sim.severities()
	_beginnings = sim.beginnings()


func _ready() -> void:
	size_flags_horizontal = SIZE_EXPAND_FILL
	add_theme_constant_override("separation", 3)
	add_child(_when)
	add_child(Look.bold("Nobody knows yet", 40))
	add_child(_sky)
	_choice("Where", _county, _counties, chosen.get("county", 0))
	_line()
	add_child(Look.kicker("How bad it is"))
	for s: PackedStringArray in _severities:
		_how.add_item(s[1])
	add_child(_how)
	var says := _say("", Look.PAPER)
	add_child(says)
	_how.item_selected.connect(func(k: int) -> void: says.text = _severities[k][2])
	_how.select(chosen.get("how", 1))
	says.text = _severities[_how.selected][2]
	add_child(_besides)
	var edited := HBoxContainer.new()
	_reset = Look.button("Reset", func() -> void: _take({}))
	_name.size_flags_horizontal = SIZE_EXPAND_FILL
	_name.size_flags_vertical = SIZE_SHRINK_CENTER
	edited.add_child(_name)
	edited.add_child(_reset)
	add_child(edited)
	_reset.visibility_changed.connect(func() -> void: edited.visible = _reset.visible)
	_choice("How it begins", _starts, _beginnings, chosen.get("starts", 0))
	_line()
	_check(_morning, "An ordinary day first", "From six in the morning until it begins, at eight. You can skip ahead.", self)
	_morning.button_pressed = chosen.get("morning", false)
	_morning.toggled.connect(func(_on: bool) -> void: _tell_when())

	_fold("Change the outbreak", _fine)
	_slide("bite", "A bite infects", _fine, 0.0, 1.0, 0.01)
	_slide("scratch", "A scratch infects", _fine, 0.0, 1.0, 0.01)
	_slide("durability", "How hard they are to put down", _fine, 0.25, 8.0, 0.05)
	_check(_specials, "Special undead", "A few of those who get up are more than one of many.", _fine)
	_shares.add_theme_constant_override("separation", 6)
	_fine.add_child(_shares)
	for k: PackedStringArray in sim.specials():
		_slide(k[0], k[1], _shares, 0.0, 1.0, 0.001, k[2])
	_shares.add_child(_rest)

	_fold("Advanced options", _more)
	_more.add_child(_say("Seed. The same number and the same choices tell the same story."))
	_seed.virtual_keyboard_type = LineEdit.KEYBOARD_TYPE_NUMBER
	_seed.text = str(randi() % 999_999 + 1)
	_seed.size_flags_horizontal = SIZE_EXPAND_FILL
	_seed.custom_minimum_size.y = 44
	var row := HBoxContainer.new()
	row.add_child(_seed)
	row.add_child(Look.button("Another", func() -> void: _seed.text = str(randi() % 999_999 + 1)))
	_more.add_child(row)

	_wrong.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	foot.add_child(_wrong)
	_go = Look.button("Let it begin", _begin)
	_go.custom_minimum_size.y = 56
	_go.add_theme_font_size_override("font_size", 23)
	for s: String in ["normal", "hover", "pressed"]:
		_go.add_theme_stylebox_override(s, Look.box(Look.BLOOD.lightened(0.0 if s == "normal" else 0.08), 9, 2))
	foot.add_child(_go)
	_gap(6)
	add_child(Look.flat(Look.button("Back", func() -> void: back.emit())))
	# (a named outbreak is taken as it comes, whatever was moved before)
	_county.item_selected.connect(func(_k: int) -> void: _take({}))
	_how.item_selected.connect(func(_k: int) -> void: _take({}))
	_starts.item_selected.connect(func(_k: int) -> void: _take(chosen.own))
	_specials.toggled.connect(func(on: bool) -> void: change("specials", on))
	_county.item_selected.connect(func(k: int) -> void:
		_tell_when()
		county_shown.emit(_counties[k][0]))
	_take(chosen.get("own", {}))
	_tell_when()
	county_shown.emit(_counties[_county.selected][0])


## The town stands above what is asked, on a screen of this height.
func leave_sky(high: float) -> void:
	_sky.custom_minimum_size.y = clampf(high * 0.44 - 200.0, 40.0, 420.0)


func _tell_when() -> void:
	_when.text = ("%s, Friday %s" % [_counties[_county.selected][1], "06:00" if _morning.button_pressed else "20:00"]).to_upper()


func _gap(high: float) -> void:
	var g := Control.new()
	g.custom_minimum_size.y = high
	add_child(g)


func _line() -> void:
	_gap(5)
	add_child(Look.line())
	_gap(3)


func _say(text: String, color := Look.FAINT) -> Label:
	var l := Look.label(text, 14, color)
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	return l


func _choice(head: String, o: OptionButton, all: Array, first: int) -> void:
	_line()
	add_child(Look.kicker(head))
	for a: PackedStringArray in all:
		o.add_item(a[1])
	o.custom_minimum_size.y = 44
	o.focus_mode = FOCUS_NONE
	Look.flat(o)
	o.alignment = HORIZONTAL_ALIGNMENT_LEFT
	o.add_theme_font_size_override("font_size", 25)
	add_child(o)
	var about := _say("")
	add_child(about)
	var tell := func(k: int) -> void: about.text = all[k][2]
	o.item_selected.connect(tell)
	o.select(first)
	tell.call(first)


func _check(b: CheckButton, text: String, about: String, into: Control) -> void:
	b.text = text
	b.focus_mode = FOCUS_NONE
	b.custom_minimum_size.y = 44
	b.alignment = HORIZONTAL_ALIGNMENT_LEFT
	Look.flat(b)
	into.add_child(b)
	into.add_child(_say(about))


## A heading that opens what is under it.
func _fold(head: String, what: VBoxContainer) -> void:
	what.visible = false
	what.add_theme_constant_override("separation", 6)
	var b := Look.button("+  " + head, func() -> void: what.visible = not what.visible)
	what.visibility_changed.connect(func() -> void: b.text = ("\u2212  " if what.visible else "+  ") + head)
	b.alignment = HORIZONTAL_ALIGNMENT_LEFT
	Look.flat(b)
	_line()
	add_child(b)
	add_child(what)


func _slide(rule: String, head: String, into: Control, least: float, most: float, step: float, about := "") -> void:
	var row := HBoxContainer.new()
	var l := Look.label(head)
	l.size_flags_horizontal = SIZE_EXPAND_FILL
	var says := LineEdit.new()
	says.alignment = HORIZONTAL_ALIGNMENT_RIGHT
	says.virtual_keyboard_type = LineEdit.KEYBOARD_TYPE_NUMBER_DECIMAL
	says.custom_minimum_size = Vector2(92, 42)
	says.select_all_on_focus = true
	says.text_submitted.connect(func(_t: String) -> void: says.release_focus())
	says.focus_exited.connect(func() -> void: typed(rule, says.text))
	l.size_flags_vertical = SIZE_SHRINK_CENTER
	row.add_child(l)
	row.add_child(says)
	into.add_child(row)
	if about != "":
		into.add_child(_say(about))
	var s := HSlider.new()
	var bent := rule not in ["bite", "scratch", "durability"]
	s.min_value = least
	s.max_value = most
	s.step = step
	s.focus_mode = FOCUS_NONE
	s.scrollable = false
	s.custom_minimum_size.y = 40
	into.add_child(s)
	_sliders[rule] = [s, says, bent]
	s.value_changed.connect(func(x: float) -> void:
		if not _quiet:
			change(rule, _round(pow(x, BEND)) if bent else x))


## A number somebody wrote: "12.5", "12,5%", "2x". What is no number, or more than can be, is said and
## holds up the beginning; the field keeps what was written.
func typed(rule: String, text: String) -> void:
	if _quiet:
		return
	if text == _told(rule):
		# (what was refused was put right, if no other field still holds such a thing)
		_refuse("")
		for other: String in _sliders:
			if _sliders[other][1].text != _told(other):
				typed(other, _sliders[other][1].text)
				return
		return
	var bare := text.strip_edges().replace(",", ".").rstrip("%\u00d7xX ")
	if not bare.is_valid_float():
		_refuse("\u201c%s\u201d is not a number." % text)
		return
	var x := bare.to_float() / (1.0 if rule == "durability" else 100.0)
	var own: Dictionary = chosen.get("own", {}).duplicate(true)
	if _sliders[rule][2]:
		own.shares = _rules.shares.duplicate()
		own.shares[rule] = x
	else:
		own[rule] = x
	_take(own)


func _refuse(why: String) -> void:
	_wrong.text = why
	_wrong.visible = why != ""
	_go.disabled = _wrong.visible


## What the field of a rule says.
func _told(rule: String) -> String:
	var s: Array = _sliders[rule]
	return percent(_rules.shares[rule] if s[2] else _rules[rule]) if rule != "durability" else times(_rules.durability)


## A share as finely as it is worth telling.
static func _round(x: float) -> float:
	return snappedf(x, 0.0001 if x < 0.01 else 0.001 if x < 0.1 else 0.01)


## Of the ordinary strain.
static func times(x: float) -> String:
	return ("%.1f\u00d7" if absf(x * 10.0 - roundf(x * 10.0)) < 0.01 else "%.2f\u00d7") % x


static func percent(x: float) -> String:
	var p := x * 100.0
	return ("%.2f%%" if p < 1.0 and absf(p * 10.0 - roundf(p * 10.0)) > 0.01 else "%.1f%%" if absf(p - roundf(p)) > 0.01 else "%.0f%%") % p


func change(rule: String, to: Variant) -> void:
	if _quiet:
		return
	var own: Dictionary = chosen.get("own", {}).duplicate(true)
	if _sliders.has(rule) and _sliders[rule][2]:
		var all: Dictionary = _rules.shares.duplicate()
		# (no more than the others leave)
		var left := 1.0
		for k: String in all:
			left -= all[k] if k != rule else 0.0
		all[rule] = clampf(to, 0.0, maxf(left, 0.0))
		own.shares = all
	else:
		own[rule] = to
	_take(own)


## These changes to the outbreak that is chosen, and what the engine makes of them.
func _take(own: Dictionary) -> void:
	var said: Dictionary = JSON.parse_string(sim.rules(_counties[_county.selected][0], JSON.stringify(_asked(own))))
	_refuse(said.get("error", ""))
	if said.has("error"):
		return
	chosen.own = own
	_rules = said
	_besides.text = _sentence(said.besides)
	_besides.visible = _besides.text != ""
	_quiet = true
	for rule: String in _sliders:
		var s: Array = _sliders[rule]
		var x: float = said.shares[rule] if s[2] else said[rule]
		s[0].value = pow(x, 1.0 / BEND) if s[2] else x
		s[1].text = _told(rule)
	_specials.button_pressed = said.specials
	_quiet = false
	_shares.visible = said.specials
	_rest.text = "Ordinary undead: %s" % percent(said.standard)
	var changed: bool = not said.changed.is_empty()
	_reset.visible = changed
	_reset.visibility_changed.emit()
	_name.text = "Custom, from %s" % said.from if changed else ""


static func _sentence(all: Array) -> String:
	var s := ", ".join(all)
	return s.left(1).to_upper() + s.substr(1) + "." if s != "" else ""


func _asked(own: Dictionary) -> Dictionary:
	return own.merged({"severity": _severities[_how.selected][0], "origin": _beginnings[_starts.selected][0], "morning": _morning.button_pressed}, true)


func _begin() -> void:
	# (a number that is still being written counts)
	get_viewport().gui_release_focus()
	if _go.disabled:
		return
	chosen.merge({"county": _county.selected, "how": _how.selected, "starts": _starts.selected, "morning": _morning.button_pressed}, true)
	begin.emit(_counties[_county.selected][0], _asked(chosen.own), maxi(0, _seed.text.to_int()))


## A few words side by side, one of them chosen.
class Strip:
	extends HBoxContainer
	signal item_selected(k: int)
	var selected := 0

	func _init() -> void:
		add_theme_constant_override("separation", 0)

	func add_item(text: String) -> void:
		var k := get_child_count()
		var b := Look.flat(Look.button(text, func() -> void:
			select(k)
			item_selected.emit(k)))
		b.add_theme_font_size_override("font_size", 20)
		b.size_flags_horizontal = SIZE_EXPAND_FILL
		b.size_flags_stretch_ratio = text.length() + 3.0
		b.draw.connect(func() -> void:
			if k == selected:
				b.draw_rect(Rect2(0, b.size.y - 5, b.size.x - 12, 3), Look.UNDEAD))
		b.alignment = HORIZONTAL_ALIGNMENT_LEFT
		add_child(b)
		select(selected)

	func select(k: int) -> void:
		selected = k
		for i in get_child_count():
			var b := get_child(i) as Button
			for c: String in ["font_color", "font_hover_color", "font_pressed_color"]:
				b.add_theme_color_override(c, Color.WHITE if i == k else Color(Look.PAPER, 0.5))
			b.queue_redraw()
