//! tja-core: TJA parser, chart model and deterministic game simulation.
//!
//! Platform-free by contract (PLAN #3): no filesystem, clock, GPU or
//! audio API access. Ports follow OpenTaiko (reference commit `56904e4`,
//! 0.6.0.111) with the Kotlin oracle under `app/` as a cross-check.

pub mod model;

pub use model::{
    evaluate_dan_exam, parse_side, BranchPoint, BoomRule, CourseId, DanCounters, DanExam,
    DanExamResult, DanExamStatus, DanExamType, DanSong, GaugeIncreaseMode, GaugeType, JPosScroll,
    Judge, NoteType, ScrollMode, Side, TjaBar, TjaCourse, TjaLyric, TjaNote, TjaRange,
    TjaScrollPoint, TjaSection, TjaSong,
};
