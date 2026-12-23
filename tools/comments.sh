#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
run_step comments ': comment' python tools/lib/comments.py "$@"
