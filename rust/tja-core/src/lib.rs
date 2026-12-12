//! tja-core: TJA parser, chart model and deterministic game simulation.
//!
//! Platform-free by contract: no filesystem, clock, GPU or
//! audio API access. Ports follow OpenTaiko (reference commit `56904e4`,
//! 0.6.0.111) with the Kotlin implementation under `app/` as a cross-check.

pub mod dan_builder;
pub mod engine;
pub mod lyrics;
pub mod model;
pub mod parser;
pub mod replay;
pub mod senotes;

pub use engine::{
    clear_gauge_threshold, hard_gauge_miss_damage, judge_windows, real_ms_to_chart_ms,
    round_gauge_delta, two_player_partner, ActiveRoll, CharaCue, CharaCueEvent, DanSound,
    GameEngine, GameSettings, JudgeEvent, NoteState, ScoringRules, ShinuchiScoreParameters,
};
pub use lyrics::parse_lyric_file;
pub use model::{
    evaluate_dan_exam, parse_side, score_rank, score_rank_thresholds, score_rank_with_ceiling,
    update_dan_reach, BoomRule, BranchPoint, CourseId, DanCounters, DanExam, DanExamLive,
    DanExamResult, DanExamStatus, DanExamType, DanReachStatus, DanSong, DanSongResult,
    DanTickColor, GaugeIncreaseMode, GaugeType, JPosScroll, Judge, NoteType, PlayResultTja,
    RegularResultFacts, ScrollMode, Side, TjaBar, TjaCourse, TjaLyric, TjaNote, TjaRange,
    TjaScrollPoint, TjaSection, TjaSong, TjaTempo, RANK_THRESHOLDS,
};
pub use parser::{decode, lyric_file_references, parse, parse_with, ParseError, ParseOptions};

/// Shared folder registration policy; absence preserves desktop and legacy scans.
pub fn content_folder_enabled(policy: Option<&str>, name: &str) -> bool {
    let Some(policy) = policy else {
        return true;
    };
    if name.starts_with("_tjapocket_source_") {
        policy
            .lines()
            .filter_map(|line| line.strip_prefix('+'))
            .any(|prefix| !prefix.is_empty() && name.starts_with(prefix))
    } else {
        policy.lines().any(|line| line == "default=1")
    }
}
pub use replay::{ChartFingerprint, Replay, ReplayError, ReplayEvent};
