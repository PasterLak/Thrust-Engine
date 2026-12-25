newest() {
  ls -d "$1"/*/ 2>/dev/null | sed 's:/$::' | grep -E "$2" | sort -V | tail -1
}

find_sdk() {
  local place
  for place in "${ANDROID_HOME:-}" "${LOCALAPPDATA:-}/Android/Sdk" "$HOME/Android/Sdk" "$HOME/Library/Android/sdk"; do
    if [[ -d "$place/build-tools" ]]; then
      SDK="${place//\\//}"
      break
    fi
  done
  [[ -n "${SDK:-}" ]] || die "no Android SDK, set ANDROID_HOME"
  BUILD_TOOLS="$(newest "$SDK/build-tools" '/[0-9.]+$')"
  PLATFORM="$(newest "$SDK/platforms" '/android-[0-9]+$')"
  NDK="${ANDROID_NDK_HOME:-$(newest "$SDK/ndk" '/[0-9.]+$')}"
  [[ -n "$BUILD_TOOLS" && -n "$PLATFORM" && -n "$NDK" ]] || die "the SDK needs build-tools, a platform and an NDK"
  [[ "${PLATFORM##*-}" -ge 36 ]] || die "the SDK needs platform 36 or newer"
  NDK="${NDK//\\//}"
  CLANG="$(ls -d "$NDK"/toolchains/llvm/prebuilt/*/bin | head -1)"
  EXE=""
  [[ ! -f "$CLANG/clang.exe" ]] || EXE=.exe
}

find_adb() {
  ADB="${ADB:-$SDK/platform-tools/adb$EXE}"
  local client server
  client="$("$ADB" version | sed -n '1s/.*\.//p' | tr -d '\r')"
  server="$(python "$ROOT/tools/lib/adb_server.py" | tr -d '\r')" || die "no adb server runs, start one with: adb start-server"
  [[ "$client" == "$server" ]] || die "the adb server speaks version $server and $ADB $client, which would restart it: set ADB to a client of version $server"
}
