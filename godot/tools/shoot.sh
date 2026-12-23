#!/usr/bin/env bash
# Runs the app with a screen of its own where there is none: godot/tools/shoot.sh --tour=DIR ...
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
exec xvfb-run -a -s "-screen 0 1600x1200x24" "${GODOT:-godot}" --path "$here" --audio-driver Dummy --rendering-driver opengl3 -- "$@"
