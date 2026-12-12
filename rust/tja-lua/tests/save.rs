//! GetSaveFile against SaveFile.Data and LuaSaveFile / LuaROSaveFile (C# semantics), and the
//! NAMEPLATE draw through the host renderer.

mod common;

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use common::two_tone_png;
use tja_lua::api::nameplate::{set_player_nameplate_renderer, PlayerNameplateDraw};
use tja_lua::api::savefile::SaveFileSource;
use tja_lua::{Ctx, Env, ScriptInfo, ScriptKind, ScriptVm, World};
use tja_render::Frame;

/// A content root: `System/Skin` is the skin, `Global` holds the shared characters and puchichara.
struct Layout {
    root: PathBuf,
}

impl Layout {
    fn new(name: &str) -> Layout {
        let root = std::env::temp_dir().join(format!("tja-lua-save-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("System/Skin")).unwrap();
        fs::create_dir_all(root.join("Global")).unwrap();
        Layout { root }
    }
    fn skin(&self) -> PathBuf {
        self.root.join("System/Skin")
    }
    fn global(&self) -> PathBuf {
        self.root.join("Global")
    }
    fn write(&self, rel: &str, text: &str) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn world(&self) -> Rc<World> {
        let mut env = Env::new(self.skin());
        env.global_dir = Some(self.global());
        World::new(env)
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Runs `script` as a module of `kind` (its `Script.lua`), failing the test if the script crashes.
fn load(world: &Rc<World>, layout: &Layout, kind: ScriptKind, script: &str) -> ScriptVm {
    let dir = layout.skin().join("Modules/Test");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Script.lua"), script).unwrap();
    let ctx = Ctx::new(world.clone(), ScriptInfo::new(kind, "test", dir, false));
    let vm = ScriptVm::new(ctx, &[], "", |_, _| Ok(()));
    assert!(
        !vm.is_crashed(),
        "script crashed: {:?}",
        world.drain_notices()
    );
    vm
}

/// `debugLog` lines with the `<Lua Log>: ` prefix removed.
fn logs(world: &World) -> Vec<String> {
    world
        .drain_logs()
        .into_iter()
        .map(|line| line.trim_start_matches("<Lua Log>: ").to_string())
        .collect()
}

#[test]
fn save_file_defaults_come_from_save_file_data_without_files() {
    let layout = Layout::new("defaults");
    let world = layout.world();
    load(
        &world,
        &layout,
        ScriptKind::Stage,
        r#"
        local sf = GetSaveFile(0)
        debugLog(table.concat({ sf.Name, tostring(sf.SaveId), sf.SaveUID, tostring(sf.TotalPlaycount),
            tostring(sf.Coins), tostring(sf.TotalEarnedCoins), sf.CharacterName, sf.SelectedHitsounds,
            sf.SelectedDan, tostring(sf.DanTitleCount), sf.NameplateInfo.Id,
            tostring(sf:GetClearStatusCount(0, 1)) }, "|"))
        "#,
    );
    assert_eq!(logs(&world), vec!["プレイヤー1|0||0|0|0|0|Taiko|新人|1||0"]);
}

#[test]
fn out_of_range_player_is_nil_and_reports_the_c_error() {
    let layout = Layout::new("range");
    let world = layout.world();
    load(
        &world,
        &layout,
        ScriptKind::Stage,
        r#"
        debugLog(tostring(GetSaveFile(5)) .. "|" .. tostring(GetSaveFile(-1)) .. "|" .. tostring(GetSaveFile(4) ~= nil))
        "#,
    );
    assert_eq!(logs(&world), vec!["nil|nil|true"]);
    let notices = world.drain_notices();
    assert_eq!(notices.len(), 2);
    assert!(notices
        .iter()
        .all(|n| n.message == "Invalid player index in lua module, expected [0,4]"));
}

#[test]
fn coins_come_from_the_score_store_file() {
    let layout = Layout::new("coins");
    layout.write("score.txt", "medals=123\n");
    let world = layout.world();
    world
        .state::<SaveFileSource>()
        .set_score_store(layout.root.join("score.txt"));
    load(
        &world,
        &layout,
        ScriptKind::Stage,
        r#"debugLog(tostring(GetSaveFile(0).Coins) .. "|" .. tostring(GetSaveFile(0).TotalEarnedCoins))"#,
    );
    assert_eq!(logs(&world), vec!["123|0"]);
}

#[test]
fn clear_counts_are_read_from_the_score_store_with_c_status_numbers() {
    let layout = Layout::new("clears");
    // Song a: Oni clear (store 1 = C# 2). Song b: Oni full combo (store 2 = C# 3) and Easy assisted
    // (store 0 = C# 1). The store's clear -1 is C# 0 (none).
    layout.write(
        "score.txt",
        "medals=0\nsong\t/songs/a.tja\ncourse\t3\t900000\t6\t1\t3\t0\nsong\t/songs/b.tja\ncourse\t3\t950000\t7\t2\t3\t0\ncourse\t0\t500000\t5\t0\t1\t0\n",
    );
    let world = layout.world();
    world
        .state::<SaveFileSource>()
        .set_score_store(layout.root.join("score.txt"));
    load(
        &world,
        &layout,
        ScriptKind::Stage,
        r#"
        local sf = GetSaveFile(0)
        debugLog(table.concat({ tostring(sf:GetClearStatusCount(3, 2)), tostring(sf:GetClearStatusCount(3, 3)),
            tostring(sf:GetClearStatusCount(0, 1)), tostring(sf:GetClearStatusCount(9, 1)) }, "|"))
        "#,
    );
    assert_eq!(logs(&world), vec!["1|1|1|0"]);
}

#[test]
fn equipped_character_and_puchichara_come_from_the_content_selection() {
    let layout = Layout::new("selection");
    layout.write(
        ".tjapocket-content.ini",
        "Characters=Hero\nPuchiChara=Ume\n",
    );
    layout.write("Global/Characters/Hero/CharaConfig.txt", "");
    layout.write("Global/PuchiChara/Ume/PuchiConfig.txt", "");
    layout.write("Global/PuchiChara/Ume/Metadata.json", r#"{"name":"ウメ"}"#);
    two_tone_png(&layout.root.join("Global/PuchiChara/Ume/Chara.png"));
    let world = layout.world();
    load(
        &world,
        &layout,
        ScriptKind::Stage,
        r#"
        local sf = GetSaveFile(0)
        local puchi = sf:GetPuchichara()
        debugLog(table.concat({ sf.CharacterName, tostring(sf:GetCharacter().IsValid),
            puchi.FolderName, puchi.Name }, "|"))
        "#,
    );
    assert_eq!(logs(&world), vec!["Hero|true|Ume|ウメ"]);
}

#[test]
fn read_only_modules_block_every_write_with_the_c_message() {
    let layout = Layout::new("readonly");
    layout.write("Global/Characters/Hero/CharaConfig.txt", "");
    let world = layout.world();
    load(
        &world,
        &layout,
        ScriptKind::ROActivity,
        r#"
        local sf = GetSaveFile(0)
        sf:EarnCoins(5)
        local changed = sf:ChangeCharacter("Hero")
        sf:UnlockCharacter("Hero")
        sf:SetGlobalTrigger("t", true)
        sf.SelectedHitsounds = "Drum"
        debugLog(table.concat({ tostring(sf.Coins), tostring(changed), tostring(sf:IsCharacterUnlocked("Hero")),
            tostring(sf:GetGlobalTrigger("t")), sf.SelectedHitsounds, sf.CharacterName }, "|"))
        "#,
    );
    assert_eq!(logs(&world), vec!["0|false|false|false|Taiko|0"]);
    let messages: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|n| n.message)
        .collect();
    let expected: Vec<String> = [
        "EarnCoins",
        "ChangeCharacter",
        "UnlockCharacter",
        "SetGlobalTrigger",
        "SelectedHitsounds",
    ]
    .iter()
    .map(|member| {
        format!("[ROActivity] 'GetSaveFile(player).{member}' is a write operation and is not allowed in a read-only module.")
    })
    .collect();
    assert_eq!(messages, expected);
}

#[test]
fn writable_modules_change_the_in_memory_save() {
    let layout = Layout::new("writes");
    let world = layout.world();
    load(
        &world,
        &layout,
        ScriptKind::Stage,
        r#"
        local sf = GetSaveFile(0)
        sf:EarnCoins(10)
        sf:SpendCoins(4)
        local coins1 = sf.Coins
        sf:SpendCoins(100)
        local coins2 = sf.Coins
        sf:UnlockCharacter("Hero")
        sf:ChangeName("ぽけっと")
        sf:ChangeName("")
        sf:SetGlobalCounter("c", 2.5)
        sf:SetGlobalString("s", "x")
        sf:SetGlobalTrigger("t", true)
        sf:UnlockPuchichara("Ume")
        sf:UnlockSong("song-1")
        sf.SelectedHitsounds = "Drum"
        sf:ChangeDan("unknown")
        debugLog(table.concat({ tostring(coins1), tostring(coins2), tostring(sf:IsCharacterUnlocked("Hero")),
            sf.Name, tostring(sf:GetGlobalCounter("c")), sf:GetGlobalString("s"), tostring(sf:GetGlobalTrigger("t")),
            tostring(sf:IsPuchicharaUnlocked("Ume")), tostring(sf:IsSongUnlocked("song-1")),
            sf.SelectedHitsounds, sf.SelectedDan, tostring(sf:GetGlobalCounter("missing")) }, "|"))
        "#,
    );
    assert_eq!(
        logs(&world),
        vec!["6|0|true|ぽけっと|2.5|x|true|true|true|Drum|unknown|0.0"]
    );
    assert_eq!(world.notice_count(), 0);
}

#[test]
fn change_character_needs_a_folder_in_the_list() {
    let layout = Layout::new("change");
    layout.write("Global/Characters/Hero/CharaConfig.txt", "");
    let world = layout.world();
    load(
        &world,
        &layout,
        ScriptKind::Stage,
        r#"
        local sf = GetSaveFile(0)
        local missing = sf:ChangeCharacter("Missing")
        local hero = sf:ChangeCharacter("Hero")
        local again = sf:ChangeCharacter("Hero")
        debugLog(table.concat({ tostring(missing), tostring(hero), tostring(again), sf.CharacterName,
            tostring(sf:IsCharacterUnlocked("Hero")) }, "|"))
        "#,
    );
    assert_eq!(logs(&world), vec!["false|true|true|Hero|true"]);
}

#[test]
fn players_have_separate_saves() {
    let layout = Layout::new("players");
    let world = layout.world();
    load(
        &world,
        &layout,
        ScriptKind::Stage,
        r#"
        GetSaveFile(1):EarnCoins(7)
        debugLog(tostring(GetSaveFile(0).Coins) .. "|" .. tostring(GetSaveFile(1).Coins))
        "#,
    );
    assert_eq!(logs(&world), vec!["0|7"]);
}

#[test]
fn as_read_only_handle_blocks_writes_and_dan_records_default_to_none() {
    let layout = Layout::new("dan");
    let world = layout.world();
    load(
        &world,
        &layout,
        ScriptKind::Stage,
        r#"
        local sf = GetSaveFile(0)
        local ro = sf:AsReadOnly()
        ro:EarnCoins(3)
        local best = sf:GetDanBestPlay(nil)
        debugLog(table.concat({ tostring(ro.Coins), tostring(best.HasRecord), tostring(best:GetExam(1).Length == 0),
            sf:GetDanTitleByIndex(0).Title, tostring(sf:GetDanTitleByIndex(1)) }, "|"))
        "#,
    );
    // No record: GetExam is an empty array (the skin tests `best_scores.Length > 0`, standard_dan_contents_draw.lua:569).
    assert_eq!(logs(&world), vec!["0|false|true|新人|nil"]);
    assert_eq!(world.notice_count(), 1);
}

/// Records what NAMEPLATE asked the renderer to draw.
type RecordedCalls = Vec<(f32, f32, f32, usize)>;
struct Recorder(Rc<RefCell<RecordedCalls>>);

impl PlayerNameplateDraw for Recorder {
    fn draw(&self, _world: &World, x: f32, y: f32, opacity: f32, player: usize, _now_ms: f64) {
        self.0.borrow_mut().push((x, y, opacity, player));
    }
}

#[test]
fn nameplate_draws_through_the_host_renderer_only_inside_a_frame() {
    let layout = Layout::new("nameplate");
    let world = layout.world();
    let seen = Rc::new(RefCell::new(Vec::new()));
    set_player_nameplate_renderer(&world, Rc::new(Recorder(seen.clone())));
    let vm = load(&world, &layout, ScriptKind::Stage, "");

    // Outside a draw there is no frame: nothing is drawn and nothing fails.
    vm.lua
        .load("NAMEPLATE:DrawPlayerNameplate(54, 922, 255, 1)")
        .exec()
        .unwrap();
    assert!(seen.borrow().is_empty());

    let mut pixels = vec![0u32; 64 * 64];
    let mut frame = Frame::new(&mut pixels, 64, 64);
    world.scope_frame(&mut frame, || {
        vm.lua
            .load("NAMEPLATE:DrawPlayerNameplate(54, 922, 255, 1)")
            .exec()
            .unwrap();
        vm.lua
            .load("NAMEPLATE:DrawPlayerNameplate(10, 20, 128, 9)")
            .exec()
            .unwrap();
    });
    // Opacity is 0..255 in Lua and 0..1 for the renderer; the player is clamped to 0..4.
    let calls = seen.borrow().clone();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], (54.0, 922.0, 1.0, 1));
    assert!((calls[1].2 - 128.0 / 255.0).abs() < 1e-6);
    assert_eq!((calls[1].0, calls[1].1, calls[1].3), (10.0, 20.0, 4));
}

#[test]
fn nameplate_without_a_renderer_is_a_no_op() {
    let layout = Layout::new("nameplate-none");
    let world = layout.world();
    let vm = load(&world, &layout, ScriptKind::Stage, "");
    let mut pixels = vec![0u32; 16];
    let mut frame = Frame::new(&mut pixels, 4, 4);
    world.scope_frame(&mut frame, || {
        vm.lua
            .load("NAMEPLATE:DrawPlayerNameplate(0, 0, 255, 0)")
            .exec()
            .unwrap();
    });
    assert_eq!(world.notice_count(), 0);
}
