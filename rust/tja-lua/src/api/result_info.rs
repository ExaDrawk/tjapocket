//! `LuaResultInfo` (src/Lua/LuaResultInfo.cs): the result of the play that a ROActivity result screen
//! (results_regular, results_dan, results_tower) is activated with. The members and their defaults follow
//! the C# class; the values are filled by the host from the play's result.

use mlua::{Lua, Result, UserData, UserDataFields, UserDataMethods, Value};

use crate::api::color::{color_value, LuaColor};

/// `LuaResultExam`: one dan exam's figures (`GetExam`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultExam {
    pub kind: i64,
    pub range: i64,
    pub value: i64,
    pub amount: i64,
    pub percent: i64,
    pub status: i64,
    /// `previousBestAmount` (-1 when there is no previous best).
    pub previous_best_amount: i64,
    /// The per-song exam figures (`GetSong`), empty for a whole-dan exam.
    pub songs: Vec<Option<ResultExam>>,
}

/// `LuaResultDanSong`: one song of a dan course (`GetDanSong`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultDanSong {
    pub title: String,
    pub subtitle: String,
    pub difficulty: i64,
    pub level: i64,
    pub level_decimal: f64,
    pub good: i64,
    pub ok: i64,
    pub bad: i64,
    pub roll: i64,
}

/// `LuaResultDanGrade`: a dan grade (`DanGrade`, `PreviousNameplateDan`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultDanGrade {
    pub title: String,
    pub gold: bool,
    pub tier: i64,
}

/// `LuaResultInfo`: one player-side result per index (0..5) and the dan / tower / AI fields.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultInfo {
    pub title: String,
    pub subtitle: String,
    pub player_count: i64,
    pub player_side: i64,
    pub good: [i64; 5],
    pub ok: [i64; 5],
    pub bad: [i64; 5],
    pub roll: [i64; 5],
    pub max_combo: [i64; 5],
    pub adlib: [i64; 5],
    pub boom: [i64; 5],
    pub score: [i64; 5],
    pub previous_best_score: [i64; 5],
    /// The play went into the player's save.
    pub saved: [bool; 5],
    pub difficulty: [i64; 5],
    pub gauge: [f64; 5],
    pub gauge_type: [i64; 5],
    pub norma: [f32; 5],
    pub kill_zone: [f32; 5],
    pub clear_type: [i64; 5],
    pub score_rank: [i64; 5],
    pub cleared: [bool; 5],
    /// `GetSpeechText(player, mood)`: the lines per mood.
    pub speech: [Vec<String>; 5],
    pub ai_battle: bool,
    pub ai_sections: Vec<i64>,
    pub tower_type: String,
    pub tower_side: i64,
    pub floor: i64,
    pub total_floors: i64,
    pub lives: i64,
    pub max_lives: i64,
    pub tower_rank: i64,
    pub previous_best_floor: i64,
    pub new_best_floor: bool,
    pub new_best_score: bool,
    pub tired: bool,
    pub bpm: f64,
    pub dan_tick: i64,
    pub dan_tick_color: (u8, u8, u8, u8),
    pub dan_result: i64,
    pub dan_combo: i64,
    pub total_hits: i64,
    pub song_reached: i64,
    pub exam_song: i64,
    pub dan_songs: Vec<ResultDanSong>,
    pub exams: Vec<ResultExam>,
    pub dan_grade_change: i64,
    pub dan_grade: ResultDanGrade,
    pub previous_nameplate_dan: ResultDanGrade,
}

impl Default for ResultInfo {
    /// The C# field initialisers: 1 player, 5 empty player slots, no dan, no tower.
    fn default() -> ResultInfo {
        ResultInfo {
            title: String::new(),
            subtitle: String::new(),
            player_count: 1,
            player_side: 0,
            good: [0; 5],
            ok: [0; 5],
            bad: [0; 5],
            roll: [0; 5],
            max_combo: [0; 5],
            adlib: [0; 5],
            boom: [0; 5],
            score: [0; 5],
            previous_best_score: [0; 5],
            saved: [false; 5],
            difficulty: [0; 5],
            gauge: [0.0; 5],
            gauge_type: [0; 5],
            norma: [0.0; 5],
            kill_zone: [0.0; 5],
            clear_type: [0; 5],
            score_rank: [0; 5],
            cleared: [false; 5],
            speech: Default::default(),
            ai_battle: false,
            ai_sections: Vec::new(),
            tower_type: String::new(),
            tower_side: 0,
            floor: 0,
            total_floors: 0,
            lives: 0,
            max_lives: 0,
            tower_rank: 0,
            previous_best_floor: 0,
            new_best_floor: false,
            new_best_score: false,
            tired: false,
            bpm: 0.0,
            dan_tick: 0,
            dan_tick_color: (255, 255, 255, 255),
            dan_result: 0,
            dan_combo: 0,
            total_hits: 0,
            song_reached: 0,
            exam_song: 0,
            dan_songs: Vec::new(),
            exams: Vec::new(),
            dan_grade_change: 0,
            dan_grade: ResultDanGrade::default(),
            previous_nameplate_dan: ResultDanGrade::default(),
        }
    }
}

/// `At(values, index)`: the value at a valid index, else nil (C# returns the default, a null reference).
fn at<T: Clone, const N: usize>(values: &[T; N], index: i64) -> Option<T> {
    usize::try_from(index)
        .ok()
        .and_then(|i| values.get(i))
        .cloned()
}

fn at_vec<T: Clone>(values: &[T], index: i64) -> Option<T> {
    usize::try_from(index)
        .ok()
        .and_then(|i| values.get(i))
        .cloned()
}

impl UserData for ResultExam {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Type", |_, this| Ok(this.kind));
        fields.add_field_method_get("Range", |_, this| Ok(this.range));
        fields.add_field_method_get("Value", |_, this| Ok(this.value));
        fields.add_field_method_get("Amount", |_, this| Ok(this.amount));
        fields.add_field_method_get(
            "PreviousBestAmount",
            |_, this| Ok(this.previous_best_amount),
        );
        fields.add_field_method_get("Percent", |_, this| Ok(this.percent));
        fields.add_field_method_get("Status", |_, this| Ok(this.status));
        fields.add_field_method_get("IsPerSong", |_, this| Ok(!this.songs.is_empty()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetSong", |_, this, song: i64| {
            Ok(at_vec(&this.songs, song).flatten())
        });
    }
}

impl UserData for ResultDanSong {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Title", |_, this| Ok(this.title.clone()));
        fields.add_field_method_get("Subtitle", |_, this| Ok(this.subtitle.clone()));
        fields.add_field_method_get("Difficulty", |_, this| Ok(this.difficulty));
        fields.add_field_method_get("Level", |_, this| Ok(this.level));
        fields.add_field_method_get("LevelDecimal", |_, this| Ok(this.level_decimal));
        fields.add_field_method_get("Good", |_, this| Ok(this.good));
        fields.add_field_method_get("Ok", |_, this| Ok(this.ok));
        fields.add_field_method_get("Bad", |_, this| Ok(this.bad));
        fields.add_field_method_get("Roll", |_, this| Ok(this.roll));
    }
}

impl UserData for ResultDanGrade {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Title", |_, this| Ok(this.title.clone()));
        fields.add_field_method_get("Gold", |_, this| Ok(this.gold));
        fields.add_field_method_get("Tier", |_, this| Ok(this.tier));
    }
}

impl UserData for ResultInfo {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Title", |_, this| Ok(this.title.clone()));
        fields.add_field_method_get("Subtitle", |_, this| Ok(this.subtitle.clone()));
        fields.add_field_method_get("PlayerCount", |_, this| Ok(this.player_count));
        fields.add_field_method_get("PlayerSide", |_, this| Ok(this.player_side));
        fields.add_field_method_get("IsAIBattle", |_, this| Ok(this.ai_battle));
        fields.add_field_method_get(
            "AISectionCount",
            |_, this| Ok(this.ai_sections.len() as i64),
        );
        fields.add_field_method_get("TowerType", |_, this| Ok(this.tower_type.clone()));
        fields.add_field_method_get("TowerSide", |_, this| Ok(this.tower_side));
        fields.add_field_method_get("ReachedFloor", |_, this| Ok(this.floor));
        fields.add_field_method_get("TotalFloors", |_, this| Ok(this.total_floors));
        fields.add_field_method_get("Lives", |_, this| Ok(this.lives));
        fields.add_field_method_get("MaxLives", |_, this| Ok(this.max_lives));
        fields.add_field_method_get("TowerRank", |_, this| Ok(this.tower_rank));
        fields.add_field_method_get("PreviousBestFloor", |_, this| Ok(this.previous_best_floor));
        fields.add_field_method_get("IsNewBestFloor", |_, this| Ok(this.new_best_floor));
        fields.add_field_method_get("IsNewBestScore", |_, this| Ok(this.new_best_score));
        fields.add_field_method_get("IsTired", |_, this| Ok(this.tired));
        fields.add_field_method_get("Bpm", |_, this| Ok(this.bpm));
        fields.add_field_method_get("DanTick", |_, this| Ok(this.dan_tick));
        fields.add_field_method_get("DanTickColor", |lua, this| {
            let (r, g, b, a) = this.dan_tick_color;
            color_value(lua, LuaColor { r, g, b, a })
        });
        fields.add_field_method_get("DanResult", |_, this| Ok(this.dan_result));
        fields.add_field_method_get("DanCombo", |_, this| Ok(this.dan_combo));
        fields.add_field_method_get("TotalHits", |_, this| Ok(this.total_hits));
        fields.add_field_method_get("DanSongCount", |_, this| Ok(this.dan_songs.len() as i64));
        fields.add_field_method_get("DanSongReached", |_, this| Ok(this.song_reached));
        fields.add_field_method_get("DanExamSong", |_, this| Ok(this.exam_song));
        fields.add_field_method_get("ExamCount", |_, this| Ok(this.exams.len() as i64));
        fields.add_field_method_get("DanGradeChange", |_, this| Ok(this.dan_grade_change));
        fields.add_field_method_get("DanGrade", |_, this| Ok(this.dan_grade.clone()));
        fields.add_field_method_get("PreviousNameplateDan", |_, this| {
            Ok(this.previous_nameplate_dan.clone())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetGoodCount", |_, this, player: i64| {
            Ok(at(&this.good, player))
        });
        methods.add_method("GetOkCount", |_, this, player: i64| {
            Ok(at(&this.ok, player))
        });
        methods.add_method("GetBadCount", |_, this, player: i64| {
            Ok(at(&this.bad, player))
        });
        methods.add_method("GetRollCount", |_, this, player: i64| {
            Ok(at(&this.roll, player))
        });
        methods.add_method("GetMaxCombo", |_, this, player: i64| {
            Ok(at(&this.max_combo, player))
        });
        methods.add_method("GetADLibCount", |_, this, player: i64| {
            Ok(at(&this.adlib, player))
        });
        methods.add_method("GetBoomCount", |_, this, player: i64| {
            Ok(at(&this.boom, player))
        });
        methods.add_method("GetScore", |_, this, player: i64| {
            Ok(at(&this.score, player))
        });
        methods.add_method("GetPreviousBestScore", |_, this, player: i64| {
            Ok(at(&this.previous_best_score, player))
        });
        methods.add_method("IsSaved", |_, this, player: i64| {
            Ok(at(&this.saved, player))
        });
        methods.add_method("GetDifficulty", |_, this, player: i64| {
            Ok(at(&this.difficulty, player))
        });
        methods.add_method("GetGauge", |_, this, player: i64| {
            Ok(at(&this.gauge, player))
        });
        methods.add_method("GetGaugeType", |_, this, player: i64| {
            Ok(at(&this.gauge_type, player))
        });
        methods.add_method("GetNorma", |_, this, player: i64| {
            Ok(at(&this.norma, player).map(f64::from))
        });
        methods.add_method("GetKillZone", |_, this, player: i64| {
            Ok(at(&this.kill_zone, player).map(f64::from))
        });
        methods.add_method("GetClearType", |_, this, player: i64| {
            Ok(at(&this.clear_type, player))
        });
        methods.add_method("GetScoreRank", |_, this, player: i64| {
            Ok(at(&this.score_rank, player))
        });
        methods.add_method("IsCleared", |_, this, player: i64| {
            Ok(at(&this.cleared, player))
        });
        methods.add_method("GetSpeechText", |_, this, (player, mood): (i64, i64)| {
            let lines = usize::try_from(player)
                .ok()
                .and_then(|p| this.speech.get(p));
            Ok(match lines {
                Some(lines) if !lines.is_empty() => {
                    let index = mood.clamp(0, lines.len() as i64 - 1) as usize;
                    lines[index].clone()
                }
                _ => String::new(),
            })
        });
        methods.add_method("GetAISectionEnd", |_, this, section: i64| {
            Ok(at_vec(&this.ai_sections, section))
        });
        methods.add_method("GetDanSong", |_, this, song: i64| {
            Ok(at_vec(&this.dan_songs, song))
        });
        methods.add_method("GetExam", |_, this, exam: i64| {
            Ok(at_vec(&this.exams, exam))
        });
    }
}

/// The `LuaResultInfo` object of a result (the value a ROActivity's `Activate` receives).
pub fn result_info_value(lua: &Lua, info: &ResultInfo) -> Result<Value> {
    Ok(Value::UserData(lua.create_userdata(info.clone())?))
}
