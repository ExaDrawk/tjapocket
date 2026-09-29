# OpenTaiko source-verified engine overrides

These expected traces override the historical Kotlin engine trace only where the pinned OpenTaiko implementation proves a semantic difference. They are deterministic Rust regression outputs checked against a source-audited contract, not OpenTaiko runtime captures.

`basic_notes.tja.golden` covers the two `G` notes in `fixtures/engine/basic_notes.tja`. OpenTaiko maps `G` to `Kadon` (`OpenTaiko/source/OpenTaiko/src/Stages/07.Game/Taiko/NotesManager.cs`, `CharToNoteType`), treats Taiko Kadon as a swap note (`IsPurpleNoteTaiko` / `IsSwapNote`), waits for the opposite red/blue input inside `BigNotesWaitTime` (`CStage演奏ドラム画面.cs`, `JudgePadInput`), and does not award the first hit when a swap note times out (`Big notes waiting time out`). The fixture supplies a single input for each Kadon, so those notes remain unjudged at first and later miss; the Kotlin golden's single-hit Good/Perfect outcomes do not match OpenTaiko.

Reference source is pinned at OpenTaiko commit `56904e4000762a881034979562b8ebf58055acad` (0.6.0.111). The matching engine regression tests are `kadon_pair_uses_opposite_sides_and_first_hit_timing`, `kadon_same_side_hit_does_not_complete_and_wait_timeout_allows_miss`, and `kadon_pair_timeout_boundary_is_exclusive` in `tja-core/src/engine.rs`.
