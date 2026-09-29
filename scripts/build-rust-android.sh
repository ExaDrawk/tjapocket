#!/bin/sh
# Build the Rust cdylib for the supported Android device ABI and stage it for
# Gradle (PLAN #18) for the shared ARM64 Android runtime; do not resurrect the
# retired non-Rust launcher or stale emulator-only native variants.
set -e
cd "$(dirname "$0")/../rust"
cargo build -p tja-app --target aarch64-linux-android --release
cd ..
mkdir -p app/src/main/jniLibs/arm64-v8a
cp rust/target/aarch64-linux-android/release/libtja_app.so app/src/main/jniLibs/arm64-v8a/
echo "jniLibs staged"
