//! Chart model ported from TJA Pocket's Kotlin `TjaModel.kt`, whose semantics
//! follow OpenTaiko `CTja.cs` / `NotesManager.cs` (reference commit `56904e4`,
//! 0.6.0.111). Field names and defaults mirror the Kotlin originals so
//! differential fixtures can compare values 1:1.

/// Note kinds appearing in a TJA chart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoteType {
    Don,
    Kat,
    DonBig,
    KatBig,
    /// A/B in OpenTaiko: partner big notes. Single-player treats them as big notes.
    DonHand,
    KatHand,
    /// G in OpenTaiko: a normal-sized swap note, completed by opposite Don/Ka sides within the default 50 ms wait.
    Kadon,
    Roll,
    RollBig,
    /// I/H in OpenTaiko: alternate small/big roll forms.
    RollKat,
    RollClap,
    Balloon,
    Kusudama,
    /// D in OpenTaiko: fuse roll.
    FuseRoll,
    /// C in OpenTaiko: mine. Hit-detectable but not a judged note.
    Mine,
    Adlib,
}

impl NoteType {
    pub fn big(self) -> bool {
        matches!(
            self,
            NoteType::DonBig
                | NoteType::KatBig
                | NoteType::DonHand
                | NoteType::KatHand
                | NoteType::RollBig
                | NoteType::RollClap
        )
    }

    pub fn is_roll(self) -> bool {
        matches!(
            self,
            NoteType::Roll
                | NoteType::RollBig
                | NoteType::RollKat
                | NoteType::RollClap
                | NoteType::Balloon
                | NoteType::Kusudama
                | NoteType::FuseRoll
        )
    }

    pub fn is_balloon(self) -> bool {
        matches!(
            self,
            NoteType::Balloon | NoteType::Kusudama | NoteType::FuseRoll
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ScrollMode {
    #[default]
    Normal,
    Bm,
    Hb,
}

/// OpenTaiko's chart-level gauge selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GaugeType {
    #[default]
    Normal,
    Hard,
    Extreme,
}

/// OpenTaiko's mine/fuse-roll damage rule.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum BoomRule {
    #[default]
    Scale,
    Ratio,
    Fatal,
}

/// OpenTaiko's per-judgement gauge-delta rounding mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GaugeIncreaseMode {
    #[default]
    Normal,
    Floor,
    Round,
    Ceiling,
    NotFix,
}

/// OpenTaiko ESide: which player side a course belongs to in 2P play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Side {
    Normal,
    Ex,
    #[default]
    Both,
}

/// Parses the SIDE header value; `None` for unrecognized values (course keeps BOTH).
pub fn parse_side(raw: &str) -> Option<Side> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "normal" | "0" => Some(Side::Normal),
        "ex" | "extra" | "1" => Some(Side::Ex),
        "both" | "2" => Some(Side::Both),
        _ => None,
    }
}

/// TJA courses. 0..4 = Easy..Ura, 5 = Dan-i Dojo, 6 = Tower.
#[derive(Clone, Debug, PartialEq)]
pub struct CourseId {
    pub index: i32,
    pub label: String,
}

impl CourseId {
    pub fn is_dan(&self) -> bool {
        self.index == 5 && self.label.eq_ignore_ascii_case("Dan")
    }

    pub fn is_tower(&self) -> bool {
        self.index == 6
    }

    /// Japanese difficulty label; kept for skin/UI parity with the Kotlin oracle.
    pub fn display_name(&self) -> &str {
        match self.index {
            0 => "かんたん",
            1 => "ふつう",
            2 => "むずかしい",
            3 => "おに",
            4 => "おに(裏)",
            5 => {
                if self.is_dan() {
                    "段位"
                } else if self.label.is_empty() {
                    "EXTRA"
                } else {
                    &self.label
                }
            }
            6 => "タワー",
            _ => {
                if self.label.is_empty() {
                    "EXTRA"
                } else {
                    &self.label
                }
            }
        }
    }

    pub fn parse(raw: &str) -> CourseId {
        let v = raw.trim();
        if let Ok(idx) = v.parse::<i32>() {
            return if idx <= 4 {
                CourseId {
                    index: idx,
                    label: String::new(),
                }
            } else if idx == 5 {
                CourseId {
                    index: 5,
                    label: "Dan".to_string(),
                }
            } else {
                CourseId {
                    index: 6,
                    label: "Tower".to_string(),
                }
            };
        }
        let i = match v.to_ascii_lowercase().as_str() {
            "easy" => 0,
            "normal" => 1,
            "hard" => 2,
            "oni" => 3,
            "ura" | "edit" => 4,
            "dan" => 5,
            "tower" => 6,
            _ => 3,
        };
        match i {
            5 => CourseId {
                index: 5,
                label: "Dan".to_string(),
            },
            6 => CourseId {
                index: 6,
                label: "Tower".to_string(),
            },
            _ => CourseId {
                index: i,
                label: String::new(),
            },
        }
    }
}

impl Default for CourseId {
    fn default() -> Self {
        CourseId {
            index: 3,
            label: String::new(),
        }
    }
}

/// OpenTaiko Dan_C exam kinds (CTja.cs tDanExamLoad).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DanExamType {
    Gauge,
    Score,
    Accuracy,
    PercentPerfect,
    Roll,
    Hit,
    Combo,
    JudgePerfect,
    JudgeGood,
    JudgeBad,
    JudgeAlib,
    JudgeMine,
}

/// One EXAMn pass condition: 赤合格(red_value) / 金合格(gold_value), -1 = border not set.
#[derive(Clone, Debug, PartialEq)]
pub struct DanExam {
    pub slot: i32,
    pub kind: DanExamType,
    pub red_value: i32,
    pub gold_value: i32,
    /// true = 以下 (l), false = 以上 (m, default).
    pub less: bool,
}

/// A #NEXTSONG segment inside a Dan-i medley; times are course-relative (OFFSET applied).
#[derive(Clone, Debug, PartialEq)]
pub struct DanSong {
    pub title: String,
    pub subtitle: String,
    pub genre: String,
    pub file_name: String,
    pub score_init: i32,
    pub score_diff: i32,
    pub level: i32,
    pub difficulty: i32,
    pub title_show: bool,
    pub exams: Vec<DanExam>,
    pub start_time_ms: f64,
    pub end_time_ms: f64,
}

/// OpenTaiko Dan-result counters for one `#NEXTSONG` medley segment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DanSongResult {
    pub title: String,
    pub difficulty: i32,
    pub level: i32,
    pub score: i64,
    pub perfect: i64,
    pub good: i64,
    pub bad: i64,
    pub roll_hits: i64,
    pub max_combo: i64,
}

/// Live/final counter snapshot fed into Dan-i exam evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DanCounters {
    pub gauge: f64,
    pub score: i64,
    pub perfect: i64,
    pub good: i64,
    pub bad: i64,
    pub roll_hits: i64,
    pub adlib: i64,
    pub mine: i64,
    pub max_combo: i64,
    pub total_notes: i64,
    pub combo: i64,
}

impl Default for DanCounters {
    fn default() -> Self {
        DanCounters {
            gauge: 0.0,
            score: 0,
            perfect: 0,
            good: 0,
            bad: 0,
            roll_hits: 0,
            adlib: 0,
            mine: 0,
            max_combo: 0,
            total_notes: 0,
            combo: 0,
        }
    }
}

/// OpenTaiko Exam.Status: failure, red border (Success), gold border (Better_Success).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DanExamStatus {
    Failure,
    Success,
    BetterSuccess,
}

/// One judged exam row for the dan result screen.
#[derive(Clone, Debug, PartialEq)]
pub struct DanExamResult {
    pub exam: DanExam,
    pub song_index: usize,
    pub song_title: String,
    pub value: f64,
    pub status: DanExamStatus,
}

/// OpenTaiko Dan_Cert: live value compared against the exam borders.
pub fn dan_exam_value(exam: &DanExam, c: &DanCounters) -> f64 {
    match exam.kind {
        DanExamType::Gauge => c.gauge,
        DanExamType::Score => c.score as f64,
        // Accuracy borders are percentages; OpenTaiko scores 良=100 / 可=50 points.
        DanExamType::Accuracy => {
            if c.total_notes == 0 {
                0.0
            } else {
                (c.perfect as f64 * 100.0 + c.good as f64 * 50.0) / c.total_notes as f64
            }
        }
        DanExamType::PercentPerfect => {
            if c.total_notes == 0 {
                0.0
            } else {
                c.perfect as f64 * 100.0 / c.total_notes as f64
            }
        }
        DanExamType::Roll => c.roll_hits as f64,
        DanExamType::Hit => (c.perfect + c.good + c.roll_hits) as f64,
        DanExamType::Combo => c.max_combo as f64,
        DanExamType::JudgePerfect => c.perfect as f64,
        DanExamType::JudgeGood => c.good as f64,
        DanExamType::JudgeBad => c.bad as f64,
        DanExamType::JudgeAlib => c.adlib as f64,
        DanExamType::JudgeMine => c.mine as f64,
    }
}

pub fn evaluate_dan_exam(exam: &DanExam, c: &DanCounters) -> DanExamStatus {
    let value = dan_exam_value(exam, c);
    let red = (exam.red_value >= 0).then_some(exam.red_value as f64);
    let gold = (exam.gold_value >= 0).then_some(exam.gold_value as f64);
    if exam.less {
        if gold.is_some_and(|g| value <= g) {
            DanExamStatus::BetterSuccess
        } else if red.is_some_and(|r| value <= r) {
            DanExamStatus::Success
        } else {
            DanExamStatus::Failure
        }
    } else if gold.is_some_and(|g| value >= g) {
        DanExamStatus::BetterSuccess
    } else if red.is_some_and(|r| value >= r) {
        DanExamStatus::Success
    } else {
        DanExamStatus::Failure
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Judge {
    Perfect,
    Good,
    Bad,
}

/// A single note with absolute hit time.
#[derive(Clone, Debug, PartialEq)]
pub struct TjaNote {
    pub time_ms: f64,
    pub kind: NoteType,
    pub balloon_hits: i32,
    /// End time for rolls/balloons (== time_ms for plain notes).
    pub end_time_ms: f64,
    pub measure_index: i32,
    /// -1 = common, 0/1/2 = normal/expert/master segment
    pub branch: i32,
    /// Scroll multiplier at this note (#SCROLL).
    pub scroll: f32,
    /// Inside #SUDDEN range: fade in near judge line.
    pub sudden: bool,
    /// Inside #JPOSSCROLL range: position by measure instead of time.
    pub jp: bool,
    /// Inside #HBSCROLL range: BPM-proportional speed.
    pub hb: bool,
    /// BPM active when this chip was authored; used by the renderer for scroll distance.
    pub bpm: f64,
    /// Vertical component of a complex #SCROLL value.
    pub scroll_y: f32,
    /// Movement mode captured at the note's cursor.
    pub scroll_mode: ScrollMode,
    /// Musical scroll cursor in sixteenth-note units.
    pub scroll_position: f64,
    /// #SUDDEN show/move offsets in milliseconds, or +infinity when disabled.
    pub sudden_show_ms: f64,
    pub sudden_move_ms: f64,
    /// Whether the note was authored inside #GOGOSTART/#GOGOEND.
    pub gogo: bool,
    /// OpenTaiko SENote row (zero-based) fixed by #SENOTECHANGE, if present.
    pub fixed_senote: Option<i32>,
    /// OpenTaiko partner-note marker; single-player keeps ordinary hit semantics.
    pub partner_note: bool,
    /// OpenTaiko #DIRECTION value (0..7); 0 keeps the normal leftward lane.
    pub scroll_direction: i32,
    /// Scroll state at the roll-end chip for rendering the body/tail.
    pub roll_end: Option<TjaRollEnd>,
    /// Stable identity; unlike (time,type), it remains unique for repeated notes.
    pub id: u32,
}

impl TjaNote {
    pub fn at(time_ms: f64, kind: NoteType) -> TjaNote {
        TjaNote {
            time_ms,
            kind,
            balloon_hits: 0,
            end_time_ms: 0.0,
            measure_index: 0,
            branch: -1,
            scroll: 1.0,
            sudden: false,
            jp: false,
            hb: false,
            bpm: 120.0,
            scroll_y: 0.0,
            scroll_mode: ScrollMode::Normal,
            scroll_position: 0.0,
            sudden_show_ms: f64::INFINITY,
            sudden_move_ms: f64::INFINITY,
            gogo: false,
            fixed_senote: None,
            partner_note: false,
            scroll_direction: 0,
            roll_end: None,
            id: 0,
        }
    }

    pub fn is_judgeable(&self) -> bool {
        !self.kind.is_roll() && self.kind != NoteType::Adlib && self.kind != NoteType::Mine
    }

    pub fn is_balloon_like(&self) -> bool {
        self.kind.is_balloon()
    }
}

/// End-chip scroll state retained for OpenTaiko's continuous roll body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TjaRollEnd {
    pub time_ms: f64,
    pub bpm: f64,
    pub scroll: f32,
    pub scroll_y: f32,
    pub scroll_mode: ScrollMode,
    pub scroll_position: f64,
    pub sudden: bool,
    pub sudden_move_ms: f64,
    pub scroll_direction: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TjaBar {
    pub time_ms: f64,
    pub visible: bool,
    pub branch: i32,
    /// Branch section owning this measure, or -1 for common-path bars.
    pub segment_index: i32,
    pub scroll_position: f64,
    pub scroll_mode: ScrollMode,
    pub scroll: f32,
    pub bpm: f64,
}

impl TjaBar {
    pub fn at(time_ms: f64, visible: bool) -> TjaBar {
        TjaBar {
            time_ms,
            visible,
            branch: -1,
            segment_index: -1,
            scroll_position: 0.0,
            scroll_mode: ScrollMode::Normal,
            scroll: 1.0,
            bpm: 120.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct JPosScroll {
    pub time_ms: f64,
    pub move_duration_ms: f64,
    pub delta_x: f32,
    pub delta_y: f32,
    pub direction: i32,
    /// -1 = common, 0..2 = branch-local event.
    pub branch: i32,
    /// Branch section owning this event, or -1 for common events.
    pub segment_index: i32,
}

/// A timed visual/gameplay range with branch ownership.
#[derive(Clone, Debug, PartialEq)]
pub struct TjaRange {
    pub start: f64,
    pub end: f64,
    pub branch: i32,
    pub segment_index: i32,
}

/// A #SECTION event with the same branch ownership as its source chart.
#[derive(Clone, Debug, PartialEq)]
pub struct TjaSection {
    pub time_ms: f64,
    pub branch: i32,
    pub segment_index: i32,
}

/// A timed #LYRIC event. Branch-local lyrics follow the selected chart path.
#[derive(Clone, Debug, PartialEq)]
pub struct TjaLyric {
    pub time_ms: f64,
    pub text: String,
    pub branch: i32,
    pub segment_index: i32,
}

/// A sampled musical clock used by BM/HB scroll rendering.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TjaScrollPoint {
    pub time_ms: f64,
    pub scroll_position: f64,
    pub bpm: f64,
    pub branch: i32,
}

/// Explicit tempo command; independent of the next note/scroll sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TjaTempo {
    pub time_ms: f64,
    pub bpm: f64,
    pub branch: i32,
    pub segment_index: i32,
}

/// A branch decision point. cond type: p=accuracy c=perfect% r=rolls s=score b=balloon hits
#[derive(Clone, Debug, PartialEq)]
pub struct BranchPoint {
    pub time_ms: f64,
    /// CTja's 0xDE decision chip, normally the preceding measure line.
    /// `time_ms` remains the actual start of the branch's note timeline.
    pub judge_time_ms: f64,
    pub cond_type: String,
    pub threshold_normal: f64,
    pub threshold_expert: f64,
    pub less_than: bool,
    /// index into the segment list where branches split
    pub segment_index: i32,
    /// Upper-case branch conditions operate on big-note judgements only.
    pub big_only: bool,
    /// p-P/r-R style conditions operate on regular notes only.
    pub regular_only: bool,
    /// Branches that carry OpenTaiko's #LEVELHOLD marker.
    pub level_hold_branches: Vec<i32>,
}

/// One parsed difficulty course of a song.
#[derive(Clone, Debug, Default)]
pub struct TjaCourse {
    pub course: CourseId,
    pub level: i32,
    /// common notes (branch == -1)
    pub notes: Vec<TjaNote>,
    /// [segment_index][branch 0..2] notes inside each branch section.
    pub branch_segments: Vec<[Vec<TjaNote>; 3]>,
    /// flat per-branch (0..2) note list across all segments (convenience).
    pub branch_notes: [Vec<TjaNote>; 3],
    pub bars: Vec<TjaBar>,
    pub branch_points: Vec<BranchPoint>,
    pub score_init: i32,
    pub score_diff: i32,
    pub score_mode: i32,
    pub has_branch: bool,
    /// common time at each BRANCHEND; parallel to branch_points
    pub segment_end_times: Vec<f64>,
    /// Timed display effect ranges; branch-local ranges are not applied to other paths.
    pub gogo_ranges: Vec<TjaRange>,
    pub jp_ranges: Vec<TjaRange>,
    pub hb_ranges: Vec<TjaRange>,
    /// Absolute times at which #SECTION resets branch-exam counters.
    pub section_times: Vec<f64>,
    /// Branch-aware #SECTION events; section_times is retained for old callers.
    pub section_events: Vec<TjaSection>,
    /// Branch-aware in-chart lyric events.
    pub lyrics: Vec<TjaLyric>,
    /// Absolute times of #LEVELHOLD events outside a branch block.
    pub level_hold_times: Vec<f64>,
    pub jpos_scrolls: Vec<JPosScroll>,
    /// Per-character musical clock samples, including common and branch paths.
    pub scroll_points: Vec<TjaScrollPoint>,
    pub tempo_changes: Vec<TjaTempo>,
    pub bpm: f64,
    /// OpenTaiko .FORCEGAUGE metadata.
    pub gauge_type: GaugeType,
    /// OpenTaiko .BOOMRULE metadata for mines and fuse rolls.
    pub boom_rule: BoomRule,
    pub boom_rule_value: f64,
    /// Cursor time at #END, used to finish charts that contain no hit notes.
    pub chart_end_time_ms: f64,
    /// OpenTaiko GAUGEINCR metadata; Normal is the chart default.
    pub gauge_increase_mode: GaugeIncreaseMode,
    /// Dan-i medley segments (#NEXTSONG); empty for ordinary courses.
    pub dan_songs: Vec<DanSong>,
    /// OpenTaiko Tower headers (LIFE / TOWERTYPE); None outside tower charts.
    pub tower_lives: Option<i32>,
    pub tower_type: Option<String>,
    /// OpenTaiko SIDE header: player side for 2P play; BOTH in single-player.
    pub side: Side,

    /// Derived in [`TjaCourse::init_derived`]: per-branch sorted clock samples.
    /// Public so the parser can construct the struct literally; callers must
    /// run [`TjaCourse::init_derived`] once after construction.
    pub scroll_points_by_branch: [Vec<TjaScrollPoint>; 3],
    /// Derived: common-path (branch < 0) clock samples, sorted by time.
    pub common_scroll_points: Vec<TjaScrollPoint>,
}

impl TjaCourse {
    /// Fill the derived scroll-clock views. Call once after constructing the
    /// course (the parser does this; JSON-fixture loading must too).
    pub fn init_derived(&mut self) {
        // Stable order keeps the last command at an identical timestamp active.
        self.tempo_changes.sort_by(|a,b| a.time_ms.total_cmp(&b.time_ms));
        for (branch, out) in self.scroll_points_by_branch.iter_mut().enumerate() {
            out.clear();
            out.extend(
                self.scroll_points
                    .iter()
                    .copied()
                    .filter(|p| p.branch < 0 || p.branch == branch as i32),
            );
            out.sort_by(|a, b| {
                a.time_ms
                    .partial_cmp(&b.time_ms)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        self.common_scroll_points.clear();
        self.common_scroll_points
            .extend(self.scroll_points.iter().copied().filter(|p| p.branch < 0));
        self.common_scroll_points.sort_by(|a, b| {
            a.time_ms
                .partial_cmp(&b.time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    pub fn total_notes(&self) -> usize {
        self.notes.iter().filter(|n| n.is_judgeable()).count()
    }

    pub fn total_rolls(&self) -> usize {
        self.notes.iter().filter(|n| n.kind.is_roll()).count()
    }

    pub fn note_count_including_branch(&self, branches: &[i32]) -> usize {
        let mut n = self.total_notes();
        for (i, &b) in branches.iter().enumerate() {
            if (0..=2).contains(&b) && i < self.branch_segments.len() {
                n += self.branch_segments[i][b as usize]
                    .iter()
                    .filter(|note| note.is_judgeable())
                    .count();
            }
        }
        n
    }

    /// Musical position in sixteenth-note units at an absolute chart time.
    pub fn musical_position_at(&self, time_ms: f64, branch: i32) -> f64 {
        // Kotlin oracle semantics: a per-branch clock that exists but has no
        // samples falls back to the BPM formula, not to the common path.
        let branch_index = usize::try_from(branch).ok().filter(|b| *b < 3);
        let points: &[TjaScrollPoint] = match branch_index {
            Some(b) => &self.scroll_points_by_branch[b],
            None => &self.common_scroll_points,
        };
        if points.is_empty() {
            return time_ms * self.bpm / 15000.0;
        }

        // `partition_point` returns the first sample after the requested
        // time without the unsigned-underflow trap of a hand-rolled binary
        // search when the playhead is still in lead-in (time < first sample).
        let after_index = points.partition_point(|point| point.time_ms <= time_ms);
        if after_index == 0 {
            let first = &points[0];
            return first.scroll_position + (time_ms - first.time_ms) * first.bpm / 15000.0;
        }
        let before = &points[after_index - 1];
        let after = match points.get(after_index) {
            Some(a) => a,
            None => {
                return before.scroll_position + (time_ms - before.time_ms) * before.bpm / 15000.0
            }
        };
        if after.time_ms <= before.time_ms {
            return after.scroll_position;
        }
        let fraction =
            ((time_ms - before.time_ms) / (after.time_ms - before.time_ms)).clamp(0.0, 1.0);
        before.scroll_position + (after.scroll_position - before.scroll_position) * fraction
    }
}

/// A whole .tja file: metadata + courses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SongMetadata {
    pub level_icons: [Option<u8>;5],
    pub branches: [bool;5],
    pub explicit: bool,
    pub movie: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TjaSong {
    pub metadata: SongMetadata,
    pub title: String,
    pub subtitle: String,
    pub maker: String,
    pub bpm: f64,
    pub wave: Option<String>,
    /// Optional song-select preview image from the TJA PREIMAGE header.
    pub preimage: Option<String>,
    pub offset_ms: f64,
    pub demo_start_ms: Option<f64>,
    pub genre: Option<String>,
    pub courses: Vec<TjaCourse>,
    pub source_path: String,
    /// File-global BGM attenuation from OpenTaiko's SONGVOL header.
    pub song_volume: i32,
    /// File-global hit-sound attenuation. TJA Pocket applies this to its SE bus.
    pub se_volume: i32,
    /// Initial horizontal scroll multiplier from OpenTaiko's HEADSCROLL header.
    pub head_scroll: f32,
    /// Localized TITLE headers preserved for the active locale.
    pub scene_presets: Vec<String>,
    pub localized_titles: Vec<(String, String)>,
    /// Localized SUBTITLE headers preserved for the active locale.
    pub localized_subtitles: Vec<(String, String)>,
    /// OpenTaiko-recognized chart commands whose effects are not implemented.
    pub unsupported_commands: Vec<UnsupportedTjaCommand>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsupportedTjaCommand {
    pub command: String,
    pub line_no: usize,
}

impl TjaSong {
    /// Select-panel base/min/max BPM, truncated like CActSelectSongInfo.
    /// CSong管理 scans CTja with difficulty 0 (or the first available course)
    /// and copies that chart's range into every difficulty's metadata.
    pub fn select_bpms(&self) -> [i32; 3] {
        let mut min = self.bpm;
        let mut max = self.bpm;
        if let Some(course) = self.courses.iter().min_by_key(|course| course.course.index) {
            for event in &course.tempo_changes {
                min = min.min(event.bpm);
                max = max.max(event.bpm);
            }
        }
        [self.bpm, min, max].map(|bpm| bpm.max(0.0) as i32)
    }

    pub fn new(source_path: &str) -> TjaSong {
        TjaSong {
            metadata: Default::default(),
            title: String::new(),
            subtitle: String::new(),
            maker: String::new(),
            bpm: 120.0,
            wave: None,
            preimage: None,
            offset_ms: 0.0,
            demo_start_ms: None,
            genre: None,
            courses: Vec::new(),
            source_path: source_path.to_string(),
            song_volume: 100,
            se_volume: 100,
            head_scroll: 1.0,
            scene_presets: Vec::new(),
            localized_titles: Vec::new(),
            localized_subtitles: Vec::new(),
            unsupported_commands: Vec::new(),
        }
    }
}

/// Result of one finished playthrough (Kotlin `PlayResult`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayResultTja {
    pub score: i64,
    /// Per-chart Gen4 ceiling used by gameplay, result badges and saved rank.
    pub rank_ceiling: i64,
    pub perfect: i64,
    pub good: i64,
    pub bad: i64,
    pub roll_hits: i64,
    pub mine: i64,
    pub mine_avoid: i64,
    pub max_combo: i64,
    pub gauge: f64,
    pub cleared: bool,
    pub total_notes: i64,
    pub branch: i32,
    pub full_combo: bool,
    pub all_perfect: bool,
    pub dan_song_results: Vec<DanSongResult>,
    pub dan_exam_results: Vec<DanExamResult>,
    /// Segment index whose exam made the run unqualifiable; -1 while alive.
    pub dan_failed_segment: i32,
    pub dan_failure_song_title: Option<String>,
    /// 金合格 / 赤合格 / 失格 for Dan-i; None outside Dan-i.
    pub dan_overall_status: Option<DanExamStatus>,
    /// Tower mode: lives remaining / max at the end; -1 outside Tower.
    pub tower_failed: bool,
    pub tower_lives_remaining: i64,
    pub tower_lives_max: i64,
}

/// First six source thresholds, plus the minimum possible Gen4 ceiling.
pub const RANK_THRESHOLDS: [i64; 7] = [
    500_000, 600_000, 700_000, 800_000, 900_000, 950_000, 1_000_000,
];

pub fn score_rank(score: i64) -> i32 {
    score_rank_with_ceiling(score, RANK_THRESHOLDS[6])
}

pub fn score_rank_with_ceiling(score: i64, ceiling: i64) -> i32 {
    score_rank_thresholds(ceiling)
        .iter()
        .rposition(|threshold| score >= *threshold)
        .map_or(-1, |index| index as i32)
}

pub fn score_rank_thresholds(ceiling: i64) -> [i64; 7] {
    let mut thresholds = RANK_THRESHOLDS;
    thresholds[6] = ceiling.max(RANK_THRESHOLDS[6]);
    thresholds
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select_bpms(chart: &str) -> [i32; 3] {
        crate::parse_with(chart, crate::ParseOptions::new("bpm-panel.tja"))
            .expect("valid BPM fixture")
            .select_bpms()
    }

    #[test]
    fn select_bpms_truncate_constant_metadata_and_handle_missing_courses() {
        assert_eq!(TjaSong::new("empty.tja").select_bpms(), [120; 3]);
        assert_eq!(select_bpms("BPM:199.9\nCOURSE:Oni\n#START\n0,\n#END"), [199; 3]);
    }

    #[test]
    fn select_bpms_use_the_first_available_difficulty_not_file_order_or_all_courses() {
        let chart = "BPM:120.9\nCOURSE:Oni\n#START\n#BPMCHANGE 400\n0,\n#END\n\
                     COURSE:Easy\n#START\n#BPMCHANGE 90.7\n0,\n#BPMCHANGE 150.9\n#END";
        assert_eq!(select_bpms(chart), [120, 90, 150]);
    }

    #[test]
    fn select_bpms_include_every_branch_and_commands_without_following_notes() {
        let chart = "BPM:120.9\nCOURSE:Oni\n#START\n#BPMCHANGE 999\n0,\n#END\n\
                     COURSE:Normal\n#START\n#BRANCHSTART p,50,80\n\
                     #N\n#BPMCHANGE 60.4\n0,\n\
                     #E\n#BPMCHANGE 300.8\n0,\n\
                     #M\n#BPMCHANGE 90.3\n0,\n\
                     #BRANCHEND\n#BPMCHANGE 400.9\n#END";
        assert_eq!(select_bpms(chart), [120, 60, 400]);
    }

    #[test]
    fn course_id_parse_matches_kotlin_oracle() {
        assert_eq!(
            CourseId::parse("3"),
            CourseId {
                index: 3,
                label: String::new()
            }
        );
        assert_eq!(
            CourseId::parse("5"),
            CourseId {
                index: 5,
                label: "Dan".into()
            }
        );
        assert_eq!(
            CourseId::parse("99"),
            CourseId {
                index: 6,
                label: "Tower".into()
            }
        );
        assert_eq!(
            CourseId::parse("Oni"),
            CourseId {
                index: 3,
                label: String::new()
            }
        );
        assert_eq!(
            CourseId::parse("Edit"),
            CourseId {
                index: 4,
                label: String::new()
            }
        );
        // Unknown strings fall through to Oni like the Kotlin oracle.
        assert_eq!(
            CourseId::parse("whatever"),
            CourseId {
                index: 3,
                label: String::new()
            }
        );
        assert!(CourseId::parse("5").is_dan());
        assert!(CourseId::parse("Tower").is_tower());
    }

    #[test]
    fn side_parsing() {
        assert_eq!(parse_side("ex"), Some(Side::Ex));
        assert_eq!(parse_side("BOTH"), Some(Side::Both));
        assert_eq!(parse_side("junk"), None);
    }

    #[test]
    fn dan_exam_evaluation_red_and_gold() {
        let exam = DanExam {
            slot: 1,
            kind: DanExamType::Score,
            red_value: 700_000,
            gold_value: 900_000,
            less: false,
        };
        let mut c = DanCounters::default();
        assert_eq!(evaluate_dan_exam(&exam, &c), DanExamStatus::Failure);
        c.score = 700_000;
        assert_eq!(evaluate_dan_exam(&exam, &c), DanExamStatus::Success);
        c.score = 900_000;
        assert_eq!(evaluate_dan_exam(&exam, &c), DanExamStatus::BetterSuccess);
    }

    #[test]
    fn musical_position_falls_back_to_bpm_interpolation() {
        let mut course = TjaCourse {
            bpm: 120.0,
            ..TjaCourse::default()
        };
        course.init_derived();
        // Empty clock: time * bpm / 15000 like the Kotlin oracle.
        assert_eq!(course.musical_position_at(15000.0, 0), 120.0);

        course.scroll_points = vec![
            TjaScrollPoint {
                time_ms: 0.0,
                scroll_position: 0.0,
                bpm: 120.0,
                branch: -1,
            },
            TjaScrollPoint {
                time_ms: 1000.0,
                scroll_position: 8.0,
                bpm: 120.0,
                branch: -1,
            },
        ];
        course.init_derived();
        assert_eq!(course.musical_position_at(500.0, 0), 4.0);
        // Per-branch views include the common (branch < 0) samples, so branch 1
        // interpolates the same clock like the Kotlin oracle.
        assert_eq!(course.musical_position_at(500.0, 1), 4.0);
    }

    #[test]
    fn note_kinds_carry_open_taiko_flags() {
        assert!(NoteType::DonBig.big());
        assert!(!NoteType::Don.big());
        assert!(NoteType::Balloon.is_roll() && NoteType::Balloon.is_balloon());
        assert!(NoteType::FuseRoll.is_balloon());
        assert!(!NoteType::Mine.is_roll());
        let n = TjaNote::at(100.0, NoteType::Mine);
        assert!(!n.is_judgeable());
        let n = TjaNote::at(100.0, NoteType::Don);
        assert!(n.is_judgeable() && n.scroll == 1.0 && n.branch == -1);
    }
}
