# OpenTaiko Skin compatibility matrix

Reference implementation: OpenTaiko `0.6.0.111`, source commit `56904e4`.
The matrix describes the Rust path in this repository. The old Kotlin runtime
and its Canvas UI were removed; Rust is the only Android gameplay path.

| Area | Status | Rust evidence / boundary |
|---|---|---|
| `SkinConfig.ini` key/value parsing | 対応 | `rust/tja-skin/src/config.rs` |
| Recursive `#include` | 対応 | bounded to depth 8; included files are resolved below the skin directory |
| Shift-JIS/UTF-8/BOM input | 対応 | shared `tja_core::decode` path |
| `Resolution` and logical 1920×1080 coordinates | 対応 | `SkinConfig::resolution`, aspect-fit sessions |
| Configured `FontName` / localized `FontName{language}` and `BoxFontName` glyph fonts | 対応 | `SkinFonts` resolves configured skin-relative font files; `TjaPocketConfig.ini` can override `font_locale`, `font_main`, and `font_box`; paths escaping the skin root are rejected |
| PNG texture metadata and source rectangles | 対応 | `Texture`, `rect4`, `blit_*` |
| Song-select background, genre bars, song information | 対応 | `SelectSkin` and `SelectSession` |
| Difficulty cards and selection frame | 対応 | `DifficultySkin` |
| Ex↔Extra transition `Script.lua` | 対応 | `CActSelectExExtraTransAnime.cs` uses `SongSelect_Difficulty_Bar_ExExtra_AnimeDuration` and `AnimeBG.Update`; Rust uses the skin's two configured durations (SimpleStyle: 150 ms each) and monotonic elapsed delta, not rendered-frame count |
| Lua graph API (`AddGraph`, `DrawGraph`, `DrawRectGraph`, center variants, `SetBlendMode`) | 対応 | commands are resolved relative to the script directory; Normal/Add/Multi/Sub/Screen sprite modes are applied by the CPU rasterizer |
| Lua transform API (`SetOpacity`, `SetScale`, `SetRotation`, `SetColor`) | 対応 | CPU sprite path applies OpenTaiko's byte opacity, scale, rotation and normalized/byte tint forms |
| Lua text API (`DrawText`, `DrawNum`) | 部分対応 | commands render through the bundled bitmap console font; OpenTaiko's screen-specific text-console font metrics and return coordinates remain separate pixel-parity work |
| Lua context globals (`playerCount`, `p1IsBlue`, `isClear`, `gauge`, `bpm`, `deltaTime`) | 対応 | zero-based player arrays and table-shaped `bpm`/`gauge` match `BGScriptAPI.lua`; Mob and background scripts are covered by focused tests |
| Lua lifecycle (`init`, `playAnime`, `update`, `draw`) | 対応 | difficulty transition, gameplay Normal Up/Down backgrounds and SimpleStyle result scripts run through the lifecycle |
| Lua security | 対応 | no `io`, `os`, `package`, `debug`; `dofile`/`loadfile`/`load`/`require` removed; asset traversal rejected; instruction budget enforced |
| Gameplay lane, notes, judge, combo, gauge, taiko and nameplate assets | 対応 | `GameSkin` and `tja-app::session` |
| Dedicated Mine/Swap/Kusudama note textures | 対応 | `Mine.png`, `Swap.png`, and `Kusu.png` are selected by `NoteType`; bundled-asset pixel regression covers each sprite row |
| Adlib note texture and visibility | 部分対応 | `Adlib.png` renders at 50/255 opacity when `[TjaPocket] show_adlib=true`; default false matches `DBPuchichara.ShowAdlib=false`, but puchichara selection/effect state is not implemented |
| Dedicated Mine/Swap/Kusudama note textures | 対応 | `Mine.png`, `Swap.png`, and `Kusu.png` are selected by `NoteType`; bundled-asset pixel regression covers each source row |
| Adlib note texture and visibility | 部分対応 | `Adlib.png` uses OpenTaiko's 50/255 opacity when `[TjaPocket] show_adlib=true`; default false matches `DBPuchichara.ShowAdlib=false`, but puchichara selection/effect state is not implemented |
| Gameplay draw order | 対応 | `tja_render::GAMEPLAY_DRAW_ORDER` is the shared order table |
| Gameplay background animation | 部分対応 | Normal Up/Down scripts under `5_Background/Normal/{Up,Down}/0` are primed from their actual DrawGraph assets and run on the audio clock; dynamic hardware Canvas slots support opacity/scale/tint/rotation and Normal/Add/Multi/Screen blends. `Sub`, Lua text, unsupported commands, and asset-budget overflow retain the CPU renderer. Arbitrary background preset selection and non-Normal branches remain open. |
| Result background, gauge, score, judge counts, combo, rolls | 対応 | `ResultSkin`, Rust result path, and bundled SimpleStyle `6_Result/Script.lua` |
| Dan/Tower-specific skin panels | 部分対応 | core model/engine foundations exist; Rust vertical UI path is not complete |
| 2P/3P/4P/5P skin layout | 未対応 | out of the current single-player slice; the old Kotlin runtime was removed and Rust render path is single-player |
| Video/movie and platform-specific effects | 未対応 | intentionally not enabled in the current Android vertical slice |
| Skin sound metadata and playback | 部分対応 | bundled SimpleStyle `Sounds/Taiko/dong.ogg` / `ka.ogg` are decoded, scheduled, and PCM-mixed on Android device; arbitrary per-skin effect routing and the full OpenTaiko sound metadata surface remain incomplete |

## Acceptance rule

`対応` means the Rust path is covered by code and a focused test. It does not
mean pixel identity against a Windows OpenTaiko screenshot. That comparison
remains a separate gate and must use the same skin, chart, resolution and
reference commit. `部分対応` and `未対応` entries remain release blockers for a
claim of full OpenTaiko skin compatibility.
