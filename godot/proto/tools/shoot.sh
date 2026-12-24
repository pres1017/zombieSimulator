#!/usr/bin/env bash
# Pictures of the prototype (Phase 3F) at work, for the report: godot/proto/tools/shoot.sh DIR
# Real runs of East Navarro (hard-won, seed 1), nothing staged, the light by the run's own clock.
# Several at once: each is a run of its own up to its hour.
set -euo pipefail
here=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$1"
out=$(cd "$1" && pwd)
shoot() { # name, window, picture scale, the rest
	local dir=$out/$1 size=$2 scale=$3
	shift 3
	XDG_DATA_HOME=$out/.home/$(basename "$dir") xvfb-run -a -s "-screen 0 2000x2400x24" "${GODOT:-godot}" --path "$here" --audio-driver Dummy --rendering-driver opengl3 \
		--resolution "$size" res://proto/town.tscn -- --scene="$dir" --scale="$scale" "$@" >"$dir.log" 2>&1 || echo "$dir: failed"
	grep -E "SCENE|SHADER ERROR|SCRIPT ERROR" "$dir.log" || true
}
phone="1080x2400 2.625"
wide="1920x1080 1.5"
# (a tick is five minutes; tick 0 is 20:00 of day 0. 6 is the pharmacy, t0 the town of Kerens)
# shellcheck disable=SC2086
{
	shoot phone-day $phone --at=516 --turn=2 --look=county,t0:0.13,t0:0.6,6:3,6:9,6:26 &
	shoot phone-dusk $phone --at=572 --turn=2 --look=county,6:7,6:16 &
	shoot phone-night $phone --at=600 --turn=2 --look=6:3,6:12,z0:18 &
	wait
	shoot phone-follow $phone --at=228 --look=t0:3 --follow=0:2:24:m --shots=3 --every=1.2 &
	shoot wide-dusk $wide --at=572 --turn=2 --look=6:6,6:14 &
	shoot wide-crowd $wide --at=1104 --turn=1 --look=z0:16,z6:26 &
	shoot wide-day $wide --at=516 --turn=2 --look=6:3 &
	wait
}
rm -rf "$out/.home"
if grep -lE "SHADER ERROR|SCRIPT ERROR|failed" "$out"/*.log; then exit 1; fi
