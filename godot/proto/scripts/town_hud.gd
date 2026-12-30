class_name TownHud
extends Hud
## The controls of the prototype: small, at the edges, and out of the way. The day and the hour
## open into the counts; the news go by one at a time and fade.

signal turned
signal slower_pressed
## One up or down in the building that is open.
signal floor_wanted(by: int)
signal scene_again
signal scene_over
## By how many steps to go on, or back.
signal scene_step(by: int)
## One of the four looks (Town.TREATMENTS), and whether the camera is held back.
signal look_wanted(which: int)
signal hold_back(on: bool)
## Whether look D's pixels are an eighth smaller close by.
signal smaller_wanted(on: bool)

## The camera is to find its own way, and somebody of those it keeps to is touched.
## The camera is to go its own way: with this one, or with whom it finds (-1).
signal watch_wanted(person: int)
signal watch_over
signal cast_pressed(person: int)

## What has been is gone through one after another: whose, or -1.
signal steps_wanted(all: Array, at: int, person: int)

## The hours until it begins are to go by at once.
signal skip_wanted
signal report_wanted
signal report_shown(on: bool)
## The county is shown as it was, or again as it is.
signal past_shown(on: bool)

## A place out of somebody's story.
signal spot_wanted(at: Vector2)

## (the letters of Phase 5 are those of an old terminal: see `Look.era`)
static var FONT: String:
	get: return "res://proto/fonts/VT323-Larger.ttf" if Look.era else "res://proto/fonts/BarlowCondensed-Medium.ttf"
static var BOLD: String:
	get: return Look.BOLD
const STAYS := 7.0

## What the county is called.
var place := ""
var _chip := Button.new()
var _stats := PanelContainer.new()
var _more := IconButton.make("menu", "Menu", func() -> void: menu.emit())
var _watch := IconButton.make("watch", "What is unfolding now", func() -> void: show_unfolding())
var unfolding: Unfolding
## What is on the screen while the camera goes its own way: the faces of those it keeps to, what is said
## under the picture, and the dark between two places.
var _cast := HBoxContainer.new()
var _caption := VBoxContainer.new()
var _says: Array[Label] = []
var _night := ColorRect.new()
var _alone := false
var _fades: Tween
var _pill := PanelContainer.new()
var _go := IconButton.make("play", "Play", func() -> void: play_pressed.emit(), true)
var _pace := Look.label("", 17)
var _left := HBoxContainer.new()
var _right := HBoxContainer.new()
var _told := 0.0
## The four looks to compare, when asked for in the menu.
var _looks := HBoxContainer.new()
## Whom to make out by a light about them, also through walls: the undead, the special ones, the living.
const LIGHTS := [["undead", "Undead", Color(0.72, 0.05, 0.08)], ["special", "Special undead", Color(1.0, 0.20, 0.12)], ["living", "The living", Color(1.0, 0.84, 0.16)]]
var _glow: IconButton
var _lights := PanelContainer.new()
var _floors := PanelContainer.new()
var _floor := Look.label("", 16)
var _higher := Look.button("\u25b2", func() -> void: floor_wanted.emit(1))
var _lower := Look.button("\u25bc", func() -> void: floor_wanted.emit(-1))
## Over a staged scene: that it is one, what it is called, what one sees.
var _staged := PanelContainer.new()
var _staged_what := Look.label("", 15, Color(0.10, 0.09, 0.06))
var _staged_name := Look.label("", 22)
var _staged_text := Look.label("", 18)
## Several people's days, a crowd, an infection: a page of its own.
var page: LinesPage
## What came of it all.
var report: ReportPage
var _skip := Look.button("Skip to the outbreak", func() -> void: skip_wanted.emit())
## That it is over.
var _over := PanelContainer.new()
## What has been, one thing after another.
var steps: Past
var playback: Playback
## Whom and what one keeps an eye on.
var watching_: Watching
## In the news: what is shown there, "latest", "since" or "tell".
var _news_of := "latest"
var _kept := KeptView.new()
var _news_tabs: Array[Button] = []
var _since_asked := -1
## From when on: when one last looked, a day ago, or the beginning.
var _since := -1
## As of when it is that is shown there; -1 until there is something.
var _since_shown := -1
var _marked := VBoxContainer.new()
var _marked_asked := -1
## What is to be told at once: a line over the picture that leads there.
var _alert := PanelContainer.new()
var _alerts: Array = []
var _alert_left := 0.0
## Whoever is chosen in Find goes beside those on the page.
var _picking := false
var _found := VBoxContainer.new()
var _found_in := ScrollContainer.new()


static func edge(b: StyleBoxFlat) -> StyleBoxFlat:
	if Look.era: # (a rim of metal)
		b.set_border_width_all(2)
		b.border_color = Color(0.36, 0.38, 0.34)
		return b
	b.set_border_width_all(1)
	b.border_color = Color(0.93, 0.91, 0.85, 0.13)
	return b


func _init(host: SimHost) -> void:
	super(host)
	steps = Past.new(host)
	playback = Playback.new(host)
	report = ReportPage.new(host)


func make_card() -> Card:
	return TownCard.new(sim)


func _ready() -> void:
	page = LinesPage.new(sim)
	unfolding = Unfolding.new(sim)
	unfolding.chosen.connect(func(p: int) -> void: watch_wanted.emit(p))
	super()
	device.buttons.add_child(Look.button("Measure both looks", func() -> void: bench_wanted.emit(true)))
	theme.default_font = load(FONT)
	theme.default_font_size = 17
	theme.set_font("bold_font", "RichTextLabel", load(BOLD))
	theme.set_font_size("normal_font_size", "RichTextLabel", 17)
	theme.set_font_size("bold_font_size", "RichTextLabel", 17)
	if not Look.era:
		theme.set_stylebox("panel", "PanelContainer", edge(Look.box(TownNames.CHROME.lerp(Color(0.055, 0.065, 0.075, 1.0), 0.5), 12, 10)))
	for s: String in ["scroll", "grabber", "grabber_highlight", "grabber_pressed"]:
		var thin := Look.box(Color(1, 1, 1, 0.03 if s == "scroll" else 0.22), 0, 2)
		thin.content_margin_left = 2.5
		thin.content_margin_right = 2.5
		theme.set_stylebox(s, "VScrollBar", thin)
	_top.visible = false
	_menu.visible = false
	_bottom.visible = false

	for s: String in ["normal", "hover", "pressed"]:
		var b := edge(Look.box(TownNames.CHROME, 0, 7))
		b.content_margin_left = 12
		b.content_margin_right = 12
		_chip.add_theme_stylebox_override(s, b)
	_chip.add_theme_font_override("font", load(BOLD))
	_chip.add_theme_font_size_override("font_size", 21)
	_chip.custom_minimum_size.y = 40
	_chip.focus_mode = FOCUS_NONE
	_chip.tooltip_text = "Counts"
	_chip.pressed.connect(func() -> void: show_counts(not _stats.visible))
	add_child(_chip)
	var in_stats := VBoxContainer.new()
	_stats.add_child(in_stats)
	_counts.reparent(in_stats)
	in_stats.add_child(Look.button("Save", func() -> void: save_pressed.emit()))
	_stats.visible = false
	add_child(_stats)
	add_child(_more)
	add_child(_watch)

	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 0)
	_pill.add_theme_stylebox_override("panel", edge(Look.box(TownNames.CHROME, 0, 22)))
	_pill.add_child(row)
	row.add_child(IconButton.make("slower", "Slower", func() -> void: slower_pressed.emit(), true))
	row.add_child(_go)
	row.add_child(IconButton.make("faster", "Faster", func() -> void: speed_pressed.emit(), true))
	row.add_child(_pace)
	row.move_child(_pace, 2)
	add_child(_pill)
	_pace.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_pace.custom_minimum_size.x = 84
	_pace.size_flags_vertical = SIZE_SHRINK_CENTER
	_left.add_child(IconButton.make("find", "Find someone", func() -> void: show_panel(find)))
	_left.add_child(IconButton.make("news", "News", func() -> void: show_panel(news)))
	_right.add_child(IconButton.make("turn", "Turn the view", func() -> void: turned.emit()))
	_right.add_child(IconButton.make("county", "The whole county", func() -> void: overview.emit()))
	# dark glass behind the news, soft at its edge: legible on noon grass and on a black street
	var glass := Look.box(Color(0.03, 0.035, 0.045, 0.58), 0, 9)
	glass.content_margin_left = 12
	glass.content_margin_right = 12
	glass.content_margin_top = 5
	glass.content_margin_bottom = 6
	glass.shadow_color = Color(0.03, 0.035, 0.045, 0.30)
	glass.shadow_size = 9
	_ticker.add_theme_stylebox_override("normal", glass)
	add_child(_left)
	add_child(_right)
	var in_floors := VBoxContainer.new()
	in_floors.add_child(_higher)
	in_floors.add_child(_floor)
	in_floors.add_child(_lower)
	_floor.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_floors.add_theme_stylebox_override("panel", edge(Look.box(TownNames.CHROME, 4, 9)))
	_floors.add_child(in_floors)
	_floors.visible = false
	add_child(_floors)
	_make_lights()
	_make_looks()
	_make_staged()
	_make_watch()
	for p: Control in panels():
		move_child(p, -1)
	_make_page()
	_make_find()
	_make_steps()
	_make_kept()
	_make_over()
	arrange()


func _make_lights() -> void:
	_glow = IconButton.make("glow", "Highlight the living and the undead", func() -> void:
		_lights.visible = not _lights.visible
		arrange())
	add_child(_glow)
	var rows := VBoxContainer.new()
	rows.add_theme_constant_override("separation", 2)
	rows.add_child(Look.label("Highlight", 15, Look.PAPER.darkened(0.25)))
	for l: Array in LIGHTS:
		var b := CheckButton.new()
		b.name = l[0]
		b.text = l[1]
		b.focus_mode = FOCUS_NONE
		b.custom_minimum_size = Vector2(196, 44)
		b.button_pressed = l[0] in Town.made_out
		for s: String in ["font_color", "font_pressed_color", "font_hover_color", "font_hover_pressed_color"]:
			b.add_theme_color_override(s, Look.PAPER)
		var dot := GradientTexture2D.new()
		dot.width = 16
		dot.height = 16
		dot.fill = GradientTexture2D.FILL_RADIAL
		dot.fill_from = Vector2(0.5, 0.5)
		dot.fill_to = Vector2(1.0, 0.5)
		dot.gradient = Gradient.new()
		dot.gradient.colors = PackedColorArray([l[2], l[2], Color(l[2], 0.0)])
		dot.gradient.offsets = PackedFloat32Array([0.0, 0.62, 1.0])
		b.icon = dot
		b.toggled.connect(func(on: bool) -> void: light_up(l[0], on))
		rows.add_child(b)
	_lights.add_theme_stylebox_override("panel", edge(Look.box(TownNames.CHROME, 10, 12)))
	_lights.add_child(rows)
	_lights.visible = false
	add_child(_lights)
	_glow.sign_of("glow" if Town.made_out.is_empty() else "glowing")


func light_up(whom: String, on: bool) -> void:
	Town.made_out.erase(whom)
	if on:
		Town.made_out.append(whom)
	_glow.sign_of("glow" if Town.made_out.is_empty() else "glowing")
	Director.keep_setting("highlight", Town.made_out)


func _make_over() -> void:
	for s: String in ["normal", "hover", "pressed"]:
		_skip.add_theme_stylebox_override(s, edge(Look.box(TownNames.CHROME, 11, 20)))
	_skip.visible = false
	add_child(_skip)
	_over.add_theme_stylebox_override("panel", edge(Look.box(Color(0.05, 0.06, 0.07, 0.97), 14, 10)))
	_over.visible = false
	add_child(_over)
	add_child(report)
	report.set_anchors_and_offsets_preset(PRESET_FULL_RECT)
	add_child(playback)
	playback.minimum_size_changed.connect(arrange)
	report.shown.connect(func(on: bool) -> void:
		bare(on)
		report_shown.emit(on))
	report.playback_wanted.connect(func(turns: Array, book_closed: bool) -> void:
		report.visible = false # (it is only laid aside)
		playing_back(true)
		playback.open(turns, book_closed))
	playback.closed.connect(func() -> void:
		playing_back(false)
		report.reveal(true))
	report.wanted.connect(func(k: int, i: int) -> void:
		report.close()
		wanted.emit(k, i))


## Whether there is an ordinary day to skip.
func show_skip(on: bool) -> void:
	if on != _skip.visible:
		_skip.visible = on
		arrange()


## The controls make room for the county as it was, or come back.
func playing_back(on: bool) -> void:
	bare(on)
	past_shown.emit(on)


## Nothing over the town, or the controls again.
func bare(on: bool) -> void:
	for c: Control in [_chip, _more, _watch, _pill, _left, _right, _glow]:
		c.visible = not on
	_stats.visible = false
	_over.visible = false
	_alert.visible = false
	_ticker.self_modulate.a = 0.0 if on else 1.0
	if on:
		card.close_card()
	arrange()


## It has come out one way or another: once, until it is put away.
const OVERS := {
	"wiped_out": ["Nobody is left", "Everyone who lived here is dead, or has got out."],
	"recovered": ["The county has come through", "The state calls it contained. People begin to go out again."],
	"zombies_gone": ["The last of the undead is gone", "None that anybody knows of. The days to come will tell."],
}


func tell_over(how: String) -> void:
	for c in _over.get_children():
		_over.remove_child(c)
		c.queue_free()
	var all := VBoxContainer.new()
	_over.add_child(all)
	var head := Look.label(OVERS[how][0], 25)
	head.add_theme_font_override("font", load(BOLD))
	all.add_child(head)
	var l := Look.label(OVERS[how][1], 17, Look.FAINT)
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	all.add_child(l)
	var row := HBoxContainer.new()
	row.add_child(Look.button("Read the report", func() -> void:
		_over.visible = false
		report_wanted.emit()))
	row.add_child(Look.button("Stay a while", func() -> void: _over.visible = false))
	all.add_child(row)
	_over.visible = true
	arrange()
	l.custom_minimum_size.x = _over.custom_minimum_size.x - 30
	arrange.call_deferred()


func _make_watch() -> void:
	_night.color = Color(0.02, 0.025, 0.03, 0.0)
	_night.mouse_filter = MOUSE_FILTER_IGNORE
	add_child(_night)
	move_child(_night, 0)
	_cast.add_theme_constant_override("separation", 5)
	_cast.visible = false
	add_child(_cast)
	_caption.mouse_filter = MOUSE_FILTER_IGNORE
	_caption.add_theme_constant_override("separation", -1)
	_caption.modulate.a = 0.0
	for k in 3:
		var l := Look.label("", [25, 18, 18][k], [Color(0.97, 0.95, 0.90), Color(0.90, 0.88, 0.82), Color(TownCard.KNOW)][k])
		if k == 0:
			l.add_theme_font_override("font", load(BOLD))
		l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		l.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
		l.mouse_filter = MOUSE_FILTER_IGNORE
		l.add_theme_constant_override("outline_size", 7)
		l.add_theme_color_override("font_outline_color", Color(0.03, 0.035, 0.04, 0.82))
		l.add_theme_constant_override("shadow_offset_y", 1)
		_caption.add_child(l)
		_says.append(l)
	add_child(_caption)


func panels() -> Array[Control]:
	return super() + ([unfolding] as Array[Control])


## What the eye opens; with somebody on the sheet, the camera can also stay with them.
func show_unfolding() -> void:
	var c := card as TownCard
	var whose := c.id if c.kind == 0 else int(c.story.get("id", -1)) if c.kind == 1 else -1
	var name_: String = c.story.get("title", "them") if whose >= 0 else ""
	var tick := c._tick
	show_panel(unfolding)
	if unfolding.visible:
		unfolding.begin(tick, whose, name_)


## The controls go, or come back.
func watching(on: bool) -> void:
	_alone = on
	for c: Control in [_more, _watch, _pill, _left, _right, _glow]:
		c.visible = not on
	_chip.mouse_filter = MOUSE_FILTER_IGNORE if on else MOUSE_FILTER_STOP
	_ticker.self_modulate.a = 0.0 if on else 1.0
	_cast.visible = on
	if on:
		_stats.visible = false
		_floors.visible = false
	else:
		darken(0.0)
		caption("", "", "")
	arrange()


func darken(much: float) -> void:
	_night.color.a = smoothstep(0.0, 1.0, much)


func caption(head: String, why: String, know: String) -> void:
	if _fades != null:
		_fades.kill()
	_fades = create_tween()
	if head == "":
		_fades.tween_property(_caption, "modulate:a", 0.0, 0.4)
		return
	for k in 3:
		_says[k].text = [head, why, know][k]
		_says[k].visible = _says[k].text != ""
	_caption.modulate.a = 0.0
	arrange()
	_fades.tween_property(_caption, "modulate:a", 1.0, 0.35)


## Those the camera keeps to, and who of them is in the picture.
func show_cast(people: Array, who: int) -> void:
	for c in _cast.get_children():
		_cast.remove_child(c)
		c.queue_free()
	for p: Dictionary in people:
		var b := Button.new()
		b.focus_mode = FOCUS_NONE
		b.flat = true
		b.tooltip_text = p.name
		b.custom_minimum_size = Vector2(38, 44)
		var mine := int(p.id) == who
		b.draw.connect(func() -> void:
			var at := Rect2(2, 4, 34, 34)
			Face.paint(b, at, p.looks, p.how, p.get("variant"))
			if mine:
				b.draw_rect(at.grow(1.5), Color(Look.LINK), false, 2.0)
			elif p.how == "bitten":
				b.draw_rect(at.grow(0.5), Look.UNDEAD, false, 1.5))
		b.pressed.connect(func() -> void: cast_pressed.emit(int(p.id)))
		_cast.add_child(b)


func _make_page() -> void:
	page.add_theme_stylebox_override("panel", edge(Look.box(Color(0.05, 0.06, 0.07), 12, 10)))
	add_child(page)
	move_child(page, find.get_index()) # (whom to put beside them is asked over it)
	page.wanted.connect(func(k: int, i: int) -> void:
		page.close()
		wanted.emit(k, i))
	page.picking.connect(func() -> void:
		_picking = true
		find.visible = true
		find.field.text = ""
		_look_for(""))
	page.closed.connect(func() -> void:
		_picking = false
		find.visible = false)
	var c := card as TownCard
	c.page_wanted.connect(func(of: String) -> void:
		page.person = int(c.story.get("id", -1))
		page.alone = int(c.story.get("size", 1)) < 2
		page.ill = bool(c.story.get("ill", false))
		var body: Variant = c.story.get("body")
		page.undead = c.id if c.kind == 1 else int(body.z) if body != null else -1
		page.up = body != null
		page.keep_up(c._tick)
		find.visible = false
		page.open(c.kind, c.id, of)
		arrange())
	c.spot_wanted.connect(func(at: Vector2) -> void: spot_wanted.emit(at))
	c.grew.connect(arrange)
	c.steps_wanted.connect(func(all: Array, at: int, person: int) -> void: steps_wanted.emit(all, at, person))


func _make_find() -> void:
	find.text.visible = false
	_found_in.size_flags_vertical = SIZE_EXPAND_FILL
	_found_in.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_found.size_flags_horizontal = SIZE_EXPAND_FILL
	_found.add_theme_constant_override("separation", 1)
	var both := VBoxContainer.new()
	both.size_flags_horizontal = SIZE_EXPAND_FILL
	both.add_child(_marked)
	both.add_child(_found)
	_found_in.add_child(both)
	find.text.get_parent().add_child(_found_in)


func choose(p: int) -> void:
	if _picking:
		_picking = false
		find.visible = false
		page.add(p)
	else:
		wanted.emit(0, p)


## Whose story one might want to know, by how things stand with them.
const HEADS := {"apart": "Not in one place", "last": "The last of their family", "found": "Together again", "strangers": "Strangers who stay together",
		"whole": "Still together", "away": "Out of the county", "ordinary": "An ordinary day"}


func _look_for(name_: String) -> void:
	_marked.visible = name_.strip_edges() == "" and not watching_.marks.is_empty() and not _picking
	if _marked.visible:
		var from: int = watching_.marks.map(func(m: Dictionary) -> int: return m.looked).min()
		_marked_asked = sim.ask(watching_.question(from, maxi((card as TownCard)._tick, 0)))
	if name_.strip_edges() != "":
		super(name_)
		return
	_asked = sim.ask(JSON.stringify({"do": "discover", "tick": maxi((card as TownCard)._tick, 0)}))


func _show_marked(said: Variant) -> void:
	for c in _marked.get_children():
		_marked.remove_child(c)
		c.queue_free()
	if not said is Dictionary or said.has("error"):
		return
	var l := Look.label("Marked", 15, Look.FAINT)
	l.custom_minimum_size.y = 30
	l.vertical_alignment = VERTICAL_ALIGNMENT_BOTTOM
	_marked.add_child(l)
	for r in KeptView.rows(said, watching_, func(k: int, i: int) -> void: wanted.emit(k, i)):
		_marked.add_child(r)


func _make_steps() -> void:
	add_child(steps.pins)
	move_child(steps.pins, _night.get_index() + 1)
	add_child(steps)
	steps.minimum_size_changed.connect(arrange)


## The controls make room for what has been, or come back.
func stepping(on: bool) -> void:
	for c: Control in [_more, _watch, _pill, _left, _right, _glow]:
		c.visible = not on
	_ticker.self_modulate.a = 0.0 if on else 1.0
	# (a shade over the town, for it is not of then)
	_night.color = Color(0.05, 0.07, 0.12, 0.42 if on else 0.0)
	arrange()


func _make_kept() -> void:
	_kept.watching = watching_
	news.text.get_parent().add_child(_kept)
	_kept.visible = false
	_kept.wanted.connect(func(k: int, i: int) -> void: wanted.emit(k, i))
	_kept.steps.connect(func(all: Array, at: int) -> void:
		# (told as a story's beats are)
		steps_wanted.emit(all.map(func(n: Dictionary) -> Dictionary: return n.merged({"head": n.text})), at, -1))
	for t: Array in [["latest", "Latest"], ["since", "Since you last looked"], ["tell", "Tell me"]]:
		var b := TownCard._link_to(t[1], func() -> void: news_of(t[0]), false)
		news.buttons.add_child(b)
		_news_tabs.append(b)
	news.buttons.add_theme_constant_override("h_separation", 16)
	news.visibility_changed.connect(func() -> void:
		if not news.visible:
			_seen_all()
		elif _news_of == "since":
			news_of("since", _since)) # (time has gone on)
	_alert.add_theme_stylebox_override("panel", edge(Look.box(Color(0.10, 0.075, 0.06, 0.95), 4, 9)))
	_alert.visible = false
	add_child(_alert)
	news_of("latest")


## What was told since one last looked has been seen, once that is left.
func _seen_all() -> void:
	if _news_of == "since" and _since < 0 and _since_shown >= 0:
		watching_.looks_at(-1, -1, _since_shown)
		watching_.store()
	_since_shown = -1
	_since_asked = -1


func news_of(which: String, from := -1) -> void:
	if which != _news_of:
		_seen_all()
	_news_of = which
	_since = from
	for k in _news_tabs.size():
		var on: bool = ["latest", "since", "tell"][k] == which
		_news_tabs[k].add_theme_color_override("font_color", Look.PAPER if on else Color(Look.LINK))
		for s: String in ["normal", "hover", "pressed"]:
			var b := _news_tabs[k].get_theme_stylebox(s) as StyleBoxFlat
			b.border_width_bottom = 2 if on else 0
			b.border_color = Color(Look.LINK)
	news.text.visible = which == "latest"
	_kept.visible = which != "latest"
	if which == "since":
		_kept.wait()
		_since_shown = -1
		_since_asked = sim.ask(watching_.question(watching_.looked if from < 0 else from, maxi((card as TownCard)._tick, 0), true))
	elif which == "tell":
		_kept.show_switches()


## Something that was to be told at once.
func alarm(a: Dictionary) -> void:
	_alerts.append(a)
	if not _alert.visible:
		_next_alert()
	elif _alerts.size() > 6:
		_alerts = _alerts.slice(-6)


func _next_alert() -> void:
	for c in _alert.get_children():
		_alert.remove_child(c)
		c.queue_free()
	_alert.visible = not _alerts.is_empty()
	if _alerts.is_empty():
		return
	var a: Dictionary = _alerts.pop_front()
	_alert_left = 9.0
	var row := HBoxContainer.new()
	_alert.add_child(row)
	var done := func() -> void:
		_alerts.clear()
		_alert.visible = false
		if a.kind < 0:
			show_panel(null)
			show_panel(news)
			news_of("since", int(a.id))
		else:
			watch_over.emit()
			wanted.emit(int(a.kind), int(a.id))
	var says: Control
	if a.get("face", {}).is_empty():
		var b := Look.button("%s\n%s" % [a.head, a.text], done)
		b.alignment = HORIZONTAL_ALIGNMENT_LEFT
		b.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		for s: String in ["normal", "hover", "pressed"]:
			b.add_theme_stylebox_override(s, Look.box(Color.TRANSPARENT, 6, 0))
		says = b
	else:
		says = Face.row(a.face, a.head, a.text, done)
	says.size_flags_horizontal = SIZE_EXPAND_FILL
	row.add_child(says)
	var x := Look.button("X", _next_alert)
	x.size_flags_vertical = SIZE_SHRINK_CENTER
	row.add_child(x)
	_alert.minimum_size_changed.connect(arrange, CONNECT_ONE_SHOT)
	arrange()


func show_panel(p: Control) -> void:
	steps.close()
	if page.visible and p != find:
		page.close()
	super(p)


func take(number: int, json: String) -> bool:
	if report.take(number, json) or playback.take(number, json) or page.take(number, json) or steps.take(number, json) or unfolding.take(number, json):
		return true
	if number == _since_asked:
		_since_asked = -1
		var a: Variant = JSON.parse_string(json)
		if a is Dictionary and _news_of == "since" and news.visible:
			_kept.show_since(a)
			_since_shown = -1 if a.has("error") else int(a.tick)
		return true
	if number == _marked_asked:
		_show_marked(JSON.parse_string(json))
		return true
	if number != _asked:
		return false
	var said: Variant = JSON.parse_string(json)
	if said is Dictionary and said.get("kind") == "anyone":
		choose(int(said.id))
		return true
	for c in _found.get_children():
		_found.remove_child(c)
		c.queue_free()
	if said is Dictionary:
		if not _picking:
			_found.add_child(Look.button("A random household", func() -> void:
				_asked = sim.ask(JSON.stringify({"do": "anyone", "n": randi() % 1000000, "tick": maxi((card as TownCard)._tick, 0)}))))
		var last := ""
		for p: Dictionary in said.get("all", []):
			if p.kind != last:
				last = p.kind
				var l := Look.label(HEADS[last], 15, Look.FAINT)
				l.custom_minimum_size.y = 30
				l.vertical_alignment = VERTICAL_ALIGNMENT_BOTTOM
				_found.add_child(l)
			var more: String = ". " + p.more if p.more != "" else ""
			_found.add_child(Face.row(p, "%s, %d" % [p.name, int(p.age)], p.text + more, func() -> void: choose(int(p.id))))
	elif said is Array:
		for p: Dictionary in said:
			p.how = "well" if p.alive else "dead"
			_found.add_child(Face.row(p, "%s, %d%s" % [p.name, int(p.age), "" if p.alive else ", dead"], p.home,
					func() -> void: choose(int(p.id))))
		if said.is_empty():
			_found.add_child(Look.label("Nobody of that name.", 16, Look.FAINT))
	return true

func _make_looks() -> void:
	var group := ButtonGroup.new()
	for k in Town.TREATMENTS.size():
		var b := Look.button(Town.TREATMENTS[k], func() -> void: look_wanted.emit(k))
		b.toggle_mode = true
		b.button_group = group
		b.button_pressed = k == Town.treatment
		_looks.add_child(b)
	var far := Look.button("−15%", func() -> void: pass)
	far.toggle_mode = true
	far.button_pressed = TownRig.held_back
	far.toggled.connect(func(on: bool) -> void: hold_back.emit(on))
	_looks.add_child(far)
	var small := Look.button("Finer", func() -> void: pass)
	small.toggle_mode = true
	small.button_pressed = Town.smaller
	small.toggled.connect(func(on: bool) -> void: smaller_wanted.emit(on))
	_looks.add_child(small)
	for b: Button in _looks.get_children():
		b.custom_minimum_size = Vector2(36, 38)
	_looks.add_theme_constant_override("separation", 3)
	_looks.visible = false
	add_child(_looks)


func show_looks(on: bool) -> void:
	_looks.visible = on
	(_looks.get_child(Town.treatment) as Button).set_pressed_no_signal(true)
	(_looks.get_child(-2) as Button).set_pressed_no_signal(TownRig.held_back)
	(_looks.get_child(-1) as Button).set_pressed_no_signal(Town.smaller)
	arrange()


func _make_staged() -> void:
	var all := VBoxContainer.new()
	_staged.add_child(all)
	var tag := PanelContainer.new()
	tag.add_theme_stylebox_override("panel", Look.box(Color(0.93, 0.72, 0.28), 6, 4))
	_staged_what.add_theme_font_override("font", load(BOLD))
	tag.add_child(_staged_what)
	tag.size_flags_horizontal = SIZE_SHRINK_BEGIN
	all.add_child(tag)
	_staged_name.add_theme_font_override("font", load(BOLD))
	all.add_child(_staged_name)
	_staged_text.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_staged_text.custom_minimum_size.y = 48
	all.add_child(_staged_text)
	var row := HBoxContainer.new()
	row.add_child(Look.button("<", func() -> void: scene_step.emit(-1)))
	row.add_child(Look.button(">", func() -> void: scene_step.emit(1)))
	row.add_child(Look.button("Again", func() -> void: scene_again.emit()))
	row.add_child(Look.button("Back to the run", func() -> void: scene_over.emit()))
	all.add_child(row)
	_staged.visible = false
	add_child(_staged)


## A staged scene is on the screen: nothing of the run's is shown meanwhile. "" for name_: it is over.
func show_scene(name_: String, text: String, step: int, steps: int) -> void:
	_staged.visible = name_ != ""
	for c: Control in [_chip, _more, _watch, _pill, _left, _right, _glow]:
		c.visible = name_ == ""
	_ticker.self_modulate.a = 1.0 if name_ == "" else 0.0
	if name_ != "":
		_stats.visible = false
		_floors.visible = false
		_staged_what.text = "STAGED EXAMPLE, NOT PART OF YOUR RUN   %d/%d" % [step, steps]
		_staged_name.text = name_
		_staged_text.text = text
	arrange()


## The floor of the open building that is seen; -1 for none.
func show_floors(floor_: int, floors: int) -> void:
	var on := floor_ >= 0 and floors > 1 and not _alone
	var says := "%d/%d" % [floor_ + 1, floors]
	if on == _floors.visible and says == _floor.text:
		return
	_floors.visible = on
	_floor.text = says
	_higher.disabled = floor_ + 1 >= floors
	_lower.disabled = floor_ <= 0
	arrange()


func back() -> bool:
	if playback.visible:
		playback.close()
		return true
	if report.visible:
		report.close()
		return true
	if _over.visible:
		_over.visible = false
		return true
	if _alone:
		watch_over.emit()
		return true
	if page.visible:
		if find.visible:
			find.visible = false
			_picking = false
		else:
			page.close()
		return true
	if _staged.visible:
		scene_over.emit()
		return true
	if steps.visible:
		steps.close()
		return true
	return super()


func arrange() -> void:
	super()
	if _pill.get_parent() == null:
		return
	var at := _top.position
	var end := Vector2(_bottom.position.x + _bottom.size.x, _bottom.position.y + 44)
	_chip.position = at
	_chip.reset_size()
	_stats.position = at + Vector2(0, 46)
	_stats.reset_size()
	_looks.reset_size()
	_looks.position = Vector2(end.x - 100 - _looks.size.x, at.y + 1)
	if _looks.position.x < _chip.position.x + _chip.size.x + 6: # (a narrow screen: under the menu's button)
		_looks.position = Vector2(end.x - _looks.size.x, at.y + 46)
	_more.position = Vector2(end.x - 44, at.y - 2)
	_watch.position = Vector2(end.x - 94, at.y - 2)
	_night.position = Vector2.ZERO
	_night.size = size
	_cast.position = at + Vector2(-2, 46)
	var line := minf(size.x - 48.0, 560.0)
	_caption.custom_minimum_size.x = line
	for l in _says:
		l.custom_minimum_size.x = line
	_caption.reset_size()
	_caption.position = Vector2((size.x - line) / 2, end.y - _caption.size.y - (14.0 if size.x > 656 else 34.0))
	_pill.reset_size()
	_pill.position = Vector2(at.x + (end.x - at.x - _pill.size.x) / 2, end.y - 46)
	_left.position = Vector2(at.x, end.y - 45)
	_right.position = Vector2(end.x - 92, end.y - 45)
	if size.x <= 656:
		for p: Control in panels():
			p.size.y = (card as TownCard).tall(size.y) if p == card else size.y * 0.56
			p.position.y = end.y - 56 - p.size.y
		page.position = at
		page.size = end - at
	else:
		for p: Control in panels():
			p.position.y = at.y + 50
			p.size.y = end.y - 56 - p.position.y
		page.size = Vector2(minf(560.0, end.x - at.x), end.y - 56 - at.y - 50)
		page.position = Vector2(end.x - page.size.x, at.y + 50)
	_alert.custom_minimum_size.x = minf(end.x - at.x, 430.0)
	_alert.reset_size()
	_alert.position = at + Vector2(-3000 if steps.visible else 0, 98 if _alone else 48)
	_skip.reset_size()
	_skip.position = Vector2(at.x + (end.x - at.x - _skip.size.x) / 2, end.y - 98) + Vector2(-3000 if steps.visible or _alone else 0, 0)
	_over.custom_minimum_size.x = minf(end.x - at.x, 430.0)
	_over.reset_size()
	_over.position = Vector2(at.x + (end.x - at.x - _over.size.x) / 2, end.y - 60 - _over.size.y)
	steps.pins.size = size
	steps.custom_minimum_size.x = minf(end.x - at.x, 520.0)
	steps.reset_size()
	steps.position = Vector2(at.x + (end.x - at.x - steps.size.x) / 2, end.y - steps.size.y)
	playback.custom_minimum_size.x = minf(end.x - at.x, 560.0)
	playback.reset_size()
	playback.position = Vector2(at.x + (end.x - at.x - playback.size.x) / 2, end.y - playback.size.y)
	_foot = end.y - 56
	(card as TownCard).wide = size.x > 656
	_floors.reset_size()
	_floors.position = Vector2(at.x, size.y * 0.36)
	_glow.position = Vector2(end.x - 44, size.y * 0.36)
	_lights.visible = _lights.visible and _glow.visible
	_lights.reset_size()
	_lights.position = Vector2(end.x - 52 - _lights.size.x, size.y * 0.36)
	var wide := minf(end.x - at.x, 440.0)
	_staged_text.custom_minimum_size.x = wide - 26
	_staged.reset_size()
	_staged.size.x = wide
	_staged.position = Vector2(at.x + (end.x - at.x - wide) / 2, end.y - _staged.size.y)
	_fit()


func show_counts(on: bool) -> void:
	_stats.visible = on
	arrange()


func covered() -> Vector2:
	if _alone:
		return Vector2.ZERO
	if _staged.visible:
		return Vector2(0, _staged.size.y / 2)
	if steps.visible:
		return Vector2(0, steps.size.y / 2)
	if playback.visible:
		return Vector2(0, playback.size.y / 2)
	var c := super()
	if c.y > 0.0:
		return Vector2(0, (card.size.y if card.visible else size.y * 0.56) / 2)
	return Vector2(290, 0) if page.visible and c.x > 0.0 else c


func _process(d: float) -> void:
	_ticker.size.y = 0 # (no taller than what is said)
	super(d)
	_told += d
	if _alert.visible and not steps.visible:
		# (it stays while the clock stands still for it)
		_alert_left -= d if _go.icon_name == "pause" or _alone else 0.0
		if _alert_left <= 0.0:
			_next_alert()
	if steps.visible:
		steps.pins.queue_redraw()
	_ticker.modulate.a = 1.0 - smoothstep(STAYS - 1.5, STAYS, _told) if _ticker.text != "" else 0.0


func set_time(minute: float) -> void:
	var m := int(minute)
	_chip.text = "DAY %02d   %02d:%02d" % [m / 1440, m % 1440 / 60, m % 60]


func set_playing(on: bool, speed: String) -> void:
	_go.sign_of("pause" if on else "play")
	_go.tooltip_text = "Pause" if on else "Play"
	_pace.text = speed


func set_counts(c: Dictionary) -> void:
	super(c)
	_counts.text = _counts.text.replace("   ", "\n")
	if _stats.visible:
		_stats.reset_size()


func tell(all: Array) -> void:
	if all.is_empty():
		return
	var before := _ticker.text
	super(all)
	_ticker.text = before
	# one at a time: what the whole county would talk of before what befalls a stranger
	var big := all.filter(func(n: Dictionary) -> bool: return n.county)
	if _told < 3.0 and big.is_empty():
		return
	_ticker.text = Look.plain((big if not big.is_empty() else all)[-1].text)
	_told = 0.0
	_fit()


## As wide as what is said, at most as wide as there is room.
func _fit() -> void:
	var line := _ticker.get_parsed_text()
	var wide := (load(FONT) as Font).get_string_size(line, HORIZONTAL_ALIGNMENT_LEFT, -1, 17).x + 34.0
	var most := size.x - (78.0 if size.x <= 656 else 368.0)
	_ticker.autowrap_mode = TextServer.AUTOWRAP_OFF if wide <= most else TextServer.AUTOWRAP_WORD_SMART
	_ticker.size = Vector2(minf(wide, most), 0)
