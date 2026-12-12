# OpenTaiko source-verified engine overrides

These expected traces override the historical Kotlin engine trace only where the pinned OpenTaiko implementation proves a semantic difference. They are deterministic Rust regression outputs checked against a source-audited contract, not OpenTaiko runtime captures.

`basic_notes.tja.golden` covers the two `G` notes in `fixtures/engine/basic_notes.tja`. OpenTaiko maps `G` to `Kadon` (`OpenTaiko/source/OpenTaiko/src/Stages/07.Game/Taiko/NotesManager.cs`, `CharToNoteType`), treats Taiko Kadon as a swap note (`IsPurpleNoteTaiko` / `IsSwapNote`), waits for the opposite red/blue input inside `BigNotesWaitTime` (`CStage演奏ドラム画面.cs`, `JudgePadInput`), and does not award the first hit when a swap note times out (`Big notes waiting time out`). The fixture supplies a single input for each Kadon, so those notes remain unjudged at first and later miss; the Kotlin golden's single-hit Good/Perfect outcomes do not match OpenTaiko.

`balloons.tja.golden`, `basic_notes.tja.golden` (blue inputs on the `D` fuse roll), `real_iosys_aki_2024.tja.golden`, `real_mada_saitama_2000.tja.golden`, and `real_taiko_drum_monster.tja.golden` cover blue-drum inputs against balloon-family notes. OpenTaiko admits generic balloons (Balloon, BalloonEx/Kusudama, BalloonFuze) on the red lane unconditionally (`NotesManager.IsAcceptRed`), while `IsAcceptBlue` admits them only for `EGameType.Konga`; blue inputs in Taiko mode are no-ops against them. The historical Kotlin golden credits blue hits on balloons, fuses, and kusudama (+300 per hit, pops included), which does not match OpenTaiko. In these fixtures every changed row reduces to the rejected blue balloon-family inputs: roll-hit counts drop by exactly the number of blue ticks, scores and pop timings rebalance around the later red-driven pops, and judgement, gauge, exam, and clear outcomes are unchanged.

Reference source is OpenTaiko 0.7.0.7 (`build/nijiiro-compat-removal/src-0.7.0.7`, the pinned reference for this repository). The file:line citations in the paragraphs above were taken from the earlier OpenTaiko 0.6.0.111 commit `56904e4000762a881034979562b8ebf58055acad` and are kept as history.

Overrides checked against 0.7.0.7:

- `basic_notes`: the `FuseRoll` (BalloonFuze) takes the balloon head window of 17 ms (`CStagePlayScreenCommon.cs:1147-1149`, `JudgeWindows.cs:7`, `NotesManager.cs:284-285`), so a tap 3.3 ms before its head at 3500 ms enters the roll. Each hit before the last scores 300 in legacy scoring (`CStagePlayScreenCommon.cs:1605-1611`).
- `scroll_commands`: a wrong-colour tap is not consumed (`CStagePlayDrumsScreen.cs:1135-1136`, Miss) and does not reset the combo (`:1115-1122`, the combo effect only with Tight). The combo resets at the note's expiry.
- `real_mada_saitama_2000`: RESULT `total_notes` is the route total, common notes included (`HGaugeMethods.cs:437-438`, `CTja.cs:3442-3451`). For the normal route that is 232 + 73 = 305.
- `real_iosys_aki_2024`: the 0.7.0.7 result is GOOD at 12668.292 ms (the earliest pending DON, `CStagePlayScreenCommon.cs:2322-2349`).

The matching engine regression tests are `kadon_pair_uses_opposite_sides_and_first_hit_timing`, `kadon_same_side_hit_does_not_complete_and_wait_timeout_allows_miss`, `kadon_pair_timeout_boundary_is_exclusive`, and `balloon_ignores_blue_hits_in_taiko_mode_like_open_taiko` in `tja-core/src/engine.rs`.
