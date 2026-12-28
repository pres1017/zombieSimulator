#!/usr/bin/env bash
# The app's own checks, without a screen, in a folder of their own; then a run killed in the middle
# of playing and saving, opened again, against one that was left alone.
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
app() { XDG_DATA_HOME=$home/$1 timeout "${LIMIT:-900}" "${GODOT:-godot}" --headless --path "$here" ${SCENE:-} -- "${@:2}" 2>&1; }

# (the app, and the prototype of Phase 3F at the same time)
SCENE=res://proto/town.tscn app look --check >"$home/look.log" &
app main --check >"$home/main.log" || true
wait $! || true
# (how a run begins, how it is reported in the end and played back)
SCENE=res://proto/town.tscn app ends --check=ends >"$home/ends.log" || true
for one in main look ends; do
	echo "== $one"
	grep -E "CHECK|SCRIPT ERROR|SHADER ERROR|panicked" -A2 "$home/$one.log" || true
	grep -q "CHECK all hold" "$home/$one.log"
	if grep -qE "SCRIPT ERROR|SHADER ERROR|panicked" "$home/$one.log"; then exit 1; fi
done

to=400
app whole --check=whole --to=$to | grep DIGEST >"$home/digest.0" &
for k in 1 2 3; do
	(
		# (whatever it is doing after a while: a tick, a save, a frame)
		XDG_DATA_HOME=$home/kill$k "${GODOT:-godot}" --headless --path "$here" -- --check=play >"$home/play$k" 2>&1 &
		pid=$!
		sleep $((k + 3)).$((RANDOM % 10))
		kill -9 $pid
		wait $pid 2>/dev/null || true
		app kill$k --check=again --to=$to >"$home/again$k"
		echo "killed at tick $(grep AT "$home/play$k" | tail -1 | cut -c4-), $(grep AGAIN "$home/again$k")"
		grep DIGEST "$home/again$k" >"$home/digest.$k"
	) &
done
wait
sort "$home"/digest.? | uniq -c
test "$(cat "$home"/digest.? | wc -l)" = 4
test "$(sort -u "$home"/digest.? | wc -l)" = 1
echo "CHECK ok   a killed run goes on as one that never was"
