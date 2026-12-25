#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
usage="usage: ios.sh run|build|device <package> <example or binary> [--files FOLDER] [--shot FILE] [--seconds N] [-- arguments]"
[[ $# -ge 3 ]] || die "$usage"
action="$1" package="$2" program="$3"
shift 3
files="" shot="" seconds=20
while [[ $# -gt 0 && "$1" != "--" ]]; do
  case "$1" in
  --files) files="$2" ;;
  --shot) shot="$2" ;;
  --seconds) seconds="$2" ;;
  *) die "$usage" ;;
  esac
  shift 2
done
[[ $# -eq 0 ]] || shift
[[ "$(uname)" == Darwin ]] || die "iOS programs are built on a Mac with Xcode"

case "$action" in
run | build)
  target=aarch64-apple-ios-sim platform=iPhoneSimulator
  [[ "$(uname -m)" == arm64 ]] || target=x86_64-apple-ios
  ;;
device) target=aarch64-apple-ios platform=iPhoneOS ;;
*) die "$usage" ;;
esac
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-16.0}"

kind=--bin place="target/$target/release/$program"
if cargo metadata --no-deps --format-version 1 | python -c '
import json, sys
found = [t for p in json.load(sys.stdin)["packages"] if p["name"] == sys.argv[1] for t in p["targets"]]
sys.exit(not any(t["name"] == sys.argv[2] and "example" in t["kind"] for t in found))' "$package" "$program"; then
  kind=--example place="target/$target/release/examples/$program"
fi
run_step ios-build '^error' cargo build --release --target "$target" -p "$package" "$kind" "$program"

name="${program//_/-}"
identity="${IOS_BUNDLE_PREFIX:-dev.thrust}.$name"
app="target/$target/release/$name.app"
mkdir -p "$app"
[[ -z "$files" ]] || cp -R "$files/." "$app/"
cp "$place" "$app/$program"
cat >"$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$identity</string>
<key>CFBundleName</key><string>$name</string>
<key>CFBundleExecutable</key><string>$program</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleSupportedPlatforms</key><array><string>$platform</string></array>
<key>MinimumOSVersion</key><string>$IPHONEOS_DEPLOYMENT_TARGET</string>
<key>LSRequiresIPhoneOS</key><true/>
<key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
<key>UILaunchScreen</key><dict/>
<key>UIRequiresFullScreen</key><true/>
<key>UIStatusBarHidden</key><true/>
<key>CADisableMinimumFrameDurationOnPhone</key><true/>
<key>UISupportedInterfaceOrientations</key><array>
<string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string>
</array>
</dict></plist>
PLIST
plutil -lint -s "$app/Info.plist"

if [[ "$action" == device ]]; then
  echo "built $app, not signed: sign it with your certificate and profile, then"
  echo "xcrun devicectl device install app --device <name> $app"
  exit 0
fi
codesign --force --sign - "$app" 2>/dev/null
echo "built $app"
[[ "$action" == run ]] || exit 0

device="${IOS_DEVICE:-booted}"
if [[ "$device" == booted ]] && ! xcrun simctl list devices booted | grep -q Booted; then
  device="$(xcrun simctl list devices available | grep -m1 -E 'iPhone' | grep -oE '[0-9A-F-]{36}')"
  [[ -n "$device" ]] || die "no iPhone simulator, add one in Xcode"
fi
[[ "$device" == booted ]] || xcrun simctl bootstatus "$device" -b >/dev/null
xcrun simctl install "$device" "$app"
mkdir -p "$LOGS"
log="$LOGS/ios-run.log"
SIMCTL_CHILD_MTL_DEBUG_LAYER="${MTL_DEBUG_LAYER:-1}" xcrun simctl launch --console-pty --terminate-running-process \
  "$device" "$identity" "$@" >"$log" 2>&1 &
launch=$!
for ((second = 0; second < seconds; second++)); do
  kill -0 "$launch" 2>/dev/null || break
  sleep 1
done
[[ -z "$shot" ]] || xcrun simctl io "$device" screenshot "$shot" 2>/dev/null
if kill -0 "$launch" 2>/dev/null; then
  xcrun simctl terminate "$device" "$identity" 2>/dev/null || true
fi
wait "$launch" || true
tail -n "$MAX_LINES" "$log" | cut -c1-240
