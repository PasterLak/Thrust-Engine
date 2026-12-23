#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
version="1.4.370.0"
digest="05b984f7279c82b5e4cee9db326ade1f759230fa07a37f5f1f486f158f3a4102"
target="$ROOT/third_party/sdk/vulkan"
if [[ -x "$target/Bin/slangc.exe" ]]; then
  echo "ok sdk $version"
  exit 0
fi
name="vulkansdk-windows-X64-$version.exe"
download="$ROOT/.cache/downloads"
mkdir -p "$download"
if [[ ! -f "$download/$name" ]]; then
  curl -sSfL "https://sdk.lunarg.com/sdk/download/$version/windows/$name" -o "$download/$name.part"
  mv "$download/$name.part" "$download/$name"
fi
echo "$digest  $download/$name" | sha256sum -c --quiet || die "checksum mismatch for $name"
run_step sdk 'rror' "$download/$name" --root "$(cygpath -w "$target")" --accept-licenses --default-answer --confirm-command install copy_only=1
rm "$download/$name"
[[ -x "$target/Bin/slangc.exe" ]] || die "slangc not found after install"
