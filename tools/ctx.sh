#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
branch="$(git branch --show-current)"
last="$(git log -1 --format='%h %s' 2>/dev/null || echo 'no commits')"
echo "branch: $branch | last: $last"
changes="$(git status --short)"
if [[ -n "$changes" ]]; then
  echo "changed: $(wc -l <<<"$changes")"
  head -n 15 <<<"$changes"
fi
if [[ -d crates ]]; then
  echo "crates: $(ls crates | tr '\n' ' ')"
fi
bash tools/task.sh next
