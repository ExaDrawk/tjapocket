//! PLAYSTATE (`LuaPlayStateFunc`): live counters of the current/last play, shared process-wide.
//!
//! The host (gameplay screen) writes [`PlayStateStore`] every frame; Lua only reads it. The derived
//! checks reproduce the C# formulas: gauge clear (`HGaugeMethods.UNSAFE_FastNormaCheck` /
//! `tNormaCheck`), full combo/perfect (`LuaPlayState.cs:71-89`) and the score-reducing mod multiplier
//! (`CModBalancing.tGetModMultiplier`).

use std::cell::Cell;

use mlua::{Lua, Result, Value};

use crate::api::config::ConfigStore;
use crate::ctx::Ctx;

/// `HGaugeMethods.EGaugeType` (src/Helpers/HGaugeMethods.cs:8-12).
pub const GAUGE_NORMAL: i32 = 0;
pub const GAUGE_HARD: i32 = 1;
pub const GAUGE_EXTREME: i32 = 2;

/// `Difficulty` (src/Common/CConstants.cs:5-14).
pub const DIFFICULTY_EASY: i32 = 0;
pub const DIFFICULTY_NORMAL: i32 = 1;
pub const DIFFICULTY_HARD: i32 = 2;
pub const DIFFICULTY_ONI: i32 = 3;
pub const DIFFICULTY_EDIT: i32 = 4;
pub const DIFFICULTY_DAN: i32 = 6;

/// `Exam.Status` (src/Songs/Dan-C.cs:241-254).
pub const DAN_FAILURE: i32 = 0;
pub const DAN_SUCCESS: i32 = 1;
pub const DAN_BETTER_SUCCESS: i32 = 2;

/// One player's live counters and gauge state (what `CChartScore`, `actCombo` and `actGauge` hold).
#[derive(Debug, Default)]
pub struct PlayerPlayState {
    /// `CChartScore.nGreat` / `nGood` / `nMiss` / `nRoll` / `nADLIB` / `nADLIBMiss` / `nMine` /
    /// `nMineAvoid` / `nScore`.
    pub great: Cell<i32>,
    pub good: Cell<i32>,
    pub miss: Cell<i32>,
    pub roll: Cell<i32>,
    pub adlib: Cell<i32>,
    pub adlib_miss: Cell<i32>,
    pub mine: Cell<i32>,
    pub mine_avoid: Cell<i32>,
    pub score: Cell<i32>,
    /// `actCombo.nCurrentCombo[player]`.
    pub combo: Cell<i32>,
    /// Highest combo reached (the combo actor's max, `LuaPlayState.cs:59-69`).
    pub highest_combo: Cell<i32>,
    /// `actGauge.dbCurrentGaugeValue[player]` (0..100).
    pub gauge_value: Cell<f64>,
    /// The chart difficulty being played (a `Difficulty` value; `SongMount.nChoosenSongDifficulty`).
    pub difficulty: Cell<i32>,
    /// The level the gauge rate/damage use (`UNSAFE_PlayLevel`).
    pub level: Cell<i32>,
    /// `HGaugeMethods.EGaugeType` of the player.
    pub gauge_type: Cell<i32>,
    /// The notes of the route the player is on (`nNotesCount_Branch`).
    pub total_notes: Cell<i32>,
    /// `stageGameScreen.IsStageFailed(player)`.
    pub stage_failed: Cell<bool>,
}

/// The process-wide play state (`LuaPlayStateFunc`, LuaPlayState.cs).
pub struct PlayStateStore {
    // Tower (FloorManagement)
    pub last_registered_floor: Cell<i32>,
    pub max_number_of_lives: Cell<i32>,
    pub current_number_of_lives: Cell<i32>,
    pub invincibility_duration_speed_dependent: Cell<f64>,
    pub invincibility_duration: Cell<i32>,
    /// `stageGameScreen.bPreviousPlayWasEndedNormally`.
    pub ended_normally: Cell<bool>,
    /// `actDan.GetResultExamStatus(...)`: [`DAN_FAILURE`], [`DAN_SUCCESS`] or
    /// [`DAN_BETTER_SUCCESS`].
    pub dan_status: Cell<i32>,
    pub players: [PlayerPlayState; 5],
}

impl Default for PlayStateStore {
    fn default() -> PlayStateStore {
        PlayStateStore {
            last_registered_floor: Cell::new(0),
            max_number_of_lives: Cell::new(0),
            current_number_of_lives: Cell::new(0),
            invincibility_duration_speed_dependent: Cell::new(0.0),
            invincibility_duration: Cell::new(0),
            ended_normally: Cell::new(false),
            dan_status: Cell::new(DAN_FAILURE),
            players: std::array::from_fn(|_| PlayerPlayState::default()),
        }
    }
}

crate::single_thread!(PlayStateStore);

impl PlayStateStore {
    pub fn player(&self, player: i32) -> Option<&PlayerPlayState> {
        usize::try_from(player)
            .ok()
            .and_then(|p| self.players.get(p))
    }

    // ---- tower (LuaPlayState.cs:5-9, 91-94) -----------------------------------------------------

    pub fn is_alive(&self) -> bool {
        self.current_number_of_lives.get() > 0
    }

    // ---- general (LuaPlayState.cs:12-18) --------------------------------------------------------

    pub fn was_play_ended_normally(&self) -> bool {
        self.ended_normally.get()
    }

    pub fn was_play_aborted(&self) -> bool {
        !self.ended_normally.get()
    }

    // ---- dan (LuaPlayState.cs:96-123) -----------------------------------------------------------

    pub fn is_pass(&self) -> bool {
        self.dan_status.get() != DAN_FAILURE
    }

    pub fn is_red_pass(&self) -> bool {
        self.dan_status.get() == DAN_SUCCESS
    }

    pub fn is_gold_pass(&self) -> bool {
        self.dan_status.get() == DAN_BETTER_SUCCESS
    }

    /// `LuaPlayState.cs:113-115`.
    pub fn is_dan_clear(&self, config: &ConfigStore) -> bool {
        self.is_pass() && score_multiplier(config, 0) >= 1.0
    }

    /// `LuaPlayState.cs:117-119`.
    pub fn is_dan_full_combo(&self, config: &ConfigStore) -> bool {
        self.is_dan_clear(config)
            && self
                .player(0)
                .is_some_and(|p| p.miss.get() == 0 && p.mine.get() == 0)
    }

    /// `LuaPlayState.cs:121-123`.
    pub fn is_dan_perfect(&self, config: &ConfigStore) -> bool {
        self.is_dan_full_combo(config) && self.player(0).is_some_and(|p| p.good.get() == 0)
    }

    // ---- clear / combo (LuaPlayState.cs:71-89; HGaugeMethods.cs:412-429) ------------------------

    /// `HGaugeMethods.UNSAFE_FastNormaCheck`.
    pub fn is_clear(&self, player: i32) -> bool {
        let Some(state) = self.player(player) else {
            return false;
        };
        let difficulty = state.difficulty.get();
        let gauge = state.gauge_type.get();
        if difficulty == DIFFICULTY_DAN && gauge == GAUGE_NORMAL {
            // "clear while neither the play nor an exam has failed"
            return !state.stage_failed.get() && self.dan_status.get() != DAN_FAILURE;
        }
        let percent = state.gauge_value.get().clamp(0.0, 100.0);
        let killzone = kill_zone_percent(state);
        t_norma_check(difficulty, state.level.get(), gauge, percent, killzone)
    }

    /// `LuaPlayState.cs:76-79`: a clear while the score mod multiplier is below 1.
    pub fn is_assisted_clear(&self, config: &ConfigStore, player: i32) -> bool {
        self.is_clear(player) && score_multiplier(config, player) < 1.0
    }

    /// `LuaPlayState.cs:81-84`.
    pub fn is_full_combo(&self, config: &ConfigStore, player: i32) -> bool {
        if !self.is_clear(player) || self.is_assisted_clear(config, player) {
            return false;
        }
        self.player(player)
            .is_some_and(|p| p.miss.get() == 0 && p.mine.get() == 0)
    }

    /// `LuaPlayState.cs:86-89`.
    pub fn is_perfect(&self, config: &ConfigStore, player: i32) -> bool {
        self.is_full_combo(config, player) && self.player(player).is_some_and(|p| p.good.get() == 0)
    }

    /// `CModBalancing.tGetMultiplier(SCORE, player)` (`CModBalancing.cs:40-47`).
    pub fn score_multiplier(&self, config: &ConfigStore, player: i32) -> f64 {
        score_multiplier(config, player)
    }
}

/// `CModBalancing.tGetModMultiplier(EBalancingType.SCORE, player)`.
fn score_multiplier(config: &ConfigStore, player: i32) -> f64 {
    // tGetSongSpeedFactor: min(1, min(2, speed / 20) ^ 1.3)
    let compare = (f64::from(config.song_speed()) / 20.0).min(2.0);
    let speed = compare.powf(1.3).min(1.0);
    // tGetJustFactor: Safe (2) scores 0.6
    let just = if config.justice_mod(player) == 2 {
        0.6
    } else {
        1.0
    };
    // tGetTimingFactor: only looser-than-Normal reduces the score
    let zone = f64::from(config.timing_zone(player) - 2);
    let timing = if zone < 0.0 { 1.0 + 0.2 * zone } else { 1.0 };
    (speed * just * timing).min(1.0)
}

/// `HGaugeMethods.UNSAFE_KillZonePercent` / `tHardGaugeGetKillscreenRatio` (HGaugeMethods.cs:92-99,
/// 445-463): only the Extreme gauge has a kill zone.
fn kill_zone_percent(state: &PlayerPlayState) -> f64 {
    if state.gauge_type.get() != GAUGE_EXTREME || state.total_notes.get() <= 0 {
        return 0.0;
    }
    let ratio = (f64::from(state.great.get()) / f64::from(state.total_notes.get())).clamp(0.0, 1.0);
    ratio * gauge_norma(state.difficulty.get(), state.level.get())
}

/// `HGaugeMethods.tNormaCheck` (HGaugeMethods.cs:130-138).
fn t_norma_check(difficulty: i32, level: i32, gauge: i32, percent: f64, killzone: f64) -> bool {
    let percent = percent.clamp(0.0, 100.0);
    if (gauge == GAUGE_HARD || gauge == GAUGE_EXTREME) && percent > killzone {
        return true;
    }
    gauge == GAUGE_NORMAL && percent >= gauge_norma(difficulty, level)
}

/// `HGaugeMethods.tGetCurrentGaugeNorma` / `tGaugeGetValue` (HGaugeMethods.cs:51-63, 67-78,
/// 107-108).
fn gauge_norma(difficulty: i32, level: i32) -> f64 {
    let mut norma = match difficulty {
        DIFFICULTY_EASY => 60.0,
        DIFFICULTY_NORMAL | DIFFICULTY_HARD => 70.0,
        DIFFICULTY_ONI | DIFFICULTY_EDIT => 80.0,
        _ => 6.5, // tGaugeGetValue's fallback
    };
    match level.min(13) {
        11 => norma = 88.0,
        12 => norma = 92.0,
        13 => norma = 96.0,
        _ => {}
    }
    norma
}

fn int_arg(value: &Value) -> i32 {
    match value {
        Value::Integer(v) => *v as i32,
        Value::Number(v) => *v as i32,
        Value::String(s) => s.to_string_lossy().trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// Registers `PLAYSTATE` (LuaPlayState.cs).
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;
    let methods = lua.create_table()?;

    macro_rules! method {
        ($name:literal, |$c:ident, $lua:ident, $($arg:ident : $ty:ty),+| $body:expr) => {{
            let context = ctx.clone();
            let f = lua.create_function(move |lua, (_this, $($arg),+): (Value, $($ty),+)| {
                #[allow(unused_variables)]
                let $c = &context;
                #[allow(unused_variables)]
                let $lua = lua;
                $body
            })?;
            methods.raw_set($name, f)?;
        }};
        ($name:literal, |$c:ident, $lua:ident| $body:expr) => {{
            let context = ctx.clone();
            let f = lua.create_function(move |lua, _this: Value| {
                #[allow(unused_variables)]
                let $c = &context;
                #[allow(unused_variables)]
                let $lua = lua;
                $body
            })?;
            methods.raw_set($name, f)?;
        }};
    }

    // ---- general (LuaPlayState.cs:20-54) ----
    method!("WasPlayEndedNormally", |c, lua| Ok(c
        .world()
        .state::<PlayStateStore>()
        .was_play_ended_normally()));
    method!("WasPlayAborted", |c, lua| Ok(c
        .world()
        .state::<PlayStateStore>()
        .was_play_aborted()));
    method!("GetGoodCount", |c, lua, player: Value| Ok(count(
        c,
        int_arg(&player),
        |p| p.great.get()
    )));
    method!("GetOkCount", |c, lua, player: Value| Ok(count(
        c,
        int_arg(&player),
        |p| p.good.get()
    )));
    method!("GetBadCount", |c, lua, player: Value| Ok(count(
        c,
        int_arg(&player),
        |p| p.miss.get()
    )));
    method!("GetRollCount", |c, lua, player: Value| Ok(count(
        c,
        int_arg(&player),
        |p| p.roll.get()
    )));
    method!("GetADLibCount", |c, lua, player: Value| Ok(count(
        c,
        int_arg(&player),
        |p| p.adlib.get()
    )));
    method!("GetMissedADLibCount", |c, lua, player: Value| Ok(count(
        c,
        int_arg(&player),
        |p| p.adlib_miss.get()
    )));
    method!("GetBoomCount", |c, lua, player: Value| Ok(count(
        c,
        int_arg(&player),
        |p| p.mine.get()
    )));
    method!("GetAvoidedBoomCount", |c, lua, player: Value| Ok(count(
        c,
        int_arg(&player),
        |p| p.mine_avoid.get()
    )));
    method!("GetScore", |c, lua, player: Value| Ok(count(
        c,
        int_arg(&player),
        |p| p.score.get()
    )));
    method!("GetCombo", |c, lua, player: Value| Ok(count(
        c,
        int_arg(&player),
        |p| p.combo.get()
    )));
    method!("GetHighestCombo", |c, lua, player: Value| Ok(count(
        c,
        int_arg(&player),
        |p| p.highest_combo.get()
    )));

    // ---- clear / combo (LuaPlayState.cs:71-94) ----
    method!("IsClear", |c, lua, player: Value| Ok(c
        .world()
        .state::<PlayStateStore>()
        .is_clear(int_arg(&player))));
    method!("IsAssistedClear", |c, lua, player: Value| {
        let store = c.world().state::<PlayStateStore>();
        let config = c.world().state::<ConfigStore>();
        Ok(store.is_assisted_clear(&config, int_arg(&player)))
    });
    method!("IsFullCombo", |c, lua, player: Value| {
        let store = c.world().state::<PlayStateStore>();
        let config = c.world().state::<ConfigStore>();
        Ok(store.is_full_combo(&config, int_arg(&player)))
    });
    method!("IsPerfect", |c, lua, player: Value| {
        let store = c.world().state::<PlayStateStore>();
        let config = c.world().state::<ConfigStore>();
        Ok(store.is_perfect(&config, int_arg(&player)))
    });
    method!("IsAlive", |c, lua| Ok(c
        .world()
        .state::<PlayStateStore>()
        .is_alive()));

    // ---- dan (LuaPlayState.cs:96-123) ----
    method!("IsPass", |c, lua| Ok(c
        .world()
        .state::<PlayStateStore>()
        .is_pass()));
    method!("IsRedPass", |c, lua| Ok(c
        .world()
        .state::<PlayStateStore>()
        .is_red_pass()));
    method!("IsGoldPass", |c, lua| Ok(c
        .world()
        .state::<PlayStateStore>()
        .is_gold_pass()));
    method!("IsDanClear", |c, lua| {
        let store = c.world().state::<PlayStateStore>();
        let config = c.world().state::<ConfigStore>();
        Ok(store.is_dan_clear(&config))
    });
    method!("IsDanFullCombo", |c, lua| {
        let store = c.world().state::<PlayStateStore>();
        let config = c.world().state::<ConfigStore>();
        Ok(store.is_dan_full_combo(&config))
    });
    method!("IsDanPerfect", |c, lua| {
        let store = c.world().state::<PlayStateStore>();
        let config = c.world().state::<ConfigStore>();
        Ok(store.is_dan_perfect(&config))
    });

    // ---- tower properties (LuaPlayState.cs:5-9) ----
    let c = ctx.clone();
    let properties = lua.create_table()?;
    properties.raw_set(
        "__index",
        lua.create_function(move |_lua, (_, key): (Value, String)| {
            let store = c.world().state::<PlayStateStore>();
            Ok(match key.as_str() {
                "LastRegisteredFloor" => {
                    Value::Integer(i64::from(store.last_registered_floor.get()))
                }
                "MaxNumberOfLives" => Value::Integer(i64::from(store.max_number_of_lives.get())),
                "CurrentNumberOfLives" => {
                    Value::Integer(i64::from(store.current_number_of_lives.get()))
                }
                "InvincibilityDurationSpeedDependent" => {
                    Value::Number(store.invincibility_duration_speed_dependent.get())
                }
                "InvincibilityDuration" => {
                    Value::Integer(i64::from(store.invincibility_duration.get()))
                }
                name => match methods.raw_get::<Option<Value>>(name)? {
                    Some(value) => value,
                    None => Value::Nil,
                },
            })
        })?,
    )?;
    table.set_metatable(Some(properties))?;
    lua.globals().set("PLAYSTATE", table)
}

fn count(ctx: &Ctx, player: i32, field: impl Fn(&PlayerPlayState) -> i32) -> i32 {
    ctx.world()
        .state::<PlayStateStore>()
        .player(player)
        .map_or(0, field)
}

/// Every C# member is implemented; kept for the crate-wide unsupported listing contract.
pub fn unsupported_members() -> &'static [&'static str] {
    &[]
}
