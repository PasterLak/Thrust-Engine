#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
file=plan/TASKS.md

find_task() {
  [[ "${1:-}" =~ ^(M[0-9]+|X)\.[0-9]+$ ]] || die "task id must look like M0.1 or X.120"
  grep -E "^- \[.\] ${1//./\\.} \|" "$file" || die "unknown task $1"
}

mark() {
  find_task "$1" >/dev/null
  sed -i -E "s/^- \[.\] (${1//./\\.} \|)/- [$2] \1/" "$file"
  find_task "$1"
}

case "${1:-next}" in
  next)
    grep -E '^- \[~\]' "$file" || grep -m1 -E '^- \[ \]' "$file" || echo "no open tasks, plan the next milestone from plan/ROADMAP.md"
    ;;
  list) grep -E "^- \[.\] ${2:-M}" "$file" || die "no tasks match '${2:-}'" ;;
  show) find_task "${2:-}" ;;
  start) mark "${2:-}" "~" ;;
  done) mark "${2:-}" "x" ;;
  reopen) mark "${2:-}" " " ;;
  *) die "usage: task.sh next|list [prefix]|show <id>|start <id>|done <id>|reopen <id>" ;;
esac
