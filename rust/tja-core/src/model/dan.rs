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
    pub individual: bool,
    pub kind: DanExamType,
    pub red_value: i32,
    pub gold_value: i32,
    /// true = 未満 (l), false = 以上 (m, default).
    pub less: bool,
}

/// `DANTICKCOLOR` as 0x00RRGGBB. OpenTaiko's `CTja.DANTICKCOLOR` starts white.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DanTickColor(pub u32);

impl DanTickColor {
    pub const WHITE: DanTickColor = DanTickColor(0x00FF_FFFF);

    /// The colour without its unused high byte, ready for a renderer.
    pub fn rgb(self) -> u32 {
        self.0 & 0x00FF_FFFF
    }
}

impl Default for DanTickColor {
    fn default() -> Self {
        Self::WHITE
    }
}

impl From<u32> for DanTickColor {
    fn from(rgb: u32) -> Self {
        DanTickColor(rgb & 0x00FF_FFFF)
    }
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
    /// The level as written with its decimals (`CTja.DanSongs.LevelDecimal`);
    /// `None` when the dan song gives only the integer level (PC's -1).
    pub level_decimal: Option<f64>,
    pub difficulty: i32,
    pub title_show: bool,
    pub exams: Vec<DanExam>,
    /// `DANTICK` of the dan chart (0-based danplate frame; the skin wraps it).
    pub tick: i32,
    /// `DANTICKCOLOR` of the dan chart.
    pub tick_color: DanTickColor,
    pub start_time_ms: f64,
    pub end_time_ms: f64,
}

impl DanSong {
    /// PC `s.LevelDecimal >= 0 ? s.LevelDecimal : s.Level`.
    pub fn level_with_decimals(&self) -> f64 {
        self.level_decimal.unwrap_or(self.level as f64)
    }

    /// PC `s.LevelDecimal - s.Level >= 0.5`: the "+" level icon.
    pub fn level_is_plus(&self) -> bool {
        self.level_with_decimals() - self.level as f64 >= 0.5
    }
}

/// OpenTaiko Dan-result counters for one `#NEXTSONG` medley segment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DanSongResult {
    pub title: String,
    pub subtitle: String,
    pub difficulty: i32,
    pub level: i32,
    /// The level as written with its decimals (`LuaResultDanSong.levelDecimal`).
    pub level_decimal: Option<f64>,
    pub score: i64,
    pub perfect: i64,
    pub good: i64,
    pub bad: i64,
    pub roll_hits: i64,
    pub max_combo: i64,
    /// `DANTICK` of the dan chart (0-based danplate frame).
    pub tick: i32,
    /// `DANTICKCOLOR` of the dan chart.
    pub tick_color: DanTickColor,
    /// `#NEXTSONG`'s TitleShow: the result screen shows "???" instead of the title
    /// (CStage結果.cs:655-657).
    pub title_show: bool,
}

impl DanSongResult {
    /// PC `s.LevelDecimal >= 0 ? s.LevelDecimal : s.Level`.
    pub fn level_with_decimals(&self) -> f64 {
        self.level_decimal.unwrap_or(self.level as f64)
    }

    /// PC `s.LevelDecimal - s.Level >= 0.5`: the "+" level icon.
    pub fn level_is_plus(&self) -> bool {
        self.level_with_decimals() - self.level as f64 >= 0.5
    }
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

/// Dan_Cert `Exam.ReachStatus`: the live prediction the gauge is drawn from.
///
/// The declaration order is the C# enum order, so `>=` comparisons keep the
/// meaning of `GetIdxExamGaugeTexture` (`>= High`, `>= Success_Or_Better`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum DanReachStatus {
    #[default]
    Unknown,
    Failure,
    Danger,
    Low,
    High,
    NearSuccess,
    NearerSuccess,
    SuccessOrBetter,
    NearBetterSuccess,
    NearerBetterSuccess,
    BetterSuccess,
}

impl DanReachStatus {
    /// `Exam.ToReachStatus` from a clear status.
    pub fn from_status(status: DanExamStatus) -> Self {
        match status {
            DanExamStatus::Success => Self::SuccessOrBetter,
            DanExamStatus::BetterSuccess => Self::BetterSuccess,
            DanExamStatus::Failure => Self::Failure,
        }
    }

    /// `Dan_Cert.GetIdxExamGaugeTexture`: index into `DanC_Gauge`
    /// (`Gauge_Normal`, `Gauge_Reach`, `Gauge_Clear`, unused `Gauge_Flush`).
    pub fn gauge_texture_row(self, less: bool) -> usize {
        if self >= Self::SuccessOrBetter || (self == Self::Unknown && less) {
            2
        } else if self >= Self::High {
            1
        } else {
            0
        }
    }

    /// `Dan_Cert.GetExamGaugeFlashSpeed`: 0 = steady, 1/2 = blink speed.
    pub fn flash_speed(self) -> f32 {
        match self {
            Self::NearerSuccess | Self::NearerBetterSuccess => 2.0,
            Self::Danger | Self::NearSuccess | Self::NearBetterSuccess => 1.0,
            _ => 0.0,
        }
    }
}

/// Every input `Dan_Cert.UpdateReachStatus` reads for one exam row, resolved
/// for the exam's scope (the whole medley, or one `#NEXTSONG` segment for a
/// per-song exam).
///
/// The skin has to reproduce the C# reach ladder exactly, and most of these
/// live counters (pending notes, the last chip, bar-roll progress, ADLIB/mine
/// maxima) only exist inside the engine, so they travel with the render
/// snapshot instead of being re-derived from the exam value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DanExamLive {
    /// `Dan_C.Amount`: the exam value truncated to an `int`.
    pub amount: i64,
    /// Judge counters of the exam's scope.
    pub perfect: i64,
    pub good: i64,
    pub bad: i64,
    pub adlib: i64,
    pub mine: i64,
    pub score: i64,
    pub roll_hits: i64,
    pub combo: i64,
    pub high_combo: i64,
    /// `nNotesMax` / `nNotesRemainMax`.
    pub notes_max: f64,
    pub notes_remaining: f64,
    /// `score.hasBranch`.
    pub has_branch: bool,
    /// `isAfterLastChip`.
    pub after_last_chip: bool,
    /// `nBarRollMax` / `nBarRollPass` / `nRollTimeMs_Dan` / `msBarRollPass`.
    pub bar_roll_max: f64,
    pub bar_roll_pass: f64,
    pub ms_bar_roll_max: f64,
    pub ms_bar_roll_pass: f64,
    /// `msCurrentBarRollProgress` of the roll being held.
    pub current_bar_roll_ms: f64,
    /// `nBalloonHitMax` / `nBalloonHitPass`.
    pub balloon_hit_max: f64,
    pub balloon_hit_pass: f64,
    /// `nAdLibMax` / `nADLIBMiss`.
    pub adlib_max: f64,
    pub adlib_miss: f64,
    /// `nMineMax` / `nMineAvoid`.
    pub mine_max: f64,
    pub mine_avoid: f64,
    /// `ConfigIni.ShinuchiMode`, used by the Score failure prediction.
    pub shinuchi: bool,
    /// `Σ nAddScoreGen4ShinUchi_Dan[i] * notesRemain(i)` from this segment on.
    pub score_remaining_points: f64,
    /// `max(nAddScoreGen4ShinUchi_Dan[i >= segment], 100)`.
    pub score_per_hit_max: f64,
}

impl DanExamLive {
    /// `Dan_C.GetExamStatus` from the integer amount and the exam borders.
    pub fn status(&self, exam: &DanExam) -> DanExamStatus {
        let red = exam.red_value as i64;
        let gold = exam.gold_value as i64;
        let (cleared, better) = if exam.less {
            (self.amount < red, self.amount < gold)
        } else {
            (self.amount >= red, self.amount >= gold)
        };
        if cleared && better {
            DanExamStatus::BetterSuccess
        } else if cleared {
            DanExamStatus::Success
        } else {
            DanExamStatus::Failure
        }
    }

    /// `Dan_C.GetAmountToPercent` of `GetDisplayedAmount`.
    pub fn amount_percent(&self, exam: &DanExam) -> f64 {
        let red = exam.red_value.max(0) as f64;
        let displayed = self.displayed_amount(exam);
        if red <= 0.0 || displayed <= 0.0 {
            return 0.0;
        }
        ((displayed / red * 100.0) as i64).clamp(1, 100) as f64
    }

    /// `Dan_C.GetDisplayedAmount`.
    pub fn displayed_amount(&self, exam: &DanExam) -> f64 {
        if exam.less {
            (exam.red_value.max(0) as f64 - self.amount as f64).max(0.0)
        } else {
            (self.amount as f64).max(0.0)
        }
    }

    /// `Dan_C.GetBetterAmountToPercent`.
    pub fn better_percent(&self, exam: &DanExam) -> f64 {
        if exam.kind == DanExamType::Accuracy {
            return 0.0;
        }
        let red = exam.red_value.max(0) as f64;
        let gold = exam.gold_value.max(0) as f64;
        let displayed = self.displayed_amount(exam);
        if gold - red <= 0.0 {
            return if displayed >= red { 100.0 } else { 0.0 };
        }
        ((displayed - red) / (gold - red) * 100.0).clamp(0.0, 100.0)
    }
}

/// `Dan_Cert.UpdateReachStatus`: the full live reach ladder.
///
/// `previous` carries the C# `Dan_C.ReachStatus` (Failure and Danger are
/// sticky), so callers must pass the value from the previous frame for the
/// same exam row and store the result.
pub fn update_dan_reach(
    exam: &DanExam,
    live: &DanExamLive,
    previous: DanReachStatus,
) -> DanReachStatus {
    use DanExamStatus::Success;
    use DanExamType as T;
    let status = live.status(exam);
    let judge_only_after_last = matches!(exam.kind, T::Gauge | T::Accuracy);
    let judge_failure_every = matches!(
        exam.kind,
        T::JudgePerfect
            | T::JudgeGood
            | T::JudgeBad
            | T::Combo
            | T::JudgeAlib
            | T::JudgeMine
            | T::Roll
            | T::Hit
            | T::Accuracy
    );
    let context = DanReachContext {
        exam,
        live,
        status,
        amount: live.amount as f64,
        value: [exam.red_value as f64, exam.gold_value as f64],
        judge_failure: (judge_failure_every && !live.has_branch) || live.after_last_chip,
    };
    let mut reach = previous;

    // Challenges judged at the last chip are final.
    if live.after_last_chip && context.final_judge(&mut reach) {
        return reach;
    }
    if reach == DanReachStatus::Failure {
        return reach;
    }
    if !judge_only_after_last {
        if !exam.less {
            if status == DanExamStatus::BetterSuccess {
                return DanReachStatus::BetterSuccess;
            }
        } else if status == DanExamStatus::Failure {
            return DanReachStatus::Failure;
        }
    }

    let mut amount_max = live.notes_max;
    let mut amount_remain = live.notes_remaining;
    match exam.kind {
        T::JudgePerfect | T::JudgeGood | T::JudgeBad => {
            if context.generic(&mut reach, amount_remain) {
                return reach;
            }
        }
        T::JudgeAlib => {
            amount_max = live.adlib_max;
            amount_remain = amount_max - live.adlib_miss;
            if context.generic(&mut reach, amount_remain) {
                return reach;
            }
        }
        T::JudgeMine => {
            amount_max = live.mine_max;
            amount_remain = live.mine_max - live.mine_avoid;
            if context.generic(&mut reach, amount_remain) {
                return reach;
            }
        }
        T::Combo => {
            if !exam.less {
                if !live.has_branch
                    && live.notes_remaining <= 0.0
                    && context.final_judge(&mut reach)
                {
                    return reach;
                }
                if status != Success && status != DanExamStatus::BetterSuccess {
                    if context.judge_failure
                        && (live.combo as f64 + live.notes_remaining) < context.value[0]
                    {
                        return DanReachStatus::Failure;
                    }
                    if live.notes_remaining - 50.0 <= context.value[0] {
                        return DanReachStatus::Danger;
                    }
                }
                context.reset_danger(&mut reach);
            } else if context.generic_less(&mut reach, amount_remain, 1.0) {
                return reach;
            }
        }
        T::Roll => {
            amount_max = live.bar_roll_max + live.balloon_hit_max;
            amount_remain = (live.bar_roll_max - live.bar_roll_pass)
                + (live.balloon_hit_max - live.balloon_hit_pass);
            if context.judge_roll(&mut reach, amount_remain, 0.0) {
                return reach;
            }
        }
        T::Hit => {
            amount_max = live.notes_max + live.bar_roll_max + live.balloon_hit_max;
            amount_remain = live.notes_remaining
                + (live.bar_roll_max - live.bar_roll_pass)
                + (live.balloon_hit_max - live.balloon_hit_pass);
            if context.judge_roll(&mut reach, amount_remain, 1.0) {
                return reach;
            }
        }
        T::Accuracy => {
            if !live.has_branch && amount_remain <= 0.0 && context.final_judge(&mut reach) {
                return reach;
            }
            let acc_success = context.value[0] * live.notes_max;
            let acc_better = context.value[1] * live.notes_max;
            let acc_point_max = (live.perfect + live.notes_remaining as i64) as f64 * 100.0
                + live.good as f64 * 50.0;
            let acc_point = live.perfect as f64 * 100.0 + live.good as f64 * 50.0;
            if !exam.less {
                if context.judge_failure && acc_point_max < acc_success {
                    return DanReachStatus::Failure;
                }
                if acc_point < acc_success
                    && acc_point_max - 0.02 * live.notes_remaining * 100.0 < acc_success
                    && !(live.good <= 0 && live.bad <= 0)
                {
                    return DanReachStatus::Danger;
                }
                if status != Success && status != DanExamStatus::BetterSuccess {
                    // A separated colour from the filled gauge: the filled
                    // state matters more than the fill percentage.
                    return DanReachStatus::Low;
                }
                // Reuse the less-type rules for the blinking status.
                let ladder = if acc_point_max >= acc_better {
                    DanExamStatus::BetterSuccess
                } else {
                    DanExamStatus::Success
                };
                return context.success_status_less(amount_max, amount_remain, ladder);
            }
            if context.judge_failure && acc_point >= acc_success {
                return DanReachStatus::Failure;
            }
            if acc_point + 400.0 >= acc_success && acc_point > 0.0 {
                return DanReachStatus::Danger;
            }
        }
        T::Score => {
            amount_max = live.notes_max + live.bar_roll_max + live.balloon_hit_max;
            amount_remain = live.notes_remaining
                + (live.bar_roll_max - live.bar_roll_pass)
                + (live.balloon_hit_max - live.balloon_hit_pass);
            if !exam.less {
                if !live.has_branch && amount_remain <= 0.0 && context.final_judge(&mut reach) {
                    return reach;
                }
                if status != Success && status != DanExamStatus::BetterSuccess {
                    let balloon_remain = live.balloon_hit_max - live.balloon_hit_pass;
                    let no_bar_roll =
                        context.amount + live.score_remaining_points + 100.0 * balloon_remain;
                    if context.judge_failure
                        && live.shinuchi
                        && no_bar_roll < context.value[0]
                        && live.bar_roll_max <= live.bar_roll_pass
                    {
                        return DanReachStatus::Failure;
                    }
                    let expected = no_bar_roll + 100.0 * context.expected_bar_roll_hits();
                    if expected < context.value[0] {
                        return DanReachStatus::Danger;
                    }
                }
                context.reset_danger(&mut reach);
            } else if context.generic_less(&mut reach, amount_remain, live.score_per_hit_max) {
                return reach;
            }
        }
        _ => {
            if !live.has_branch && amount_remain <= 0.0 && context.final_judge(&mut reach) {
                return reach;
            }
            if context.judge_failure && status != Success && status != DanExamStatus::BetterSuccess
            {
                return DanReachStatus::Failure;
            }
            context.reset_danger(&mut reach);
        }
    }

    if reach == DanReachStatus::Danger {
        return reach; // keep the danger status
    }
    if !exam.less {
        let percent = live.amount_percent(exam);
        if percent < 50.0 {
            DanReachStatus::Low
        } else if percent < 95.0 {
            DanReachStatus::High
        } else if percent < 100.0 {
            DanReachStatus::NearSuccess
        } else {
            let better = live.better_percent(exam);
            if live.after_last_chip || better < 100.0 / 3.0 {
                DanReachStatus::SuccessOrBetter
            } else if better < 200.0 / 3.0 {
                DanReachStatus::NearBetterSuccess
            } else {
                DanReachStatus::NearerBetterSuccess
            }
        }
    } else {
        let percent = live.amount_percent(exam);
        if percent < 20.0 && !live.after_last_chip {
            DanReachStatus::Danger
        } else if percent < 30.0 && !live.after_last_chip {
            DanReachStatus::Low
        } else {
            context.success_status_less(amount_max, amount_remain, status)
        }
    }
}

struct DanReachContext<'a> {
    exam: &'a DanExam,
    live: &'a DanExamLive,
    status: DanExamStatus,
    amount: f64,
    value: [f64; 2],
    judge_failure: bool,
}

impl DanReachContext<'_> {
    /// `doFinalJudge`: writes the clear status and reports whether the exam
    /// can still be checked for a reach prediction.
    fn final_judge(&self, reach: &mut DanReachStatus) -> bool {
        *reach = DanReachStatus::from_status(self.status);
        self.status != DanExamStatus::Success
    }

    fn cleared(&self) -> bool {
        self.status != DanExamStatus::Failure
    }

    fn reset_danger(&self, reach: &mut DanReachStatus) {
        if self.cleared() {
            *reach = DanReachStatus::from_status(self.status);
        }
    }

    fn expected_bar_roll_hits(&self) -> f64 {
        let remain = self.live.ms_bar_roll_max
            - (self.live.ms_bar_roll_pass + self.live.current_bar_roll_ms);
        20.0 * remain / 1000.0
    }

    fn generic_more(&self, reach: &mut DanReachStatus, remain: f64) -> bool {
        if !self.live.has_branch && remain <= 0.0 && self.final_judge(reach) {
            return true;
        }
        if !self.cleared() {
            if self.judge_failure && remain < self.value[0] - self.amount {
                *reach = DanReachStatus::Failure;
                return true;
            }
            if remain - 0.02 * remain < self.value[0] - self.amount {
                *reach = DanReachStatus::Danger;
                return true;
            }
        }
        self.reset_danger(reach);
        false
    }

    fn generic_less(&self, reach: &mut DanReachStatus, remain: f64, danger_weight: f64) -> bool {
        if !self.live.has_branch && remain <= 0.0 && self.final_judge(reach) {
            return true;
        }
        if self.amount + 4.0 * danger_weight >= self.value[0] && self.amount > 0.0 {
            *reach = DanReachStatus::Danger;
            return true;
        }
        self.reset_danger(reach);
        false
    }

    fn generic(&self, reach: &mut DanReachStatus, remain: f64) -> bool {
        if !self.exam.less {
            self.generic_more(reach, remain)
        } else {
            self.generic_less(reach, remain, 1.0)
        }
    }

    fn judge_roll(&self, reach: &mut DanReachStatus, remain: f64, note_hit_weight: f64) -> bool {
        if !self.exam.less {
            if !self.live.has_branch && remain <= 0.0 && self.final_judge(reach) {
                return true;
            }
            if !self.cleared() {
                let balloon_remain = self.live.balloon_hit_max - self.live.balloon_hit_pass;
                let no_bar_roll =
                    self.amount + note_hit_weight * self.live.notes_remaining + balloon_remain;
                if self.judge_failure
                    && no_bar_roll < self.value[0]
                    && self.live.bar_roll_max <= self.live.bar_roll_pass
                {
                    *reach = DanReachStatus::Failure;
                    return true;
                }
                let expected = no_bar_roll + self.expected_bar_roll_hits();
                if expected < self.value[0] {
                    *reach = DanReachStatus::Danger;
                    return true;
                }
            }
            self.reset_danger(reach);
            false
        } else {
            self.generic_less(reach, remain, 1.0)
        }
    }

    fn success_status_less(
        &self,
        amount_max: f64,
        amount_remain: f64,
        ladder: DanExamStatus,
    ) -> DanReachStatus {
        if self.live.after_last_chip {
            // No white blinking at the exam end, and no better success here.
            return DanReachStatus::SuccessOrBetter;
        }
        let percent = if amount_max < 0.0 {
            0.0
        } else {
            100.0 * amount_remain / amount_max
        };
        let better = ladder == DanExamStatus::BetterSuccess;
        if percent >= 10.0 {
            if better {
                DanReachStatus::SuccessOrBetter
            } else {
                DanReachStatus::High
            }
        } else if percent >= 5.0 {
            if better {
                DanReachStatus::NearBetterSuccess
            } else {
                DanReachStatus::NearSuccess
            }
        } else if better {
            DanReachStatus::NearerBetterSuccess
        } else {
            DanReachStatus::NearerSuccess
        }
    }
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
        // OpenTaiko's live Accuracy uses the notes judged so far, not the whole
        // chart (Dan_Cert.GetUpdatedAccuracy).  A failed medley therefore
        // reports the accuracy of the played portion; the final note makes the
        // denominator equal to total_notes.
        DanExamType::Accuracy => {
            let judged = c.perfect + c.good + c.bad;
            if judged == 0 {
                0.0
            } else {
                (c.perfect as f64 * 100.0 + c.good as f64 * 50.0) / judged as f64
            }
        }
        DanExamType::PercentPerfect => {
            let judged = c.perfect + c.good + c.bad;
            if judged == 0 {
                0.0
            } else {
                c.perfect as f64 * 100.0 / judged as f64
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
        if gold.is_some_and(|g| value < g) {
            DanExamStatus::BetterSuccess
        } else if red.is_some_and(|r| value < r) {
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
