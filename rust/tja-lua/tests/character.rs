//! CHARACTER, CHARACTERLIST and PUCHICHARALIST: the catalogues, the character handle as a safe no-op
//! (CharaScript.lua is not run yet), and the puchichara textures.

mod common;

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use common::two_tone_png;
use tja_lua::{Ctx, Env, ScriptInfo, ScriptKind, ScriptVm, World};

/// A content root: `System/Skin` is the skin, `Global` holds the shared characters and puchichara.
struct Layout {
    root: PathBuf,
}

impl Layout {
    fn new(name: &str) -> Layout {
        let root =
            std::env::temp_dir().join(format!("tja-lua-character-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("System/Skin")).unwrap();
        fs::create_dir_all(root.join("Global")).unwrap();
        Layout { root }
    }
    fn skin(&self) -> PathBuf {
        self.root.join("System/Skin")
    }
    fn write(&self, rel: &str, text: &str) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn world(&self) -> Rc<World> {
        let mut env = Env::new(self.skin());
        env.global_dir = Some(self.root.join("Global"));
        World::new(env)
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn load(world: &Rc<World>, layout: &Layout, script: &str) -> ScriptVm {
    let dir = layout.skin().join("Modules/Test");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Script.lua"), script).unwrap();
    let ctx = Ctx::new(
        world.clone(),
        ScriptInfo::new(ScriptKind::Stage, "test", dir, false),
    );
    let vm = ScriptVm::new(ctx, &[], "", |_, _| Ok(()));
    assert!(
        !vm.is_crashed(),
        "script crashed: {:?}",
        world
            .drain_notices()
            .into_iter()
            .map(|n| n.message)
            .collect::<Vec<_>>()
    );
    vm
}

fn logs(world: &World) -> Vec<String> {
    world
        .drain_logs()
        .into_iter()
        .map(|line| line.trim_start_matches("<Lua Log>: ").to_string())
        .collect()
}

#[test]
fn character_list_holds_the_global_folders_with_their_metadata_in_name_order() {
    let layout = Layout::new("list");
    layout.write("Global/Characters/Hero/CharaConfig.txt", "");
    layout.write(
        "Global/Characters/Hero/Metadata.json",
        r#"{"name":{"strings":{"en":"Hero EN","default":"Hero"}},"rarity":"Rare","author":"Ann","description":"desc"}"#,
    );
    layout.write("Global/Characters/Plain/CharaConfig.txt", "");
    // Metadata without art is still listed (its IsValid is false).
    layout.write("Global/Characters/Bare/Metadata.json", r#"{"name":"Bare"}"#);
    let world = layout.world();
    load(
        &world,
        &layout,
        r#"
        local list = CHARACTERLIST
        debugLog(table.concat({ tostring(list.Count), list:GetByName("Hero").DisplayName,
            list:GetByName("Hero").Rarity, list:GetByName("Hero").Author, list:GetByName("Hero").Description,
            list:GetByName("Plain").DisplayName, list:GetByName("Plain").Rarity, tostring(list:GetByName("Nope")),
            tostring(list:GetByName("Bare").Character.IsValid), list:GetByIndex(0).FolderName,
            tostring(list:GetByIndex(9)), tostring(#list:GetAll()) }, "|"))
        "#,
    );
    assert_eq!(
        logs(&world),
        vec!["3|Hero EN|Rare|Ann|desc|Plain|Common|nil|false|Bare|nil|3"]
    );
}

#[test]
fn character_handles_are_safe_no_ops_without_animations() {
    let layout = Layout::new("noop");
    layout.write("Global/Characters/Hero/CharaConfig.txt", "");
    let world = layout.world();
    load(
        &world,
        &layout,
        r#"
        local hero = CHARACTER:CreateCharacter("Hero")
        local missing = CHARACTER:CreateCharacter("Missing")
        local out = {}
        out[#out + 1] = tostring(hero.IsValid)
        out[#out + 1] = tostring(missing.IsValid)
        out[#out + 1] = hero.FolderName
        out[#out + 1] = tostring(missing.FolderName == "")
        hero:LoadAnimation(CHARACTER.ANIM_MENU_NORMAL)
        hero:DrawAtAnchor(100, 200, CHARACTER.ANIM_MENU_NORMAL, "bottom", 1.0, 1.0, 255)
        hero:Draw(0, 0, CHARACTER.ANIM_MENU_NORMAL)
        hero:DrawRect(0, 0, 10, 10, CHARACTER.ANIM_MENU_NORMAL)
        hero:DrawRectAtAnchor(0, 0, 10, 10, CHARACTER.ANIM_MENU_NORMAL)
        hero:SetAnimationDuration(CHARACTER.ANIM_MENU_NORMAL, 1000)
        hero:LoadVoice(CHARACTER.VOICE_MENU_SONGSELECT)
        hero:PlayVoice(CHARACTER.VOICE_MENU_SONGSELECT)
        hero:DisposeVoice(CHARACTER.VOICE_MENU_SONGSELECT)
        hero:SetPaletteGradient({}, 1.0)
        hero:ClearPaletteGradient()
        out[#out + 1] = tostring(hero:Update(CHARACTER.ANIM_MENU_NORMAL, true))
        out[#out + 1] = tostring(hero:AvailableAnimation(CHARACTER.ANIM_MENU_NORMAL))
        hero:SetOpacity(0.5)
        hero:SetScale(2, 3)
        hero:SetColor(1.0, 0.5, 0.25)
        hero:SetRotation(90)
        hero:SetBlendMode("add")
        hero:SetWrapMode("mirror")
        local r, g, b = hero:GetColor()
        out[#out + 1] = tostring(r) .. "," .. tostring(g) .. "," .. tostring(b)
        out[#out + 1] = tostring(hero:GetRotation())
        out[#out + 1] = hero:GetBlendMode()
        out[#out + 1] = hero:GetWrapMode()
        hero:Dispose()
        out[#out + 1] = tostring(hero.IsValid)
        debugLog(table.concat(out, "|"))
        "#,
    );
    // The default CharaScript (CLuaCharacterScript.cs:152) now always exists, so LoadVoice on the
    // fixture's missing voice reaches SOUND and warns as CSystemSound.tLoading does; the handle
    // lines are what this test checks.
    let logs: Vec<String> = logs(&world)
        .into_iter()
        .filter(|line| !line.starts_with("Lua Sound:"))
        .collect();
    assert_eq!(
        logs,
        vec!["true|false|Hero|true|false|false|1.0,0.5,0.25|90.0|add|mirror|false"]
    );
}

#[test]
fn animation_and_voice_constants_match_the_c_names() {
    let layout = Layout::new("constants");
    let world = layout.world();
    load(
        &world,
        &layout,
        r#"
        debugLog(table.concat({ CHARACTER.ANIM_MENU_NORMAL, CHARACTER.ANIM_GAME_TOWER_CLEAR_TIRED,
            CHARACTER.ANIM_PREVIEW, CHARACTER.VOICE_RESULT_DANGOLDPASS, CHARACTER.ANIM_RESULT_FAILED_IN,
            CHARACTER.VOICE_END_FAILED, CHARACTER.ANIM_GAME_10COMBO_MAX }, "|"))
        "#,
    );
    assert_eq!(
        logs(&world),
        vec!["Menu/Normal|Game/Tower/Clear_Tired|Preview|Result/DanGoldPass|Result/Failed_In|End/Failed|Game/10combo_Max"]
    );
}

#[test]
fn player_character_follows_the_equipped_selection() {
    let layout = Layout::new("player");
    layout.write(".tjapocket-content.ini", "Characters=Hero\n");
    layout.write("Global/Characters/Hero/CharaConfig.txt", "");
    let world = layout.world();
    load(
        &world,
        &layout,
        r#"
        local c = GetSaveFile(0):GetCharacter()
        debugLog(table.concat({ tostring(c.IsValid), c.FolderName, c.DisplayName,
            tostring(string.find(c.FullPath, "Hero") ~= nil), tostring(CHARACTER:GetPlayerCharacter(0).IsValid),
            tostring(CHARACTER:GetPlayerCharacter(7).IsValid), tostring(CHARACTER:GetPlayerCharacter(-1).FolderName == "") }, "|"))
        "#,
    );
    assert_eq!(logs(&world), vec!["true|Hero|Hero|true|true|false|true"]);
}

#[test]
fn an_equipped_character_without_a_folder_is_invalid() {
    let layout = Layout::new("ghost");
    layout.write(".tjapocket-content.ini", "Characters=Ghost\n");
    let world = layout.world();
    load(
        &world,
        &layout,
        r#"
        local c = GetSaveFile(0):GetCharacter()
        debugLog(tostring(c.IsValid) .. "|" .. c.FolderName .. "|" .. GetSaveFile(0).CharacterName)
        "#,
    );
    assert_eq!(logs(&world), vec!["false||Ghost"]);
}

#[test]
fn the_built_in_character_zero_is_the_default_player_character() {
    let layout = Layout::new("builtin");
    layout.write("System/Skin/Graphics/11_Characters/0/Normal/0.png", "");
    let world = layout.world();
    load(
        &world,
        &layout,
        r#"
        debugLog(table.concat({ tostring(CHARACTERLIST.Count), tostring(GetSaveFile(0):GetCharacter().IsValid),
            GetSaveFile(0):GetCharacter().FolderName, CHARACTERLIST:GetByIndex(0).FolderName }, "|"))
        "#,
    );
    assert_eq!(logs(&world), vec!["1|true|0|0"]);
}

#[test]
fn puchichara_textures_are_loaded_once_per_script_and_keep_their_state() {
    let layout = Layout::new("puchi");
    layout.write("Global/PuchiChara/Ume/PuchiConfig.txt", "");
    layout.write(
        "Global/PuchiChara/Ume/Metadata.json",
        r#"{"name":"ウメ","rarity":"Rare","author":"A","description":"D"}"#,
    );
    layout.write("Global/PuchiChara/Ume/Welcome.ogg", "");
    two_tone_png(&layout.root.join("Global/PuchiChara/Ume/Chara.png"));
    // No sheet: the entry is listed, its textures are empty handles.
    layout.write("Global/PuchiChara/Bare/PuchiConfig.txt", "");
    let world = layout.world();
    load(
        &world,
        &layout,
        r#"
        local p = PUCHICHARALIST:GetByName("Ume")
        local out = { tostring(PUCHICHARALIST.Count), p.Name, p.Rarity, p.Author, p.Description,
            tostring(p.HasWelcome), tostring(p.tx.Loaded), tostring(p.tx.Width),
            tostring(p.render.Loaded), tostring(p.render.Width) }
        p.tx:SetOpacity(0.5)
        local again = PUCHICHARALIST:GetByName("Ume").tx
        out[#out + 1] = tostring(math.abs(again:GetOpacity() - 0.5) < 0.01)
        out[#out + 1] = tostring(PUCHICHARALIST:GetByName("Missing"))
        out[#out + 1] = tostring(PUCHICHARALIST:GetByName("Bare").tx.Loaded)
        out[#out + 1] = PUCHICHARALIST:GetByIndex(0).FolderName
        debugLog(table.concat(out, "|"))
        "#,
    );
    assert_eq!(
        logs(&world),
        vec!["2|ウメ|Rare|A|D|true|true|4|false|-1|true|nil|false|Bare"]
    );
}

/// CharaScript.lua advances by `1000 / duration / beat * delta` with `delta` in seconds
/// (CCharacterLua.cs:35 passes `OpenTaiko.FPS.DeltaTime`): the frame time reaches the script
/// in seconds even though the Rust callers hold it in milliseconds.
#[test]
fn character_update_passes_the_frame_delta_to_the_script_in_seconds() {
    let layout = Layout::new("delta");
    layout.write("Global/Characters/Hero/CharaConfig.txt", "");
    layout.write(
        "Global/Characters/Hero/CharaScript.lua",
        r#"
        function loadAnimation(a) end
        function availableAnimation(a) return true end
        function update(delta, anim, looping)
            debugLog("chara-delta=" .. tostring(delta))
            return false
        end
        "#,
    );
    let world = layout.world();
    world.set_time(250, 0.25);
    load(
        &world,
        &layout,
        r#"
        local hero = CHARACTER:CreateCharacter("Hero")
        hero:Update(CHARACTER.ANIM_MENU_NORMAL, true)
        "#,
    );
    let got: Vec<String> = logs(&world)
        .into_iter()
        .filter(|l| l.starts_with("chara-delta="))
        .collect();
    assert_eq!(got, vec!["chara-delta=0.25"]);
}
