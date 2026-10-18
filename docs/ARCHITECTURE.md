# アーキテクチャ

## 現在の対象（2026-10-15）

今回の対象は通常1人プレイの選曲・難易度選択・演奏・結果とその遷移。
AI・段位・多人数は追加要件に含めない。既存実装は保持する。
OpenTaiko全体の構成と関連処理のレビュー、ホスト検証を進め、Android deviceの
検証はコードレビュー後に行う。ソース一覧の作成を全コード読了とは扱わない。

新しい軽量デフォルトスキンはPocket Simple。独自の図形素材の正本は
`scripts/generate-pocket-simple.py`。既存720pスキン契約、OFLフォント、
静止背景、短い合成打音を使い、既存の外部スキンは保持する。
ホスト描画時間と実機FPSは別の指標であり、ロード・描画成功だけで
プレイ全体の完成とは判定しない。

最終更新: 2026-09-25

## 現行 Rust 正本

```text
rust/
├─ tja-core      TJA parser / chart model / deterministic game simulation
├─ tja-skin      SkinConfig.ini / #include / texture / Lua bridge
├─ tja-render    skin-configured logical canvas / sprite rasterizer / draw order
├─ tja-audio     decode thread / PCM ring / realtime mixer / audio master clock
├─ tja-input     timestamped Don/Ka/Decide/Back/Pause input model
├─ tja-library   song metadata / chart and audio resolution
├─ tja-app       select / gameplay / result session and JNI entry points
└─ difftest      OpenTaiko compatibility fixtures, goldens, and audio gates
```

- `tja-core` owns chart timing, note state, judgement, score, gauge, rolls, and result data.
- `tja-audio` owns decoded BGM/SE output and the clock used by gameplay and effects. The wall clock is not the gameplay master.
- `tja-render` and `tja-skin` own the OpenTaiko draw order, each skin's configured logical resolution and coordinates, texture cells, and bundled SimpleStyle assets. Presentation fits or stretches that skin-sized raster according to the selected viewport mode; gameplay does not impose a fixed canvas resolution.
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

The current 1P flow is song select → difficulty → gameplay → result, including Dan and Tower-specific selection, gameplay, and result paths. Online Lounge, 2P/3P/4P/5P, practice, and iOS remain outside the implemented slice. OpenTaiko pixel identity and human auditory comparison are separate acceptance gates even when host tests pass.
