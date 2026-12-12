@echo off
rem Build ARM64 for device iteration, or all distribution ABIs for release.
rem Usage: scripts\build-android-release.bat [check|build|all] [cargo options]
setlocal
rem Resolve the NDK from the environment so no machine-local config is needed:
rem ANDROID_NDK_HOME wins, then ANDROID_HOME / ANDROID_SDK_ROOT, then the
rem default %LOCALAPPDATA%\Android\Sdk. The version matches the CI workflow.
set "NDK_VERSION=29.0.14206865"
if defined ANDROID_NDK_HOME set "NDK=%ANDROID_NDK_HOME%"
if not defined NDK if defined ANDROID_HOME set "NDK=%ANDROID_HOME%\ndk\%NDK_VERSION%"
if not defined NDK if defined ANDROID_SDK_ROOT set "NDK=%ANDROID_SDK_ROOT%\ndk\%NDK_VERSION%"
if not defined NDK set "NDK=%LOCALAPPDATA%\Android\Sdk\ndk\%NDK_VERSION%"
set "NDK_BIN=%NDK%\toolchains\llvm\prebuilt\windows-x86_64\bin"
if not exist "%NDK_BIN%\llvm-ar.exe" (
    echo Android NDK not found under "%NDK%".
    echo Set ANDROID_NDK_HOME to the NDK ^(%NDK_VERSION%^) directory and retry.
    exit /b 1
)
set "CC_aarch64_linux_android=%NDK_BIN%\aarch64-linux-android24-clang.cmd"
set "CXX_aarch64_linux_android=%NDK_BIN%\aarch64-linux-android24-clang++.cmd"
set "AR_aarch64_linux_android=%NDK_BIN%\llvm-ar.exe"
set "RANLIB_aarch64_linux_android=%NDK_BIN%\llvm-ranlib.exe"
set "CC_x86_64_linux_android=%NDK_BIN%\x86_64-linux-android24-clang.cmd"
set "AR_x86_64_linux_android=%AR_aarch64_linux_android%"
set "RANLIB_x86_64_linux_android=%RANLIB_aarch64_linux_android%"
set "CC_i686_linux_android=%NDK_BIN%\i686-linux-android24-clang.cmd"
set "AR_i686_linux_android=%AR_aarch64_linux_android%"
set "RANLIB_i686_linux_android=%RANLIB_aarch64_linux_android%"
set "CXX_x86_64_linux_android=%NDK_BIN%\x86_64-linux-android24-clang++.cmd"
set "CXX_i686_linux_android=%NDK_BIN%\i686-linux-android24-clang++.cmd"
rem rustc linkers, so the build also works without a local .cargo/config.toml.
set "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=%CC_aarch64_linux_android%"
set "CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER=%CC_x86_64_linux_android%"
set "CARGO_TARGET_I686_LINUX_ANDROID_LINKER=%CC_i686_linux_android%"

cd /d "%~dp0..\rust"
rem cargo writes to CARGO_TARGET_DIR when it is set; the copy below must read from the same place.
if "%CARGO_TARGET_DIR%"=="" (set "TGT=target") else (set "TGT=%CARGO_TARGET_DIR%")
if /i "%~1"=="check" (
    cargo check -p tja-app --target aarch64-linux-android %2 %3 %4
    exit /b %errorlevel%
)
rem check-all: every distribution ABI compiles (the NDK toolchains above), without writing jniLibs;
rem also links each ABI's .so and fails when a Kotlin external fun has no JNI symbol in it
if /i "%~1"=="check-all" (
    for %%T in (aarch64-linux-android x86_64-linux-android i686-linux-android) do (
        cargo check -p tja-app -p tja-skin --target %%T %2 %3 %4
        if errorlevel 1 exit /b %errorlevel%
        cargo build -p tja-app --target %%T %2 %3 %4
        if errorlevel 1 exit /b %errorlevel%
    )
    python "%~dp0check-jni-symbols.py" "%NDK_BIN%" "%TGT%\aarch64-linux-android\debug\libtja_app.so" "%TGT%\x86_64-linux-android\debug\libtja_app.so" "%TGT%\i686-linux-android\debug\libtja_app.so"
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
copy /y "%TGT%\%1\release\libtja_app.so" "..\app\src\main\jniLibs\%2\libtja_app.so"
exit /b %errorlevel%
