#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
awk -F'\t' '{ printf "%-34s %s\n", $1, $2 }' tools/index.tsv
