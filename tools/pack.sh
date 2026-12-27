#!/usr/bin/env bash
folder_of_call="$PWD"
source "$(dirname "$0")/lib/common.sh"
usage="usage: pack.sh <package> <program> [--for linux,windows,android] [--title TEXT] [--version 1.2.3] [--icon FILE.png] [--assets FOLDER] [--library NAME] [--project FOLDER]"
[[ $# -ge 2 && "$1" != --* && "$2" != --* ]] || die "$usage"
package="$1" program="$2"
shift 2
here() {
  case "$1" in
  /* | [A-Za-z]:*) echo "$1" ;;
  *) echo "$folder_of_call/$1" ;;
  esac
}
case "$(uname -s)" in
Linux) systems=linux ;;
MINGW* | MSYS* | CYGWIN*) systems=windows ;;
*) systems="" ;;
esac
title="" version="" picture="$ROOT/crates/thrust-platform/icon.ico" assets="" library="$program" project="$ROOT"
while [[ $# -gt 0 ]]; do
  [[ $# -ge 2 ]] || die "$usage"
  case "$1" in
  --for) systems="$2" ;;
  --title) title="$2" ;;
  --version) version="$2" ;;
  --icon) picture="$(here "$2")" ;;
  --assets) assets="$(here "$2")" ;;
  --library) library="$2" ;;
  --project) project="$(here "$2")" ;;
  *) die "$usage" ;;
  esac
  shift 2
done
[[ -n "$systems" ]] || die "choose systems with --for"
IFS=, read -ra systems <<<"$systems"
for system in "${systems[@]}"; do
  [[ "$system" =~ ^(linux|windows|android)$ ]] || die "unknown system $system"
done
[[ -f "$picture" ]] || die "no icon $picture"
[[ -z "$assets" || -d "$assets" ]] || die "no folder $assets"
[[ -f "$project/Cargo.toml" ]] || die "no Cargo.toml in $project"
project="$(cd "$project" && pwd)"

found="$(cargo metadata --no-deps --format-version 1 --manifest-path "$project/Cargo.toml" |
  python tools/lib/pack_files.py target "$package" "$program" | tr -d '\r')"
read -r kind packaged_version builds <<<"$found"
version="${version:-$packaged_version}"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.+-]+)?$ ]] || die "version $version must look like 1.2.3"
name="${program//_/-}"
title="${title:-$name}"
[[ "$title" != *[$'\n\r']* ]] || die "the title must be one line"
output="$project/.cache/packages"
export THRUST_PACKED=1
work="$output/build/$name"
mkdir -p "$work"
folder=""
[[ "$kind" == bin ]] || folder=/examples

build() {
  local system="$1" target="$2"
  shift 2
  run_step "pack-$system" '^error' cargo rustc --release --manifest-path "$project/Cargo.toml" --target "$target" \
    -p "$package" "--$kind" "$program" -- -C strip=symbols "$@" || die "is the target installed? rustup target add $target"
}

notices() {
  cargo metadata --format-version 1 --filter-platform "$1" --manifest-path "$project/Cargo.toml" 2>/dev/null |
    python tools/lib/notices.py "$package" "$ROOT/LICENSE" "$2"
}

gather() {
  rm -rf "$place"
  mkdir -p "$place"
  cp "$1" "$place/"
  if [[ -n "$assets" ]]; then
    cp -R "$assets" "$place/assets"
  fi
  notices "$target" "$place/NOTICES.txt"
}

finish() {
  rm -f "$1"
  python tools/lib/pack_files.py archive "$place" "$1"
  echo "packed $1, $(($(wc -c <"$1") / 1024)) KB"
}

pack_linux() {
  [[ "$(uname -s)" == Linux ]] || die "Linux packages are built on Linux"
  local machine target newest
  machine="$(uname -m)" target="$(uname -m)-unknown-linux-gnu"
  place="$work/$name-$version-linux-$machine"
  build linux "$target"
  gather "$builds/$target/release$folder/$program"
  python tools/lib/pack_files.py linux "$picture" "$place/icon.png"
  {
    echo '#!/usr/bin/env bash'
    echo 'set -euo pipefail'
    printf 'program=%q title=%q\n' "$program" "$title"
    cat "$ROOT/tools/lib/pack_install.sh"
  } >"$place/install.sh"
  chmod +x "$place/install.sh"
  finish "$output/$name-$version-linux-$machine.tar.gz"
  if command -v objdump >/dev/null; then
    newest="$(objdump -T "$place/$program" | grep -oE 'GLIBC_[0-9.]+' | sort -uV | tail -1)"
    echo "needs glibc ${newest#GLIBC_} or newer"
  fi
}

pack_windows() {
  local target resource foreign
  place="$work/$name-$version-windows-x86_64"
  resource="$work/resource.res"
  python tools/lib/pack_files.py windows "$picture" "$title" "$version" "$program" "$resource"
  if [[ "$(uname -s)" == Linux ]]; then
    target=x86_64-pc-windows-gnu
    command -v x86_64-w64-mingw32-windres >/dev/null || die "MinGW is missing, install mingw64-gcc and mingw64-gcc-c++"
    x86_64-w64-mingw32-windres -J res -O coff "$resource" "$work/resource.o"
    CXXSTDLIB_STATIC_x86_64_pc_windows_gnu=1 \
      CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-C target-feature=+crt-static" \
      build windows "$target" -C "link-arg=$work/resource.o" -C link-arg=-mwindows
  else
    target=x86_64-pc-windows-msvc
    CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static" \
      build windows "$target" -C "link-arg=$(cygpath -m "$resource")" \
      -C link-arg=/SUBSYSTEM:WINDOWS -C link-arg=/ENTRY:mainCRTStartup
  fi
  gather "$builds/$target/release$folder/$program.exe"
  if command -v x86_64-w64-mingw32-objdump >/dev/null; then
    foreign="$(x86_64-w64-mingw32-objdump -p "$place/$program.exe" |
      grep -oiE 'DLL Name: (lib(gcc|stdc|winpthread|ssp|atomic)|vcruntime|msvcp).*' || true)"
    [[ -z "$foreign" ]] || die "the program needs libraries that Windows lacks: $foreign"
  fi
  finish "$output/$name-$version-windows-x86_64.zip"
}

pack_android() {
  local options=(--project "$project" --title "$title" --version "$version" --icon "$picture")
  local carried="$work/android-assets"
  rm -rf "$carried"
  mkdir -p "$carried"
  [[ -z "$assets" ]] || cp -R "$assets/." "$carried/"
  notices aarch64-linux-android "$carried/NOTICES.txt"
  options+=(--assets "$carried")
  bash tools/android.sh build "$package" "$library" --abi "${ANDROID_ABI:-all}" "${options[@]}" \
    --output "$output/$name-$version-android.apk"
}

for system in "${systems[@]}"; do
  "pack_$system"
done
