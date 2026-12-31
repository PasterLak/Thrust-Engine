#!/usr/bin/env bash
source "$(dirname "$0")/lib/common.sh"
usage="usage: web.sh <example> [--build | --try chrome|edge|firefox [query]] [--port N]"
example="${1:-}"
[[ -n "$example" ]] || die "$usage"
shift
mode=serve browser="" query="" port=8080
while [[ $# -gt 0 ]]; do
  case "$1" in
    --build) mode=build ;;
    --try)
      mode=try browser="${2:-}"
      shift
      if [[ -n "${2:-}" && "${2:-}" != --* ]]; then
        query="$2"
        shift
      fi
      ;;
    --port)
      port="${2:-}"
      shift
      ;;
    *) die "$usage" ;;
  esac
  shift
done

squeeze() {
  find "$1" -type f ! -name '*.br' -print0 | xargs -0 -n 1 -P 4 brotli -q 11 -k -f
}

find_vulkan
web="$ROOT/.cache/web"
page="$web/$example"
package="$(grep -l . crates/*/examples/"$example".rs 2>/dev/null | head -n 1 | cut -d/ -f2)"
[[ -n "$package" ]] || die "no example named $example"
bindgen="$(command -v wasm-bindgen || echo "$web/bindgen/wasm-bindgen.exe")"
shrink="$(command -v wasm-opt || echo "$web/binaryen/bin/wasm-opt.exe")"
[[ -x "$bindgen" ]] || die "wasm-bindgen is missing, specs/041-web.md says where it belongs"
[[ -x "$shrink" ]] || die "wasm-opt is missing, specs/041-web.md says where it belongs"

if [[ "$mode" != try || ! -f "$page/program.wasm.br" ]]; then
  if [[ ! -d "$web/assets" ]]; then
    run_step web-assets '^error' cargo run -q --release -p thrust-gl --example browser -- export
    squeeze "$web/assets"
  fi
  export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="-C target-feature=+simd128,+bulk-memory,+sign-ext,+nontrapping-fptoint,+mutable-globals,+multivalue,+reference-types"
  run_step web-build '^error' cargo build -q --profile web --target wasm32-unknown-unknown -p "$package" --example "$example"
  target="$(cargo metadata --no-deps --format-version 1 | python -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
  rm -rf "$page"
  mkdir -p "$page"
  run_step web-bind 'error' "$bindgen" --target web --no-typescript --out-dir "$page" --out-name program \
    "$target/wasm32-unknown-unknown/web/examples/$example.wasm"
  run_step web-shrink 'rror' "$shrink" -O3 --enable-simd --enable-bulk-memory --enable-sign-ext \
    --enable-nontrapping-float-to-int --enable-mutable-globals --enable-multivalue --enable-reference-types \
    "$page/program_bg.wasm" -o "$page/program.wasm"
  rm "$page/program_bg.wasm"
  cp crates/thrust-platform/web/* "$page"
  squeeze "$page"
  cp -r "$web/assets" "$page/assets"
  echo "$example: $(cat "$page"/program.wasm.br | wc -c) bytes of program, $(cat "$page"/{index.html,boot.js,program.js}.br | wc -c) of page, with Brotli"
fi

case "$mode" in
  serve) exec node tools/lib/web_serve.mjs "$page" "$port" ;;
  try) exec node tools/lib/web_try.mjs "$page" "$browser" "$query" "$web/$example-$browser${query:+-${query//[^a-z0-9]/-}}.png" ;;
esac
