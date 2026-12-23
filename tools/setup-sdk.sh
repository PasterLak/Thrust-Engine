#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
version="1.4.370.0"
target="$ROOT/third_party/sdk/vulkan"
if [[ "$(uname -s)" == Linux ]]; then
  system="linux"
  digest="bb620dd5874ca198e07aebaff9a5824af6dc15074927dc93c43dc525bf42fdc4"
  name="vulkansdk-linux-x86_64-$version.tar.xz"
  compiler="$target/x86_64/bin/slangc"
else
  system="windows"
  digest="05b984f7279c82b5e4cee9db326ade1f759230fa07a37f5f1f486f158f3a4102"
  name="vulkansdk-windows-X64-$version.exe"
  compiler="$target/Bin/slangc.exe"
fi
if [[ -x "$compiler" ]]; then
  echo "ok sdk $version"
  exit 0
fi
download="$ROOT/.cache/downloads"
mkdir -p "$download"
if [[ ! -f "$download/$name" ]]; then
  curl -sSfL "https://sdk.lunarg.com/sdk/download/$version/$system/$name" -o "$download/$name.part"
  mv "$download/$name.part" "$download/$name"
fi
echo "$digest  $download/$name" | sha256sum -c --quiet || die "checksum mismatch for $name"
if [[ "$system" == linux ]]; then
  mkdir -p "$target"
  run_step sdk 'rror' tar -xJf "$download/$name" -C "$target" --strip-components=1 \
    "$version/x86_64/bin" "$version/x86_64/lib" "$version/x86_64/share/vulkan"
else
  run_step sdk 'rror' "$download/$name" --root "$(cygpath -w "$target")" --accept-licenses --default-answer --confirm-command install copy_only=1
fi
rm "$download/$name"
[[ -x "$compiler" ]] || die "slangc not found after install"
