#!/bin/bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MANIFEST="$ROOT/crates/ytm-ffi/Cargo.toml"
TARGET="$ROOT/crates/ytm-ffi/target"
PROFILE=debug
FLAGS=()
if [[ "${1:-}" == "--release" ]]; then
    PROFILE=release
    FLAGS=(--release)
    shift
fi
if [[ $# -ne 0 ]]; then
    echo "Usage: $0 [--release]" >&2
    exit 2
fi

export CARGO_TARGET_DIR="$TARGET"
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-15.0}"
cargo build --locked --manifest-path "$MANIFEST" --lib ${FLAGS[@]+"${FLAGS[@]}"}
cargo build --locked --manifest-path "$MANIFEST" --lib --target aarch64-apple-ios ${FLAGS[@]+"${FLAGS[@]}"}
cargo build --locked --manifest-path "$MANIFEST" --lib --target aarch64-apple-ios-sim ${FLAGS[@]+"${FLAGS[@]}"}
mkdir -p "$ROOT/ios/Generated" "$ROOT/ios/Frameworks"
cargo run --locked --manifest-path "$MANIFEST" --features bindgen --bin uniffi-bindgen ${FLAGS[@]+"${FLAGS[@]}"} -- generate --library "$TARGET/$PROFILE/libytm_ffi.dylib" --language swift --out-dir "$ROOT/ios/Generated"

HEADERS="$TARGET/xcframework-headers"
mkdir -p "$HEADERS"
cp "$ROOT/ios/Generated/ytm_ffiFFI.h" "$HEADERS/ytm_ffiFFI.h"
cp "$ROOT/ios/Generated/ytm_ffiFFI.modulemap" "$HEADERS/module.modulemap"

# xcodebuild refuses an existing output, so build a replacement before moving it into place.
STAGING="$ROOT/ios/Frameworks/.YtmFfi-build.xcframework"
if [[ -e "$STAGING" ]]; then
    echo "Remove stale build output $STAGING before retrying" >&2
    exit 1
fi
xcodebuild -create-xcframework \
    -library "$TARGET/aarch64-apple-ios/$PROFILE/libytm_ffi.a" -headers "$HEADERS" \
    -library "$TARGET/aarch64-apple-ios-sim/$PROFILE/libytm_ffi.a" -headers "$HEADERS" \
    -output "$STAGING"
if [[ -e "$ROOT/ios/Frameworks/YtmFfi.xcframework" ]]; then
    rm -r "$ROOT/ios/Frameworks/YtmFfi.xcframework"
fi
mv "$STAGING" "$ROOT/ios/Frameworks/YtmFfi.xcframework"
