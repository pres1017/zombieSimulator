class_name Device
## How the device bears it: frame times, memory, heat, battery. For measuring, and for a report
## from a phone nobody can plug in.

const KEPT := 1200
## A line of what the device went through, this often (seconds), for this many lines: an hour.
const EVERY := 10.0
const LINES := 360

## The run in play, by name.
var run := ""
## The most memory it took until the run was there to be seen, MiB.
var peak_at_start := 0.0
var _frames := PackedFloat32Array()
var _next := 0
var _lines: Array[Dictionary] = []
var _span := PackedFloat32Array()
var _since := 0.0
var _age := 0.0
var _power: JavaObject
var _battery: JavaObject
var _headroom_at := -9000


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
	return spread(_frames)


## Every frame. Each EVERY seconds it notes how the last ones went: a report at the end of ten
## minutes says little of the nine before.
func sample(delta: float, sim: SimHost, status: Dictionary) -> void:
	_age += delta
	_since += delta
	_span.append(delta * 1000.0)
	if _since < EVERY:
		return
	var f := spread(_span)
	var l := {"s": roundi(_age), "fps": snappedf(f.n / _since, 0.1), "ms": f.mean, "p95": f.p95, "p99": f.p99, "max": f.max,
			"tick": sim.tick(), "tick_ms": snappedf(status.get("tick_ms", 0.0), 0.1),
			"playing": int(status.get("phase", "") == "playing"),
			"rss_mib": roundi(sim.memory().get("VmRSS", 0) / 1024.0)}
	l.merge(heat())
	_lines.append(l)
	if _lines.size() > LINES:
		_lines.pop_front()
	skip()
	print("ZOMSIM sample ", JSON.stringify(l))


## Begin the next line here: the app was out of sight.
func skip() -> void:
	_span.clear()
	_since = 0.0


## The worst of the lines kept, and how it began and ended.
func worst() -> Dictionary:
	if _lines.is_empty():
		return {}
	var most := func(k: String) -> float:
		return _lines.map(func(l: Dictionary) -> float: return l.get(k, 0.0)).max()
	var d := {"samples": _lines.size(), "worst_p95": most.call("p95"), "worst_p99": most.call("p99"), "longest_frame": most.call("max"),
			"samples_p95_over_33": _lines.filter(func(l: Dictionary) -> bool: return l.p95 > 33.4).size(),
			"peak_rss_seen": most.call("rss_mib")}
	if _lines[-1].has("thermal"):
		d.peak_thermal = most.call("thermal")
	if _lines[-1].has("battery"):
		d.battery_from_to = "%s to %s" % [_lines[0].battery, _lines[-1].battery]
	if _lines.any(func(l: Dictionary) -> bool: return l.has("headroom")):
		d.peak_headroom = most.call("headroom")
	return d


## All of them, for a spreadsheet.
func table() -> String:
	if _lines.is_empty():
		return ""
	var keys: Array = []
	for l in _lines:
		for k: String in l:
			if not keys.has(k):
				keys.append(k)
	var t := PackedStringArray([",".join(keys)])
	for l in _lines:
		t.append(",".join(keys.map(func(k: String) -> String: return str(l.get(k, "")))))
	return "\n".join(t)


static func spread(all: PackedFloat32Array) -> Dictionary:
	if all.is_empty():
		return {"n": 0, "mean": 0.0, "p95": 0.0, "p99": 0.0, "max": 0.0}
	var s := all.duplicate()
	s.sort()
	var sum := 0.0
	for f in s:
		sum += f
	var n := s.size()
	return {"n": n, "mean": snappedf(sum / n, 0.01), "p95": snappedf(s[int(n * 0.95)], 0.01),
			"p99": snappedf(s[int(n * 0.99)], 0.01), "max": snappedf(s[n - 1], 0.01)}


## 0 none, 1 light, 2 moderate, 3 severe and worse (Android's own scale); the battery's charge in
## percent and what it gives in mA; and how near it is to being slowed down for heat (1: it is),
## where the phone tells. Empty elsewhere.
func heat() -> Dictionary:
	if _power == null or _battery == null:
		return {}
	var d := {"battery": _battery.getIntProperty(4), "mA": snappedf(_battery.getIntProperty(2) / 1000.0, 1)}
	# (Android 10 and 11 brought these two)
	if _power.has_java_method("getCurrentThermalStatus"):
		d.thermal = _power.getCurrentThermalStatus()
	# (it may be asked once in a while only, and then says NaN)
	if Time.get_ticks_msec() - _headroom_at > 9000 and _power.has_java_method("getThermalHeadroom"):
		_headroom_at = Time.get_ticks_msec()
		var h: float = _power.getThermalHeadroom(0)
		if is_finite(h):
			d.headroom = snappedf(h, 0.01)
	return d


func report(sim: SimHost, status: Dictionary, more := {}) -> Dictionary:
	var m := sim.memory()
	var d := {
		"app": ProjectSettings.get_setting("application/config/version"), "engine": sim.engine_rev(), "run": run,
		"device": OS.get_model_name(), "system": "%s %s" % [OS.get_name(), OS.get_version()],
		"gpu": RenderingServer.get_video_adapter_name(), "screen": str(DisplayServer.window_get_size()),
		"fps": Engine.get_frames_per_second(), "frame_ms": frames(),
		"draw_calls": Performance.get_monitor(Performance.RENDER_TOTAL_DRAW_CALLS_IN_FRAME),
		"drawn": sim.drawn(), "nodes": Performance.get_monitor(Performance.OBJECT_NODE_COUNT),
		"rss_mib": snappedf(m.get("VmRSS", 0) / 1024.0, 0.1), "peak_mib": snappedf(m.get("VmHWM", 0) / 1024.0, 0.1),
		"peak_at_start_mib": peak_at_start,
		"swap_mib": snappedf(m.get("VmSwap", 0) / 1024.0, 0.1), "threads": m.get("Threads", 0),
		"video_mib": snappedf(Performance.get_monitor(Performance.RENDER_VIDEO_MEM_USED) / 1048576.0, 0.1),
	}
	d.merge(heat())
	d.merge(worst())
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
