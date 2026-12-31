#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
if [[ "${1:-}" != list ]]; then
  layouts="$(python tools/lib/layouts.py crates/thrust-render/src crates/thrust-render/shaders)" || die "Rust and Slang disagree, this can hang the driver: $layouts"
fi
cd "$OLDPWD"
queue="$HOME/.claude/tools/gpu.sh"
[[ -f "$queue" ]] && exec bash "$queue" "$@"
[[ "${1:-}" == list ]] && exit 0
[[ "${1:-}" == share || "${1:-}" == measure ]] || die "usage: gpu.sh list | gpu.sh share|measure [--limit SECONDS] COMMAND..."
shift
[[ "${1:-}" == --limit ]] && shift 2
exec "$@"
