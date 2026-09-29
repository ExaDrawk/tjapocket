# アーキテクチャ

最終更新: 2026-09-25

## 現行 Rust 正本

```text
rust/
├─ tja-core      TJA parser / chart model / deterministic game simulation
├─ tja-skin      SkinConfig.ini / #include / texture / Lua bridge
├─ tja-render    1920x1080 logical canvas / sprite rasterizer / draw order
├─ tja-audio     decode thread / PCM ring / realtime mixer / audio master clock
├─ tja-input     timestamped Don/Ka/Decide/Back/Pause input model
├─ tja-library   song metadata / chart and audio resolution
├─ tja-app       select / gameplay / result session and JNI entry points
└─ difftest      OpenTaiko compatibility fixtures, goldens, and audio gates
```

- `tja-core` owns chart timing, note state, judgement, score, gauge, rolls, and result data.
- `tja-audio` owns decoded BGM/SE output and the clock used by gameplay and effects. The wall clock is not the gameplay master.
- `tja-render` and `tja-skin` own the OpenTaiko draw order, logical coordinates, texture cells, and bundled SimpleStyle assets.
- `tja-app` combines the sessions and exposes the Android JNI surface. The supplied charts and audio fixtures are tested in `difftest`.

## Android shell

```text
app/src/main/java/com/drawk/tjapocket/native/
├─ NativeSelectActivity.kt       MAIN/LAUNCHER entry point
├─ NativeDifficultyActivity.kt   difficulty selection shell
├─ NativeGameActivity.kt         gameplay/result shell and touch forwarding
├─ NativeBridge.kt               Rust JNI declarations
├─ NativeSkin.kt                 bundled skin asset access
└─ NativeWindow.kt               surface/window configuration
```

The Kotlin layer is deliberately limited to lifecycle, surface, file access, touch forwarding, and JNI calls. Chart decoding, game state, rendering, audio decoding, and result state live in Rust. The former Kotlin `MainActivity`, Canvas UI, parser, engine, skin, audio, and data runtime were removed on 2026-09-22, so they cannot win launcher resolution or become a second implementation.

For the supported Normal Up/Down gameplay scripts, Rust probes the background Lua draw stream and exports the actual skin-relative texture paths. Android preloads them and draws supported sprite transforms/blends from dynamic command slots in `BackgroundBitmapView` on display callbacks. Dynamic background positions use the audio-clock anchor; unsupported Lua operations keep the CPU renderer. This is not yet proof of device smoothness or full OpenTaiko pixel parity.

## Scope and boundaries

The current vertical slice is song select → gameplay → result. Dan, Tower, 2P/3P/4P/5P, practice, and iOS remain outside this cutover. OpenTaiko pixel identity and human auditory comparison are separate acceptance gates even when host tests pass.
