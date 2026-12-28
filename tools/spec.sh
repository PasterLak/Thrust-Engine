#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
if [[ $# -eq 0 ]]; then
  cat specs/INDEX.md
  exit 0
fi
matches=(specs/"$1"*.md)
[[ -f "${matches[0]}" ]] || die "no spec matches '$1'"
file="${matches[0]}"
if [[ $# -eq 1 ]]; then
  echo "$file ($(wc -l <"$file") lines)"
  grep -n '^## ' "$file" || true
  exit 0
fi
section="$(WANTED="$2" awk '
  /^## / { active = index(tolower($0), tolower(ENVIRON["WANTED"])) > 0 }
  active { print }
' "$file")"
[[ -n "$section" ]] || die "no heading in $file matches '$2'"
echo "$section"
