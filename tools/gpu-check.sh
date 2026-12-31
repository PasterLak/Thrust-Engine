#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
start="$OLDPWD"
layouts="$(python tools/lib/layouts.py crates/thrust-render/src crates/thrust-render/shaders)" || die "Rust and Slang disagree, this can hang the driver: $layouts"
[[ "${1:-}" == --limit ]] && shift 2
program="${1:-}"
[[ -n "$program" ]] || exit 0
[[ "$program" == /* || "$program" == ?:* ]] || program="$start/$program"
[[ -f "$program" ]] || program="$program.exe"
program="$(realpath -m "$program")"
[[ -f "$program" && "$program" == "$(realpath "$ROOT")"/target/* ]] || exit 0
mapfile -t shared < <(grep -rl 'repr(C' crates/thrust-render/src)
newer="$(find "${shared[@]}" -newer "$program" | head -n 3)"
[[ -z "$newer" ]] || die "$(basename "$program") is older than structs it shares with the shaders, build it again: $newer"
