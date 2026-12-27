#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
if ! has_workspace; then
  echo "skip tests (no Cargo.toml)"
  exit 0
fi
scope=(--workspace)
if [[ $# -gt 0 ]]; then
  scope=(-p "$1")
  shift
fi
run_step test '^error|: error|panicked at|^test .*FAILED|^ +(left|right):|^test result: FAILED' cargo test -q --no-fail-fast "${scope[@]}" "$@"
grep -hE '^test result' "$LOGS/test.log" | awk '{ passed += $4; ignored += $8 } END { printf "passed %d, ignored %d\n", passed, ignored }'
