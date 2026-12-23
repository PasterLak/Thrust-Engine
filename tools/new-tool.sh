#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
name="${1:-}"
purpose="${2:-}"
[[ "$name" =~ ^[a-z][a-z0-9-]*$ ]] || die "usage: new-tool.sh <kebab-name> \"<purpose>\""
[[ -n "$purpose" && "$purpose" != *$'\t'* && "$purpose" != *$'\n'* ]] || die "purpose must be one line without tabs"
file="tools/$name.sh"
[[ ! -e "$file" ]] || die "$file already exists"
cat >"$file" <<'TEMPLATE'
#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
die "not implemented"
TEMPLATE
printf '%s\t%s\n' "$name.sh" "$purpose" >>tools/index.tsv
echo "created $file and registered it in tools/index.tsv"
