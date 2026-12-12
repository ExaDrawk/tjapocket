//! CONFIG / THEME / PLAYSTATE against the C# semantics and a real OpenTaiko skin when present.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tja_lua::api::config::{ConfigChange, ConfigStore};
use tja_lua::api::playstate::{
    PlayStateStore, DAN_BETTER_SUCCESS, DAN_FAILURE, DAN_SUCCESS, GAUGE_EXTREME,
};
use tja_lua::api::theme::ThemeState;
use tja_lua::lifecycle::Stage;
use tja_lua::{Ctx, Env, ScriptInfo, ScriptKind, ScriptVm, World};

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Tree {
        let root =
            std::env::temp_dir().join(format!("tja-lua-settings-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("skin")).unwrap();
        Tree { root }
    }
    fn skin(&self) -> PathBuf {
        self.root.join("skin")
    }
    fn write(&self, rel: &str, text: &str) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn world(&self) -> Rc<World> {
        World::new(Env::new(self.skin()))
    }
    fn stage(&self, world: &Rc<World>, name: &str, script: &str) -> tja_lua::StageHandle {
        let dir = self.skin().join("Modules/Stages").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Script.lua"), script).unwrap();
        Stage::load(world, name, dir, false)
    }
    /// A world whose skin folder is something else (the real skin).
    fn world_with_skin(&self, skin: PathBuf) -> Rc<World> {
        World::new(Env {
            skin_dir: skin,
            global_dir: None,
            resolution: (1920, 1080),
            lang: "en".into(),
        })
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn logs(world: &World) -> Vec<String> {
    world
        .drain_logs()
        .into_iter()
        .map(|line| line.trim_start_matches("<Lua Log>: ").to_string())
        .collect()
}

fn run_on_start(stage: &tja_lua::StageHandle) {
    stage.borrow_mut().begin_on_start();
    while stage.borrow_mut().step_on_start().is_some() {}
}

fn ro_module(world: &Rc<World>, dir: &Path, script: &str) {
    let ctx = Ctx::new(
        world.clone(),
        ScriptInfo::new(ScriptKind::ROActivity, "ro", dir, false),
    );
    let vm = ScriptVm::new(ctx, &[], "", |_, _| Ok(()));
    vm.lua.load(script).set_name("ro/script").exec().unwrap();
}

/// The OpenTaiko 0.7.0.7 skin the dan screens are verified against, or `None` outside the repo
/// (the work copy) — the tests then skip.
fn real_skin() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("TJA_POCKET_SKIN") {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return Some(path);
        }
    }
    let path = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("System")
        .join("Open-World Memories");
    path.is_dir().then_some(path)
}

// ---- CONFIG ------------------------------------------------------------------------------------

#[test]
fn config_defaults_match_cconfigini() {
    let config = ConfigStore::default();
    assert_eq!(config.language(), "en");
    assert_eq!(config.player_count(), 1);
    assert!(!config.ai_battle_mode());
    assert_eq!(config.ai_level(), 1);
    assert!(config.modern_scoring());
    assert_eq!(config.legacy_scoring(), 2);
    assert_eq!(config.default_course(0), 1);
    assert_eq!(config.song_speed(), 20);
    assert_eq!(config.scroll_speed(0), 9);
    assert_eq!(config.timing_zone(0), 2);
    assert_eq!(config.game_type(0), 0);
    assert_eq!(config.random_mod(0), 0);
    assert_eq!(config.fun_mod(0), 0);
    assert_eq!(config.stealth_mod(0), 0);
    assert_eq!(config.justice_mod(0), 0);
    assert_eq!(config.special_mod(0), 0);
    assert!(!config.auto_status(0));
    assert_eq!(config.master_volume(), 20);
    assert_eq!(config.sound_effect_volume(), 80);
    assert_eq!(config.voice_volume(), 90);
    assert_eq!(config.song_volume(), 90);
    assert_eq!(config.preview_volume(), 90);
    // out-of-range players read the C# defaults
    assert_eq!(config.scroll_speed(-1), 9);
    assert_eq!(config.scroll_speed(9), 9);
    assert_eq!(config.timing_zone(9), 2);
    assert!(!config.auto_status(9));
    assert_eq!(config.game_type(9), 0);
    assert_eq!(config.default_course(9), 1);
}

#[test]
fn config_store_clamps_and_records() {
    let config = ConfigStore::default();
    config.set_song_speed(999);
    assert_eq!(config.song_speed(), 200);
    config.set_song_speed(1);
    assert_eq!(config.song_speed(), 2);
    config.set_scroll_speed(0, -4);
    assert_eq!(config.scroll_speed(0), 0);
    config.set_scroll_speed(0, 500);
    assert_eq!(config.scroll_speed(0), 99);
    config.set_timing_zone(0, 9);
    assert_eq!(config.timing_zone(0), 4);
    config.set_justice_mod(0, 9);
    assert_eq!(config.justice_mod(0), 2);
    config.set_ai_level(0);
    assert_eq!(config.ai_level(), 1);
    config.set_player_count(9); // ignored
    assert_eq!(config.player_count(), 1);
    config.set_player_count(4);
    assert_eq!(config.player_count(), 4);
    config.set_ai_battle_mode(true);
    assert_eq!(config.player_count(), 2); // nPlayerCount is 2 in AI battle mode
    config.set_ai_battle_mode(false);
    config.set_default_course(0, 99);
    assert_eq!(config.default_course(0), 5); // Difficulty.Edit + 1
    config.set_game_type(0, 7); // not a defined EGameType: ignored
    assert_eq!(config.game_type(0), 0);
    config.set_game_type(0, 1);
    assert_eq!(config.game_type(0), 1);
    config.set_special_mod(0, 1);
    assert_eq!(config.special_mod(0), 1);
    assert!(config.auto_status(0));
    config.set_special_mod(0, 3);
    assert_eq!(config.special_mod(0), 3);
    assert!(!config.auto_status(0));
    config.set_replay_mode(0, true);
    assert!(config.auto_status(0));

    // GetModFlags packs 7 bytes: scroll, stealth, random, song speed, timing, justice, unused, fun.
    config.set_scroll_speed(1, 12);
    config.set_stealth_mod(1, 2);
    config.set_random_mod(1, 3);
    config.set_song_speed(30);
    config.set_timing_zone(1, 0);
    config.set_justice_mod(1, 1);
    config.set_fun_mod(1, 4);
    let flags = config.mod_flags(1);
    assert_eq!(flags.to_le_bytes(), [12, 2, 3, 30, 0, 1, 0, 4]);

    config.set_scroll_speed(1, 0);
    config.set_song_speed(20);
    config.set_mod_flags(1, flags);
    assert_eq!(config.scroll_speed(1), 12);
    assert_eq!(config.song_speed(), 30);

    assert!(config.revision() > 0);
    let changes: Vec<ConfigChange> = config.drain_changes();
    assert!(changes.iter().any(|change| change.member == "SongSpeed"));
    assert!(changes
        .windows(2)
        .all(|pair| pair[0].revision < pair[1].revision));
    assert!(config.drain_changes().is_empty());
}

#[test]
fn config_lua_surface() {
    let tree = Tree::new("config");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "c",
        r#"
        function onStart()
            debugLog(CONFIG.PlayerCount .. "|" .. CONFIG.SongSpeed .. "|" .. CONFIG.MasterVolume .. "|" .. CONFIG.Language)
            debugLog(CONFIG:GetScrollSpeed(0) .. "|" .. CONFIG:GetTimingZone(0) .. "|" .. tostring(CONFIG:GetAutoStatus(0)))
            CONFIG.PlayerCount = 3
            CONFIG.SongSpeed = 999
            CONFIG.AILevel = 0
            CONFIG:SetScrollSpeed(1, -5)
            CONFIG:SetTimingZone(0, 9)
            CONFIG:SetAutoStatus(0, true)
            debugLog(CONFIG.PlayerCount .. "|" .. CONFIG.SongSpeed .. "|" .. CONFIG.AILevel .. "|" .. CONFIG:GetScrollSpeed(1) .. "|" .. CONFIG:GetTimingZone(0) .. "|" .. tostring(CONFIG:GetAutoStatus(0)))
            debugLog(string.format("%.2f|%.2f|%d", CONFIG.SONGSPEED:ToActual(CONFIG.SongSpeed), CONFIG.SCROLLSPEED:ToActual(9), CONFIG.SONGSPEED:FromActual(0.5)))
            CONFIG.SongSpeed = 20
            CONFIG:SetScrollSpeed(1, 12)
            CONFIG:SetStealthMod(1, 2)
            CONFIG:SetRandomMod(1, 3)
            CONFIG:SetTimingZone(1, 0)
            CONFIG:SetJusticeMod(1, 1)
            CONFIG:SetFunMod(1, 4)
            local flags = CONFIG:GetModFlags(1)
            local state = CONFIG:ModFlagsToState(flags)
            debugLog(state.ScrollSpeed .. "|" .. state.StealthMod .. "|" .. state.RandomMod .. "|" .. state.SongSpeed .. "|" .. state.TimingZone .. "|" .. state.JusticeMod .. "|" .. state.FunMod)
            debugLog(tostring(CONFIG:ModFlagsFromState(state) == flags))
            debugLog(CONFIG:GetGameType(9) .. "|" .. CONFIG:GetDefaultCourse(9) .. "|" .. CONFIG.GAMETYPE.Konga .. "|" .. CONFIG.TIMINGZONE.Loose .. "|" .. CONFIG.RANDOM.MirrorRandom)
        end
        "#,
    );
    run_on_start(&stage);
    assert!(!stage.borrow().is_crashed());
    assert_eq!(
        logs(&world),
        vec![
            "1|20|20|en".to_string(),
            "9|2|false".to_string(),
            "3|200|1|0|4|true".to_string(),
            // song speed 200 -> 10.00x, scroll 9 -> 1.00x, FromActual(0.5) -> 10
            "10.00|1.00|10".to_string(),
            "12|2|3|20|0|1|4".to_string(),
            "true".to_string(),
            "0|1|1|-2|4".to_string(),
        ]
    );
    let store = world.state::<ConfigStore>();
    assert_eq!(store.player_count(), 3);
    assert_eq!(store.song_speed(), 20);
}

#[test]
fn config_in_read_only_module_blocks_writes() {
    let tree = Tree::new("config-ro");
    let world = tree.world();
    ro_module(
        &world,
        &tree.skin(),
        r#"
        CONFIG.PlayerCount = 4
        CONFIG.SongSpeed = 50
        CONFIG:SetScrollSpeed(0, 50)
        debugLog(CONFIG.PlayerCount .. "|" .. CONFIG.SongSpeed .. "|" .. CONFIG:GetScrollSpeed(0))
        local ok, err = pcall(function() CONFIG.Language = "ja" end)
        debugLog(tostring(ok))
        "#,
    );
    assert_eq!(
        logs(&world),
        vec!["1|20|9".to_string(), "false".to_string()]
    );
    let store = world.state::<ConfigStore>();
    assert_eq!(store.player_count(), 1);
    assert_eq!(store.song_speed(), 20);
    assert_eq!(store.scroll_speed(0), 9);
    let notices: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|notice| notice.message)
        .collect();
    assert_eq!(notices.len(), 3);
    assert!(notices[0].contains("'CONFIG.PlayerCount'"));
    assert!(notices[1].contains("'CONFIG.SongSpeed'"));
    assert!(notices[2].contains("'CONFIG.SetScrollSpeed'"));
}

// ---- THEME -------------------------------------------------------------------------------------

#[test]
fn theme_resolution_and_missing_skin() {
    let tree = Tree::new("theme-empty");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "t",
        r#"
        function onStart()
            local r = THEME:GetResolution()
            debugLog(string.format("%d", r.X) .. "x" .. string.format("%d", r.Y))
            debugLog(THEME:GetSkinString("DANSELECT_STANDARD"))
            debugLog(tostring(THEME:GetDefinitionCount()))
            debugLog(tostring(THEME:GetJudgeFrames()) .. "|" .. tostring(THEME:GetNotesSkinFile("judges", "Judge.png")))
            debugLog(tostring(THEME:SetThemeSetting("anything", "1")))
            debugLog(tostring(THEME:GetThemeSetting("anything")))
        end
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec![
            "1920x1080".to_string(),
            "[LOCALE NOT FOUND: DANSELECT_STANDARD]".to_string(),
            "0".to_string(),
            "5|".to_string(),
            "false".to_string(),
            "".to_string(),
        ]
    );
}

#[test]
fn theme_read_only_module_blocks_setting_writes() {
    let tree = Tree::new("theme-ro");
    let world = tree.world();
    tree.write(
        "skin/ThemeSettings.json",
        r#"{"settings":[{"id":"flag","type":"bool","scope":"global","default":"1"}]}"#,
    );
    ro_module(
        &world,
        &tree.skin(),
        r#"
        debugLog(tostring(THEME:SetThemeSetting("flag", "0")))
        debugLog(THEME:GetThemeSetting("flag"))
        "#,
    );
    assert_eq!(logs(&world), vec!["false".to_string(), "1".to_string()]);
    let notices: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|notice| notice.message)
        .collect();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].contains("'THEME.SetThemeSetting'"));
}

#[test]
fn theme_reads_the_real_skin() {
    let Some(skin) = real_skin() else {
        eprintln!("Open-World Memories skin not found: skipping");
        return;
    };
    let tree = Tree::new("theme-real");
    let world = tree.world_with_skin(skin.clone());
    let stage = tree.stage(
        &world,
        "t",
        r#"
        function onStart()
            local r = THEME:GetResolution()
            debugLog(string.format("%d", r.X) .. "x" .. string.format("%d", r.Y))
            debugLog(THEME:GetSkinString("DANSELECT_STANDARD"))
            debugLog(THEME:GetSkinString("NO_SUCH_KEY"))
            debugLog(THEME:GetThemeSetting("songselect_mouse") .. "|" .. THEME:GetThemeSetting("songselect_key_sort") .. "|" .. THEME:GetThemeSetting("event_mode"))
            debugLog(tostring(THEME:SetThemeSetting("songselect_mouse", "0")) .. "|" .. THEME:GetThemeSetting("songselect_mouse"))
            debugLog(tostring(THEME:SetThemeSetting("no_such_id", "x")))
            debugLog(THEME:GetDefinitionCount() .. "|" .. THEME:GetDefinitionId(0) .. "|" .. THEME:GetDefinitionType(8) .. "|" .. THEME:GetDefinitionScope(0))
            debugLog(THEME:GetNotesSkinFile("judges", "Judge.png"))
            debugLog(tostring(THEME:GetJudgeFrames()))
            THEME:SetThemeSettingForPlayer("songselect_mouse", 0, "0")
            debugLog(THEME:GetThemeSettingForPlayer("songselect_mouse", 0) .. "|" .. THEME:GetThemeSetting("songselect_mouse") .. "|" .. THEME:GetThemeSettingForPlayer("songselect_key_sort", 0))
        end
        "#,
    );
    run_on_start(&stage);
    assert!(!stage.borrow().is_crashed());
    assert_eq!(
        logs(&world),
        vec![
            "1920x1080".to_string(),
            "Standard Dan Challenge".to_string(),
            "[LOCALE NOT FOUND: NO_SUCH_KEY]".to_string(),
            // songselect_mouse = 1, songselect_key_sort keeps its skin default (Space), event_mode = 0
            "1|Space|0".to_string(),
            "true|0".to_string(),
            "false".to_string(),
            "21|songselect_mouse|key|global".to_string(),
            "5_Game/Judges Skin/1/Judge.png".to_string(),
            "7".to_string(),
            "0|0|Space".to_string(),
        ]
    );
    let theme = world.state::<ThemeState>();
    let changes = theme.drain_changes();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].id, "songselect_mouse");
    assert_eq!(changes[1].save_id, Some(0));

    // the active language wins, then the skin's DefaultLocale (en)
    let ja = tree.world_with_skin(skin);
    ja.env_mut().lang = "ja".into();
    let stage = tree.stage(
        &ja,
        "ja",
        r#"
        function onStart()
            debugLog(THEME:GetSkinString("DANSELECT_STANDARD"))
            debugLog(THEME:GetSkinString("NO_SUCH_KEY"))
        end
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&ja),
        vec![
            "通常段位認定".to_string(),
            "[LOCALE NOT FOUND: NO_SUCH_KEY]".to_string()
        ]
    );
}

/// A `key` setting returns its skin default when nothing is stored, like C# `DBThemeSettings.GetSetting`
/// (DBThemeSettings.cs:88-94), so the skin's shortcuts work with a keyboard; an explicit binding wins.
#[test]
fn an_unset_key_setting_returns_its_default_and_an_explicit_binding_wins() {
    let tree = Tree::new("theme-key");
    tree.write(
        "skin/ThemeSettings.json",
        r#"{"settings":[{"id":"shortcut","type":"key","scope":"global","default":"Space"}]}"#,
    );
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "t",
        r#"
        function onStart()
            debugLog("[" .. THEME:GetThemeSetting("shortcut") .. "]")
            THEME:SetThemeSetting("shortcut", "LeftControl")
            debugLog("[" .. THEME:GetThemeSetting("shortcut") .. "]")
            THEME:SetThemeSettingForPlayer("shortcut", 0, "F2")
            debugLog("[" .. THEME:GetThemeSettingForPlayer("shortcut", 0) .. "]")
        end
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec![
            "[Space]".to_string(),
            "[LeftControl]".to_string(),
            "[F2]".to_string()
        ]
    );
}

/// The shortcut-list key is the PC-only keyboard display: with nothing stored it reads `""` so the helper
/// line and the panel stay hidden, while the other `key` settings keep their defaults.
#[test]
fn the_shortcut_list_key_is_hidden_but_the_other_keys_keep_their_defaults() {
    let tree = Tree::new("theme-key-help");
    tree.write(
        "skin/ThemeSettings.json",
        r#"{"settings":[
            {"id":"songselect_key_help","type":"key","scope":"global","default":"Tab"},
            {"id":"songselect_key_favorite","type":"key","scope":"global","default":"LeftControl"},
            {"id":"songselect_key_favorites_folder","type":"key","scope":"global","default":"F2"}
        ]}"#,
    );
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "t",
        r#"
        function onStart()
            debugLog("[" .. THEME:GetThemeSetting("songselect_key_help") .. "]")
            debugLog("[" .. THEME:GetThemeSetting("songselect_key_favorite") .. "]")
            debugLog("[" .. THEME:GetThemeSettingForPlayer("songselect_key_favorites_folder", 0) .. "]")
        end
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec![
            "[]".to_string(),
            "[LeftControl]".to_string(),
            "[F2]".to_string()
        ]
    );
}

#[test]
fn theme_definitions_and_values_from_files() {
    let tree = Tree::new("theme-files");
    // legacy single-file locale + a folder with two files (last one wins a duplicate), comments and
    // a trailing comma, a BOM, and a default locale other than the UI language.
    tree.write("skin/SkinConfig.ini", "DefaultLocale=ja\n");
    tree.write(
        "skin/Locales/en.json",
        "\u{feff}{\n  // single-file skin\n  \"Entries\": { \"HELLO\": \"Hello\", \"ONLY_EN\": \"English\" },\n}\n",
    );
    tree.write(
        "skin/Locales/ja/a.json",
        r#"{"Entries":{"HELLO":"こんにちは"}}"#,
    );
    tree.write(
        "skin/Locales/ja/b.json",
        r#"{"Entries":{"HELLO":"やあ","ONLY_JA":"日本語"}}"#,
    );
    tree.write(
        "skin/ThemeSettings.json",
        r#"{
          "sections": { "one": { "strings": { "default": "One" } } },
          "settings": [
            { "id": "flag", "type": "bool", "scope": "global", "default": "1" },
            { "id": "count", "type": "int", "scope": "global", "default": "3", "session": true },
            { "id": "per_save", "type": "string", "scope": "save", "default": "d" }
          ]
        }"#,
    );
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "t",
        r#"
        function onStart()
            debugLog(THEME:GetSkinString("HELLO") .. "|" .. THEME:GetSkinString("ONLY_EN") .. "|" .. THEME:GetSkinString("ONLY_JA"))
            debugLog(THEME:GetDefinitionCount() .. "|" .. THEME:GetDefinitionScope(2) .. "|" .. THEME:GetThemeSetting("per_save"))
            THEME:SetThemeSetting("count", "9")
            debugLog(THEME:GetThemeSetting("count"))
        end
        "#,
    );
    run_on_start(&stage);
    // UI language en: HELLO from en; the rest falls back to the skin's ja
    assert_eq!(
        logs(&world),
        vec![
            "Hello|English|日本語".to_string(),
            "3|save|d".to_string(),
            "9".to_string()
        ]
    );
}

// ---- PLAYSTATE ---------------------------------------------------------------------------------

#[test]
fn playstate_lua_reads_the_store() {
    let tree = Tree::new("playstate");
    let world = tree.world();
    {
        let store = world.state::<PlayStateStore>();
        store.last_registered_floor.set(12);
        store.max_number_of_lives.set(5);
        store.current_number_of_lives.set(3);
        store.invincibility_duration_speed_dependent.set(1.5);
        store.invincibility_duration.set(400);
        store.ended_normally.set(true);
        store.dan_status.set(DAN_SUCCESS);
        let player = &store.players[0];
        player.great.set(100);
        player.good.set(0);
        player.miss.set(0);
        player.mine.set(0);
        player.score.set(123456);
        player.combo.set(50);
        player.highest_combo.set(99);
        player.gauge_value.set(100.0);
        player.difficulty.set(3); // Oni
        player.level.set(8);
        player.gauge_type.set(0); // Normal
        player.total_notes.set(100);
    }
    let stage = tree.stage(
        &world,
        "p",
        r#"
        function onStart()
            debugLog(PLAYSTATE.LastRegisteredFloor .. "|" .. PLAYSTATE.MaxNumberOfLives .. "|" .. PLAYSTATE.CurrentNumberOfLives .. "|" .. PLAYSTATE.InvincibilityDuration .. "|" .. string.format("%.1f", PLAYSTATE.InvincibilityDurationSpeedDependent))
            debugLog(PLAYSTATE:GetGoodCount(0) .. "|" .. PLAYSTATE:GetOkCount(0) .. "|" .. PLAYSTATE:GetBadCount(0) .. "|" .. PLAYSTATE:GetRollCount(0) .. "|" .. PLAYSTATE:GetADLibCount(0) .. "|" .. PLAYSTATE:GetMissedADLibCount(0) .. "|" .. PLAYSTATE:GetBoomCount(0) .. "|" .. PLAYSTATE:GetAvoidedBoomCount(0))
            debugLog(PLAYSTATE:GetScore(0) .. "|" .. PLAYSTATE:GetCombo(0) .. "|" .. PLAYSTATE:GetHighestCombo(0))
            debugLog(tostring(PLAYSTATE:IsClear(0)) .. "|" .. tostring(PLAYSTATE:IsAssistedClear(0)) .. "|" .. tostring(PLAYSTATE:IsFullCombo(0)) .. "|" .. tostring(PLAYSTATE:IsPerfect(0)))
            debugLog(tostring(PLAYSTATE:WasPlayEndedNormally()) .. "|" .. tostring(PLAYSTATE:WasPlayAborted()) .. "|" .. tostring(PLAYSTATE:IsAlive()))
            debugLog(tostring(PLAYSTATE:IsPass()) .. "|" .. tostring(PLAYSTATE:IsRedPass()) .. "|" .. tostring(PLAYSTATE:IsGoldPass()) .. "|" .. tostring(PLAYSTATE:IsDanClear()) .. "|" .. tostring(PLAYSTATE:IsDanFullCombo()) .. "|" .. tostring(PLAYSTATE:IsDanPerfect()))
            debugLog(tostring(PLAYSTATE:GetBadCount(9)))
        end
        "#,
    );
    run_on_start(&stage);
    assert!(!stage.borrow().is_crashed());
    assert_eq!(
        logs(&world),
        vec![
            "12|5|3|400|1.5".to_string(),
            "100|0|0|0|0|0|0|0".to_string(),
            "123456|50|99".to_string(),
            "true|false|true|true".to_string(),
            "true|false|true".to_string(),
            "true|true|false|true|true|true".to_string(),
            "0".to_string(),
        ]
    );
}

#[test]
fn playstate_gauge_and_mod_rules() {
    let store = PlayStateStore::default();
    let config = ConfigStore::default();
    let player = &store.players[0];
    player.difficulty.set(3); // Oni: norma 80
    player.level.set(8);
    player.gauge_type.set(0); // Normal

    player.gauge_value.set(79.9);
    assert!(!store.is_clear(0));
    player.gauge_value.set(80.0);
    assert!(store.is_clear(0));

    // Extreme: kill zone = norma * great / total_notes (HGaugeMethods.cs:92-99)
    player.gauge_type.set(GAUGE_EXTREME);
    player.total_notes.set(100);
    player.great.set(50);
    player.gauge_value.set(40.0);
    assert!(!store.is_clear(0));
    player.gauge_value.set(40.5);
    assert!(store.is_clear(0));

    // a looser timing zone is a score-reducing mod -> assisted clear, never a full combo
    player.gauge_type.set(0);
    player.gauge_value.set(100.0);
    player.good.set(0);
    player.miss.set(0);
    player.mine.set(0);
    assert!(store.is_full_combo(&config, 0));
    assert!(store.is_perfect(&config, 0));
    config.set_timing_zone(0, 0);
    assert!(store.is_assisted_clear(&config, 0));
    assert!(!store.is_full_combo(&config, 0));
    assert!(!store.is_perfect(&config, 0));
    config.set_timing_zone(0, 2);

    // a dan on the normal gauge clears while neither the play nor an exam failed
    player.difficulty.set(6);
    store.dan_status.set(DAN_FAILURE);
    assert!(!store.is_clear(0));
    store.dan_status.set(DAN_SUCCESS);
    assert!(store.is_clear(0));
    assert!(store.is_pass());
    assert!(store.is_red_pass());
    assert!(!store.is_gold_pass());
    store.dan_status.set(DAN_BETTER_SUCCESS);
    assert!(store.is_gold_pass());
    assert!(store.is_dan_perfect(&config));
    config.set_justice_mod(0, 2); // 0.6x score
    assert!(!store.is_dan_clear(&config));
    assert!(!store.is_dan_perfect(&config));
}
