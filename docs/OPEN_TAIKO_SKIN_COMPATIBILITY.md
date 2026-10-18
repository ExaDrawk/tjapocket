# OpenTaiko Skin compatibility matrix

Current local reference (2026-10-16): `OpenTaiko`,
Reference source file hashes are recorded in the verification manifest; this
reference directory is not a separate Git checkout.
User content is copied from `OpenTaiko/OpenTaiko/bin/Release/net8.0/win-x64/publish`.
Earlier matrix rows were initially compared with OpenTaiko `0.6.0.111`, commit `56904e4`.
The matrix describes the Rust path in this repository. The old Kotlin runtime
and its Canvas UI were removed; Rust is the only Android gameplay path.

Current requested port scope (2026-10-16): regular single-player song selection,
difficulty selection, loading, gameplay and results. Entry, Dan, Tower, AI and
online stages are outside this pass. An optional image missing from the bundled
skin does **not** exclude its actor from implementation: retain the source load,
trigger, animation and null guard so another skin can supply the image.

### Optional skin files added, 2026-10-18

This pass follows reads and draw callers in the local OpenTaiko source, within
regular 1P selection/game/result scope. The historical rows below retain their
older verification boundaries; this section supersedes their specific missing
preset, menu badge, character-voice and optional normal-play asset entries.

- Texture loading resolves the current language suffix for both decoded pixels
  and Android's uploaded images. Missing localized files retain the base asset.
- `5_Background/Presets.json` resolves chart `SCENEPRESET`, enclosing `box.def`,
  and default groups once per session. Up/Down, dancer, footer, mob and runner
  receive the same retained choice. A null footer/mob/runner disables that actor.
- DancerConfig sets, entrance/loop/exit strips and their motion/beat counters are
  supported alongside legacy dancer strips. Optional RunnerConfig/Runner.png
  uses bounded retained flights and shared CPU/GPU sprite commands.
- Branch measure art, LevelUp/LevelDown, hit Bomb, Norma_Base and Killzone art
  are connected to branch/judgement/gauge state. Modern result speech-bubble
  rows and killzone art retain their optional null guards.
- Selection/difficulty branch marks, colored level numbers/icons, explicit/movie
  badges, saved favorites, BOXCHARA and SearchD/SearchT folder flows are connected.
  Movie badges do not add a chart-video decoder.
- ModIcons share option mapping and configured offsets across song selection,
  gameplay and results. Config BGM and Error/Skip cues are connected. Selected
  character menu, clear and result voices precede skin sound fallbacks.
- `Combo_1P.png`, `Number_Combo.png` and best-score voice are loaded without an
  invented trigger: the inspected reference loads them but has no 1P play caller.
  `Notes_Arm.png` is excluded because its reference draw caller is multiplayer only.
- Automatic missed notes retain bad count/gauge damage without a judgement popup,
  as in the reference's `eJudgeResult != Miss` guard. A struck Bad still displays.
- Roll number cells derive from actual image width/10 and image height. SimpleStyle
  ships 945x112 art with an INI size of 95x113; the earlier rectangle check skipped
  every digit. Fractional cell boundaries now round independently without drift.
- Character composition follows the complete Mtaiko pass (base, lit Don/Ka pads,
  labels), in both CPU and Android command rendering. No lit-pad image can be
  inserted over the balloon character between those passes.

Evidence and exact build/device boundaries are recorded in
[the 2026-10-18 manifest](verification/opentaiko-skin-files-20261018.json).
Original executable pixel identity, microphone touch-to-audio latency, arbitrary
third-party Lua modules and excluded stages are not established by these checks.

### Normal-play hardcode audit, 2026-10-16

- Android's independent 560-logical-pixel lane crop was not an OpenTaiko rule.
  The lane now retains the complete authored viewport; GoGoSplash remains after
  Mtaiko and before score/combo instead of moving to a final overlay.
- `opentaiko_game_defaults.ini` centralizes 212 numeric defaults copied from
  the reference CSkin declarations, including regular select/loading/result
  geometry and the ScrollField parser aliases. Skin includes override these
  values. Sparse 720p skins no longer inherit unrelated 1080p loader constants.
- Character directory and parameter resolution are common to gameplay,
  balloon/kusudama, menu and result loaders. Legacy `5_Game/1_Chara` and global
  SkinConfig values precede copied adapter data; current local character data
  retains its CharaConfig contract. Legacy layout is detected without requiring
  a TjaPocket format tag.
- Normal art is optional independently of GoGo, MAX and action art. Clearin,
  Soulin, Soulout, Clearout, 10combo and MAX combo transitions are implemented.
  Miss/MissDown loops, their entrances and Return use retained judgement-side
  consecutive-miss state, including six misses between display frames.
  Current MAX loops read their own motion/beat keys; GoGoStartClear/Max read
  the official beat names, retaining the previous underscore aliases.
- Loading plate/title/subtitle reference points and plate Screen mode are
  implemented even when the bundled skin does not supply a plate. Generated
  optional-art checks cover odd-sized plate anchors, Screen mode and null art.
- Rainbow loading no longer truncates an animation to Android's 128-frame
  texture cache. Frame 128+ requests the complete CPU path instead of aliasing
  the following texture slot; the CPU retains the complete frame sequence.
- No yellow aura was invented. Both inspected character implementations leave
  a yellow PuchiChara filter as a TODO; they do not implement the requested
  continuous yellow main-character effect.

This audit is not a full-compatibility claim. Normal-play blockers still include
PuchiChara/global character selection, runner and branch actors, arbitrary
background preset selection, chart movies, SimpleMode, exact translucent Lua
blend/text behavior, remaining sound-bank/voice paths and aligned original
executable/device acceptance. Missing sample images do not waive these items.

Evidence for this pass: [Android device manifest](verification/Android device-splash-skin-compat-manifest-20261016.json).
The final APK was installed and its hash checked on Android device. 432 Rust/Kotlin
checks passed; the 48-note autoplay recording reaches results, preserves save
bytes and restores preferences. Captured GoGoSplash continues below the old
560-pixel boundary. The measured audio-head/wall-clock ratio was 0.99837 with
zero AudioTrack underruns; this does not measure physical input/audio latency.

Normal APK builds bundle Pocket Simple, the shared Japanese fallback font and
nameplate resources. `-PbundledSkinSet=all` includes the complete local reference
skin catalog for compatibility QA. Source assets remain in place. Already
installed managed skins retain their IDs and remain selectable after switching
to the small APK; imported skins retain their path IDs. The selected profile is
also an APK packaging input so a profile switch recreates the archive rather
than retaining unused regions from a previous large APK.

Pocket Simple's authored layout and artwork are generated by
`scripts/generate-pocket-simple.py`, without importing a reference INI. Core
geometry shares the generator's canvas, note-cell and judge-center definitions.
`scripts/verify-pocket-simple-assets.py` checks atlas boundaries, reference
geometry, actor/badge separation and reproducible output.

Optional skin extensions retain reference behavior when absent:
`Text_ForeColor`, `Text_BackColor`, `Text_OutlineScale`, `Text_MaxWidth`,
`SongSelect_Info_Foreground`, `SongSelect_Difficulty_Table_Show`,
`Game_Score_Add_Plus` and `Game_Judge_Overlap`. The bounds keys
`Menu_Chara_Bounds`, `Game_Chara_Bounds` and `Result_Chara_Bounds` accept
`x,y,width,height`, fit selected external art proportionally and bottom-align it.
They do not change character animation cadence or judgement behavior.

`SongSelect_List_Rect=x,y,width,height` opts into a bounded list instead of the
carousel. `SongSelect_Bar_Count` controls its visible row count, with no repeated
entries or folder-colour tint. `SongSelect_List_Detail_Rect` locates the selected
entry's title and chart data. Optional `List_Background.png` and four-cell
`List_Icons.png` live in `Graphics/3_SongSelect`; the existing song panel is drawn
only for songs. All five difficulty cards remain independent in this layout.
Pocket Simple supplies these assets from its generator. Other skins retain the
carousel when the list rectangle is absent.

Bundled revisions use the existing asset manifest and transactional installer.
The manifest includes editable INIs and skin metadata so a pristine revision
can be distinguished from user edits on its next update.
Edited or unrecognized installed revisions are first copied and verified as a
selectable `System/<skin>_saved_N` skin. Current revisions stay editable until a
new bundled revision arrives. Saved revisions retain their unmanaged files;
the new bundled directory starts from the verified distribution so obsolete
artwork cannot override it or repeatedly trigger backups. Extraction/rollback directories are excluded from
skin discovery, and incomplete updates leave the previous installation intact.

Android device verification (2026-10-16): selection now draws its retained raster
directly into the hardware window. Nijiiro selection committed about 119.6
frames/s; the preceding texture/software producer measured about 59.6 callbacks/s
in the same chart fixture. Lua backdrop positions are sampled without inferred
velocities, so tile wraps do not extrapolate whole layers offscreen.
See [selection evidence](verification/Android device-select-flicker-manifest-20261016.json).

The same device verification covers 240-frame audio writes with a two-burst
queue, continued result BGM/effects, legacy result-character art at its source
0.8 scale and 16ms cadence, embedded yellow gauge segments, regular gameplay
soul fire, and the complete stage fade into the result. Entrance clocks wait
for presentation instead of being consumed by loading/prewarming. The final
recording's audio head advanced 63.265 seconds in 63.328 wall seconds, with two
sink underruns (the previous run had zero); microphone latency and complete
pixel alignment with the original executable remain unmeasured.
See [stage/result evidence](verification/Android device-stage-result-manifest-20261016.json).

| Area | Status | Rust evidence / boundary |
|---|---|---|
| `SkinConfig.ini` key/value parsing | 対応 | `rust/tja-skin/src/config.rs` |
| Recursive `#include` | 対応 | bounded to depth 8; included files are resolved below the skin directory |
| Shift-JIS/UTF-8/BOM input | 対応 | shared `tja_core::decode` path |
| `Resolution` and logical coordinates | 対応 | `SkinConfig::resolution` (missing key defaults to 1280×720); aspect-fit or stretch presentation setting |
| Configured `FontName` / localized `FontName{language}` and `BoxFontName` glyph fonts | 対応 | `SkinFonts` resolves configured skin-relative font files; `TjaPocketConfig.ini` can override `font_locale`, `font_main`, and `font_box`; paths escaping the skin root are rejected |
| PNG texture metadata and source rectangles | 対応 | `Texture`, `rect4`, `blit_*` |
| Song-select background, genre bars, song information | 部分対応 | `SelectSkin` and `SelectSession` draw the background and carousel. Base/min/max BPM metadata and sprite positions are covered by the dedicated BPM row below. Optional explicit/movie badges and exact maker/BPM text metrics need further parity work. |
| Regular song preview audio | 部分対応 | The 270ms wait is gated by list scrolling, independently of ctBarOpen, as in CActSelectPresound. SelectSession retains one immutable shared chart/audio selection; repeated native PCM callbacks clone its Arc instead of path strings. A real WAV/decode/DEMOSTART/SONGVOL test measures zero allocations across 2000 warmed 5ms selection-observation/PCM blocks while checking stereo samples and repeated demo-region loops. Cache invalidation and immediate old-preview stop remain tested. Loudness normalization, exact BGM fades and Android focus/transition/output behavior remain separate parity work. See `docs/verification/menu-preview-manifest-20261015.json`. |
| Song-select score-rank board and high-score course | 対応 | Seven rank counters exclude unranked scores; legacy Oni/Ura artwork uses its combined counters. The table preserves authored dimensions and scale. Individual difficulty cursors read that course's record, including zero for an unplayed course. Latest APK installed on SCV46: 62 host tests passed, all seven rank digits matched independent skin-image templates across six select/difficulty screens (42 checks), and install/navigation preserved save bytes. Evidence: `docs/verification/select-rank-latest-manifest-20261015.json`; original-binary pixel identity remains unverified. |
| Song-select BPM numbers | 対応 | Base/min/max values follow CSong管理's default difficulty scan (Easy or the first available course), including all branches and final BPM commands without following notes. Values truncate toward zero, survive incremental library reuse and use CActSelectSongInfo's units origin with both X/Y intervals. The range is computed while indexing, without chart reads during rendering. Actual number-sheet pixel checks, 409 host tests and all three Android ABI builds are recorded in `docs/verification/select-bpm-manifest-20261015.json`. Skins without Bpm_Number.png keep the source null guard; optional BPM text and explicit/movie badges remain separate work. This build has not been installed on a device. |
| Difficulty cards and selection frame | 対応 | `DifficultySkin` |
| Regular Gen4 rank ceiling and saved-rank migration | 部分対応 | One `ShinuchiScoreParameters` calculation budgets all common plus master-branch notes, integer-timestamp balloon hits and roll durations. Its chart-dependent ceiling reaches engine results, result badges, medal calculation and save records. The first six thresholds stay fixed; the seventh is at least one million. Indexed course metadata reconciles unverified legacy ranks without changing score, clear, medals, play count or timestamp; unavailable charts stay unverified and verified historical ranks survive chart revisions. Save format appends an optional ceiling column; old columns and 20-long result readers remain compatible, with an optional 21st JNI value for recording. `docs/verification/rank-ceiling-manifest-20261016.json` records host/image/pipeline tests and Android builds. The in-game rank-popup actor is covered by the row below; aligned source/device scoring and non-unit playback-rate acceptance remain incomplete. |
| Regular gameplay rank arrival popup | 部分対応 | Seven fixed-size, audio-clocked trigger slots feed one CPU/Android sprite visitor. Fade/translation 0..255ms, sine expansion through 435ms, hold, exit 2745..3000ms, integer movement offsets and source row sizing match CActImplScoreRank. Thresholds crossed between display frames persist and each tier triggers once. Popup draws after other HUD actors and before the loading curtain; the separate CPU lane omits its hardware-overlay copy. Optional sheet absent in Pocket Simple remains absent. Evidence: `docs/verification/rank-popup-manifest-20261016.json` (host phases, actual Nijiiro pixels, all three command routes, allocation checks and Android builds). Original/display trigger phase, Android plane overlap and device pixel/pacing acceptance remain unverified. Per-row scale is independent rather than inheriting another source counter's mutable texture scale. |
| Queued judgement text and special-note rows | 部分対応 | A reusable input-side queue reserves one slot per parsed note before play, preserves overlapping 410ms judgements and retires expired entries without dropping newer rows. Render snapshots reserve only their active window. Shared CPU/full-sprite visitor uses integer counter steps, byte opacity, cubic movement and current JPOS displacement; Perfect/Good/Bad/ADLIB/Mine map to rows 0..4. Mine hits now reach the normal event/sound/render route without increasing ordinary Bad counters. Four-row legacy sheets omit only unavailable mine art. `docs/verification/judge-queue-manifest-20261016.json` records queue, special-note, JPOS, actual-image/wire, allocation and Android build checks. SimpleMode suppression and original/device aligned pixel/trigger/pacing acceptance remain incomplete. |
| Play-option panel, values, navigation and open/close counters | 対応 | `PlayOptionSkin` / `PlayOptions` render the skin textures in Rust. Current `CActPlayOption.cs` supplies the 12-row layout; the locally retained v0.5.2.1 actor supplies Nijiiro's 8-row layout. Android dialogs and standalone option buttons are not used. |
| Play-option effects on gameplay | 部分対応 | Scroll speed, Doron/Stealth, mirror/random, timing/justice, auto play, song speed and fun modifiers reach the Rust session. Konga and the source training-mode actor remain unimplemented; selectable game-type/mode values do not yet change gameplay. Hit-sound/voice rows show the source's unavailable value when there is no selectable bank. |
| Ex↔Extra transition `Script.lua` | 対応 | `CActSelectExExtraTransAnime.cs` uses `SongSelect_Difficulty_Bar_ExExtra_AnimeDuration` and `AnimeBG.Update`; Rust uses the skin's two configured durations (SimpleStyle: 150 ms each) and monotonic elapsed delta, not rendered-frame count |
| Regular song-loading scene | 部分対応 | Background/character images keep authored dimensions at the raster scale. Plate/title/subtitle reference points and optional plate Screen mode are connected; text uses shared horizontal fitting with its configured anchor. Generated-art checks cover odd-size anchors and null guards. Exact Skia padded-text metrics, rich text, translucent Screen composition and Android cancellation/load timing remain open. |
| Regular start curtain (`CActFIFOStart`) | 部分対応 | Shared CPU/Android command visitors retain integer counter time, truncate positions before device scale and quantize opacity to source bytes. Missing `Bg.png` follows the source null guard. Runtime paths no longer allocate an intermediate Vec per frame; a counting allocator measures zero command-generation allocations over 1001 closing plus 1001 opening frames after skin loading. Fractional UV/float-operation exactness and aligned Android frame/pacing evidence remain open. See `docs/verification/loading-parity-manifest-20261015.json`. |
| Lua graph API (`AddGraph`, `DrawGraph`, `DrawRectGraph`, center variants, `SetBlendMode`) | 部分対応 | Commands are resolved relative to the script directory. CPU modes include Normal/Add/Multi/Sub/Screen, but translucent-source Multi/Screen equations and composition through retained transparent layers are not fully equivalent to the reference shader plus GL blend factors. Android supports the listed PorterDuff modes with CPU fallback for Sub; exact device blend parity remains open. |
| Lua transform API (`SetOpacity`, `SetScale`, `SetRotation`, `SetColor`) | 部分対応 | CPU/GPU metadata share integer byte opacity, scaled whole-image/rectangle anchors, integer/float half-size distinction and draw-point truncation. Lua rotation now converts upward-positive GL angles into downward-positive screen angles; coloured-corner tests cover both directions and CPU/GPU command equality. Android applies local horizontal flip before rotation. Signed X/Y scales preserve the source quad centre with positive-size geometry, local X flip and a 180-degree turn for negative Y; 48 independent signed-matrix/anchor cases, visible background replay and Kusudama metadata checks cover both CPU and sprite commands. Background flags retain blend bits 0..2 and add flip bit 3; foreground encoding stays unchanged. Extrapolation resets when size/rotation/flip changes. Exact fractional UV behavior and Android pixel/frame-pacing parity remain open. State-only calls validate without decoding pixels; width/height use cached PNG-header geometry. |
| Result rotating petals | 部分対応 | Source radians are converted to screen degrees instead of treating the divisor as turns; the unscaled integer-half anchor used by `t2D中心基準描画` is preserved at 0.6 scale. Host checks cover both spin directions and odd/even texture sizes. Android/original-binary aligned visual and pacing checks remain pending. See `docs/verification/texture-transform-manifest-20261015.json`. |
| Lua text API (`DrawText`, `DrawNum`) | 部分対応 | commands render through the bundled bitmap console font; OpenTaiko's screen-specific text-console font metrics and return coordinates remain separate pixel-parity work |
| Lua context globals (`playerCount`, `p1IsBlue`, `isClear`, `gauge`, `bpm`, `deltaTime`) | 対応 | zero-based player arrays and table-shaped `bpm`/`gauge` match `BGScriptAPI.lua`; Mob and background scripts are covered by focused tests |
| Lua lifecycle (`init`, `playAnime`, `update`, `draw`) | 対応 | difficulty transition, gameplay Normal Up/Down backgrounds and SimpleStyle result scripts run through the lifecycle |
| Lua security | 対応 | no `io`, `os`, `package`, `debug`; `dofile`/`loadfile`/`load`/`require` removed; both legacy path separators are normalized, absolute/root-relative and parent traversal paths rejected before resolution; instruction budget enforced |
| Gameplay lane, notes, judge, combo, gauge, taiko and nameplate assets | 対応 | `GameSkin` and `tja-app::session` |
| Regular chart branching | 部分対応 | `#BRANCHSTART` has separate decision/start times following CTja's previous real bar line and roll-end delay; OFFSET and playback speed transform both clocks. Undecided sections preview the current route; decisions retain already judged notes and select N/E/M once, including SECTION and LEVELHOLD. Optional `12_Lane/Base_{Normal,Expert,Master}.png` and `Text_*.png` use one CPU/Android sprite visitor, with AC15 lane fade and text slide below notes. Pocket Simple generates six original assets. All four courses of the unmodified Mada Saitama 2000 chart exercise normal/master paths; a synthetic accuracy fixture covers expert. Device evidence: `docs/verification/mada-saitama-branch-20261018.json`. AC7-style configurable transitions and Mtaiko level-up/down arrow actors are not covered by this implementation. |
| Dedicated Mine/Swap/Kusudama note textures | 対応 | `Mine.png`, `Swap.png`, and `Kusu.png` are selected by `NoteType`; bundled-asset pixel regression covers each sprite row |
| Adlib note texture and visibility | 部分対応 | `Adlib.png` renders at 50/255 opacity when `[TjaPocket] show_adlib=true`; default false matches `DBPuchichara.ShowAdlib=false`, but puchichara selection/effect state is not implemented |
| Dedicated Mine/Swap/Kusudama note textures | 対応 | `Mine.png`, `Swap.png`, and `Kusu.png` are selected by `NoteType`; bundled-asset pixel regression covers each source row |
| Adlib note texture and visibility | 部分対応 | `Adlib.png` uses OpenTaiko's 50/255 opacity when `[TjaPocket] show_adlib=true`; default false matches `DBPuchichara.ShowAdlib=false`, but puchichara selection/effect state is not implemented |
| Gameplay draw order | 対応 | `tja_render::GAMEPLAY_DRAW_ORDER` is the shared order table |
| Combo display threshold | 対応 | Default 10 matches `MinComboDrums`. `[TjaPocket] min_displayed_combo=1..99999` in the existing layout overlay overrides it; `[System] MinComboDrums` is also accepted. Invalid values keep the default. CPU and hardware sprite paths share the gate without changing judgement, branching or maximum combo. |
| Ending sequence image reuse | 部分対応 | The active Lua script lazily loads images and retains at most 8 recent textures with a 16 MiB decoded-pixel budget; textures required by the current frame may exceed that budget. The cache is released on result handoff. Host tests cover loop reuse, unchanged pixels and inactive-image eviction; Android frame pacing remains unverified. |
| Balloon / Fuse / Kusudama counters | 部分対応 | The scene retains the note type. Fuse uses `11_Balloon/Fuseroll/Fuse.png` and `Number_Fuse.png`; Kusudama uses `11_Balloon/Kusudama/Kusudama_Number.png`, its own number anchor and the source's fixed-height digit layout. Balloon/Fuse frames and numbers follow JPOS; only Balloon uses Breaking images. CPU/sprite equality and non-truncated Android slots 624..626 are host-tested. Missing dedicated images follow the reference's null guards; optional Kusudama Lua is described below. |
| Kusudama background Lua | 部分対応 | `kusuIn/kusuBroke/kusuMiss` follow immutable note/result cues, including skipped heads and late results. Relevant charts register PNG headers during stage loading; Android uploads them through the existing bounded catalog before play. CPU and GPU share source crops, transform/state resolution; foreground Lua slots 1139..1266 keep character -> Lua -> remaining-count order in both full-sprite and separate-overlay modes. GPU command generation does not decode PNG pixels. Unsupported commands/catalog overflow or failed Android bitmap/crop validation request the complete CPU pass; that fallback can still incur cold decode and cannot exactly composite Add over a later opaque backdrop. Device blend/pacing parity remains unverified. See `docs/verification/kusudama-gpu-manifest-20261015.json`. |
| Kusudama character | 部分対応 | Skin-local idle/breaking/broke/miss images, 0.4ms integer entry counter, phase durations, double-speed miss frames, and non-JPOS entry/exit motion are connected. Kusudama no longer uses ordinary balloon characters, rainbow, flying notes or fireworks. Android phase slots 627..1138 preserve u16 IDs; strips beyond the Android 128-frame phase cache request CPU fallback. Global character-directory selection and PuchiChara companion motion remain open. See `docs/verification/kusudama-character-manifest-20261015.json`. |
| Gameplay animation elapsed time | 対応 | The common background/Mob/dancer/character delta preserves elapsed time after a stall, matching `CFPS.DeltaTime`; it no longer discards time beyond 100ms. Backward/non-finite snapshots do not rewind or poison its epoch. This is a host-tested timing contract, not proof of device frame pacing. |
| Gameplay GOGO entry effects | 部分対応 | Optional Fire.png and GoGoSplash.png now use shared CPU/sprite commands: 18-step fire entrance, independent 7-frame/50ms loop, configured splash cells/timer, integer bottom-center anchor, rotations and terminal suppression. The engine retains the latest selected-branch start after GOGO ends, including ranges skipped between display frames. Fire stays between judge frame and chips; splash follows Mtaiko and precedes score within the CPU lane and full sprite stream. Separate raster mode retains both in its lane instead of forcing the slower full Canvas note path. Actual Nijiiro cell/pixel checks, allocation checks and build evidence: `docs/verification/gogo-effects-manifest-20261015.json`. Android's separate immediate Mtaiko flash plane, original activation-clock alignment, SimpleMode setting and device pacing still need acceptance. Pocket Simple supplies independent fire/splash sheets through the same visitors. |
| Gameplay live tempo | 部分対応 | Explicit `#BPMCHANGE`/legacy `#BPM` events retain their cursor time, OFFSET and branch-segment scope even without following notes. RenderSnapshot queries the latest active event instead of base song metadata; Lua/background/character contexts receive the live value. Parsing sorts events once; runtime uses binary search and skips inactive branch events without allocating or scanning notes. Playback options retain the current effective-BPM policy and transform event time/rate together; exact raw-Lua versus effective-animation BPM behavior at non-unit playback rates remains separate parity work. Host checks cover empty delays, embedded changes, same-time precedence, course reset, selected branch history and actual Lua CPU/GPU context. |
| Lane hit flashes and frame order | 部分対応 | Regular Taiko red/blue/hit images run on independent 0..100 counters with source integer-byte opacity and one terminal frame. Main/GOGO -> flashes -> frame/seam repair -> chips is shared by CPU and both Android sprite modes; slots 1267..1273 are kept below notes. Pocket Simple adds three original low-alpha strips. Original Nijiiro/SimpleStyle frame-edge and seam pixels are host-checked; Android blending/pacing, Konga sheets, branch transition visuals and GoGoSplash remain unverified or incomplete. See `docs/verification/lane-flash-manifest-20261015.json`. |
| Gameplay input edges and stage guard | 部分対応 | DFJK follows OpenTaiko press edges: Android auto-repeat produces no additional drum hits, and held keys do not dismiss results. Touch/keyboard share one submission guard during pause, loading, stopped playback and result display. Host mapping/state checks pass; physical input latency and peripheral support remain incomplete. |
| OpenTaiko SimpleMode | 未対応 | This affects many gameplay actors and Lua globals in the reference. Pocket Simple uses its own small/static assets; selecting that skin does not enable the reference's SimpleMode setting. |
| Gameplay background animation | 部分対応 | Normal Up/Down scripts under `5_Background/Normal/{Up,Down}/0` are primed from their actual DrawGraph assets and run on the audio clock; dynamic hardware Canvas slots support opacity/scale/tint/rotation and Normal/Add/Multi/Screen blends. `Sub`, Lua text, unsupported commands, and asset-budget overflow retain the CPU renderer. Arbitrary background preset selection and non-Normal branches remain open. |
| Result background, gauge, score, judge counts, combo, rolls | 対応 | `ResultSkin`, Rust result path, and bundled SimpleStyle `6_Result/Script.lua` |
| Dan/Tower-specific skin panels | 部分対応 | Dan certificate background, timed curtains, live exam rows, per-medley-segment counters and result panels are connected; Tower gameplay/result layers are connected, while full OpenTaiko timing and pixel parity remain incomplete |
| Online Lounge, CDN downloads, and online multiplayer | 未対応 | no Kotlin/Rust stage or service contract exists in this app; the OpenTaiko source depends on configured CDN metadata and online APIs |
| 2P/3P/4P/5P skin layout | 未対応 | out of the current single-player slice; the old Kotlin runtime was removed and Rust render path is single-player |
| Video/movie and platform-specific effects | 未対応 | the Rust gameplay renderer has no chart-video decode/presentation path |
| Skin sound metadata and playback | 部分対応 | Song-select/Dan/Tower select BGM, select cues and preview, chart WAVE (`SONGVOL`), gameplay SE (`SEVOL`), Taiko/global Don/Ka/Adlib/Clap, Balloon/Kusudama/Bomb, ending cues, and normal/Dan/Tower result BGM are connected. Lead-in now delays chart WAVE only: drum/SE voices continue immediately on the output PCM clock; the 32-voice limit drops before insertion to avoid a 33rd-entry allocation. Host PCM/capacity regression checks pass; physical latency remains unverified. Hit-sound bank selection, character/AI voices, online-stage audio, and detailed result-animation cue timing remain incomplete. |

## Acceptance rule

### Android device transition corrections (2026-10-16)

The difficulty closing curtain now sends the existing FIFO visitor's six texture
commands through JNI into hardware Canvas instead of compositing a full bitmap
on every display callback. Missing or undecodable textures retain the CPU path.
At the result boundary, the last ending frame stays presented until the result
cover and first committed result frame are ready; an empty native boundary
snapshot cannot replace it. GOGO lane entry uses the reference's literal
54/40/26/13 offsets independent of artwork height, and the character entry starts
at frame zero without consuming the preceding normal frame's elapsed time.

`docs/verification/Android device-transition-bugs-manifest-20261016.json` records 435
passing checks, three packaged native ABIs, the installed Android device APK, actual
autoplay video and restored preferences/unchanged score bytes. The recorded
result boundary reached black and all 100 subsequent visible 60 Hz samples
matched the result template more closely than the gameplay template. Difficulty
callbacks usually measured about 119.7 Hz, with one decision-time window around
92.8 Hz; this does not establish perfect frame pacing. The recording is capped
at 60 fps and is not a Windows/Android aligned pixel comparison.

`対応` means the Rust path is covered by code and a focused test. It does not
mean pixel identity against a Windows OpenTaiko screenshot. That comparison
remains a separate gate and must use the same skin, chart, resolution and
reference commit. `部分対応` and `未対応` entries remain release blockers for a
claim of full OpenTaiko skin compatibility.


### External content and result return (2026-10-16)

The active Android content root is `getExternalFilesDir(null)` (internal app files
only when external storage is unusable). It follows the reference executable:

- `System/<skin>/SkinConfig.ini`: discovered skin packages. Bundled skins are
  seeded once; later APK updates preserve edits. Previously installed internal
  skins are copied and hash checked into System when selected, retaining the
  original as a recovery copy.
- `Songs`: the chart scanner and folder importer use this root. Existing
  `imports` is moved intact to `Songs/imports`.
- `Global/Characters`, `Global/PuchiChara`, `Global/HitSounds`: independent
  settings choices shared across skins. `.tjapocket-content.ini` stores names,
  which are resolved only among canonical children of the appropriate folder.

Character configuration, menu/game/result frames and balloon/kusudama assets
resolve through the same selected character (Global or an explicit skin-local choice). Missing dedicated menu or
result strips use the Normal/10combo substitutes from CMenuCharacter and
CResultCharacter; unavailable states remain independent. An explicit None folder
stays empty. Legacy skin-local actors remain the fallback outside this layout.
PuchiChara uses the source sheet, configured size, beat interval, scale and sine
motion across normal selection, difficulty, gameplay and result screens. The
source's unimplemented yellow filter remains unimplemented here as well.
During a balloon character action, PuchiChara is emitted after the balloon HUD
in both the CPU composition and Android sprite stream (texture slot 158).
Optional `Game_Balloon_Number_Centered=1` treats regular roll/balloon number X
as the center of the digit run; absent/zero retains OpenTaiko's original anchor.
Fuse and Kusudama keep their dedicated source geometry.

`Game_End_Hold_MS` and `Game_End_Fade_MS` optionally shorten the ending hold
and full-stage fade. The session handoff and CPU/GPU fade share these timings;
omitting them retains 6600ms + 3000ms. Pocket Simple uses 1800ms + 350ms.
`SongSelect_Difficulty_Transition_Speed` scales the Android difficulty scene
clock, input gates and closing curtain together (default 1; Pocket Simple 3).
`SongLoading_Transition=fade` opts into a stationary full-screen background fade
through the shared CPU/Android FIFO visitors. Omitted values retain OpenTaiko's
two-panel transition. Pocket Simple uses the stationary fade.
Current character balloon animations use OpenTaiko's 200ms whole-animation
duration; legacy characters retain their configured per-image timer.

Result confirmation and Back share the return path. The outgoing result and
incoming selection use CActFIFOBlack's 0..100 counter with 5ms steps (500ms each),
integer opacity, and optional `Graphics/Tile_Black.png`. The outgoing black
frame commits before finishing; selection reveals after a fresh generation
commits. Deferred reveal tickets are invalidated on pause/cover replacement,
so a missing or late callback cannot leave the retained cover stuck.

Evidence: `docs/verification/Android device-content-and-result-return-20261016.json`.
This proves copied-data loading and the exercised transitions, not complete
pixel parity or all character effect/metadata features of OpenTaiko.


### Settings, skin-local characters and nameplate type (2026-10-16)

The settings hub no longer contains song filtering/search or selected-song detail
cards. The underlying song-select preferences remain available to the selection
stage. Skin, character, PuchiChara and hit-sound choices share one row and picker;
auto-play, touch-drum opacity/visibility, aspect ratio and folder import remain.
The native stage host's black background is overridden only for this settings
surface, after installation into the host.

Characters can explicitly select the active skin's original
`Graphics/5_Game/1_Chara` or numbered `Graphics/11_Characters/<number>` directories,
as well as Global characters. `.tjapocket-content.ini` stores these choices as
`Characters=@skin/<relative directory>`. Only known layouts inside the canonical
skin directory are accepted. Invalid/missing choices fall back to the existing
Global/default resolver. This common resolver feeds menu, gameplay, balloon and
result loading; legacy actors retain SkinConfig timing and dedicated result art,
while current actors use their own CharaConfig and optional animation strips.

Nameplate type follows `CLuaScript.LoadFontRenderer`, `HPrivateFastFont`,
`CSkiaSharpTextRenderer` and `TitleTextureKey`: use the main skin font, regular
style, point size multiplied by 1.3 and round black outline with edge ratio 30
for white name/dan text. Plain title text stays black. Text is vertically centered
by the font body and fitted horizontally using the reference module's width
limits; its height is retained. Existing main-font locale/file/default resolution
is shared by stages. This does not implement arbitrary custom NamePlate Lua.

Evidence: `docs/verification/Android device-settings-redesign-20261016.json` and linked
Android device UI, screenshot, runtime, APK-hash and regression-test records.


### Persistent settings and cross-skin actors (2026-10-16 follow-up)

Content pickers dismiss only their dialog, keeping settings and focus available.
Their values refresh in place. Every installed external System skin contributes
character/PuchiChara choices labelled with the skin display name; compatibility
copies of the legacy default character are hidden. Qualified selections use
`@content/System/<skin>/<supported asset path>`, retaining the original owner
when another skin is active. Older `@skin/` character settings remain readable.
Canonical path and supported-layout checks constrain resolution to real System
skins. Legacy menu/result actors and SkinConfig come from the selected actor's
owner, while stage layout remains that of the active skin.

Changing to a different skin selects its first included character and PuchiChara
once, where present. Reselecting the same skin preserves later personal choices.
Global actors remain independently selectable. The play-options sound row cycles
real Global/HitSounds entries, persists the selected bank and loads it for the
next performance using the same bank order as the option labels.

PuchiChara's CSoundTimer CCounter constructor multiplies the sine tick interval
by 1000; the previous port omitted this and moved roughly 1000 times too fast.
The corrected 120 BPM default sine period is 2000 ms. Source rectangles in Lua
DrawRectGraph repeat texture coordinates beyond PNG bounds, matching CTexture;
clipping them to the source image previously removed most of Open-World
Memories' upper background. Bounded repeat commands serve CPU and hardware
paths; solid small textures use one equivalent stretched sample. Repeated draw
budgets are bounded for user-provided scripts.

Nameplate AnchorCenter also includes Skia's trailing 25px of vertical texture
padding. Width fitting includes 50px of horizontal texture padding. The previous
port centered only the font body and therefore placed names too low. The fix
preserves the configured typeface and offsets and applies those source texture
metrics.

Evidence: `docs/verification/Android device-settings-followup-20261016.json`.
