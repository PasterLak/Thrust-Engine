#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
usage="usage: worktree.sh add <kebab-name>|remove <kebab-name>|list"
action="${1:-list}"
name="${2:-}"
main="$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")"
folder="$(dirname "$main")/$(basename "$main")-$name"
[[ "$action" == list || "$name" =~ ^[a-z][a-z0-9-]*$ ]] || die "$usage"
case "$action" in
  list) git worktree list ;;
  add)
    git worktree add -q -b "$name" "$folder" main
    echo "created $folder on branch $name"
    echo "run there: export VULKAN_SDK=\"$main/third_party/sdk/vulkan\""
    ;;
  remove)
    git worktree remove "$folder"
    echo "removed $folder, branch $name is kept"
    ;;
  *) die "$usage" ;;
esac
