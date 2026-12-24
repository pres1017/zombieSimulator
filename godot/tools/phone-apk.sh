#!/usr/bin/env bash
# Looks over the phone's own APK (arm64), then installs and opens it on a running emulator that can
# translate arm64 (Android 11 on, Google's x86_64 images). It takes the app off again afterwards.
#   godot/tools/phone-apk.sh zomsim-debug.apk [VERSION]      the version it must say it is
set -euo pipefail
apk=$1 app=${APP:-com.zomsim.prototype}
tools=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
"$tools/aapt" dump badging "$apk" | grep -E "^package|sdkVersion|targetSdk|native-code|testOnly|debuggable|launchable|uses-permission|uses-feature"
if [ -n "${2:-}" ]; then
	"$tools/aapt" dump badging "$apk" | grep -q "versionCode='${2##*.}' versionName='$2'" || { echo "FAIL it is not version $2"; exit 1; }
	echo "ok   it is version $2"
fi
"$tools/apksigner" verify --verbose --print-certs "$apk" | grep -vE "public key|WARNING"
"$tools/zipalign" -c -P 16 4 "$apk" && echo "ok   aligned, also for 16 KB pages"
adb shell getprop ro.product.cpu.abilist
# (as from a file on the phone, with Android's own checks of what it installs)
adb shell settings put global verifier_verify_adb_installs 1
adb push "$apk" /data/local/tmp/z.apk >/dev/null
adb shell pm install --abi arm64-v8a -i com.google.android.packageinstaller /data/local/tmp/z.apk
adb shell dumpsys package $app | grep -E "primaryCpuAbi|versionName|targetSdk"
echo "ok   the phone's APK installs"
adb logcat -b all -c || adb logcat -c
adb shell monkey -p $app -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1
for _ in $(seq 120); do
	adb logcat -d -s godot:V | grep -q "ZOMSIM ready" && break
	sleep 1
done
adb logcat -d -s godot:V AndroidRuntime:E DEBUG:F libc:F | tail -40
if ! adb logcat -d -s godot:V | grep -q "ZOMSIM ready"; then
	echo "FAIL the phone's APK does not start"
	adb logcat -d -b main,system,crash,events | grep -E "zomsim| godot |wm_(relaunch|destroy|finish|pause|stop|create)|am_(kill|proc_died|crash)|Config changes|Fatal signal|DEBUG  " |
		grep -v AppsFilter | head -120
	exit 1
fi
echo "ok   and starts"
adb uninstall $app
