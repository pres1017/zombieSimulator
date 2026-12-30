#!/usr/bin/env bash
# The Rust tests in three parts that take about as long as each other, for three jobs side by side:
#   .github/rust-tests.sh fights|story|rest [--list]
# `rest` is whatever the other two do not name, so a new test file is run without a word here. If one part
# grows past the others, move a file (docs: "Checks" in AGENTS.md: 15 minutes, 20 at most).
set -euo pipefail
cd "$(dirname "$0")/../rust"
fights="fights walk"
story="story proto marks report host interiors recovery"

# (sim-godot has no tests here: it needs Godot)
all=$(ls sim-core/tests/*.rs sim-cli/tests/*.rs sim-host/tests/*.rs | xargs -n1 basename -s .rs | sort -u)
for f in $fights $story; do
	grep -qx "$f" <<<"$all" || { echo "no test file is named $f: $0" >&2; exit 1; }
done
case ${1:-} in
fights) mine=$fights ;;
story) mine=$story ;;
rest) mine=$(grep -vxF "$(tr ' ' '\n' <<<"$fights $story")" <<<"$all") ;;
*) sed -n '2,6p' "$0" >&2; exit 1 ;;
esac
if [ "${2:-}" = --list ]; then printf '%s\n' $mine; exit; fi

# (as optimized as a release, only without linking each test program as a whole program: rust/Cargo.toml)
test=(cargo test --locked --profile quick)
if [ "$1" = rest ]; then
	"${test[@]}" --lib --bins $(printf -- '--test %s ' $mine)
	"${test[@]}" --doc
else
	"${test[@]}" $(printf -- '--test %s ' $mine)
fi
