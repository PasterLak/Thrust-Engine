#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
status=0
python="$(type -P python || type -P python3)"
bash tools/comments.sh || status=1
if ! has_workspace; then
  echo "skip cargo (no Cargo.toml)"
  exit "$status"
fi
run_step layers '^error' bash -c 'cargo metadata --no-deps --format-version 1 | "$1" tools/lib/layers.py specs/001-architecture.md' - "$python" || status=1
run_step safety '^error' python tools/lib/unsafe_register.py crates specs/safety.md || status=1
if [[ $# -eq 0 ]] && command -v cargo-deny >/dev/null; then
  run_step licences '^error|rejected|license = ' cargo deny --offline check licenses bans sources || status=1
fi
run_step layouts '^error' python tools/lib/layouts.py crates/thrust-render/src crates/thrust-render/shaders || status=1
scope=(--workspace)
if [[ $# -gt 0 ]]; then
  scope=(-p "$1")
fi
run_step fmt '^Diff in|^error' cargo fmt --all --check || status=1
run_step clippy '(error|warning)(\[|:)' cargo clippy -q "${scope[@]}" --all-targets --message-format short -- -D warnings || status=1
web=wasm32-unknown-unknown
if [[ $# -eq 0 ]] && rustup target list --installed 2>/dev/null | grep -q "$web"; then
  find_vulkan
  run_step web '(error|warning)(\[|:)' cargo clippy -q --target "$web" -p thrust-gl -p thrust-webgpu --example browser --example parade --example webgpu_street --example webgpu_parade --message-format short -- -D warnings || status=1
fi
exit "$status"
