# OpenTaiko source-verified parser overrides

These files override the sibling Kotlin implementation goldens only where current, pinned OpenTaiko source proves the Kotlin result is incompatible. They are parser-output regressions, not captured OpenTaiko runtime dumps; the corresponding semantic assertion and source provenance are documented in `docs/OPEN_TAIKO_TJA_COMPATIBILITY.md`.

`basic_notes.tja.golden` excludes `K`/`W` as Adlib notes and preserves their subdivisions as blank roll terminators, following `NotesManager.GetNoteType` and `CTja.cs` at OpenTaiko commit `56904e4000762a881034979562b8ebf58055acad`. The original Kotlin golden remains unchanged for audit.
