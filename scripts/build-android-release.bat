@echo off
rem Build ARM64 for device iteration, or all distribution ABIs for release.
rem Usage: scripts\build-android-release.bat [check|build|all] [cargo options]
setlocal
set "CC_aarch64_linux_android=C:/Users/user/AppData/Local/Android/Sdk/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android24-clang.cmd"
set "CXX_aarch64_linux_android=C:/Users/user/AppData/Local/Android/Sdk/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android24-clang++.cmd"
set "AR_aarch64_linux_android=C:/Users/user/AppData/Local/Android/Sdk/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin/llvm-ar.exe"
set "RANLIB_aarch64_linux_android=C:/Users/user/AppData/Local/Android/Sdk/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin/llvm-ranlib.exe"
set "CC_x86_64_linux_android=C:/Users/user/AppData/Local/Android/Sdk/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin/x86_64-linux-android24-clang.cmd"
set "AR_x86_64_linux_android=%AR_aarch64_linux_android%"
set "RANLIB_x86_64_linux_android=%RANLIB_aarch64_linux_android%"
set "CC_i686_linux_android=C:/Users/user/AppData/Local/Android/Sdk/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin/i686-linux-android24-clang.cmd"
set "AR_i686_linux_android=%AR_aarch64_linux_android%"
set "RANLIB_i686_linux_android=%RANLIB_aarch64_linux_android%"

cd /d "%~dp0..\rust"
if /i "%~1"=="check" (
    cargo check -p tja-app --target aarch64-linux-android %2 %3 %4
    exit /b %errorlevel%
)
call :build aarch64-linux-android arm64-v8a %2 %3 %4
if errorlevel 1 exit /b %errorlevel%
if /i not "%~1"=="all" exit /b 0
call :build x86_64-linux-android x86_64 %2 %3 %4
if errorlevel 1 exit /b %errorlevel%
call :build i686-linux-android x86 %2 %3 %4
exit /b %errorlevel%

:build
cargo build -p tja-app --target %1 --release %3 %4 %5
if errorlevel 1 exit /b %errorlevel%
if not exist "..\app\src\main\jniLibs\%2" mkdir "..\app\src\main\jniLibs\%2"
if errorlevel 1 exit /b %errorlevel%
copy /y "target\%1\release\libtja_app.so" "..\app\src\main\jniLibs\%2\libtja_app.so"
exit /b %errorlevel%
