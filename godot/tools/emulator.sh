#!/usr/bin/env bash
# Plays the app on a running Android emulator (or a phone on a cable) by touch, as a person would:
# begin, play, leave it, come back, have it killed, go on. Pictures and the log go to a folder.
#   godot/tools/emulator.sh build/android/zomsim-emulator.apk OUT
set -euo pipefail
apk=$1 out=$2 app=${APP:-com.zomsim.prototype}
mkdir -p "$out"
log() { adb logcat -d -s godot:V AndroidRuntime:E DEBUG:F libc:F; }
fail() { echo "FAIL $1"; shot failed; adb shell dumpsys window | grep -E "mCurrentFocus|mFocusedApp"; log | tail -60; trace; exit 1; }
trace() { # why it fell over, where the emulator lets one see
	adb root >/dev/null 2>&1 && sleep 3 && adb wait-for-device
	adb shell 't=$(ls -t /data/tombstones 2>/dev/null | grep -v pb | head -1); [ -n "$t" ] && head -70 /data/tombstones/$t' || true
}
shot() { adb exec-out screencap -p >"$out/$1.png"; }
lines() { log | grep -c "$1" || true; }
# wait until the log has one more line like this
after() { # what, how many there were, seconds
	for _ in $(seq "$3"); do
		[ "$(lines "$1")" -gt "$2" ] && return 0
		sleep 1
	done
	fail "nothing said \"$1\" within $3 s"
}
told() { # the buttons and the tick, asked anew
	local n
	n=$(lines "ZOMSIM tick")
	adb shell input keyevent KEYCODE_F9
	after "ZOMSIM tick" "$n" 60
}
touch_() { # a button by its text
	local at
	told
	at=$(log | grep "ZOMSIM button" | grep -E " $1\s*$" | tail -1 | sed -E 's/.*button ([0-9]+) ([0-9]+).*/\1 \2/' || true)
	[ -n "$at" ] || fail "no button \"$1\""
	# shellcheck disable=SC2086
	adb shell input tap $at
	sleep 1
}
tick() {
	told
	log | grep "ZOMSIM tick" | tail -1 | sed -E 's/.*tick (-?[0-9]+) .*/\1/'
}
start() { adb shell monkey -p $app -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1; }

adb logcat -c
# (or Android's own word about full screens lies over the app and takes the keys)
adb shell settings put secure immersive_mode_confirmations confirmed
adb install -r "$apk"
start
after "ZOMSIM ready" 0 120
sleep 3
shot 1-menu
n=$(lines "in play at")
touch_ "New simulation"
shot 2-new
touch_ "Let it begin"
after "in play at" "$n" 120
sleep 2
shot 3-county
if [ "$app" = com.zomsim.look ]; then
	# the prototype of Phase 3F: that it draws on Android at every closeness, and what it measures
	# (it first makes all materials ready, one in each picture; that takes this emulator seconds for each)
	after "ZOMSIM warm" 0 240
	log | grep "ZOMSIM warm" | sed 's/.*ZOMSIM/ok   it is/'
	touch_ "Play"
	sleep 20
	shot 4-playing
	a=$(tick)
	[ "$a" -gt 1 ] || fail "it does not play"
	echo "ok   it plays: tick $a"
	measure() { # the pictures' name
		touch_ "Menu"
		touch_ "Developer"
		touch_ "Measure drawing"
		n=$(lines "ZOMSIM measured")
		touch_ "Measure"
		for k in $(seq 10 25); do
			sleep 4
			[ "$(lines "ZOMSIM measured")" -gt "$n" ] && break
			shot "$k-$1"
		done
		after "ZOMSIM measured" "$n" 600
	}
	measure measuring
	# the look before the close-up experiment is still in there, with shaders and shapes of its own
	touch_ "Menu"
	touch_ "Developer"
	touch_ "Compare close-range looks"
	touch_ "Show the bar and look around"
	touch_ "A"
	sleep 5
	shot 30-look-a
	log | grep -E "BENCH|SHADER|ERROR" | cut -c1-600
	if log | grep -qE "SHADER ERROR|SCRIPT ERROR|panicked"; then fail "something is wrong with it"; fi
	exit 0
fi
touch_ "5 min/s"
touch_ "Play"
sleep 15
shot 4-playing
a=$(tick)
echo "ok   it plays: tick $a"
[ "$a" -gt 5 ] || fail "it does not play"

# the phone's theme changes while it plays (here: its row of buttons): the app must not be begun anew
bars=com.android.internal.systemui.navbar
bar=$(adb shell cmd overlay list | tr -d '\r' | grep -oE "^\[x\] $bars.*" | head -1 | cut -c5-)
p=$(adb shell pidof $app)
for to in gestural threebutton; do
	adb shell cmd overlay enable-exclusive --category $bars.$to
	sleep 4
done
[ -z "$bar" ] || adb shell cmd overlay enable-exclusive --category "$bar"
sleep 4
adb logcat -d -b system | grep -qE "Config changes=[89a-f][0-9a-f]{7} " || fail "the theme did not change: nothing was tested"
[ "$(adb shell pidof $app)" = "$p" ] || fail "a change of theme closes it"
t=$(tick)
[ "$t" -gt "$a" ] || fail "a change of theme stops it"
echo "ok   it plays on through a change of theme: tick $t"

n=$(lines "out of sight")
adb shell input keyevent KEYCODE_HOME
after "out of sight, saved: true" "$n" 20
sleep 3
n=$(lines "back in sight")
start
after "back in sight" "$n" 30
b=$(tick)
sleep 3
c=$(tick)
echo "ok   out of sight and back: tick $b, and still $c"
[ "$b" -ge "$a" ] && [ "$b" = "$c" ] || fail "it did not wait"
shot 5-back

n=$(lines "out of sight")
adb shell input keyevent KEYCODE_POWER # the screen off, and on again
after "out of sight, saved: true" "$n" 20
adb shell input keyevent KEYCODE_WAKEUP
adb shell wm dismiss-keyguard
sleep 4
c=$(tick)
[ "$c" = "$b" ] || fail "locked at $b, at $c after"
echo "ok   locked and unlocked"

touch_ "Play"
sleep 12
c=$(tick)
adb shell am force-stop $app
sleep 2
r=$(lines "ZOMSIM ready")
start
after "ZOMSIM ready" "$r" 60
sleep 3
shot 6-again
n=$(lines "in play at")
touch_ "Continue"
after "in play at" "$n" 60
d=$(log | grep "in play at" | tail -1 | sed -E 's/.*tick ([0-9]+).*/\1/')
echo "ok   killed at tick $c or later, goes on from $d"
[ "$d" -ge "$b" ] || fail "lost more than it may"
sleep 2
shot 7-continued
n=$(lines "saved by hand")
touch_ "Save"
after "saved by hand: ok" "$n" 30
echo "ok   saved, and said so when it was"
# measuring: asked first, and the run is where it was afterwards
touch_ "Menu"
touch_ "Developer"
touch_ "Measure drawing"
shot 8-measure
n=$(lines "ZOMSIM measured")
touch_ "Measure"
after "ZOMSIM measured" "$n" 600
m=$(log | grep "ZOMSIM measured" | tail -1)
echo "$m" | grep -qE "true, from tick ([0-9]+), back at \1\s*$" || fail "measuring moved the run: $m"
echo "ok   ${m##*ZOMSIM }"
[ "$(lines "ZOMSIM sample .*battery")" -gt 0 ] || fail "no sample of heat and battery"
touch_ "Find"
sleep 2
shot 9-find
adb shell input keyevent KEYCODE_BACK
sleep 1
w=$(adb shell wm size | grep -oE '[0-9]+x[0-9]+' | tail -1)
x=$((${w%x*} / 2)) y=$((${w#*x} / 2))
where() { told; log | grep "ZOMSIM tick" | tail -1; }
e=$(where)
adb shell input swipe $x $y $((x - x / 2)) $y 400
sleep 1
f=$(where)
[ "${e#* at }" != "${f#* at }" ] || fail "a finger does not move the map: $f"
echo "ok   a finger moves the map"
touch_ "County"
# Ashford, the middle of the made-up county, or whatever town is nearest
for dx in 0 -40 40 -80 80 -120; do
	adb shell input tap $((x + dx)) $y
	sleep 1
	case $(where) in *"card 4"*) echo "ok   a touch on a town opens its card"; break ;; esac
done
where | grep -q "card 4" || fail "no town was touched"
sleep 1
shot 10-touched
adb shell dumpsys meminfo $app >"$out/meminfo.txt" || true
log >"$out/log.txt"
if grep -E "SCRIPT ERROR|panicked|FATAL|Fatal signal" "$out/log.txt"; then fail "errors in the log"; fi
echo "ok   no errors in the log"
# each picture shows something
python3 - "$out" <<'PY'
import glob, sys
for f in sorted(glob.glob(sys.argv[1] + "/*.png")):
    n = len(open(f, "rb").read())
    print(f"     {f}: {n} bytes")
    assert n > 20_000, f + " looks empty"
PY
grep -E "TOTAL PSS|TOTAL RSS" "$out/meminfo.txt" || true
log | grep "ZOMSIM tick" | tail -3
