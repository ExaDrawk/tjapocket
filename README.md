# TJA Pocket

TJA Pocket is an Android rhythm-game client that plays TJA charts. It is
designed to run OpenTaiko skins and their Lua unmodified; see the
compatibility matrices in `docs/` for what is supported today. The Android
app layer (screens, settings, input, and platform integration) is written
in Kotlin; the game engine, skin rendering, audio, and Lua runtime are
written in Rust and loaded as a JNI library.

TJA Pocket is an independent implementation, not an OpenTaiko fork. Parts
are ported from [OpenTaiko](https://github.com/0auBSQ/OpenTaiko) (MIT,
Copyright (c) 2021 0auBSQ): OpenTaiko 0.7.0.7 for 0.7-format skins and
0.5.3 for 0.5-format skins, covering skin rendering and draw order,
judgement and gauge timing, and the skin Lua API. See
`THIRD_PARTY_NOTICES` for the MIT notice, upstream link, and scope of the
ported parts.

TJA Pocket is not endorsed, sponsored, or affiliated with OpenTaiko, the
OpenTaiko Team, or any skin author, and it is unrelated to Bandai Namco
Entertainment Inc. ("Taiko no Tatsujin" is a trademark of Bandai Namco
Entertainment Inc.).

See `LICENSE`. All rights reserved; no redistribution, republication, or
reuse is permitted without written permission, including ad-supported or
paid publication.

## Requirements

- JDK 17
- Android SDK (platform 36, build-tools 36) and NDK 29.0.14206865
- Rust 1.93.0 or newer stable (verified locally with 1.93.0; CI is pinned
  to 1.100.1) with the `aarch64-linux-android`, `x86_64-linux-android`,
  and `i686-linux-android` targets (the latter two are used by the
  emulator/release builds)
- Gradle wrapper (Gradle 8.13; `gradlew`, `gradlew.bat`, and
  `gradle/wrapper/gradle-wrapper.jar` are committed)

## Building

1. Build the Rust JNI library and stage it into
   `app/src/main/jniLibs/arm64-v8a/`:

   ```sh
   scripts/build-rust-android.sh
   ```

   On Windows, `scripts\build-android-release.bat build` does the same and
   also provides `check-all` for compiling every ABI.
2. Build the debug APK with the default skin set:

   ```sh
   ./gradlew :app:assembleDebug
   ```

   On Windows, use `gradlew.bat` instead. The default
   `bundledSkinSet=simple` ships only the bundled Pocket Simple skin. The
   release tasks (`preReleaseBuild` and friends) verify the license
   inventory and asset rights before packaging.

   Release builds are Windows-only: the release native build runs
   `scripts\build-android-release.bat`, so use that script on Windows for
   release APKs/bundles (Linux/macOS can build the debug APK with
   `scripts/build-rust-android.sh` as above).

## Tests

```sh
cargo test --workspace --all-targets   # run from rust/
```

The `difftest` crate holds chart fixtures and golden files for the TJA
parser and the game engine. A few probe-style tests need local skin
assets that are not part of this repository and skip themselves when
those assets are absent.

## Layout

- `app/` — Android app (Kotlin), manifest, resources, and bundled assets.
- `app/src/main/assets/skins/pocket-simple/` — the original bundled skin.
- `rust/` — the Rust workspace: `tja-core` (chart model/engine),
  `tja-skin`, `tja-render`, `tja-render-gpu`, `tja-audio`, `tja-input`,
  `tja-library`, `tja-lua`, `tja-app` (JNI), `tja-video`, and `difftest`.
- `scripts/` — build helpers, skin/sound generators, and license
  collection (`collect-licenses.ps1`, `collect-android-licenses.ps1`,
  `collect-package-notices.py`).
- `docs/` — architecture notes and the OpenTaiko skin/TJA compatibility
  matrices.

## Third-party rights

Bundled third-party components and assets are documented in
`THIRD_PARTY_NOTICES` and `app/src/main/assets/licenses/` (including
`asset-rights.tsv`, which records which assets are cleared for
distribution). Only assets with cleared rights are shipped in the
package; third-party skins without a redistribution grant are not
included in this repository. Third-party skins such as Open-World
Memories are not bundled and are not required; no permission from their
authors is assumed.
