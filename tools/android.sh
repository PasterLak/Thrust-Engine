#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
source "$ROOT/tools/lib/android_sdk.sh"
usage="usage: android.sh build|run <package> <example or library> [--abi arm64|x86|all] [--assets FOLDER]"
[[ $# -ge 3 && ("$1" == build || "$1" == run) ]] || die "$usage"
action="$1" package="$2" program="$3"
shift 3
abi=all assets=""
while [[ $# -gt 0 ]]; do
  case "$1" in
  --abi) abi="${2:-}" ;;
  --assets) assets="${2:-}" ;;
  *) die "$usage" ;;
  esac
  shift 2 || die "$usage"
done
oldest=26
case "$abi" in
arm64) targets=(aarch64-linux-android) ;;
x86) targets=(x86_64-linux-android) ;;
all) targets=(aarch64-linux-android x86_64-linux-android) ;;
*) die "$usage" ;;
esac
find_sdk
command -v keytool >/dev/null || die "a JDK is missing, keytool is not in the path"

name="${program//_/-}"
identity="${ANDROID_PACKAGE_PREFIX:-dev.thrust}.${program//-/_}"
output=".cache/android"
work="$output/build/$name"
mkdir -p "$work/res/values"

if [[ -z "$assets" && "$package/$program" == thrust-gl/phone ]]; then
  assets="$output/village"
  mkdir -p "$assets"
  run_step android-assets '^error' cargo run --release -p thrust-raster --example cook_village -- "$output/village.pack"
  cp "$output/village.pack" "$assets/village.pack"
fi

kind=(--lib) folder=""
if cargo metadata --no-deps --format-version 1 | python -c '
import json, sys
found = [t for p in json.load(sys.stdin)["packages"] if p["name"] == sys.argv[1] for t in p["targets"]]
sys.exit(not any(t["name"] == sys.argv[2] and "example" in t["kind"] for t in found))' "$package" "$program"; then
  kind=(--example "$program") folder=/examples
fi

libraries=()
for target in "${targets[@]}"; do
  below="${target//-/_}"
  upper="$(tr '[:lower:]' '[:upper:]' <<<"$below")"
  export "CC_$below=$CLANG/clang$EXE" "CXX_$below=$CLANG/clang++$EXE" "AR_$below=$CLANG/llvm-ar$EXE"
  export "CFLAGS_$below=--target=$target$oldest" "CXXFLAGS_$below=--target=$target$oldest"
  export "CXXSTDLIB_$below=c++_static"
  export "CARGO_TARGET_${upper}_LINKER=$CLANG/clang$EXE"
  export "CARGO_TARGET_${upper}_RUSTFLAGS=-C link-arg=--target=$target$oldest -C link-arg=-Wl,-z,max-page-size=16384"
  CARGO_PROFILE_RELEASE_STRIP=symbols CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
    run_step "android-$target" '^error' cargo build --release --target "$target" -p "$package" "${kind[@]}" ||
    die "is the target installed? rustup target add $target"
  case "$target" in
  aarch64*) place=arm64-v8a ;;
  *) place=x86_64 ;;
  esac
  libraries+=("$place=target/$target/release$folder/lib${program//-/_}.so")
done

level="${PLATFORM##*-}"
cat >"$work/res/values/styles.xml" <<XML
<?xml version="1.0" encoding="utf-8"?>
<resources>
<style name="Game" parent="@android:style/Theme.Material.NoActionBar.Fullscreen">
<item name="android:windowBackground">@android:color/black</item>
<item name="android:navigationBarColor">@android:color/transparent</item>
</style>
</resources>
XML
mkdir -p "$work/res/values-v28"
sed 's|</style>|<item name="android:windowLayoutInDisplayCutoutMode">shortEdges</item>\n</style>|' \
  "$work/res/values/styles.xml" >"$work/res/values-v28/styles.xml"
cat >"$work/AndroidManifest.xml" <<XML
<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="$identity" android:versionCode="1" android:versionName="1.0">
<uses-sdk android:minSdkVersion="$oldest" android:targetSdkVersion="$level"/>
<uses-feature android:glEsVersion="0x00030000" android:required="true"/>
<uses-feature android:name="android.hardware.touchscreen" android:required="false"/>
<application android:label="$name" android:theme="@style/Game" android:hasCode="false" android:debuggable="true"
 android:extractNativeLibs="false" android:allowBackup="false" android:appCategory="game" android:enableOnBackInvokedCallback="false">
<activity android:name="android.app.NativeActivity" android:exported="true" android:launchMode="singleTask" android:resizeableActivity="true"
 android:configChanges="orientation|screenSize|smallestScreenSize|screenLayout|density|keyboard|keyboardHidden|navigation|uiMode|fontScale|layoutDirection|locale|touchscreen|colorMode|mcc|mnc|fontWeightAdjustment|grammaticalGender|assetsPaths|resourcesUnused">
<meta-data android:name="android.app.lib_name" android:value="${program//-/_}"/>
<meta-data android:name="android.app.func_name" android:value="thrust_activity"/>
<intent-filter><action android:name="android.intent.action.MAIN"/><category android:name="android.intent.category.LAUNCHER"/></intent-filter>
</activity>
</application>
</manifest>
XML
"$BUILD_TOOLS/aapt2$EXE" compile --dir "$work/res" -o "$work/res.zip"
"$BUILD_TOOLS/aapt2$EXE" link -o "$work/base.apk" -I "$PLATFORM/android.jar" --manifest "$work/AndroidManifest.xml" "$work/res.zip"
python tools/lib/android_pack.py "$work/base.apk" "$assets" "${libraries[@]}"
"$BUILD_TOOLS/zipalign$EXE" -P 16 -f 4 "$work/base.apk" "$output/$name.apk"

key="$output/debug.keystore"
if [[ ! -f "$key" ]]; then
  keytool -genkeypair -keystore "$key" -storepass android -keypass android -alias debug \
    -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Debug" 2>/dev/null
fi
java -jar "$BUILD_TOOLS/lib/apksigner.jar" sign --v4-signing-enabled false --ks "$key" --ks-pass pass:android "$output/$name.apk"
echo "built $output/$name.apk, $(($(wc -c <"$output/$name.apk") / 1024)) KB"
[[ "$action" == run ]] || exit 0
exec bash tools/gpu.sh share --limit "${ANDROID_LIMIT:-540}" bash "$ROOT/tools/lib/android_try.sh" "$ROOT/$output/$name.apk" "$identity"
