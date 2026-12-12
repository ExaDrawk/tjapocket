# アーキテクチャ

## 対象範囲

通常1人プレイの選曲・難易度選択・演奏・結果とその遷移を実装し、
Dan/Tower向けの選曲・演奏・結果パスも含む。
Android側はKotlinシェル、エンジン本体はRustで実装し、RustをJNIライブラリとして読み込む。

新しい軽量デフォルトスキンはPocket Simple。独自の図形素材の正本は
`scripts/generate-pocket-simple.py`。既存720pスキン契約、OFLフォント、
静止背景、短い合成打音を使い、既存の外部スキンは保持する。

## 現行 Rust 正本

```text
rust/
├─ tja-core      TJA parser / chart model / deterministic game simulation
├─ tja-skin      SkinConfig.ini / #include / texture / Lua bridge
├─ tja-render    skin-configured logical canvas / sprite rasterizer / draw order
├─ tja-render-gpu GPU renderer
├─ tja-audio     decode thread / PCM ring / realtime mixer / audio master clock
├─ tja-input     timestamped Don/Ka/Decide/Back/Pause input model
├─ tja-library   song metadata / chart and audio resolution
├─ tja-lua       Lua runtime for skin scripts
├─ tja-video     chart video playback
├─ tja-app       select / gameplay / result session and JNI entry points
└─ difftest      OpenTaiko compatibility fixtures, goldens, and audio gates
```

- `tja-core` owns chart timing, note state, judgement, score, gauge, rolls, and result data.
- `tja-audio` owns decoded BGM/SE output and the clock used by gameplay and effects. The wall clock is not the gameplay master.
- `tja-render` and `tja-skin` own the OpenTaiko draw order, each skin's configured logical resolution and coordinates, and texture cells. Presentation fits or stretches that skin-sized raster according to the selected viewport mode; gameplay does not impose a fixed canvas resolution.
- `tja-app` combines the sessions and exposes the Android JNI surface. The supplied charts and audio fixtures are tested in `difftest`.

## Android shell

The Kotlin shell lives in `app/src/main/java/com/drawk/tjapocket/native/`
(about 77 files). The main entry points by role are:

| Role | Main files |
|---|---|
| Screens (entry points) | `NativeSelectActivity.kt` (MAIN/LAUNCHER), `NativeDifficultyActivity.kt`, `NativeGameActivity.kt`, `NativeSettingsActivity.kt`, `NativeSongsActivity.kt`, `NativeLicensesActivity.kt` |
| Lua screen hosts | `NativeLuaSelectActivity.kt`, `NativeLuaDanActivity.kt`, `NativeLuaResultActivity.kt`, `NativeLuaCutSceneActivity.kt`, `NativeLuaScreenActivity.kt` |
| Gameplay shell | `NativeGameActivity.kt` plus the split-out `NativeGameSession.kt`, `NativeGamePlayback.kt`, `NativeGameInput.kt`, `NativeGameResult.kt`, `NativeGameTraining.kt` |
| Sprite drawing / frame loops | `NativeGameSpriteDrawing.kt`, `NativeGameSpriteSupport.kt`, `NativeGameSpriteTextures.kt`, `NativeGameRenderLoops.kt`, `NativeGameRasterLoops.kt`, `NativeGameFramePacing.kt` |
| Game audio / training UI | `NativeGameAudio.kt`, `NativeGameAudioTiming.kt`, `NativeTrainingView.kt`, `NativeTrainingMarkers.kt`, `NativeTrainingAudio.kt` |
| Stage, surface, input | `NativeStageHost.kt`, `NativeWindow.kt`, `NativeTouchLayer.kt`, `NativeGameTouchDrumView.kt`, `NativeGameTouchGeometry.kt` |
| Storage, import, song discovery | `NativeStorage.kt`, `NativeStorageGate.kt`, `NativeSongDiscovery.kt`, `NativeSongImporter.kt`, `NativeSongStorage.kt`, `NativeFolderSources.kt`, `NativeDocumentTree.kt`, `NativeAssetImporter.kt`, `SongFiles.kt` |
| Skin assets, preferences | `NativeSkin.kt`, `SkinBitmapCache.kt`, `SkinBitmapPrefetch.kt`, `SkinCachePolicy.kt`, `GameplaySkinPrefetch.kt`, `NativePlayerPreferences.kt`, `NativeLanguage.kt` |
| Rust JNI surface | `NativeBridge.kt` (the `tja_app` declarations; see `rust/tja-app`) |

Start at `NativeSelectActivity.kt` for the launcher flow, `NativeGameActivity.kt`
together with the other `NativeGame*.kt` files for gameplay, `NativeStageHost.kt`
for surface hosting, and `NativeBridge.kt` for the boundary with Rust.

The Kotlin layer owns the Android screens, settings, storage and import,
input forwarding, surface hosting, and drawing of the sprite commands Rust
exports. Chart parsing, the game simulation, skin and Lua rendering logic,
audio decoding and mixing, and result computation live in Rust. The former
Kotlin `MainActivity`, Canvas UI, parser, engine, skin, audio, and data runtime
were removed, so they cannot win launcher resolution or become a second
implementation.

For the supported Normal Up/Down gameplay scripts, Rust probes the background Lua draw stream and exports the actual skin-relative texture paths. Android preloads them and draws supported sprite transforms/blends from dynamic command slots in `BackgroundBitmapView` on display callbacks. Dynamic background positions use the audio-clock anchor; unsupported Lua operations keep the CPU renderer. This is not by itself a claim of full OpenTaiko pixel parity.

## Scope and boundaries

The current 1P flow is song select → difficulty → gameplay → result, including Dan and Tower-specific selection, gameplay, and result paths. Online Lounge, 2P/3P/4P/5P, practice, and iOS remain outside the implemented slice. OpenTaiko pixel identity and human auditory comparison are separate acceptance gates even when host tests pass.
