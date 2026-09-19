# アーキテクチャ

最終更新: 2026-09-20

## 現行 Kotlin 版（回帰 oracle・リリース正本）

```text
app/
├─ audio/  AudioEngine（MediaPlayer+SE バス）, AudioPreparation
├─ core/   TjaParser / TjaModel / TjaLyricFileParser / GameEngine（決定論的状態機械）/ Replay
├─ data/   SongLibrary / ScoreStore / Prefs / GenreIni
├─ skin/   OpenTaikoSkin / OpenTaikoSkinConfig / OpenTaikoSkinStore / OpenTaikoImageDecoder
└─ ui/     GameView / SongSelectView / ResultView / SkinFonts / GogoLaneAnimation / UiTheme
MainActivity.kt
```

- `GameEngine` は仮想時計の `update(timeMs)` で判定・分岐・スコア・ゲージ・ロールを進める決定論的状態機械。描画は観測のみ。
- 時計は audio 出力遅延補正込みで MediaPlayer を基準にする（Kotlin 版の既知限界）。

## 目標 Rust 版

```text
rust/
├─ tja-core      TJA parser / chart model / deterministic simulation（platform API 不含）
├─ tja-skin      SkinConfig.ini / #include / directory 規約 / Lua bridge
├─ tja-render    wgpu sprite renderer / glyph cache / layer model / 1920x1080 logical canvas
├─ tja-audio     decode thread + PCM ring buffer + realtime mixer / audio master clock
├─ tja-input     timestamped Don/Ka/Decide/Back/Pause/Option 抽象
├─ tja-library   曲探索 / metadata index / search / ZIP import / encoding
└─ tja-app       画面遷移・シーン統合（song select / gameplay / result）
```

- ゲーム時計 = 実送出 PCM frame ÷ sample rate。壁時計 master / MediaPlayer 追従は廃止。
- engine.update(audio_time) + engine.input(timestamped_event)。同一 chart・同一入力 → 同一結果。
- 描画は OpenTaiko の draw order を layer model として固定（推測の関数呼び出し順にしない）。
- Android: 最小 Kotlin shell（lifecycle/SAF/surface）。iOS: 最小 Swift shell（API 設計段階から想定）。

## 移行方針

Kotlin 版を oracle に、同一 fixture・同一端末で差分を測って Rust 版を育てる。cutover 条件は `docs/RUST_OPENTAIKO_REWRITE_PLAN.md`。既存ユーザーデータ（score/history/settings）は cutover 時に migration で維持する。
