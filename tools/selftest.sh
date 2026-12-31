#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0

expect() {
  local label="$1" wanted="$2"
  shift 2
  local actual=0
  "$@" >"$work/output" 2>&1 || actual=$?
  if [[ "$actual" != "$wanted" ]]; then
    echo "FAIL $label: exit $actual, wanted $wanted"
    head -n 5 "$work/output"
    failures=$((failures + 1))
  fi
}

cat >"$work/clean.rs" <<'SOURCE'
pub fn link<'a>(x: &'a str) -> char {
    let _ = ("https://example.com", r#"a "// b" c"#, '"', '\'', x);
    '/'
}
SOURCE
printf 'fn a() {}\nlet x = 1; // no\n' >"$work/line.rs"
printf '/// no\nfn a() {}\n' >"$work/doc.rs"
printf 'float a; /* no */\n' >"$work/block.slang"
printf 'name = "a"\n# no\n' >"$work/bad.toml"

expect "clean rust" 0 python tools/lib/comments.py "$work/clean.rs"
for bad in line.rs doc.rs block.slang bad.toml; do
  expect "comment in $bad" 1 python tools/lib/comments.py "$work/$bad"
done
expect "outline" 0 bash tools/outline.sh "$work/clean.rs"
expect "outline finds item" 0 grep -qx "$work/clean.rs:1:pub fn link.*" <(bash tools/outline.sh "$work/clean.rs")
expect "spec section" 0 bash tools/spec.sh 001 "Layers"
expect "unknown spec" 1 bash tools/spec.sh zzz
expect "unknown task" 1 bash tools/task.sh show M99.99
expect "next task" 0 bash tools/task.sh next

export THRUST_GPU_QUEUE="$work/queue"
expect "a check before a GPU program" 0 bash tools/gpu-check.sh
if [[ -f "$HOME/.claude/tools/gpu.sh" ]]; then
cat >"$work/turn.sh" <<'SOURCE'
set -e
mkdir "$1/busy"
sleep 0.5
rmdir "$1/busy"
SOURCE
bash tools/gpu.sh measure bash "$work/turn.sh" "$work" 2>/dev/null &
first=$!
expect "gpu turns do not overlap" 0 bash tools/gpu.sh measure bash "$work/turn.sh" "$work"
expect "gpu first turn" 0 wait "$first"
expect "gpu limit" 124 bash tools/gpu.sh share --limit 1 sleep 20
fi
expect "gpu passes the exit code" 7 bash tools/gpu.sh share bash -c "exit 7"
expect "gpu usage" 1 bash tools/gpu.sh play
expect "gpu queue is empty" 0 test -z "$(bash tools/gpu.sh list)"

told() {
  printf 'x\nbench\tmachine\t%s\t0\t0\nbench\ta/b\t%s\t%s\t%s\n' "$@" >"$work/bench.log"
}
told 100 1000 4 100000
expect "keep benchmarks" 0 python tools/lib/bench.py keep "$work/bench" "$work/bench.log"
told 100 1030 4 100000
expect "equal benchmark" 0 python tools/lib/bench.py compare "$work/bench" "$work/bench.log"
told 110 1100 4 100000
expect "slower machine" 0 python tools/lib/bench.py compare "$work/bench" "$work/bench.log"
expect "keep on a slower machine" 0 python tools/lib/bench.py keep "$work/bench" "$work/bench.log"
expect "times of the first machine" 0 grep -q "^a/b.1000.0" -r "$work/bench"
told 100 1100 4 100000
expect "slower benchmark" 1 python tools/lib/bench.py compare "$work/bench" "$work/bench.log"
told 100 1000 5 100000
expect "more allocations" 1 python tools/lib/bench.py compare "$work/bench" "$work/bench.log"
told 100 1000 4 110000
expect "more memory" 1 python tools/lib/bench.py compare "$work/bench" "$work/bench.log"
expect "bench usage" 1 bash tools/bench.sh --fast

expect "android usage" 1 bash tools/android.sh build thrust-gl
expect "pack usage" 1 bash tools/pack.sh thrust-gl
expect "pack for an unknown system" 1 bash tools/pack.sh thrust-gl stroll --for amiga
expect "pack an unknown program" 1 bash tools/pack.sh thrust-gl nothing --for linux
expect "pack icon and version" 0 python tools/lib/pack_files.py windows crates/thrust-platform/icon.ico Game 1.2.3 game "$work/game.res"
expect "pack version code" 0 test "$(python tools/lib/pack_files.py code 1.2.3 | tr -d '\r')" = 1002003

mkdir "$work/logs"
printf 'a::b --- FAILED\nthread x panicked at a.rs:1:2:\n50%% off\n' >"$work/logs/test.log"
expect "annotation" 0 grep -qx '::error title=test::a::b --- FAILED%0Athread x panicked at a.rs:1:2:%0A50%25 off' <(bash tools/annotate.sh "$work/logs")
rm "$work/logs/test.log"
expect "annotation of an unknown failure" 0 grep -q '^::error::a step failed' <(bash tools/annotate.sh "$work/logs")

for script in tools/lib/*.sh; do
  expect "syntax of $script" 0 bash -n "$script"
done
for script in tools/*.sh; do
  expect "syntax of $script" 0 bash -n "$script"
  expect "$script is registered" 0 grep -q "^$(basename "$script")" tools/index.tsv
done

layered() {
  python tools/lib/layers.py "$work/layers.md" <<<"$1"
}
printf '| L0 | `thrust-low` |\n| L1 | `thrust-high`, `thrust-side` |\nAllowed is `thrust-side -> thrust-high`.\n' >"$work/layers.md"
crate() {
  printf '{"packages":[{"name":"%s","dependencies":[{"name":"%s","kind":%s}]}]}' "$1" "$2" "$3"
}
expect "layer downwards" 0 layered "$(crate thrust-high thrust-low null)"
expect "layer upwards" 1 layered "$(crate thrust-low thrust-high null)"
expect "layer sideways" 1 layered "$(crate thrust-high thrust-side null)"
expect "layer exception" 0 layered "$(crate thrust-side thrust-high null)"
expect "layer in tests" 0 layered "$(crate thrust-low thrust-high '"dev"')"
expect "crate without a layer" 1 layered "$(crate thrust-new thrust-low null)"

mkdir -p "$work/crates/thrust-low/src"
printf 'fn a() { unsafe { b() } }\n' >"$work/crates/thrust-low/src/deep.rs"
printf '| `thrust-low` deep |\n' >"$work/register.md"
printf '| `thrust-low` other |\n' >"$work/empty.md"
expect "unsafe with a row" 0 python tools/lib/unsafe_register.py "$work/crates" "$work/register.md"
expect "unsafe without a row" 1 python tools/lib/unsafe_register.py "$work/crates" "$work/empty.md"
expect "notices of an unknown package" 1 python tools/lib/notices.py none LICENSE "$work/notices.txt" < <(cargo metadata --format-version 1 --offline --filter-platform "$(rustc -vV | sed -n 's/^host: //p')")
expect "notices" 0 python tools/lib/notices.py thrust-text LICENSE "$work/notices.txt" < <(cargo metadata --format-version 1 --offline --filter-platform "$(rustc -vV | sed -n 's/^host: //p')")
expect "notices name the software" 0 grep -q '^harfrust .*MIT' "$work/notices.txt"

mkdir -p "$work/same/src" "$work/same/shaders"
shared() {
  printf '#[repr(C)]\nstruct Quad {\n    pub corner: [f32; 2],\n    pub %s,\n    pub %s,\n}\n' "$1" "$2" >"$work/same/src/a.rs"
  python tools/lib/layouts.py "$work/same/src" "$work/same/shaders"
}
printf 'struct Quad {\n    float2 corner;\n    uint kind;\n    uint firstPage;\n};\n' >"$work/same/shaders/quad_common.slang"
expect "equal layouts" 0 shared "kind: u32" "first_page: u32"
expect "swapped fields" 1 shared "first_page: u32" "kind: u32"
expect "another type" 1 shared "kind: f32" "first_page: u32"
expect "another size" 1 shared "kind: u32" "first_page: [u32; 2]"

if python -c "import PIL" 2>/dev/null; then
  mkdir -p "$work/pictures/work" "$work/pictures/a"
  paint() {
    python -c "import sys; from PIL import Image; Image.new('RGB', (8, 8), (int(sys.argv[2]),) * 3).save(sys.argv[1])" "$work/pictures/a/one.png" "$1"
  }
  touch "$work/pictures/work/start"
  paint 100
  expect "keep pictures" 0 python tools/lib/pictures.py "$work/pictures" "$work/pictures/work" keep
  paint 101
  expect "nearly equal pictures" 0 python tools/lib/pictures.py "$work/pictures" "$work/pictures/work"
  paint 110
  expect "changed picture" 1 python tools/lib/pictures.py "$work/pictures" "$work/pictures/work"
fi
expect "unknown picture example" 1 bash tools/pictures.sh nothing

if ((failures > 0)); then
  exit 1
fi
echo "ok selftest"
