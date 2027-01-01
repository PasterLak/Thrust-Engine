#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
commit="HEAD" patience=2400
for word in "$@"; do
  case "$word" in
    --now) patience=0 ;;
    *) commit="$word" ;;
  esac
done
commit="$(git rev-parse --verify --quiet "$commit^{commit}")" || die "no such commit"
project="$(git remote get-url origin | sed -E 's#^.*github\.com[:/]##; s#\.git$##')"
PYTHONUTF8=1 python "$ROOT/tools/lib/ci.py" "$project" "$commit" "$patience"
