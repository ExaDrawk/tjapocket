//! tja-core: TJA parser, chart model and deterministic game simulation.
//!
//! Platform-free by contract (PLAN #3): no filesystem, clock, GPU or
//! audio API access. Ports follow OpenTaiko (reference commit `56904e4`,
//! 0.6.0.111) with the Kotlin oracle under `app/` as a cross-check.

pub mod engine;
pub mod lyrics;
pub mod model;
pub mod parser;
pub mod replay;
pub mod senotes;

pub use engine::{
    clear_gauge_threshold, hard_gauge_miss_damage, judge_windows, round_gauge_delta,
    two_player_partner, ActiveRoll, GameEngine, GameSettings, ScoringRules, JudgeEvent, NoteState, ShinuchiScoreParameters,
};
pub use lyrics::parse_lyric_file;
pub use model::{
    evaluate_dan_exam, parse_side, score_rank, score_rank_with_ceiling, score_rank_thresholds, BoomRule, BranchPoint, CourseId, DanCounters,
    DanExam, DanExamResult, DanExamStatus, DanExamType, DanSong, DanSongResult, GaugeIncreaseMode,
    GaugeType, JPosScroll, Judge, NoteType, PlayResultTja, ScrollMode, Side, TjaBar, TjaCourse,
    TjaLyric, TjaNote, TjaRange, TjaScrollPoint, TjaSection, TjaSong, TjaTempo, RANK_THRESHOLDS,
};
pub use parser::{decode, lyric_file_references, parse, parse_with, ParseError, ParseOptions};

/// Shared folder registration policy; absence preserves desktop and legacy scans.
pub fn content_folder_enabled(policy: Option<&str>, name: &str) -> bool {
    let Some(policy) = policy else { return true; };
    if name.starts_with("_tjapocket_source_") {
        policy.lines().filter_map(|line| line.strip_prefix('+')).any(|prefix| !prefix.is_empty() && name.starts_with(prefix))
    } else {
        policy.lines().any(|line| line == "default=1")
    }
}
pub use replay::{ChartFingerprint, Replay, ReplayError, ReplayEvent};
