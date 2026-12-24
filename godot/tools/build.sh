#!/usr/bin/env bash
# Builds the app. From anywhere:
#
#   godot/tools/build.sh lib              the engine for this machine (Linux), for the editor and tests
#   godot/tools/build.sh desktop          and the Linux app: godot/build/linux/
#   godot/tools/build.sh android          the phone's APK (arm64): godot/build/android/zomsim-debug.apk
#   godot/tools/build.sh look             the same with the prototype of Phase 3F in it (proto/), under a
#                                         name of its own, to stand beside it: .../zomsim-look.apk
#   godot/tools/build.sh emulator         the same for an x86_64 emulator
#   godot/tools/build.sh version          the version of what it would build
#
# (`version look` for that one: 0.3.N, where the app itself is 0.2.N)
#
# A version is 0.2.N: 0.2 is config/version in project.godot, N is $ZOMSIM_BUILD, which on GitHub is
# the number of the run (0 for a build made by hand). Android takes only a higher N over a lower one.
#
# Needs: Rust (rustup), Godot 4.6.3 as $GODOT (default: godot) with its export templates. For Android
# also ANDROID_HOME (platform-tools, build-tools), ANDROID_NDK_HOME and a JDK 17 (docs/engine-phase3-e.md).
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
rust=$here/../rust
godot=${GODOT:-godot}
target=${CARGO_TARGET_DIR:-$rust/target}
api=24 # Android 7: Godot 4.6's own minimum

build=${ZOMSIM_BUILD:-0}
[[ $build =~ ^[0-9]+$ ]] || { echo "ZOMSIM_BUILD is not a number: $build" >&2; exit 1; }
version=$(sed -nE 's|^config/version="([0-9]+\.[0-9]+)\.[0-9]+"$|\1|p' "$here/project.godot").$build
[[ " $* " == *" look "* ]] && version=0.3.$build

stamp() { # the version into the project while it is exported, and out again
	local was
	was=$(mktemp -d)
	cp "$here/project.godot" "$here/export_presets.cfg" "$was/"
	# shellcheck disable=SC2064
	trap "cp '$was/project.godot' '$was/export_presets.cfg' '$here/' && rm -r '$was'" EXIT
	sed -i "s|^config/version=.*|config/version=\"$version\"|" "$here/project.godot"
	sed -i "s|^version/code=.*|version/code=$((build > 0 ? build : 1))|" "$here/export_presets.cfg"
}

lib() { # rust target, folder under extensions/bin
	(cd "$rust" && cargo build --locked --release -p sim-godot ${1:+--target "$1"})
	mkdir -p "$here/extensions/bin/$2"
	cp "$target/${1:+$1/}release/libsim_godot.so" "$here/extensions/bin/$2/"
}

ndk() { # rust target, folder
	: "${ANDROID_NDK_HOME:?set it to the NDK}"
	local tools up
	tools=$(echo "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin)
	up=$(echo "$1" | tr 'a-z-' 'A-Z_')
	rustup target add "$1"
	export "CARGO_TARGET_${up}_LINKER=$tools/$1$api-clang"
	# (phones with 16 KB pages, Android 15 on, refuse a library laid out for 4 KB)
	export "CARGO_TARGET_${up}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384"
	lib "$1" "$2"
	"$tools/llvm-strip" "$here/extensions/bin/$2/libsim_godot.so"
}

settings() { # what the editor would ask for once: where the SDK is, and a throwaway debug key
	: "${ANDROID_HOME:?set it to the Android SDK}"
	local dir=${XDG_CONFIG_HOME:-$HOME/.config}/godot key=${ZOMSIM_DEBUG_KEYSTORE:-$HOME/.android/debug.keystore}
	local java=${JAVA_HOME:-$(dirname "$(dirname "$(readlink -f "$(command -v javac)")")")}
	if [ ! -f "$key" ]; then
		mkdir -p "$(dirname "$key")"
		keytool -genkeypair -keyalg RSA -alias androiddebugkey -keypass android -storepass android \
			-keystore "$key" -dname "CN=Android Debug,O=Android,C=US" -validity 9999
	fi
	export GODOT_ANDROID_KEYSTORE_DEBUG_PATH=$key
	export GODOT_ANDROID_KEYSTORE_DEBUG_USER=androiddebugkey GODOT_ANDROID_KEYSTORE_DEBUG_PASSWORD=android
	local f=$dir/editor_settings-4.6.tres
	if [ ! -f "$f" ]; then
		mkdir -p "$dir"
		printf '[gd_resource type="EditorSettings" format=3]\n\n[resource]\nexport/android/java_sdk_path = "%s"\nexport/android/android_sdk_path = "%s"\n' \
			"$java" "$ANDROID_HOME" >"$f"
	fi
	mkdir -p "$here/build/android"
	python3 "$here/tools/keep_open.py" "$("$godot" --headless --version | grep -oE '^[0-9.]+[0-9]\.[a-z]+[0-9]*' |
		sed "s|^|${XDG_DATA_HOME:-$HOME/.local/share}/godot/export_templates/|")/android_debug.apk" "$here/build/android/template.apk"
}

app() { # preset, file, debug or release
	mkdir -p "$(dirname "$here/$2")"
	stamp
	# (with only a phone's library built, the editor says it does not know SimHost: the app will)
	# (the editor now and then falls over as it closes after a first import, with all of it done:
	# the second has nothing left to do and must end well)
	"$godot" --headless --path "$here" --import || "$godot" --headless --path "$here" --import
	"$godot" --headless --path "$here" "--export-$3" "$1" "$here/$2"
	test -s "$here/$2"
	ls -l "$here/$2"
}

case ${1:-lib} in
version) echo "$version" ;;
lib) lib "" linux.x86_64 ;;
desktop)
	lib "" linux.x86_64
	strip --strip-debug "$here/extensions/bin/linux.x86_64/libsim_godot.so"
	app Linux build/linux/zomsim.x86_64 release
	;;
android)
	ndk aarch64-linux-android android.arm64
	settings
	app Android build/android/zomsim-debug.apk debug
	;;
look)
	ndk aarch64-linux-android android.arm64
	settings
	app "Android look" build/android/zomsim-look.apk debug
	;;
emulator)
	ndk x86_64-linux-android android.x86_64
	settings
	app "Android emulator" build/android/zomsim-emulator.apk debug
	;;
*)
	sed -n '2,20p' "$0"
	exit 1
	;;
esac
