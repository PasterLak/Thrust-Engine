set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
LOGS="$ROOT/.cache/logs"
MAX_LINES="${MAX_LINES:-30}"
export PYTHONIOENCODING=utf-8 CARGO_TERM_COLOR=never
cd "$ROOT"

if ! command -v python >/dev/null 2>&1; then
  python() { python3 "$@"; }
fi

die() {
  echo "error: $*" >&2
  exit 1
}

find_vulkan() {
  local main sdk
  main="$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")"
  for sdk in "$ROOT/third_party/sdk/vulkan" "${VULKAN_SDK:-}" "$main/third_party/sdk/vulkan"; do
    [[ -n "$sdk" && -d "$sdk" ]] || continue
    export VULKAN_SDK="$sdk" VK_ADD_LAYER_PATH="$sdk/Bin"
    [[ -d "$VK_ADD_LAYER_PATH" ]] || export VK_ADD_LAYER_PATH="$sdk/share/vulkan/explicit_layer.d"
    return 0
  done
}

has_workspace() {
  [[ -f "$ROOT/Cargo.toml" ]]
}

run_step() {
  local name="$1" filter="$2"
  shift 2
  mkdir -p "$LOGS"
  local log="$LOGS/$name.log"
  if "$@" >"$log" 2>&1; then
    echo "ok $name"
    return 0
  fi
  echo "FAIL $name (.cache/logs/$name.log)"
  local shown
  shown="$(grep -E "$filter" "$log" | awk '!seen[$0]++' | head -n "$MAX_LINES" | cut -c1-240 || true)"
  if [[ -n "$shown" ]]; then
    echo "$shown"
  else
    tail -n "$MAX_LINES" "$log" | cut -c1-240
  fi
  return 1
}
