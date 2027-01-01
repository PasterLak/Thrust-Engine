#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
table="tools/lib/pictures.tsv"
work="$ROOT/.cache/pictures"
logs="$LOGS/pictures"
at_once="${PICTURES_AT_ONCE:-2}"
limit="${PICTURES_LIMIT:-60}"
built="${CARGO_TARGET_DIR:-target}/debug/examples"
find_vulkan
keep=""
checked=()
[[ "${1:-}" == keep ]] && keep=1 && shift
[[ "${1:-}" == --validation ]] && checked=(--validation) && shift
names=("$@")
[[ ${#names[@]} -gt 0 ]] || mapfile -t names < <(awk -F"\t" '$3 != "slow" { print $1 }' "$table")
targets=()
for name in "${names[@]}"; do
  grep -q "^$name"$'\t' "$table" || die "$name is not in $table"
  targets+=(--example "$name")
done
python -c "import PIL" 2>/dev/null || die "pictures are compared with Pillow: python -m pip install pillow"
run_step pictures-build '^error|: error' cargo build -q -p thrust-render "${targets[@]}"
rm -rf "$logs"
mkdir -p "$logs" "$work"
touch "$work/start"
sleep 1
seed="$(ls -S .cache/*/pipelines.bin 2>/dev/null | head -n 1 || true)"
if [[ -n "$seed" ]]; then
  for name in "${names[@]}"; do
    folder=".cache/${name//_/-}"
    mkdir -p "$folder"
    [[ -e "$folder/pipelines.bin" ]] || cp "$seed" "$folder/pipelines.bin"
  done
fi
trap 'kill $(jobs -p) 2>/dev/null || true' EXIT

try() {
  local name="$1" arguments code=0 start=$SECONDS
  arguments="$(grep "^$name"$'\t' "$table" | cut -f2)"
  read -ra arguments <<<"$arguments"
  bash tools/gpu.sh share --limit "$limit" "$built/$name" "${arguments[@]}" "${checked[@]}" >"$logs/$name.log" 2>&1 || code=$?
  echo "$code $((SECONDS - start))" >"$logs/$name.code"
}

for name in "${names[@]}"; do
  while (($(jobs -rp | wc -l) >= at_once)); do wait -n || true; done
  try "$name" &
done
wait
for name in "${names[@]}"; do
  read -r code seconds <"$logs/$name.code"
  if [[ "$code" == 124 ]]; then
    echo "again $name: its first start compiles pipelines, limit $((limit * 4)) s"
    limit=$((limit * 4)) try "$name"
  fi
done
failed=0
for name in "${names[@]}"; do
  read -r code seconds <"$logs/$name.code"
  if [[ "$code" != 0 ]]; then
    failed=$((failed + 1))
    echo "FAIL $name: exit $code after $seconds s (.cache/logs/pictures/$name.log)"
    tail -n 3 "$logs/$name.log" | cut -c1-240
  fi
done
echo "ran ${#names[@]}, failed $failed"
python tools/lib/pictures.py "$ROOT/.cache" "$work" ${keep:+keep} || failed=1
[[ "$failed" == 0 ]]
