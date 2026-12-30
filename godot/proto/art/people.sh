#!/bin/bash
# Makes the people of Phase 5 anew: people.sh MAKEHUMAN_DATA (its `data` directory; docs/credits.md says from where).
# Needs Blender 4 with numpy, and Godot on a screen (xvfb-run will do).
set -e
here=$(cd "$(dirname "$0")" && pwd); work=$(mktemp -d)
python3 -I "$here/people.py" "$1" "$work"
blender -b --python-exit-code 1 -P "$here/people_blender.py" -- "$work" man_a man_b man_c woman_a woman_b woman_c boy girl | grep FIGURE
python3 -I "$here/people_pack.py" "$work"
xvfb-run -a godot --path "$here/../.." --rendering-driver opengl3 --script res://proto/scripts/tools/people.gd -- "$work/people.json"
rm -r "$work"
# The portraits by hand, some five minutes (docs/phase-5a.md): three folders living, undead and howls;
#   people.py DATA living faces; people.py DATA undead undead; people.py DATA howls howls
#   blender -b -P faces_blender.py -- FOLDER face_00 ... face_47     for each, in several processes
#   faces_pack.py living undead howls ../faces.png
