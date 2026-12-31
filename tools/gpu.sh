#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
if [[ "${1:-}" != list ]]; then
  (cd "$OLDPWD" && bash "$ROOT/tools/gpu-check.sh" "${@:2}") || exit 1
fi
cd "$OLDPWD"
queue="$HOME/.claude/tools/gpu.sh"
[[ -f "$queue" ]] && exec bash "$queue" "$@"
[[ "${1:-}" == list ]] && exit 0
[[ "${1:-}" == share || "${1:-}" == measure ]] || die "usage: gpu.sh list | gpu.sh share|measure [--limit SECONDS] COMMAND..."
shift
[[ "${1:-}" == --limit ]] && shift 2
exec "$@"
