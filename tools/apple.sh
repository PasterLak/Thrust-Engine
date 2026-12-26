#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-}" in
    -h | --help)
        echo "apple.sh: check the types of thrust-metal for macOS on any computer"
        exit 0
        ;;
esac
target=x86_64-apple-darwin
folder=.cache/apple
mkdir -p "$folder" .cache/logs
rustup target list --installed | grep -q "$target" || rustup target add "$target" > /dev/null 2>&1
if [ ! -f "$folder/compiler.exe" ]; then
    cat > "$folder/compiler.rs" <<'RUST'
fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let output = arguments.iter().position(|argument| argument == "-o");
    let output = output.and_then(|place| arguments.get(place + 1));
    let archive = arguments.iter().find(|argument| argument.ends_with(".a"));
    if let Some(path) = output.or(archive) {
        let _ = std::fs::write(path, b"!<arch>\n");
    }
    println!("clang");
}
RUST
    rustc -o "$folder/compiler.exe" "$folder/compiler.rs"
fi
stand_in="$PWD/$folder/compiler.exe"
command -v cygpath > /dev/null && stand_in=$(cygpath -m "$stand_in")
export CC_x86_64_apple_darwin="$stand_in" CXX_x86_64_apple_darwin="$stand_in" AR_x86_64_apple_darwin="$stand_in" SDKROOT=/
log=.cache/logs/apple.log
if cargo clippy -p thrust-metal --examples --target "$target" -- -D warnings > "$log" 2>&1; then
    echo "apple: ok, types only, nothing was linked or run"
else
    grep -E '^(error|warning)' -A 6 "$log" | head -40
    echo "apple: failed, see $log"
    exit 1
fi
