#!/usr/bin/env bash
# The films of the audit, as MP4 with a manifest: film.sh DIR [NAME ...] (all of them, if none is named);
# film.sh --list names them.
# From 31 to 39 they compare the four looks of docs/phase-3f-close-look.md: each is made four times, and put
# together A B over C D. 40 is stopped in the middle of a stride and goes from one look to another and back.
# 41 to 56 are the fights of docs/phase-3f-combat.md; 55 and 56 are 41 and 42 with smaller pixels.
# 57 to 59 are the benchmark of docs/phase-3g.md; 60 and 62 to 66 are other scenes of it.
# 72 and 73 follow somebody in the sheet of Phase 4A, upright as on a phone (docs/phase-4a.md); 73 across a save.
# 80 and 81 are the camera that finds its own way (docs/phase-4b.md); 82 is the county played back (docs/phase-4c.md).
# 90 to 99 are of Phase 5A (docs/phase-5a.md), with sound; 90 has the look of Phase 4 beside it; 92 and 97 to 99 are fights.
# 21 to 24 are windows of 99, 97, 98 and 92 for comparing motion (docs/phase-5c.md), the card hidden and without sound; 28 is 24 from two seconds earlier.
# 29 is a rescue of the same run for the same purpose. The *-grips-* go on from moments of it that were kept.
# 77 and 78 are two cues of a fight for Phase 5C: a struggle in vain in a crowd, and a first shot that misses one that comes late.
# 79 is how the undead come at somebody across a hall with nothing in the way.
# 30 is a fight in the open, to see that what changes indoors does it no harm.
# 25 to 27 are of Phase 5B (docs/phase-5b.md), with sound.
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
  if [ "${1%%-*}" -gt 30 ] && [ "${1%%-*}" -lt 40 ] && [ -z "${TREAT:-}" ]; then
    four "$1"
    return
  fi
  if [ "$1" = 90-one-street ] && [ -z "${ERA:-}" ]; then
    versus "$1"
    return
  fi
  local sound=()
  [[ ${1%%-*} -ge 90 || ${1%%-*} = 2[5-7] ]] && sound=(--write-movie "$OUT/$1.avi")
  export XDG_DATA_HOME; XDG_DATA_HOME=$(mktemp -d)
  # (these go on from a moment that was kept, the one before film 41's shot: Phase 3G's benchmark)
  local kept=()
  if [[ $1 = *-benchmark-* || $1 = *-kept-* ]]; then
    local which=film-41
    [[ $1 = *-kept-* ]] && which=film-${1%%-*}
    tar -C "$XDG_DATA_HOME" -xJf "proto/benchmark/$which.tar.xz"
    kept=(--run="$XDG_DATA_HOME")
  elif [[ $1 = *-grips-* ]]; then
    tar -C "$XDG_DATA_HOME" -xJf proto/benchmark/film-grips.tar.xz
    kept=(--run="$XDG_DATA_HOME/$(cut -d- -f2-3 <<<"$1")")
  fi
  xvfb-run -a -s "-screen 0 2000x2000x24" timeout 3000 "$GODOT" --path . --fixed-fps 30 --audio-driver Dummy \
    --rendering-driver opengl3 --resolution 1920x1080 "${sound[@]}" res://proto/town.tscn -- \
    --film="$OUT" --name="$1" ${ERA:+--era=$ERA} --treat="${TREAT:-D}" "${kept[@]}" ${SHORT:+--short=1} > "$OUT/$1.log" 2>&1 || true
  rm -rf "$XDG_DATA_HOME"
  grep -E "^FILM|SCRIPT ERROR|SHADER ERROR" "$OUT/$1.log" || true
  if [ ${#sound[@]} -gt 0 ] && [ -s "$OUT/$1.json" ]; then
    # (Godot's own film is only wanted for its sound: it has every frame in it, also those between two moments)
    ffmpeg -y -loglevel error -i "$OUT/$1.mp4" -ss "$(jq .sound_from "$OUT/$1.json")" -i "$OUT/$1.avi" -map 0:v -map 1:a \
      -c:v copy -c:a aac -b:a 128k -shortest -movflags +faststart "$OUT/with-$1.mp4"
    mv "$OUT/with-$1.mp4" "$OUT/$1.mp4"
  fi
  rm -f "$OUT/$1.avi"
  [ -s "$OUT/$1.json" ] || { tail -20 "$OUT/$1.log"; return 1; }
}
versus() { # (as it was, and as it is, with the sound of the second)
  local all=$OUT here e in=()
  for e in 4 5; do
    here=$(mktemp -d)
    (OUT=$here ERA=$e; export OUT ERA; one "$1") || { cp "$here"/*.log "$all/" || true; return 1; }
    mv "$here/$1.mp4" "$all/part-$1-$e.mp4"
    jq '.looks = "Phase 4 at the left, Phase 5A at the right" | .size = "2160x1920"' "$here/$1.json" > "$all/$1.json"
    in+=(-i "$all/part-$1-$e.mp4")
  done
  ffmpeg -y -loglevel error "${in[@]}" -filter_complex "[0:v][1:v]hstack[v]" -map "[v]" -map 1:a -c:v libx264 -preset fast -crf 21 \
    -c:a copy -pix_fmt yuv420p -movflags +faststart "$all/$1.mp4"
  rm "$all/part-$1"-*.mp4
}
four() {
  local all=$OUT here t in=()
  for t in A B C D; do
    here=$(mktemp -d)
    (OUT=$here TREAT=$t; export OUT TREAT; one "$1") || { cp "$here"/*.log "$all/" || true; return 1; }
    mv "$here/$1.mp4" "$all/part-$1-$t.mp4"
    jq '.looks = "A as it is, B larger pixels close by, C refined, D both" | .size = "1920x1920"' "$here/$1.json" > "$all/$1.json"
    in+=(-i "$all/part-$1-$t.mp4")
  done
  ffmpeg -y -loglevel error "${in[@]}" -filter_complex \
    "[0][1]hstack[u];[2][3]hstack[l];[u][l]vstack" -c:v libx264 -preset fast -crf 20 -pix_fmt yuv420p \
    -movflags +faststart "$all/$1.mp4"
  rm "$all/part-$1"-*.mp4
}
export -f one four versus
printf '%s\n' "$@" | xargs -P "${JOBS:-2}" -I{} bash -c 'one {}'
# one list of all that is there
jq -s '{films: .}' "$out"/[0-9]*.json > "$out/manifest.json"
