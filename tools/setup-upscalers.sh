#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
sdk="$ROOT/third_party/sdk"
download="$ROOT/.cache/downloads"
amd="https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/v2.4.0/Kits/FidelityFX"
intel="https://github.com/intel/xess/releases/download/v3.0.2/XeSS_SDK_3.0.2.zip"
fetch() {
  local url="$1" file="$2" digest="$3"
  if ! echo "$digest  $file" | sha256sum -c --quiet >/dev/null 2>&1; then
    mkdir -p "$(dirname "$file")"
    curl -sSfL "$url" -o "$file.part" || die "download failed: $url"
    echo "$digest  $file.part" | sha256sum -c --quiet || die "checksum mismatch for $(basename "$file")"
    mv "$file.part" "$file"
  fi
}
fetch "$amd/signedbin/amd_fidelityfx_loader_vk.dll" "$sdk/fsr/amd_fidelityfx_loader_vk.dll" 38a56a01fb3565c0757d9f5c1e4e69de4b65e5f2e5769b323b200dc1f142bab9
fetch "$amd/signedbin/amd_fidelityfx_upscaler_vk.dll" "$sdk/fsr/amd_fidelityfx_upscaler_vk.dll" 4a7e895af6e0b615d40a84d59eb8c2b1054ad91cdd0c739567940270d51bdab7
fetch "$amd/docs/license.md" "$sdk/fsr/license.md" 32357259b965d6a8001e9e508ba60eda6034027c5923a7d226ffbaff813c2bfb
if [[ ! -f "$sdk/xess/libxess.dll" ]]; then
  fetch "$intel" "$download/xess.zip" 88b8a373f30e33f3558a77a93e634f11b8132fc3047ea1a8edeead32b8471990
  mkdir -p "$sdk/xess"
  unzip -q -o -j "$download/xess.zip" bin/libxess.dll LICENSE.txt third-party-programs.txt -d "$sdk/xess" || die "unpacking XeSS failed"
  rm "$download/xess.zip"
fi
echo "ok upscalers fsr 2.4.0 xess 3.0.2"
