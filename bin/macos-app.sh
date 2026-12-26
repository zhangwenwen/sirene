#!/bin/bash
# Build a native, locally signed macOS app and a Finder-compatible archive.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked --release -p sirene -p xtask
out=target/bundle
app="$out/Sirene.app"
target/release/xtask bundle --binary target/release/sirene --out "$out"
plutil -lint "$app/Contents/Info.plist"
xcrun strip -S "$app/Contents/MacOS/sirene"
codesign --force --sign - "$app"
codesign --verify --deep --strict --verbose "$app"
exe="$app/Contents/MacOS/sirene"
"$exe" --version
"$exe" svg examples/login.mmd > "$out/login.svg"
grep -q '<svg' "$out/login.svg"
zip="$out/Sirene-$(lipo -archs "$exe").zip"
ditto -c -k --keepParent "$app" "$zip"
unzip -tq "$zip"
shasum -a 256 "$zip"
