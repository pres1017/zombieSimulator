class_name Sheet
extends PanelContainer
## A panel of text with links, perhaps a field to type in and some buttons.

signal linked(what: String)
signal typed(text: String)
signal closed

var text := RichTextLabel.new()
var field := LineEdit.new()
var buttons := HFlowContainer.new()


func _init(title: String, hint := "") -> void:
	visible = false
	var all := VBoxContainer.new()
	add_child(all)
	var head := HBoxContainer.new()
	all.add_child(head)
	var name_ := Look.label(title, 19)
	name_.size_flags_horizontal = SIZE_EXPAND_FILL
	head.add_child(name_)
	head.add_child(Look.button("X", close))
	field.placeholder_text = hint
	field.visible = hint != ""
	field.custom_minimum_size.y = 42
	field.text_changed.connect(func(t: String) -> void: typed.emit(t))
	all.add_child(field)
	all.add_child(buttons)
	text.bbcode_enabled = true
	text.meta_underlined = false
	text.size_flags_vertical = SIZE_EXPAND_FILL
	text.meta_clicked.connect(func(m: Variant) -> void: linked.emit(str(m)))
	all.add_child(text)


func close() -> void:
	visible = false
	field.release_focus()
	closed.emit()
