#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
packages=(thrust-jobs thrust-ecs)
if [[ $# -gt 0 ]]; then
  packages=("$1")
fi
cargo +nightly miri --version >/dev/null 2>&1 || die "rustup component add miri rust-src --toolchain nightly"
export MIRIFLAGS="${MIRIFLAGS:--Zmiri-disable-isolation -Zmiri-tree-borrows -Zmiri-ignore-leaks}"
parts=()
for package in "${packages[@]}"; do
  run_step "miri-build-$package" '^error' cargo +nightly miri test -q -p "$package" --lib --tests --no-run --target-dir target/miri
  parts+=("$package --lib")
  for file in "crates/$package"/tests/*.rs; do
    name="$(basename "$file" .rs)"
    [[ "$name" != steady ]] || continue
    parts+=("$package --test $name -- --skip _part_")
    for split in $(grep -oE 'fn [a-z_0-9]+_part_[0-9]+' "$file" | cut -c4-); do
      parts+=("$package --test $name -- $split")
    done
  done
done
one() {
  local log="miri-$1-${3:---lib}"
  [[ "${5:-}" != *_part_? ]] || log+="-$5"
  run_step "${log//--/}" '^error|panicked at|^test .*FAILED|^test result: FAILED' \
    cargo +nightly miri test -q --target-dir target/miri -p "$@"
}
status=0
for part in "${parts[@]}"; do
  while (($(jobs -rp | wc -l) >= 4)); do
    wait -n || status=1
  done
  read -ra words <<<"$part"
  one "${words[@]}" &
done
while (($(jobs -p | wc -l) > 0)); do
  wait -n || status=1
done
exit "$status"
