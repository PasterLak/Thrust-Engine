#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"

probe() {
  local name="$1" needed="$2"
  if command -v "$name" >/dev/null 2>&1; then
    echo "ok      $name"
  else
    echo "missing $name ($needed)"
  fi
}

probe cargo "required"
probe python "required"
probe cargo-deny "M0, cargo install cargo-deny"
probe slangc "M1, ships with the Vulkan SDK"
if [[ -n "${VULKAN_SDK:-}" ]]; then
  echo "ok      VULKAN_SDK"
else
  echo "missing VULKAN_SDK (M1, validation layers)"
fi
if command -v nvidia-smi >/dev/null 2>&1; then
  echo "gpu     $(nvidia-smi --query-gpu=name,driver_version --format=csv,noheader)"
fi
