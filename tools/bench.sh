#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
usage="usage: bench.sh [keep | all] [crate...]"
mode=compare
case "${1:-}" in
  keep | all) mode="$1" && shift ;;
  -*) die "$usage" ;;
esac
kept="${BENCH_KEPT:-tools/lib/bench}"
logs="$LOGS/bench"
crates=("$@")
[[ ${#crates[@]} -gt 0 ]] || mapfile -t crates < <(grep -rlE 'thrust_counting::(\{[^}]*)?bench' crates --include=*.rs | grep -v thrust-counting | cut -d/ -f2 | sort -u)
scope=(-p thrust-counting)
for crate in "${crates[@]}"; do
  [[ -d "crates/$crate" ]] || die "no crate named $crate, $usage"
  scope+=(-p "$crate")
done
rm -rf "$logs"
mkdir -p "$logs"
run_step bench-build '^error|: error' cargo test -q --release --no-run "${scope[@]}"
queue="$HOME/.claude/tools/queue.sh"
alone=()
[[ -f "$queue" ]] && alone=(bash "$queue" cpu measure --limit 300)

turn() {
  "${alone[@]}" bash -c 'log="$1"; shift; for round in 1 2 3; do cargo test -q --release "$@" bench_ -- --ignored --nocapture --test-threads=1 >"$log-$round.log" 2>&1 || exit 1; done' turn "$logs/$1" "${scope[@]}" ||
    die "a benchmark failed, see .cache/logs/bench/"
}

turn first
if [[ "$mode" != keep ]] && ! python tools/lib/bench.py suspects "$kept" "$logs"/*.log >/dev/null; then
  turn second
fi
python tools/lib/bench.py "$mode" "$kept" "$logs"/*.log
