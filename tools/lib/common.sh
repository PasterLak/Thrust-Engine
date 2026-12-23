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
