@echo off
rem Build the Rust JNI library for arm64 and stage it into app/src/main/jniLibs.
rem Usage: scripts\build-android-release.bat [check|build]
setlocal
set "CC_aarch64_linux_android=C:/Users/user/AppData/Local/Android/Sdk/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android24-clang.cmd"
set "CXX_aarch64_linux_android=C:/Users/user/AppData/Local/Android/Sdk/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android24-clang++.cmd"
set "AR_aarch64_linux_android=C:/Users/user/AppData/Local/Android/Sdk/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin/llvm-ar.exe"
set "RANLIB_aarch64_linux_android=C:/Users/user/AppData/Local/Android/Sdk/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin/llvm-ranlib.exe"

cd /d "%~dp0..\rust"
if /i "%~1"=="check" (
    cargo check -p tja-app --target aarch64-linux-android %2 %3 %4
    exit /b %errorlevel%
)
cargo build -p tja-app --target aarch64-linux-android --release %2 %3 %4
if errorlevel 1 exit /b %errorlevel%
copy /y "target\aarch64-linux-android\release\libtja_app.so" "..\app\src\main\jniLibs\arm64-v8a\libtja_app.so"
exit /b %errorlevel%
