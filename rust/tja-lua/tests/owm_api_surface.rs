//! The engine API that the Open-World Memories Lua calls (its ALL-CAPS engine globals and their members, read from the
//! 0.7.0.7 bundle's System/Open-World Memories scripts). Each pair must exist in the VM, or the call fails on nil. The
//! test prints the pairs that are missing; the Android no-op tables (unsupported.rs) count as present.

mod common;

use common::{logs, Tree};

/// `Global:member` pairs the OWM scripts use (members read from their call sites).
const PAIRS: &str = "ACTIVITY:GetActivity CANVAS:CreateCanvas CHARACTER:CreateCharacter CHARACTER:GetPlayerCharacter \
CHARACTER:GetPlayerGradientMap CHARACTER:ANIM_GAME_TOWER_CLIMBING CHARACTER:ANIM_MENU_NORMAL CHARACTER:ANIM_RENDER \
CHARACTER:ANIM_RESULT_CLEAR CHARACTER:ANIM_RESULT_FAILED CHARACTER:ANIM_RESULT_FAILED_IN CHARACTER:ANIM_RESULT_NORMAL \
CHARACTER:VOICE_RESULT_CLEARFAILED CHARACTER:VOICE_RESULT_CLEARSUCCESS CHARACTER:VOICE_RESULT_DANGOLDPASS \
CHARACTER:VOICE_RESULT_DANREDPASS CHARACTERLIST:Count CHARACTERLIST:GetByIndex CHARACTERLIST:GetByName \
COLOR:Create COLOR:CreateColorFromARGB COLOR:CreateColorFromHex COLOR:CreateColorFromRGBA \
CONFIG:AILevel CONFIG:AreLuaNetworkingConnectionsAllowed CONFIG:ConfigIsNew CONFIG:FUN CONFIG:GetAutoStatus \
CONFIG:GetDefaultCourse CONFIG:GetFunMod CONFIG:GetGameType CONFIG:GetJusticeMod CONFIG:GetModFlags CONFIG:GetRandomMod \
CONFIG:GetScrollSpeed CONFIG:GetSpecialMod CONFIG:GetStealthMod CONFIG:GetTimingZone CONFIG:IsAIBattleMode \
CONFIG:IsTrainingMode CONFIG:JUSTICE CONFIG:MasterVolume CONFIG:PlayerCount CONFIG:PreviewVolume CONFIG:RANDOM \
CONFIG:SCROLLSPEED CONFIG:SetAutoStatus CONFIG:SetDefaultCourse CONFIG:SetFunMod CONFIG:SetGameType CONFIG:SetJusticeMod \
CONFIG:SetModFlags CONFIG:SetRandomMod CONFIG:SetScrollSpeed CONFIG:SetSpecialMod CONFIG:SetStealthMod CONFIG:SetTimingZone \
CONFIG:ShowPuchiChara CONFIG:SongSpeed CONFIG:SongVolume CONFIG:SoundEffectVolume CONFIG:STEALTH CONFIG:TIMINGZONE \
CONFIG:VoiceVolume COUNTER:CreateCounter COUNTER:CreateCounterDuration COUNTER:EmptyCounter DATABASE:OpenGlobalDatabase \
DATABASE:OpenLocalDatabase GLOBALCAMERA:Reset GLOBALCAMERA:SetRotation GLOBALCAMERA:SetUniformZoom GLOBALCAMERA:Shake \
GLOBALCAMERA:Update GRADIENT:ClearActive GRADIENT:Create GRADIENT:SetActive GRAPHICS:ClearClip GRAPHICS:SetClip \
HITSOUNDSLIST:Count HITSOUNDSLIST:GetByIndex INPUT:CreateTextInput INPUT:GetMouseDelta INPUT:GetMouseXY \
INPUT:GetScrollDelta INPUT:GetSurfaceHeight INPUT:GetSurfaceWidth INPUT:IsMouseInside INPUT:KeyboardPressed \
INPUT:KeyboardReleased INPUT:MousePressed INPUT:MousePressing INPUT:MouseReleased INPUT:Pressed INPUT:SetMouseLocked \
JSONLOADER:JsonCount JSONLOADER:JsonGet JSONLOADER:JsonParseFileAny LANG:ChangeLanguage LANG:GetAvailableLanguages \
LANG:GetExamName LANG:GetLanguageId LANG:GetString MODEL:Load NAMEPLATE:DrawNameplateTitleById \
NAMEPLATE:DrawPlayerNameplate NAMEPLATE:DrawTitlePlate NAMEPLATESLIST:Count NAMEPLATESLIST:GetByIndex NET:Broadcast \
NET:Connected NET:CreateRoom NET:HostRoleId NET:IsHost NET:JoinRoom NET:Leave NET:PeerCount NET:PeersJson NET:Poll \
NET:RotateHost NET:SelfId NET:SetLocalPlayer PLAYSTATE:CurrentNumberOfLives PLAYSTATE:IsClear PLAYSTATE:IsPass \
PLAYSTATE:LastRegisteredFloor PLAYSTATE:MaxNumberOfLives PLAYSTATE:WasPlayAborted PUCHICHARALIST:Count \
PUCHICHARALIST:GetByIndex PUCHICHARALIST:GetByName PUCHICHARALIST:GetPlayerPuchichara REPLAY:ListReplaysAsync \
REPLAY:MODFLAG REPLAY:Watch ROACTIVITY:GetROActivity SCENE3D:CreateScene SHARED:ClearSharedSound SHARED:ClearSharedTexture \
SHARED:GetSharedSound SHARED:GetSharedString SHARED:GetSharedTexture SHARED:SetSharedPreviewUsingAbsolutePath \
SHARED:SetSharedSFX SHARED:SetSharedString SHARED:SetSharedTexture SHARED:SetSharedTextureUsingAbsolutePath \
SONGMOUNT:ChosenDifficulty SONGMOUNT:ChosenSongNode SONGMOUNT:ChosenUniqueId SONGMOUNT:SetBackgrounds \
SOUND:CreateBGM SOUND:CreateSFX SOUND:CreateSFXFromAbsolutePath STORAGE:DirectoryExists STORAGE:FileExists \
STORAGE:ReadText STORAGE:WriteText TEXT:Create TEXT:CreateGlyphCached TEXT:GetText TEXTURE:CreateTexture \
TEXTURE:CreateTextureFromAbsolutePath TEXTURE:CreateTextureSync TEXTURE:Exists THEME:GetJudgeFrames \
THEME:GetNotesSkinFile THEME:GetResolution THEME:GetSkinString THEME:GetThemeSetting THEME:SetThemeSetting \
VIDEO:CreateVideo VIDEO:CreateVideoFromAbsolutePath VIRTUALSLOTS:MountSlot MOD:Mirror RANDOM:Random STEALTH:Hidden \
TIMING:Normal TOWERTYPE:Day DANBUILDER:Mount OWM:World SL:GetSkinString";

#[test]
fn owm_engine_members_exist_in_the_vm() {
    let tree = Tree::new("owm-surface");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "surface",
        &format!(
            r#"
            local pairs_text = "{PAIRS}"
            local missing = {{}}
            for pair in string.gmatch(pairs_text, "%S+") do
                local global, member = string.match(pair, "^([%w_]+):([%w_]+)$")
                local ok, value = pcall(function() return _G[global][member] end)
                if not ok or value == nil then table.insert(missing, pair) end
            end
            debugLog("missing " .. #missing .. ": " .. table.concat(missing, " "))
            "#
        ),
    );
    stage.borrow_mut().begin_on_start();
    while stage.borrow_mut().step_on_start().is_some() {}
    let out = logs(&world);
    eprintln!("{}", out.join("\n"));
}
