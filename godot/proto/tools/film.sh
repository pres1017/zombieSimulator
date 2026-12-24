#!/usr/bin/env bash
# The films of the audit, as MP4 with a manifest: film.sh DIR [NAME ...] (all of them, if none is named);
# film.sh --list names them.
# SHORT=1 makes a tenth of each; JOBS at once (2). Needs the desktop build, ffmpeg and xvfb.
set -euo pipefail
cd "$(dirname "$0")/../.."
names() { grep -oE '^	"[0-9]{2}-[a-z0-9-]+"' proto/scripts/tools/film.gd | tr -d '"	'; }
[ "$1" = --list ] && { names; exit; }
mkdir -p "$1" && out=$(cd "$1" && pwd) && shift
export GODOT=${GODOT:-godot} FILM_COMMIT=${FILM_COMMIT:-$(git rev-parse HEAD)} OUT=$out
if [ $# = 0 ]; then
  # shellcheck disable=SC2046
  set -- $(names)
fi
one() {
  export XDG_DATA_HOME; XDG_DATA_HOME=$(mktemp -d)
  xvfb-run -a -s "-screen 0 2000x2000x24" timeout 3000 "$GODOT" --path . --fixed-fps 30 --audio-driver Dummy \
    --rendering-driver opengl3 --resolution 1920x1080 res://proto/town.tscn -- \
    --film="$OUT" --name="$1" ${SHORT:+--short=1} > "$OUT/$1.log" 2>&1 || true
  rm -rf "$XDG_DATA_HOME"
  grep -E "^FILM|SCRIPT ERROR|SHADER ERROR" "$OUT/$1.log" || true
  [ -s "$OUT/$1.json" ] || { tail -20 "$OUT/$1.log"; return 1; }
}
export -f one
printf '%s\n' "$@" | xargs -P "${JOBS:-2}" -I{} bash -c 'one {}'
# one list of all that is there
jq -s '{films: .}' "$out"/[0-9]*.json > "$out/manifest.json"
