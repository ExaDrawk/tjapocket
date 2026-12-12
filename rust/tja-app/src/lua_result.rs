//! The Lua result screen: the active skin's `results_dan` / `results_regular` ROActivities hosted for the play
//! that just ended. 0.7.0.7 activates them with a `LuaResultInfo` (CStageResult.cs:785-795) and draws the dan
//! background before them (CStageResult.cs:857-863). This file builds that `LuaResultInfo` from the play's
//! `PlayResultTja` (the fields of CStageResult.cs:156-231), hosts the background (`Graphics/7_DanResult`, drawn at
//! (0,0) by its Script.lua), and maps the input the way CStageResult.cs:934-989 does.
//!
//! The skin's Lua is not changed. `open` fails when the skin has no such ROActivity, and the caller keeps the Rust
//! result. This is the same rule as the dan list (`jni_lua_dan.rs`: a failed open is handle 0).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use tja_core::{DanExamResult, DanExamStatus, DanExamType, PlayResultTja};
use tja_lua::api::config::ConfigStore;
use tja_lua::api::input::{InputFrame, InputState, Pad, PadSet};
use tja_lua::api::result_info::{
    result_info_value, ResultDanGrade, ResultDanSong, ResultExam, ResultInfo,
};
use tja_lua::background::{BackgroundState, LuaBackground};
use tja_lua::modules::ModuleHandle;
use tja_lua::{ModuleRegistry, World};
use tja_render::gpu::GpuFrameRecorder;
use tja_render::Frame;
use tja_skin::dan_result::{DanBestCommit, DanPreviousDan};

use crate::lua_dan::LuaDanScreen;
use crate::lua_process::LuaProcess;
use crate::lua_sound::SharedBank;

const LOGICAL_WIDTH: usize = crate::lua_dan::LOGICAL_WIDTH;
const LOGICAL_HEIGHT: usize = crate::lua_dan::LOGICAL_HEIGHT;
const FRAME_SECONDS: f32 = 1.0 / 60.0;
/// The two result ROActivities (CStageResult.cs:1065-1066).
pub const RESULTS_DAN: &str = "results_dan";
pub const RESULTS_REGULAR: &str = "results_regular";

/// What the result stage knows beyond the play itself: the save and the song the play was on
/// (CStageResult.cs:156-231 reads these; the save is not part of `PlayResultTja`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultHost {
    /// `song.ldTitle` (CStageResult.cs:163).
    pub title: String,
    /// `song.ldSubtitle` (CStageResult.cs:164).
    pub subtitle: String,
    /// `OpenTaiko.P1IsBlue() ? 1 : 0` (CStageResult.cs:165).
    pub player_side: i64,
    /// `IsScoreValid[0]`: the play went into the save (CStageResult.cs:197). An Auto play does not.
    pub saved: bool,
    /// `bestBefore[0]?.HighScore ?? 0` (CStageResult.cs:196).
    pub previous_best_score: i64,
    /// `danGradeChange` (CStageResult.cs:198): 0 none, 1 new, 2 better.
    pub dan_grade_change: i64,
    /// `danGrade` (CStageResult.cs:199-201), the title "" when the play earned no grade.
    pub dan_grade: ResultDanGrade,
    /// `nameplateDanBefore` (CStageResult.cs:202-204).
    pub previous_nameplate_dan: ResultDanGrade,
    /// The best amounts before this play (`bestBefore[0].DanExam1..7`, CStageResult.cs:206-217).
    pub previous_exams: Vec<tja_skin::dan_result::DanExamBest>,
}

/// The host figures of a dan play from the dan record commit (`record_dan_best`, CStageResult.cs:199-204 and
/// 420-435): the best before this play, the grade it earned and the nameplate dan before it.
pub fn dan_host(
    title: &str,
    subtitle: &str,
    saved: bool,
    commit: Option<&DanBestCommit>,
) -> ResultHost {
    let mut host = ResultHost {
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        saved,
        ..Default::default()
    };
    let Some(commit) = commit else { return host };
    host.previous_best_score = commit.previous.as_ref().map_or(0, |best| best.score);
    host.previous_exams = commit
        .previous
        .as_ref()
        .map(|best| best.exams.clone())
        .unwrap_or_default();
    host.dan_grade_change = i64::from(commit.grade_change);
    if let (true, Some(grade)) = (commit.grade_change != 0, commit.grade.as_ref()) {
        host.dan_grade = ResultDanGrade {
            title: commit.nameplate_dan.clone().unwrap_or_default(),
            gold: grade.gold,
            tier: i64::from(grade.tier),
        };
    }
    host.previous_nameplate_dan = previous_grade(commit.previous_nameplate_dan.as_ref());
    host
}

fn previous_grade(previous: Option<&DanPreviousDan>) -> ResultDanGrade {
    previous.map_or_else(ResultDanGrade::default, |dan| ResultDanGrade {
        title: dan.title.clone(),
        gold: dan.gold,
        tier: i64::from(dan.tier),
    })
}

/// `Dan_C.ExamType` as the Lua side reads it (Dan-C.cs:201; `Exam.Type`).
fn exam_type_value(kind: DanExamType) -> i64 {
    match kind {
        DanExamType::Gauge => 0,
        DanExamType::JudgePerfect => 1,
        DanExamType::JudgeGood => 2,
        DanExamType::JudgeBad => 3,
        DanExamType::Score => 4,
        DanExamType::Roll => 5,
        DanExamType::Hit => 6,
        DanExamType::Combo => 7,
        DanExamType::Accuracy => 8,
        DanExamType::JudgeAlib => 9,
        DanExamType::JudgeMine => 10,
        DanExamType::PercentPerfect => 12,
    }
}

/// `ExamStatus` in the C# order (Failure, Success, BetterSuccess; the Rust enum keeps the same order).
fn status_value(status: DanExamStatus) -> i64 {
    match status {
        DanExamStatus::Failure => 0,
        DanExamStatus::Success => 1,
        DanExamStatus::BetterSuccess => 2,
    }
}

/// `Dan_C` figures of one entry as `tExamInfo` gives them (CStageResult.cs:234-243): `value` is the threshold,
/// `amount` the count shown for a "more than" exam and what was left for a "less than" exam (red minus the
/// bad notes hit), so the Lua count `Value - Amount` is the bad notes for a "less than" exam.
fn exam_entry(entry: &DanExamResult, saved: Option<i32>) -> ResultExam {
    let red = i64::from(entry.exam.red_value);
    let played = entry.value.max(0.0).round() as i64;
    let less = entry.exam.less;
    // Dan_C.GetDisplayedAmount (Dan-C.cs:135-138): what the bar shows (a "less than" exam shows what is left).
    let amount = if less { (red - played).max(0) } else { played };
    // CStageResult.cs:239-240: the save's best raw amount, shown in the terms of Amount; -1 for none.
    let previous_best_amount = match saved {
        None => -1,
        Some(saved) => {
            let saved = i64::from(saved);
            if less {
                (red - saved).max(0)
            } else {
                saved
            }
        }
    };
    // Dan_C.GetAmountToPercent (Dan-C.cs:118-124): the displayed amount over the red threshold, 1..100,
    // 0 for a zero threshold or nothing shown. Every exam type uses it (results_dan Script.lua:560).
    let percent = if red == 0 || amount == 0 {
        0
    } else {
        ((amount as f64 / red as f64) * 100.0).clamp(1.0, 100.0) as i64
    };
    ResultExam {
        kind: exam_type_value(entry.exam.kind),
        range: i64::from(less),
        value: red,
        amount,
        percent,
        status: status_value(entry.status),
        previous_best_amount,
        songs: Vec::new(),
    }
}

/// The exams of the play, grouped as results_dan shows them (CStageResult.cs:219-229): one tile per exam, a
/// per-song exam with one entry per song (`songs`, null for a song without that exam). The whole-exam figures
/// (the label, the value, the status) are the last reached song's entry: C# `shown = tExamInfo(stPlayRecord.Dan_C[i])`
/// and the record holds the exam the last song played had (Dan_Cert.cs:45, 698), which is what `ReferenceEquals`
/// finds as `ownSong` (CStageResult.cs:223-224). `reached` is the last song the play got to.
fn exam_tiles(
    results: &[DanExamResult],
    song_count: usize,
    reached: Option<usize>,
    previous: &[tja_skin::dan_result::DanExamBest],
) -> Vec<ResultExam> {
    let mut slots: Vec<(i32, bool, Vec<&DanExamResult>)> = Vec::new();
    for entry in results {
        let key = (entry.exam.slot, entry.exam.individual);
        match slots
            .iter_mut()
            .find(|(slot, individual, _)| (*slot, *individual) == key)
        {
            Some((_, _, group)) => group.push(entry),
            None => slots.push((key.0, key.1, vec![entry])),
        }
    }
    // CStageResult.cs:219-229 walks the slots in order (for i in 0..cMaxExam), so the tiles are by
    // slot, not by the order the chart's EXAM lines appear (a per-song EXAM2 can follow EXAM3).
    slots.sort_by_key(|(slot, _, _)| *slot);
    slots
        .into_iter()
        .map(|(slot, individual, group)| {
            // CStageResult.cs:206-217 `tSaved`: the save keeps one best amount per song that has the exam,
            // in the songs' order, so a song's amount is at the number of earlier songs with the exam.
            let saved = |entry: &DanExamResult| -> Option<i32> {
                let best = previous.iter().find(|best| i32::from(best.slot) == slot)?;
                let at = group
                    .iter()
                    .filter(|other| other.song_index < entry.song_index)
                    .count();
                best.amounts.get(at).copied()
            };
            let shown = if individual {
                group
                    .iter()
                    .filter(|entry| reached.is_none_or(|last| entry.song_index <= last))
                    .max_by_key(|entry| entry.song_index)
                    .copied()
                    .unwrap_or(group[0])
            } else {
                group[0]
            };
            let mut tile = exam_entry(shown, saved(shown));
            if individual {
                tile.songs = (0..song_count)
                    .map(|song| {
                        group
                            .iter()
                            .find(|entry| entry.song_index == song)
                            .map(|entry| exam_entry(entry, saved(entry)))
                    })
                    .collect();
            }
            tile
        })
        .collect()
}

/// `LuaResultInfo` of a dan play (CStageResult.cs:156-231, `tDanResultInfo`) from the play's figures.
pub fn dan_result_info(result: &PlayResultTja, host: &ResultHost) -> ResultInfo {
    let mut info = ResultInfo {
        title: host.title.clone(),
        subtitle: host.subtitle.clone(),
        player_count: 1,
        player_side: host.player_side,
        ..Default::default()
    };
    info.good[0] = result.perfect;
    info.ok[0] = result.good;
    info.bad[0] = result.bad;
    info.roll[0] = result.roll_hits;
    info.max_combo[0] = result.max_combo;
    info.adlib[0] = result.adlib;
    info.boom[0] = result.mine;
    info.score[0] = result.score;
    info.previous_best_score[0] = host.previous_best_score;
    info.saved[0] = host.saved;
    info.gauge[0] = result.gauge;
    info.cleared[0] = result.cleared;
    info.total_hits = result.perfect + result.good + result.roll_hits; // chart.nGreat + nGood + GetRoll
    info.dan_combo = if result.bad != 0 {
        0
    } else if result.good != 0 {
        1
    } else {
        2
    };
    info.dan_result = result.dan_overall_status.map_or(0, status_value);
    info.dan_grade_change = host.dan_grade_change;
    info.dan_grade = host.dan_grade.clone();
    info.previous_nameplate_dan = host.previous_nameplate_dan.clone();

    info.dan_songs = result
        .dan_song_results
        .iter()
        .map(|song| ResultDanSong {
            title: if song.title_show {
                "???".into()
            } else {
                song.title.clone()
            },
            subtitle: if song.title_show {
                String::new()
            } else {
                song.subtitle.clone()
            },
            difficulty: i64::from(song.difficulty),
            level: i64::from(song.level),
            // CStageResult.cs:180: a negative decimal means "none", then the level itself.
            level_decimal: song
                .level_decimal
                .filter(|d| *d >= 0.0)
                .unwrap_or(f64::from(song.level)),
            good: song.perfect,
            ok: song.good,
            bad: song.bad,
            roll: song.roll_hits,
        })
        .collect();
    // the chart's DANTICK and DANTICKCOLOR (CStageResult.cs:166-167): every song of the course carries them
    if let Some(song) = result.dan_song_results.first() {
        info.dan_tick = i64::from(song.tick);
        let rgb = song.tick_color.rgb();
        info.dan_tick_color = ((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255);
    }
    let last = result
        .dan_song_reached
        .unwrap_or(result.dan_song_results.len().saturating_sub(1)) as i64;
    info.song_reached = last; // NowShowingNumber (CStageResult.cs:171)
    info.exam_song = last; // NowCymbolShowingNumber (CStageResult.cs:172)
    info.exams = exam_tiles(
        &result.dan_exam_results,
        result.dan_song_results.len(),
        result.dan_song_reached,
        &host.previous_exams,
    );
    info
}

/// `EGaugeType` as the Lua side reads `GaugeType` (HGaugeMethods.cs: NORMAL 0, HARD 1, EXTREME 2).
fn gauge_type_value(gauge: tja_core::GaugeType) -> i64 {
    match gauge {
        tja_core::GaugeType::Normal => 0,
        tja_core::GaugeType::Hard => 1,
        tja_core::GaugeType::Extreme => 2,
    }
}

/// `LuaResultInfo` of a regular play (CStageResult.cs:116-153, `tRegularResultInfo`). Pocket plays one player, so
/// the player-0 fields are the play's. The speech lines are empty: the character's speech text is not read yet.
pub fn regular_result_info(result: &PlayResultTja, host: &ResultHost) -> ResultInfo {
    let facts = &result.regular;
    let mut info = ResultInfo {
        title: host.title.clone(),
        subtitle: host.subtitle.clone(),
        player_count: 1,
        player_side: host.player_side,
        ..Default::default()
    };
    info.good[0] = result.perfect;
    info.ok[0] = result.good;
    info.bad[0] = result.bad;
    info.roll[0] = result.roll_hits;
    info.max_combo[0] = result.max_combo;
    info.adlib[0] = result.adlib;
    info.boom[0] = result.mine;
    info.score[0] = result.score;
    info.previous_best_score[0] = host.previous_best_score;
    info.saved[0] = host.saved;
    info.difficulty[0] = i64::from(facts.difficulty);
    info.gauge[0] = result.gauge;
    info.gauge_type[0] = gauge_type_value(facts.gauge_type);
    info.norma[0] = facts.norma;
    info.kill_zone[0] = facts.kill_zone;
    info.clear_type[0] = i64::from(facts.clear_type);
    info.score_rank[0] = i64::from(facts.score_rank);
    info.cleared[0] = result.cleared;
    info
}

/// The folder of a result's background module (CStageResult.cs:785 and 790: `DANRESULT` and `RESULT`).
fn background_folder(name: &str) -> &'static str {
    if name == RESULTS_DAN {
        "Graphics/7_DanResult"
    } else {
        "Graphics/6_Result"
    }
}

/// What a shared-process result still has to do before its activity runs.
enum Pending {
    /// The process modules are loading (one unit per frame, C#: CStageTransition's Load).
    Load,
}

/// One open result screen. Not `Send` (the World is single-threaded).
pub struct LuaResultScreen {
    process: Rc<LuaProcess>,
    world: Rc<World>,
    _registry: ModuleRegistry,
    module: Option<ModuleHandle>,
    pending: Option<Pending>,
    /// The result given to `activate` while the process was still loading.
    pending_info: Option<ResultInfo>,
    name: &'static str,
    skin: PathBuf,
    lang: String,
    /// The result's background module, made at `activate` (CStageResult.cs:785-786 / 790-793).
    background: Option<LuaBackground>,
    audio: SharedBank,
    logical: Vec<u32>,
    started_ms: Option<f64>,
    last_ms: Option<f64>,
    held: PadSet,
    pending_pressed: PadSet,
    finished: bool,
    /// The frame profile since the last report: the stage's step (the script's input, timing and drawing) and the blit.
    step_time: std::time::Duration,
    blit_time: std::time::Duration,
    frames: u64,
    frames_at_report: u64,
}

impl LuaResultScreen {
    /// Opens the result ROActivity `name` (`results_dan` or `results_regular`) of the skin. Fails when the skin has
    /// no such activity, so the caller keeps the Rust result. The setup is the dan list's (`LuaDanScreen::open`).
    pub fn open(
        skin: &Path,
        global: &Path,
        name: &'static str,
        lang: &str,
        auto_play: bool,
    ) -> Result<LuaResultScreen, String> {
        let process = LuaProcess::standalone(skin, global, lang, None);
        Self::open_in_process(process, skin, name, auto_play, false)
    }

    /// [`LuaResultScreen::open`] in the process-wide runtime: the modules load once per process and
    /// this screen advances the load one unit per frame behind a cover. The caller holds
    /// `lua_process::lock`.
    pub fn open_shared(
        skin: &Path,
        global: &Path,
        name: &'static str,
        lang: &str,
        auto_play: bool,
    ) -> Result<LuaResultScreen, String> {
        let process = LuaProcess::acquire(skin, global, lang, None);
        Self::open_in_process(process, skin, name, auto_play, true)
    }

    fn open_in_process(
        process: Rc<LuaProcess>,
        skin: &Path,
        name: &'static str,
        auto_play: bool,
        staged: bool,
    ) -> Result<LuaResultScreen, String> {
        // the activity folder is checked before the load: a skin without it keeps the Rust result
        if !skin
            .join("Modules")
            .join("ROActivities")
            .join(name)
            .is_dir()
        {
            return Err(format!("the skin has no {name} ROActivity"));
        }
        let world = process.world.clone();
        let store = world.state::<ConfigStore>();
        store.set_language(&world.env().lang);
        store.set_auto_status(0, auto_play);
        let registry = ModuleRegistry::new(world.clone());
        let mut pending = None;
        let module = if staged {
            if process.is_loaded() {
                Some(
                    world
                        .state::<tja_lua::modules::ModuleStore>()
                        .roactivity(name, false)
                        .ok_or_else(|| format!("the skin has no {name} ROActivity"))?,
                )
            } else {
                pending = Some(Pending::Load);
                None
            }
        } else {
            process.run_load_to_end();
            let module = world
                .state::<tja_lua::modules::ModuleStore>()
                .roactivity(name, false)
                .ok_or_else(|| format!("the skin has no {name} ROActivity"))?;
            Some(module)
        };
        let audio = process.audio.clone();
        let lang = world.env().lang.clone();
        Ok(LuaResultScreen {
            process,
            world,
            _registry: registry,
            module,
            pending,
            pending_info: None,
            name,
            skin: skin.to_path_buf(),
            lang,
            background: None,
            audio,
            logical: vec![0; LOGICAL_WIDTH * LOGICAL_HEIGHT],
            started_ms: None,
            last_ms: None,
            held: PadSet::EMPTY,
            pending_pressed: PadSet::EMPTY,
            finished: false,
            step_time: std::time::Duration::ZERO,
            blit_time: std::time::Duration::ZERO,
            frames: 0,
            frames_at_report: 0,
        })
    }

    /// Advances the staged start by one unit. Some(progress) while starting, None when ready.
    fn step_pending(&mut self) -> Option<f32> {
        self.pending.as_ref()?;
        let progress = self.process.load_progress();
        if self.process.step_load() {
            self.pending = None;
            self.module = self
                .world
                .state::<tja_lua::modules::ModuleStore>()
                .roactivity(self.name, false);
            if let Some(info) = self.pending_info.take() {
                if let Err(error) = self.activate_now(&info) {
                    self.world.pop_error("result", error);
                }
            }
        }
        Some(progress)
    }

    /// One cover frame while the screen starts. True when the frame was drawn.
    fn pending_frame(&mut self, gpu: Option<&mut GpuFrameRecorder>, tee: bool) -> bool {
        if self.step_pending().is_none() {
            return false;
        }
        // No Lua-side cover: the process loads behind the app's startup screen.
        let _ = (gpu, tee);
        self.logical.fill(0);
        true
    }

    /// Deactivates the result activity when the screen closes: the module stays loaded in the
    /// shared process for the next screen.
    pub fn close(&mut self) {
        if let Some(module) = self.module.clone() {
            module.borrow_mut().deactivate(());
        }
    }

    /// The voice bank the device's output thread mixes (`nativeLuaResultAudioFill`).
    pub fn audio(&self) -> SharedBank {
        self.audio.clone()
    }

    /// `activate(info)`: the play's result shown from now (CStageResult.cs:788 / 795). While the
    /// shared process is still loading, the info is kept and activated when the load finishes.
    pub fn activate(&mut self, info: &ResultInfo) -> Result<(), String> {
        if self.pending.is_some() || self.module.is_none() {
            self.pending_info = Some(info.clone());
            return Ok(());
        }
        self.activate_now(info)
    }

    fn activate_now(&mut self, info: &ResultInfo) -> Result<(), String> {
        // The speech lines of the player's character (CStageResult.cs:149): the saved character's Metadata.json.
        let mut info = info.clone();
        if self.name == RESULTS_REGULAR {
            let folder = tja_lua::api::savefile::slot_character(&self.world, 0);
            let env = self.world.env();
            info.speech[0] = tja_lua::api::character::speech_lines(&env, &folder, &self.lang);
        }
        let info = &info;
        // CStageResult.cs:785-786 / 790-793: the background is activated with the refreshed state, before the activity.
        let state = BackgroundState {
            player_count: info.player_count,
            p1_is_blue: info.player_side == 1,
            lang: self.lang.clone(),
            is_clear: std::array::from_fn(|player| info.cleared[player]),
            gauge: info.gauge,
            ..Default::default()
        };
        let dir = self.skin.join(background_folder(self.name));
        self.background = Some(LuaBackground::open(&self.world, self.name, dir, state));
        let Some(module) = self.module.clone() else {
            return Err(format!("the skin has no {} ROActivity", self.name));
        };
        let lua = module.borrow().vm.lua.clone();
        let value = result_info_value(&lua, info).map_err(|error| error.to_string())?;
        self.started_ms = None;
        self.last_ms = None;
        module.borrow_mut().activate_yieldable((value,));
        Ok(())
    }

    /// The World the result runs in (the save and the content it reads are the host's: the tests set the save's slot).
    pub fn world(&self) -> &Rc<World> {
        &self.world
    }

    /// The errors and notices the Lua side raised since the last call, for the log (the dan list's
    /// `LuaDanScreen::notices`): a cut-off by the per-call limit is one, so a device log shows it.
    pub fn notices(&self) -> Vec<String> {
        self.world
            .drain_notices()
            .into_iter()
            .map(|n| format!("{}: {}", n.script, n.message))
            .collect()
    }

    /// A pad went down or up (a press between two renders is kept).
    pub fn pad(&mut self, pad: Pad, down: bool) {
        if down {
            self.held.insert(pad);
            self.pending_pressed.insert(pad);
        } else {
            self.held.remove(pad);
        }
    }

    /// True while the shared process load (or the activity's activate) is still running: the frames
    /// drawn meanwhile are the loading cover.
    pub fn is_starting(&self) -> bool {
        self.pending.is_some()
    }

    /// 0..1 of the shared process start (the module load, then the nameplate).
    pub fn start_progress(&self) -> f32 {
        self.process.load_progress()
    }

    /// True once the player left the result (the decide press found nothing left to skip or advance).
    pub fn finished(&self) -> bool {
        self.finished
    }

    /// Runs one frame at `now_ms` and draws it into `out` (`width` x `height`, 0xAARRGGBB): the input first
    /// (CStageResult.cs:934-989), then the background (857-858) and the activity (861-863).
    pub fn render(&mut self, out: &mut [u32], width: usize, height: usize, now_ms: f64) {
        if !self.pending_frame(None, false) {
            self.step(now_ms, None, false);
        }
        let blit_start = std::time::Instant::now();
        LuaDanScreen::blit_logical(&self.logical, out, width, height);
        self.blit_time += blit_start.elapsed();
    }

    /// One frame recorded for the GPU present path: no CPU frame and no blit.
    pub fn render_gpu(&mut self, recorder: &mut GpuFrameRecorder, now_ms: f64) {
        if !self.pending_frame(Some(recorder), false) {
            self.step(now_ms, Some(recorder), false);
        }
    }

    /// One frame that also records its drawing into `recorder` (GPU parity
    /// tests): the drawing runs once and feeds both the CPU and the GPU side.
    pub fn render_tee(
        &mut self,
        recorder: &mut GpuFrameRecorder,
        out: &mut [u32],
        width: usize,
        height: usize,
        now_ms: f64,
    ) {
        if !self.pending_frame(Some(recorder), true) {
            self.step(now_ms, Some(recorder), true);
        }
        LuaDanScreen::blit_logical(&self.logical, out, width, height);
    }

    /// The logical frame last drawn (`render_tee` parity tests).
    pub fn logical(&self) -> &[u32] {
        &self.logical
    }

    /// The frame profile since the previous report, one line: per-frame averages of the stage step (the script's
    /// input, its timing and its drawing) and the blit, with the texture, text and bake sections inside the step.
    /// Resets the sums. It is the same report as the dan list's (`LuaDanScreen::profile_report`).
    pub fn profile_report(&mut self) -> String {
        let frames = (self.frames - self.frames_at_report).max(1) as f64;
        let report = self.world.state::<tja_lua::profile::DrawProfile>().take();
        let per_frame_ms = |time: std::time::Duration| time.as_secs_f64() * 1000.0 / frames;
        let per_frame_calls = |calls: u64| calls as f64 / frames;
        let line = format!(
            "step_ms={:.2} blit_ms={:.2} texture_ms={:.2} texture_calls={:.1} text_ms={:.2} text_calls={:.1} bake_ms={:.2} bake_calls={:.1}",
            per_frame_ms(self.step_time),
            per_frame_ms(self.blit_time),
            per_frame_ms(report.texture.0),
            per_frame_calls(report.texture.1),
            per_frame_ms(report.text.0),
            per_frame_calls(report.text.1),
            per_frame_ms(report.bake.0),
            per_frame_calls(report.bake.1),
        );
        self.step_time = std::time::Duration::ZERO;
        self.blit_time = std::time::Duration::ZERO;
        self.frames_at_report = self.frames;
        line
    }

    fn step(&mut self, now_ms: f64, gpu: Option<&mut GpuFrameRecorder>, tee: bool) {
        let started = *self.started_ms.get_or_insert(now_ms);
        let delta = match self.last_ms {
            Some(last) => ((now_ms - last) / 1000.0) as f32,
            None => FRAME_SECONDS,
        };
        self.last_ms = Some(now_ms);
        let pressed = std::mem::replace(&mut self.pending_pressed, PadSet::EMPTY);
        self.world.state::<InputState>().begin_frame(InputFrame {
            held: self.held,
            pressed,
            ..Default::default()
        });
        self.world
            .set_time((now_ms - started).max(0.0) as i64, delta.max(0.0));
        self.audio
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .script_ms = (now_ms - started).max(0.0);
        let world = self.world.clone();
        let Some(module) = self.module.clone() else {
            return;
        };
        let mut frame = match gpu {
            Some(recorder) if tee => Frame::new_gpu_tee(
                recorder,
                &mut self.logical,
                LOGICAL_WIDTH,
                LOGICAL_HEIGHT,
                0.0,
                0.0,
            ),
            Some(recorder) => Frame::new_gpu(recorder, 0.0, 0.0),
            None => Frame::new(&mut self.logical, LOGICAL_WIDTH, LOGICAL_HEIGHT),
        };
        frame.pixels.fill(0);
        // CStageResult.cs:934-977: a decide press skips the animation (`skip`), else goes on (`advance`, dan only),
        // else leaves once nothing is left to show. The rims swap the verdict and the details (`swap`, 980-989).
        let (decide, swap) = {
            let input = world.state::<InputState>();
            (
                input.pressed(Pad::DECIDE) || input.pressed(Pad::LRED) || input.pressed(Pad::RRED),
                input.pressed(Pad::LBLUE)
                    || input.pressed(Pad::RBLUE)
                    || input.pressed(Pad::LEFT_CHANGE)
                    || input.pressed(Pad::RIGHT_CHANGE),
            )
        };
        let name = self.name;
        let mut background = self.background.as_mut();
        let mut leave = false;
        let step_start = std::time::Instant::now();
        world.scope_frame(&mut frame, || {
            if decide {
                let skipped = module.borrow_mut().call_flag("skip");
                // results_regular was still animating: the background jumps to its end too (CStageResult.cs:943-946)
                if skipped && name == RESULTS_REGULAR {
                    if let Some(bg) = background.as_deref_mut() {
                        bg.skip_anime();
                    }
                }
                let advanced = name == RESULTS_DAN && module.borrow_mut().call_flag("advance");
                leave = !skipped && !advanced;
            }
            if swap && name == RESULTS_DAN {
                module.borrow_mut().call_flag("swap");
            }
            if let Some(bg) = background {
                bg.frame();
            }
            module.borrow_mut().frame();
        });
        self.step_time += step_start.elapsed();
        self.frames += 1;
        if leave {
            self.finished = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tja_core::DanExam;

    fn judge_bad_entry(song: usize, red: i32, bad: f64) -> DanExamResult {
        DanExamResult {
            exam: DanExam {
                slot: 5,
                individual: true,
                kind: DanExamType::JudgeBad,
                red_value: red,
                gold_value: 0,
                less: true,
            },
            song_index: song,
            song_title: String::new(),
            value: bad,
            status: DanExamStatus::BetterSuccess,
        }
    }

    #[test]
    fn a_play_without_ai_battle_gets_the_csharp_defaults() {
        // C# LuaResultInfo starts aiBattle = false, aiSections = [] and tRegularResultInfo only changes them
        // in an AI battle (CStageResult.cs:125-126). Pocket has no AI battle mode, so the defaults are the
        // "not an AI battle" values the skin reads.
        let play = PlayResultTja {
            regular: Default::default(),
            score: 0,
            rank_ceiling: 0,
            perfect: 0,
            good: 0,
            bad: 0,
            roll_hits: 0,
            adlib: 0,
            mine: 0,
            mine_avoid: 0,
            max_combo: 0,
            gauge: 0.0,
            cleared: false,
            total_notes: 0,
            branch: 0,
            full_combo: false,
            all_perfect: false,
            dan_song_results: Vec::new(),
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_song_reached: None,
            dan_overall_status: None,
            dan_notes_total: 0,
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        let info = regular_result_info(&play, &ResultHost::default());
        assert!(!info.ai_battle);
        assert!(info.ai_sections.is_empty());
    }

    #[test]
    fn an_exam_percent_is_the_displayed_amount_over_the_red_threshold() {
        // Dan_C.GetAmountToPercent (Dan-C.cs:118-124): clamp(displayed / red * 100, 1, 100), 0 when empty.
        let entry = |kind, red, played| DanExamResult {
            exam: DanExam {
                slot: 1,
                individual: false,
                kind,
                red_value: red,
                gold_value: 0,
                less: false,
            },
            song_index: 0,
            song_title: String::new(),
            value: played,
            status: DanExamStatus::Failure,
        };
        assert_eq!(
            exam_entry(&entry(DanExamType::JudgeBad, 35, 7.0), None).percent,
            20,
            "7 of 35"
        );
        assert_eq!(
            exam_entry(&entry(DanExamType::JudgeBad, 35, 0.0), None).percent,
            0,
            "nothing hit"
        );
        assert_eq!(
            exam_entry(&entry(DanExamType::Gauge, 92, 100.0), None).percent,
            100,
            "clamped to 100"
        );
        assert_eq!(
            exam_entry(&entry(DanExamType::Gauge, 92, 0.5), None).percent,
            1,
            "clamped up to 1"
        );
        let mut less = entry(DanExamType::JudgeBad, 10, 3.0);
        less.exam.less = true;
        assert_eq!(
            exam_entry(&less, None).percent,
            70,
            "3 hit of a 10 maximum shows the 7 left"
        );
    }

    #[test]
    fn a_per_song_exam_tile_shows_the_last_reached_songs_figures() {
        // three songs with 10, 15 and 25 as the red borders; the play got to song 2 (CStageResult.cs:219-227: the
        // record's exam is the one the last song played had, so its label and whole-exam value are song 2's)
        let entries = [
            judge_bad_entry(0, 10, 0.0),
            judge_bad_entry(1, 15, 0.0),
            judge_bad_entry(2, 25, 0.0),
        ];
        let tiles = exam_tiles(&entries, 3, Some(2), &[]);
        assert_eq!(tiles.len(), 1);
        assert_eq!(
            tiles[0].value, 25,
            "the label is the last reached song's red"
        );
        assert_eq!(tiles[0].songs.len(), 3, "one block per song");
        assert_eq!(
            tiles[0].songs[0].as_ref().map(|song| song.value),
            Some(10),
            "each block keeps its own song's exam"
        );
        assert_eq!(tiles[0].songs[2].as_ref().map(|song| song.value), Some(25));
    }

    #[test]
    fn the_last_reached_song_is_the_reached_one_not_the_last_listed() {
        // the play stopped at song 1: song 2 was never played, so song 1's exam is the one shown
        let entries = [
            judge_bad_entry(0, 10, 0.0),
            judge_bad_entry(1, 15, 0.0),
            judge_bad_entry(2, 25, 0.0),
        ];
        let tiles = exam_tiles(&entries, 3, Some(1), &[]);
        assert_eq!(tiles[0].value, 15);
        assert_eq!(
            exam_tiles(&entries, 3, None, &[])[0].value,
            25,
            "with no reached count the last listed song"
        );
    }

    #[test]
    fn a_saved_best_comes_back_in_the_tiles_terms() {
        use tja_skin::dan_result::DanExamBest;
        // CStageResult.cs:239-240: a "less than" exam shows value - saved (the hit count it leaves room for).
        let entries = [judge_bad_entry(0, 10, 0.0), judge_bad_entry(1, 15, 0.0)];
        let previous = vec![DanExamBest {
            slot: 5,
            individual: true,
            less: true,
            amounts: vec![4, 9],
        }];
        let tiles = exam_tiles(&entries, 2, Some(1), &previous);
        assert_eq!(
            tiles[0].songs[0].as_ref().unwrap().previous_best_amount,
            6,
            "10 - 4"
        );
        assert_eq!(
            tiles[0].songs[1].as_ref().unwrap().previous_best_amount,
            6,
            "15 - 9"
        );
        assert_eq!(
            exam_tiles(&entries, 2, Some(1), &[])[0].songs[0]
                .as_ref()
                .unwrap()
                .previous_best_amount,
            -1
        );
    }

    #[test]
    fn tiles_follow_the_exam_slot_order() {
        // a ten段 chart declares EXAM3 before the per-song EXAM2; CStageResult.cs:219-229 walks slots 1..7,
        // so the result shows EXAM2's tile before EXAM3's.
        let entry = |slot: i32| DanExamResult {
            exam: DanExam {
                slot,
                individual: false,
                kind: DanExamType::JudgeBad,
                red_value: slot,
                gold_value: 0,
                less: true,
            },
            song_index: 0,
            song_title: String::new(),
            value: 0.0,
            status: DanExamStatus::Success,
        };
        let tiles = exam_tiles(&[entry(3), entry(2)], 1, Some(0), &[]);
        assert_eq!(
            tiles.iter().map(|t| t.value).collect::<Vec<_>>(),
            vec![2, 3]
        );
    }
}
