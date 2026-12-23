class_name Device
## How the device bears it: frame times, memory, heat, battery. For measuring, and for a report
## from a phone nobody can plug in.

const KEPT := 1200

var _frames := PackedFloat32Array()
var _next := 0
var _power: JavaObject
var _battery: JavaObject


func _init() -> void:
	if OS.get_name() != "Android" or not Engine.has_singleton("AndroidRuntime"):
		return
	var context: Variant = Engine.get_singleton("AndroidRuntime").getApplicationContext()
	_power = context.getSystemService("power")
	_battery = context.getSystemService("batterymanager")


func frame(delta: float) -> void:
	if _frames.size() < KEPT:
		_frames.append(delta * 1000.0)
	else:
		_frames[_next] = delta * 1000.0
	_next = (_next + 1) % KEPT


func forget() -> void:
	_frames.clear()
	_next = 0


## Milliseconds from one frame to the next: the mean, 95 and 99 of 100, the longest.
func frames() -> Dictionary:
	if _frames.is_empty():
		return {"n": 0, "mean": 0.0, "p95": 0.0, "p99": 0.0, "max": 0.0}
	var s := _frames.duplicate()
	s.sort()
	var sum := 0.0
	for f in s:
		sum += f
	var n := s.size()
	return {"n": n, "mean": snappedf(sum / n, 0.01), "p95": snappedf(s[int(n * 0.95)], 0.01),
			"p99": snappedf(s[int(n * 0.99)], 0.01), "max": snappedf(s[n - 1], 0.01)}


## 0 none, 1 light, 2 moderate, 3 severe and worse (Android's own scale); the battery's charge in
## percent and what it gives in mA. Empty elsewhere.
func heat() -> Dictionary:
	if _power == null or _battery == null:
		return {}
	return {"thermal": _power.getCurrentThermalStatus(), "battery": _battery.getIntProperty(4),
			"mA": snappedf(_battery.getIntProperty(2) / 1000.0, 1)}


func report(sim: SimHost, status: Dictionary, more := {}) -> Dictionary:
	var m := sim.memory()
	var d := {
		"app": ProjectSettings.get_setting("application/config/version"), "engine": sim.engine_rev(),
		"device": OS.get_model_name(), "system": "%s %s" % [OS.get_name(), OS.get_version()],
		"gpu": RenderingServer.get_video_adapter_name(), "screen": str(DisplayServer.window_get_size()),
		"fps": Engine.get_frames_per_second(), "frame_ms": frames(),
		"draw_calls": Performance.get_monitor(Performance.RENDER_TOTAL_DRAW_CALLS_IN_FRAME),
		"drawn": sim.drawn(), "nodes": Performance.get_monitor(Performance.OBJECT_NODE_COUNT),
		"rss_mib": snappedf(m.get("VmRSS", 0) / 1024.0, 0.1), "peak_mib": snappedf(m.get("VmHWM", 0) / 1024.0, 0.1),
		"swap_mib": snappedf(m.get("VmSwap", 0) / 1024.0, 0.1), "threads": m.get("Threads", 0),
		"video_mib": snappedf(Performance.get_monitor(Performance.RENDER_VIDEO_MEM_USED) / 1048576.0, 0.1),
	}
	d.merge(heat())
	for k: String in ["tick", "tick_ms", "tick_ms_max", "look_ms", "copy_ms", "save_ms", "saves", "snaps", "unseen", "start_ms", "save_error", "error"]:
		if status.get(k) != null:
			d[k] = snappedf(status[k], 0.01) if status[k] is float else status[k]
	d.merge(more)
	return d


static func text(d: Dictionary) -> String:
	var t := PackedStringArray()
	for k: String in d:
		t.append("%s: %s" % [k, d[k]])
	return "\n".join(t)
