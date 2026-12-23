#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
visibility='(pub(\([^)]*\))? )?'
if [[ "${1:-}" == "--pub" ]]; then
  visibility='pub '
  shift
fi
[[ $# -gt 0 ]] || die "usage: outline.sh [--pub] <file-or-dir>..."
for target in "$@"; do
  [[ -e "$target" ]] || die "not found: $target"
done
pattern="^ *(${visibility}((const|async|unsafe|extern \"[^\"]*\") )*(fn|struct|enum|union|trait|type|mod|const|static|macro_rules!) |impl[ <])"
output="$(grep -rHnE --include='*.rs' "$pattern" "$@" | sed -E 's/:( *)([^ ].*)$/:\1\2/; s/ *\{ *$//' | cut -c1-200 || true)"
[[ -n "$output" ]] || { echo "no items"; exit 0; }
total="$(wc -l <<<"$output")"
limit="${MAX_ITEMS:-150}"
head -n "$limit" <<<"$output"
if ((total > limit)); then
  echo "... $((total - limit)) more, narrow the path or set MAX_ITEMS"
fi
