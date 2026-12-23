#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
status=0
bash tools/comments.sh || status=1
if ! has_workspace; then
  echo "skip cargo (no Cargo.toml)"
  exit "$status"
fi
scope=(--workspace)
if [[ $# -gt 0 ]]; then
  scope=(-p "$1")
fi
run_step fmt '^Diff in|^error' cargo fmt --all --check || status=1
run_step clippy '(error|warning)(\[|:)' cargo clippy -q "${scope[@]}" --all-targets --message-format short -- -D warnings || status=1
exit "$status"
