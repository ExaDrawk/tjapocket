#!/bin/sh
# Build the Rust JNI library for the ARM64 Android ABI and stage it for Gradle.
# The NDK is resolved from ANDROID_NDK_HOME / ANDROID_NDK_ROOT, then from
# ANDROID_HOME / ANDROID_SDK_ROOT (ndk/29.0.14206865), then from the default
# SDK locations (~/Android/Sdk on Linux/macOS, %LOCALAPPDATA%\Android\Sdk on
# Windows), so the build also works without a local rust/.cargo/config.toml.
# Set CARGO_TARGET_DIR to build into a different target directory; the staged
# copy follows it.
set -e
cd "$(dirname "$0")/../rust"
NDK="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
if [ -z "$NDK" ] && [ -n "${ANDROID_HOME:-}" ]; then
    NDK="$ANDROID_HOME/ndk/29.0.14206865"
fi
if [ -z "$NDK" ] && [ -n "${ANDROID_SDK_ROOT:-}" ]; then
    NDK="$ANDROID_SDK_ROOT/ndk/29.0.14206865"
fi
if [ -z "$NDK" ]; then
    for CANDIDATE in "$HOME/Android/Sdk/ndk/29.0.14206865" \
                     "${LOCALAPPDATA:+$LOCALAPPDATA/Android/Sdk/ndk/29.0.14206865}"; do
        if [ -n "$CANDIDATE" ] && [ -d "$CANDIDATE" ]; then
            NDK="$CANDIDATE"
            break
        fi
    done
fi
if [ -z "$NDK" ] || [ ! -d "$NDK" ]; then
    echo "error: Android NDK 29.0.14206865 not found." >&2
    echo "Set ANDROID_NDK_HOME (or ANDROID_NDK_ROOT) to the NDK directory, or" >&2
    echo "ANDROID_HOME / ANDROID_SDK_ROOT to an Android SDK that contains" >&2
    echo "ndk/29.0.14206865, then re-run this script." >&2
    exit 1
fi
case "$(uname -s)" in
    Darwin) HOST_BIN="darwin-x86_64/bin" ;;
    MINGW*|MSYS*|CYGWIN*) HOST_BIN="windows-x86_64/bin" ;;
    *) HOST_BIN="linux-x86_64/bin" ;;
esac
NDK_BIN="$NDK/toolchains/llvm/prebuilt/$HOST_BIN"
[ -d "$NDK_BIN" ] || { echo "Android NDK bin not found under $NDK_BIN" >&2; exit 1; }
export CC_aarch64_linux_android="$NDK_BIN/aarch64-linux-android24-clang"
export CXX_aarch64_linux_android="$NDK_BIN/aarch64-linux-android24-clang++"
export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
export RANLIB_aarch64_linux_android="$NDK_BIN/llvm-ranlib"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
# Windows clang wrappers carry the .cmd suffix and take no extra args here.
case "$HOST_BIN" in
    windows-x86_64/bin)
        export CC_aarch64_linux_android="$CC_aarch64_linux_android.cmd"
        export CXX_aarch64_linux_android="$CXX_aarch64_linux_android.cmd"
        export AR_aarch64_linux_android="$AR_aarch64_linux_android.exe"
        export RANLIB_aarch64_linux_android="$RANLIB_aarch64_linux_android.exe"
        export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
        ;;
esac
cargo build -p tja-app --target aarch64-linux-android --release
cd ..
TGT="${CARGO_TARGET_DIR:-rust/target}"
mkdir -p app/src/main/jniLibs/arm64-v8a
cp "$TGT/aarch64-linux-android/release/libtja_app.so" app/src/main/jniLibs/arm64-v8a/
echo "jniLibs staged"
