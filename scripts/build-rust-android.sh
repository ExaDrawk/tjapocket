#!/bin/sh
# Build the Rust cdylib for Android ABIs and stage it for gradle (PLAN #18).
set -e
cd "$(dirname "$0")/../rust"
cargo build -p tja-app --target i686-linux-android --release
cargo build -p tja-app --target aarch64-linux-android --release
cargo build -p tja-app --target armv7-linux-androideabi --release
cd ..
mkdir -p app/src/main/jniLibs/x86 app/src/main/jniLibs/arm64-v8a app/src/main/jniLibs/armeabi-v7a
cp rust/target/i686-linux-android/release/libtja_app.so app/src/main/jniLibs/x86/
cp rust/target/aarch64-linux-android/release/libtja_app.so app/src/main/jniLibs/arm64-v8a/
cp rust/target/armv7-linux-androideabi/release/libtja_app.so app/src/main/jniLibs/armeabi-v7a/
echo "jniLibs staged"
