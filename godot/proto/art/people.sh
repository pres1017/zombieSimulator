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
# (the portraits, docs/phase-5a.md: people.py DATA DIR faces, faces_blender.py on DIR, faces_pack.py DIR ../faces.png)
