#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
pattern='--- FAILED|^test .*FAILED|panicked at|^error|: error|^FAIL|signal: |No space left'
found=0
for log in "${1:-$LOGS}"/*.log; do
  [[ -f "$log" ]] || continue
  lines="$(tr -d '\r' <"$log" | grep -E -A 2 -e "$pattern" | grep -vE '^(--|note: .*)?$' | awk '!seen[$0]++' | head -n 40 | cut -c1-300 || true)"
  [[ -n "$lines" ]] || continue
  found=1
  lines="${lines//%/%25}"
  echo "::error title=$(basename "$log" .log)::${lines//$'\n'/%0A}"
done
if ((found == 0)); then
  echo "::error::a step failed without a known message, free space $(df -h . | awk 'END { print $4 }')"
fi
