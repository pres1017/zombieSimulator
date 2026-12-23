extends Node


func _ready() -> void:
	print("ZOMSIM engine ", SimHost.new().engine_rev())
