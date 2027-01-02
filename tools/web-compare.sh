#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
browser="${1:-chrome}"
web="$ROOT/.cache/web"
for example in parade webgpu_parade; do
  bash tools/web.sh "$example" --build >"$LOGS/web-compare.log" 2>&1 || die "$example does not build (.cache/logs/web-compare.log)"
done
failed=0
for scene in plain rich panini planet=ground planet=orbit planet=saturn; do
  name="${scene//[^a-z0-9]/-}"
  for example in parade webgpu_parade; do
    log="$LOGS/$example-$name.log"
    rm -f "$web/$example-$browser-$name.png"
    bash tools/gpu.sh share --limit 60 bash tools/web.sh "$example" --try "$browser" "$scene" >"$log" 2>&1 || echo "exit $?" >>"$log"
    if ! grep -q "report problems 0" "$log" || grep -q "^[0-9x ]*error" "$log"; then
      failed=1
      echo "FAIL $example $scene (${log#"$ROOT"/})"
    fi
  done
  end="$browser-$name.png"
  [[ -e "$web/webgpu_parade-$end" && -e "$web/parade-$end" ]] || continue
  told="$(python tools/lib/web_compare.py "$web/webgpu_parade-$end" "$web/parade-$end" "$web/compare-$name.png")" || failed=1
  echo "$scene: $told"
done
exit "$failed"
