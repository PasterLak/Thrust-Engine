#!/usr/bin/env bash
source "$(dirname "$0")/common.sh"
source "$ROOT/tools/lib/android_sdk.sh"
file="$1" identity="$2"
find_sdk
find_adb
home="$ROOT/.cache/android"
port="${ANDROID_PORT:-5582}"
serial="emulator-$port"
image="$(cd "$SDK" && ls -d system-images/*/*/x86_64 2>/dev/null | sort -V | tail -1)"
[[ -n "$image" ]] || die "the SDK has no x86_64 system image"
mkdir -p "$home/avd/thrust.avd" "$home/home" "$home/shots" "$LOGS"
real() { if command -v cygpath >/dev/null; then cygpath -m "$1"; else echo "$1"; fi; }
avd="$(real "$home/avd")"
cat >"$home/avd/thrust.ini" <<INI
path=$avd/thrust.avd
path.rel=avd/thrust.avd
target=$(cut -d/ -f2 <<<"$image")
INI
cat >"$home/avd/thrust.avd/config.ini" <<INI
AvdId=thrust
abi.type=x86_64
hw.cpu.arch=x86_64
hw.cpu.ncore=4
hw.ramSize=2048
hw.lcd.width=1080
hw.lcd.height=2400
hw.lcd.density=420
hw.gpu.enabled=yes
hw.keyboard=yes
hw.mainKeys=no
disk.dataPartition.size=2G
image.sysdir.1=$image/
tag.id=$(cut -d/ -f3 <<<"$image")
INI
[[ ! -f "$HOME/.android/adbkey.pub" ]] || cp "$HOME/.android/adbkey.pub" "$home/home/"

device() { "$ADB" -s "$serial" "$@"; }
ask() { device shell "$@" </dev/null | tr -d '\r'; }

ANDROID_SDK_ROOT="$SDK" ANDROID_HOME="$SDK" ANDROID_AVD_HOME="$avd" ANDROID_EMULATOR_HOME="$(real "$home/home")" \
  "$SDK/emulator/emulator$EXE" -avd thrust -port "$port" -adb-path "$ADB" -no-window -no-audio -no-snapshot \
  -no-boot-anim -no-metrics -gpu "${ANDROID_GPU:-host}" >"$LOGS/android-emulator.log" 2>&1 &
emulator=$!
finish() {
  device emu kill >/dev/null 2>&1 || true
  for ((wait = 0; wait < 20; wait++)); do
    kill -0 "$emulator" 2>/dev/null || return 0
    sleep 1
  done
  kill "$emulator" 2>/dev/null || true
}
trap finish EXIT

for ((second = 0; ; second += 2)); do
  kill -0 "$emulator" 2>/dev/null || die "the emulator ended (.cache/logs/android-emulator.log)"
  [[ "$(ask getprop sys.boot_completed 2>/dev/null || true)" != 1 ]] || break
  [[ "$second" -lt 300 ]] || die "the emulator does not start"
  sleep 2
done
echo "emulator ready, Android $(ask getprop ro.build.version.release)"

failed=0
check() {
  if [[ "$2" == "$3" ]]; then
    echo "ok $1"
  else
    echo "FAIL $1: $2, expected $3"
    failed=1
  fi
}
process() { ask pidof "$identity" || true; }
begin() { ask am start -W -n "$identity/android.app.NativeActivity" | grep -E 'Error|TotalTime' || true; }
shot() { device exec-out screencap -p >"$home/shots/$1.png"; }
said() { device logcat -d -s RustStdoutStderr:V | tr -d '\r' | grep -c "$1" || true; }
more() {
  local second
  for ((second = 0; second < 40; second++)); do
    if [[ "$(said "$1")" -gt "$2" ]]; then
      echo yes
      return
    fi
    sleep 1
  done
  echo no
}
frames() { more 'frame .*problems 0' "$(said 'frame .*problems 0')"; }
turn() {
  ask settings put system accelerometer_rotation 0
  ask settings put system user_rotation "$1"
}

ask settings put global window_animation_scale 0
ask settings put secure immersive_mode_confirmations confirmed
turn 0
driver=default
[[ -z "${ANDROID_ANGLE:-}" ]] || driver=angle
ask settings put global angle_gl_driver_selection_pkgs "$identity"
ask settings put global angle_gl_driver_selection_values "$driver"
device install -r -t "$file" 2>&1 | tail -1
device logcat -c
begin
check "draws" "$(frames)" yes
first="$(process)"
shot start
if [[ "$failed" != 0 ]]; then
  device logcat -d | tr -d '\r' >"$LOGS/android-log.log"
  grep -E "RustStdoutStderr|DEBUG  *:|AndroidRuntime|NativeActivity" "$LOGS/android-log.log" | tail -n 40 | cut -c1-240
  exit 1
fi
ask input tap 800 1200
ask input swipe 900 1300 500 1300 400
ask input swipe 200 1600 200 1300 1200
sleep 1
shot touched
check "touch arrives" "$(more 'finger 0' 2)" yes

ask input keyevent HOME
check "pause is told" "$(more ': paused' 0)" yes
begin
check "draws after home" "$(frames)" yes
check "same process after home" "$(process)" "$first"
ask input keyevent SLEEP
sleep 3
ask input keyevent WAKEUP
ask wm dismiss-keyguard
sleep 2
check "draws after screen off" "$(frames)" yes
turn 1
sleep 2
check "draws turned" "$(frames)" yes
shot turned
turn 0
check "draws turned back" "$(frames)" yes
shot back
check "same process after turning" "$(process)" "$first"
for ((round = 0; round < 5; round++)); do
  ask input keyevent HOME
  ask am start -n "$identity/android.app.NativeActivity" >/dev/null
done
check "draws after quick changes" "$(frames)" yes
ask dumpsys meminfo "$identity" | grep -E 'TOTAL PSS|Native Heap:|Graphics:' || true
ask input keyevent BACK
for ((second = 0; second < 15; second++)); do
  [[ -n "$(process)" ]] || break
  sleep 1
done
check "back ends the process" "$(process)" ""
begin
check "draws after a new start" "$(frames)" yes
if [[ -n "${ANDROID_PLAY:-}" ]]; then
  while read -r words; do
    if [[ "$words" == sleep* ]]; then sleep "${words#sleep }"; else ask input $words; fi
  done < <(tr ';' '\n' <<<"$ANDROID_PLAY")
  shot played
  check "draws while played" "$(frames)" yes
fi
ask am force-stop "$identity"

device logcat -d | tr -d '\r' >"$LOGS/android-log.log"
device logcat -d -b crash | tr -d '\r' >"$LOGS/android-crash.log"
grep 'RustStdoutStderr' "$LOGS/android-log.log" | sed 's/.*RustStdoutStderr: //' | awk '!seen[$0]++' | tail -n "$MAX_LINES" | cut -c1-240
check "crashes" "$(grep -c "$identity" "$LOGS/android-crash.log" || true)" 0
pids="$(grep -E "Start proc [0-9]+:$identity" "$LOGS/android-log.log" | sed -E 's/.*Start proc ([0-9]+):.*/\1/' | sort -u | paste -sd'|' -)"
[[ -n "$pids" ]] || die "the program is not in the log"
own="$(grep -E "^[0-9-]+ [0-9:.]+ +($pids) +[0-9]+ [EF] " "$LOGS/android-log.log" | { [[ "$driver" == angle ]] && grep -v "MESA .*rendernode" || cat; } | awk '!seen[$0]++' || true)"
check "errors in the log" "$(grep -c . <<<"$own" || true)" 0
[[ -z "$own" ]] || head -n 12 <<<"$own" | cut -c1-200
exit "$failed"
