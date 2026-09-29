# OpenTaiko CTja.cs / Rust対応表

調査日: 2026-09-14  
比較対象: `OpenTaiko/source/OpenTaiko/src/Songs/CTja.cs`、`OpenTaiko/source/OpenTaiko/src/Stages/07.Game/Taiko/NotesManager.cs`  
主実装: `rust/tja-core/src/parser.rs`、`rust/tja-core/src/model.rs`、`rust/tja-core/src/engine.rs`、`rust/tja-render/src/lib.rs`
旧Kotlin oracle: 2026-09-22に削除。現在の実行系はRust parser/engineのみで、golden fixtureは`rust/difftest`に固定する。

## 判定

「実装済み」はRustでパースした値がゲームエンジンまたは描画まで消費され、fixtureまたはunit testで確認できるものを指す。「部分実装」はOpenTaikoのイベントを読み取るが、TJA Pocketのゲーム仕様に存在しない表示・モードが残るものを指す。表中の旧Kotlinファイル位置は意味のoracleであり、Rust cutoverの完了を意味しない。

| TJA command | CTja.cs の意味 | TJA Pocket の対応 | 根拠・検証 |
| --- | --- | --- | --- |
| `#START` | 譜面本体を初期化し、初期スクロール/BPM/BGM開始イベントを置く | 実装済み。コース時計、初期モード、全状態をリセットする | `TjaParser.kt:613-617`, `TjaParser.kt:166-180`; `TjaParserTest.kt:523-549` |
| `#END` | 譜面を閉じ、未完了ロールを終端で閉じる | 実装済み。未完了ロールはチャートカーソルで終了し、`chartEndTimeMs` を保存する | `TjaParser.kt:418-455`, `TjaParser.kt:618`; `unfinishedRollEndsAtChartCursor` |
| `BPM:` / `#BPMCHANGE` | 初期BPMまたはカーソル位置からのBPM変更 | 実装済み。文字単位の時計、ノートBPM、BM/HB用の音楽位置サンプルへ反映 | CTja.cs `:1703-1722`, `:2484-2510`; `TjaParser.kt:208-216, 422-430`; `musicalScrollClockTracksBpmChangesForBmAndHb` |
| `WAVE:` | BGMファイル名を曲へ登録 | 実装済み。TJAメタデータに保持し、`SongLibrary` の同階層音源解決へ渡す | `TjaParser.kt:659-664`; `SongLibrary.resolveAudio` |
| `OFFSET:` | 秒単位の符号付きオフセットを全チップ時刻へ適用 | 実装済み。秒をmsへ変換し、コース時刻・イベント時刻を同じシフトで保存 | `TjaParser.kt:661-664`, `:532-553`; `offsetShiftsNoteTimes` |
| `#SCROLL x` / `#SCROLL x+yi` | 水平`SCROLL`と垂直`SCROLL_Y`を別々に更新 | 実装済み。複素数を別フィールドで保持し、ノートY移動に水平倍率を重ねない | CTja.cs `:1723-1743,4390-4396`; `NotesManager.cs:70-100`; `rust/tja-core/src/parser.rs`; `rust/tja-render/src/lib.rs::note_position`; `complex_scroll_y_is_independent_of_horizontal_scroll` |
| `#MEASURE n/d` | 小節長を変更し、以後のカーソル分割へ適用 | 実装済み。各文字の時間・BMカーソルを現在の比率で進める | CTja.cs `:1744-1756`; `TjaParser.kt:218-227, 422-430`; `midMeasureTimingUsesActiveBpmAndMeasureRatioPerCharacter` |
| `#DELAY seconds` | 実時間を進め、BMカーソルもBPM分進める | 実装済み。`delayMs` と `delayScroll` の両方を時計へ加算 | CTja.cs `:1757-1768`; `TjaParser.kt:235-240`; `branchEndUsesLastDefinedBranchClock` |
| `#GOGOSTART` / `#GOGOEND` | GOGO区間を開始・終了 | 実装済み。ノートのGOGO属性、範囲、実演中の背景/スコア状態へ反映 | CTja.cs `:1769-1774`; `TjaParser.kt:242-249`; `GameEngine.kt:188,208` |
| `BALLOON:` / `BALLOONNOR/EXP/MAS:` | 風船ごとの必要打数。分岐別指定も可能 | 実装済み。分岐ごとのリスト、風船ノート、連打判定・破裂・ボーナスへ接続 | `TjaParser.kt:408-417, 628-631`; `GameEngine.kt:282-301`; `manual_gate_wide_balloon_pop.png` |
| `#SECTION` | 分岐評価の累積値をリセットするイベント | 実装済み。時刻を保存し、エンジンがその時刻を通過したとき分岐メトリクスをリセット | CTja.cs `:2013-2015`; `TjaParser.kt:369-370,619`; `GameEngine.kt:218-223`; `sectionResetsBranchExamMetricsAtItsCursor` |
| `#BRANCHSTART p/pp/jb/r/rb/s/d/jp/jg` | 分岐条件、閾値、大小面指定を登録 | 実装済み。条件種別、normal/expert閾値、大小面、less-than形式を保存し、エンジンが評価 | CTja.cs `:2015-2093`; `TjaParser.kt:558-576`; `GameEngine.kt:499-530`; branch tests `TjaParserTest.kt:177-245,821-845` |
| `#N` / `#E` / `#M` | 分岐譜面を選択 | 実装済み。明示形式と旧ラウンドロビン形式を保持し、`#BRANCHEND` で時計を同期 | CTja.cs `:2106-2111,2124-2130`; `TjaParser.kt:632-636,579-588` |
| `#LEVELHOLD` | 現在の分岐難度を固定 | 実装済み。分岐内では選択肢ごとのhold属性、分岐外では時刻イベントとして保存し、選択後/通過後の後続分岐を固定 | CTja.cs `:2112-2123`, `CStage演奏画面共通.cs:2953-2958,2981-2984,3530-3536`; `TjaParser.kt:313-326,568-576`; `GameEngine.kt:193-205,218-226`; `levelHoldLocksTheSelectedBranchForLaterDecisions` |
| `#BRANCHEND` | 分岐を終了し、最長/最後の分岐時計へ同期 | 実装済み。最後に定義された時計を選び、3時計へコピーし共通区間を続行 | CTja.cs `:2124-2130`; `TjaParser.kt:579-588`; `branchEndUsesLastDefinedBranchClock` |
| `#BARLINEOFF` / `#BARLINEON` | 小節線の表示を切替 | 実装済み。小節の `visible` として保持し、GameViewが描画を抑制/表示 | CTja.cs `:2131-2145`; `TjaParser.kt:250-251`; `TjaBar.visible` |
| `#DIRECTION 0..7` | スクロール方向を切替。0=左、1=下、2=上、3=左下、4=左上、5=右、6=右下、7=右上 | 実装済み。ノートとロール終点へOpenTaikoと同じ方向変換を適用 | CTja.cs `:2155-2166`; `CStage演奏ドラム画面.cs:881-899`; `TjaParser.kt`; `GameView.kt`; `directionChangesTheFollowingNotesLikeOpenTaiko` |
| `#SUDDEN show move` | 判定線への出現・移動待機時間を設定。0は無効値 | 実装済み。ms化、0/極小値の無効化、次のSUDDENまでの持続、描画アルファへ反映 | CTja.cs `:2167-2182`; `TjaParser.kt:252-269`; `suddenZeroDisablesPreviousEffectWithoutNORMResettingIt` |
| `#JPOSSCROLL seconds vector [direction]` | 判定位置を時間移動。0方向は符号反転。重複時は直前移動を切詰め | 実装済み。複素数・方向・時間、重複切詰めを保存し、GameViewで補間 | CTja.cs `:2183-2217`; `TjaParser.kt:271-296`; `GameView.kt:281-297`; `jposScrollTruncatesOverlappingMoveLikeCTja` |
| `#NMSCROLL` / `#BMSCROLL` / `#HBSCROLL` | 通常/BM/HBスクロールを切替。譜面前にも許可 | 実装済み。モードをノートへ保持し、BM/HBは音楽位置、通常はmsで描画距離を算出。BMは倍率1.0固定 | CTja.cs `:2295-2312`, `:3061-3072`; `NotesManager.cs:70-115`; `GameView.kt:439-490`; `openTaikoScrollModesRespectPreStartAndExitCommands`, `musicalScrollClockTracksBpmChangesForBmAndHb` |
| `#NORM` | TJAP3系のHB区間を通常へ戻す | 部分実装。HB区間の終了と以後の通常モードは実装済み。OpenTaikoの全表示イベントは持たない | `TjaParser.kt:313-319`; `suddenZero...` |
| `#SENOTECHANGE` | 固定SENote切替値を設定 | 実装済み。次の音符記号だけへ0-based行を付け、原本 `SENotes.png` をその行で描画 | CTja.cs `:2218-2220`; Rust `tja-core::parser`, `tja-skin::senote_source`; `senoteAndPartnerCommandsApplyToOnlyTheNextNoteSymbol` |
| `#PARTNERNOTE` | PartnerNoteモードを有効化 | 部分実装。次の音符へマーカーを付与し、A/Bの単人判定はOpenTaiko同様に維持。2P専用の相手レーン/腕アニメーションは対象外 | CTja.cs `:2221-2222`; `TjaParser.kt`; `TjaModel.kt`; `senoteAndPartnerCommandsApplyToOnlyTheNextNoteSymbol` |
| `HEADSCROLL:` | 譜面開始時の水平スクロール倍率を設定 | 実装済み。各譜面時計の初期 `#SCROLL` 値へ反映し、ノートと小節の描画値へ保持 | CTja.cs `:3460-3465`; `TjaParser.kt`; `TjaModel.kt`; `globalHeadersKeepOpenTaikoHeadScrollAndChartVolumes` |
| `SONGVOL:` | BGM音量を0..100へ制限し、WAVへ適用 | 実装済み。ファイルメタデータへ保存し、ユーザー設定との積でMediaPlayerへ適用 | CTja.cs `:3447-3452`; `TjaParser.kt`; `MainActivity.kt` |
| `SEVOL:` | OpenTaikoの現行CTjaではヘッダーを受理するが処理本体は空 | 実装済み（拡張）。0..100を保存し、ユーザーの効果音設定との積でSEバスへ適用 | CTja.cs `:3453-3455`; `TjaParser.kt`; `MainActivity.kt` |

## ノート種別のOpenTaiko sprite routing

`NotesManager.DisplayNote` / `DisplayRoll`（固定commit `56904e4`）を基準に、Rust rendererでTJA note kindを専用assetへ振り分ける。これらのテストはsource selectionとpixel outputを確認するが、Windows OpenTaikoとの同時刻画面差分は別ゲートである。

| TJA symbol | OpenTaiko sprite | Rust route/status |
| --- | --- | --- |
| `1` / `2` / `3` / `4` | `Notes.png` columns 1-4 | 対応。regular sprite columns and combo rows |
| `5` / `6` / `H` / `I` | `Notes.png` roll columns, or `FuseRoll.png` for `D` | 対応。head/body/tail and rotated anchors have focused tests |
| `7` / `9` | `Notes.png` balloon or `Kusu.png` kusudama | 対応。separate two-cell sources |
| `C` | `Mine.png` | 対応。Mine no longer falls through to the Don column |
| `G` | `Swap.png` | 対応. Kadon no longer falls through to the Don column; it requires opposite Don/Ka hits within OpenTaiko's default 50-ms wait |
| `F` | `Adlib.png` at 50/255 opacity when `Puchichara.effect.ShowAdlib` is true | 部分対応. TjaPocket `[TjaPocket] show_adlib` defaults false and is configurable; puchichara selection/effect state is not implemented |
| `K` / `W` / other unknown ASCII alphanumerics | No note sprite; consume a timing subdivision and terminate an open roll | 対応. They remain blank note slots, matching `NotesManager.GetNoteType` + `CTja.cs` in pinned OpenTaiko `56904e4000762a881034979562b8ebf58055acad`; regression `unknown_opentaiko_symbols_are_timed_blanks_and_terminate_rolls` |

## ノート種別のOpenTaiko sprite routing

`NotesManager.DisplayNote` / `DisplayRoll`（固定commit `56904e4`）を基準に、Rust rendererでTJA note kindを専用assetへ振り分ける。focused pixel testsはsource selectionを確認するが、Windows OpenTaikoとの同時刻画面差分は別ゲートである。

| TJA symbol | OpenTaiko sprite | Rust route/status |
| --- | --- | --- |
| `1` / `2` / `3` / `4` | `Notes.png` columns 1-4 | 対応。regular note and combo rows |
| `5` / `6` / `H` / `I` / `D` | `Notes.png` or `FuseRoll.png` head/body/tail | 対応。roll-strip and anchor tests |
| `7` / `9` | `Notes.png` balloon / `Kusu.png` kusudama | 対応。two-cell source tests |
| `C` | `Mine.png` | 対応。Mine no longer falls through to the Don column |
| `G` | `Swap.png` | 対応。Kadon no longer falls through to the Don column; opposite Don/Ka hits are paired within OpenTaiko's default 50-ms wait |
| `F` | `Adlib.png` at 50/255 opacity when `Puchichara.effect.ShowAdlib` is true | 部分対応。`[TjaPocket] show_adlib` defaults false and can opt in; puchichara selection/effect state is not implemented |
| `K` / `W` / other unknown ASCII alphanumerics | No note sprite; consume a timing subdivision and terminate an open roll | 対応。pinned OpenTaiko `56904e4000762a881034979562b8ebf58055acad` treats these as unknown blanks; regression `unknown_opentaiko_symbols_are_timed_blanks_and_terminate_rolls` |

## 描画距離の突き合わせ

`NotesManager.GetNoteX/Y`（`NotesManager.cs:70-115`）と `CTja.UpdateScrolledChipPosition`（`CTja.cs:4373-4396`）に合わせ、TJA Pocketは次を実装している。

- Normal: `(targetTime - now) * bpm / 240000` を4拍単位へ変換。
- BM/HB: `targetScrollPosition - currentMusicalPosition` を16分音符単位から4拍単位へ変換。
- BM: 水平倍率を1.0、垂直移動を0へ固定。
- Normal/HBの水平移動は`#SCROLL`、垂直移動は`#SCROLL_Y`を独立適用し、横倍率をYへ二重乗算しない。
- `CTja.UpdateScrolledChipPosition`と同様、ノートと小節線の相対ピクセル距離は整数化してからscroll-field originへ加算する。
- `TjaCourse.musicalPositionAt` はBPM変更と遅延を含む文字単位サンプルを二分探索し、フレームごとのソートを行わない。

## 未解決範囲

Current parser diagnostics now retain OpenTaiko-known-but-unimplemented chart effects (`#BGAON/OFF`, `#CAM*`, `#OBJ*`, `#BORDERCOLOR`, `#GAMETYPE`, `#SPLITLANE`, `#MERGELANE`, etc.) with line numbers in `TjaSong.unsupported_commands`; `Session` carries them to Android and emits a `TjaCompatibility` warning instead of silently treating those effects as supported. The chart still plays, so this is an explicit partial-compatibility path, not an implementation of those visuals. Truly unknown command names remain ignored, matching OpenTaiko's behavior. Regressions: `parser::recognized_but_unimplemented_opentaiko_effects_are_reported_with_line_numbers` and `session::open_taiko_unimplemented_effects_are_retained_as_session_diagnostics`.

The historical Kotlin engine golden treats each `G`/Kadon input as a standalone judged note. This conflicts with the pinned OpenTaiko source: `NotesManager.CharToNoteType` maps `G` to `Kadon`, `IsSwapNote` identifies it as a Taiko swap note, and `CStage演奏ドラム画面.JudgePadInput` waits for the opposite Don/Ka input within `BigNotesWaitTime`; Kadon timeout does not award the first tap. `rust/difftest/goldens-opentaiko-engine/basic_notes.tja.golden` is a source-audited Rust behavior override for the two single-tap Kadon cases in that fixture, kept separate from the historical Kotlin oracle. Its provenance is documented in that directory's README, and the exact pairing/timeout boundaries have dedicated `tja-core` tests. This is not a Windows OpenTaiko runtime capture.

`#SENOTECHANGE` は単人プレイのノート表示まで対応済み。`#PARTNERNOTE` はマーカーを保持するが、現在のTJA Pocketは1P専用のためOpenTaikoの2P相手レーン/腕アニメーションを再現しない。2P対応を追加する場合は、まずプレイヤー数・入力レーン・腕アニメーションのモデルを追加し、専用fixtureと実機回帰を通す必要がある。

## 実機回帰

- BlueStacks `Nougat32_1` / `127.0.0.1:5565` (`SCG02`, 1280x720 landscape) に
  `senote_partner_gate.tja` を追加し、選曲から演奏・結果まで完走した。
- `senote_game_5s.png` で、元の `SENotes.png` に含まれる「カッ」表示を確認した。
- `senote_result.png` / `senote_result.xml` で、結果画面への遷移と3ノートの失敗集計を確認した。
