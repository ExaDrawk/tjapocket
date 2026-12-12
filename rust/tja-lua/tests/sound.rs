//! SOUND: LuaSound handles over the audio host, through real Lua stages (LuaSound.cs, CSystemSound).
//! The recording host lists every call in order, so the tests can assert the order C# applies them in.

mod common;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use common::{logs, Tree};
use tja_lua::api::sound::{HostHandle, SoundGroup, SoundHost, SoundHostSlot};
use tja_lua::World;

#[derive(Clone, Default)]
struct Calls(Rc<RefCell<Vec<String>>>);

impl Calls {
    fn push(&self, call: String) {
        self.0.borrow_mut().push(call);
    }
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

struct Recording {
    calls: Calls,
    next: u64,
}

impl SoundHost for Recording {
    fn load(&mut self, path: &Path, _group: SoundGroup) -> Result<HostHandle, String> {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("bad") {
            return Err("unsupported codec".to_string());
        }
        self.next += 1;
        self.calls.push(format!("load {name}"));
        Ok(HostHandle(self.next))
    }
    fn release(&mut self, _handle: HostHandle) {
        self.calls.push("release".to_string());
    }
    fn play(&mut self, _handle: HostHandle, looping: bool) {
        self.calls.push(format!("play loop={looping}"));
    }
    fn resume(&mut self, _handle: HostHandle, looping: bool) {
        self.calls.push(format!("resume loop={looping}"));
    }
    fn stop(&mut self, _handle: HostHandle) {
        self.calls.push("stop".to_string());
    }
    fn pause(&mut self, _handle: HostHandle) {
        self.calls.push("pause".to_string());
    }
    fn set_loop(&mut self, _handle: HostHandle, looping: bool) {
        self.calls.push(format!("loop {looping}"));
    }
    fn set_volume(&mut self, _handle: HostHandle, percent: i32) {
        self.calls.push(format!("volume {percent}"));
    }
    fn volume(&self, _handle: HostHandle) -> f64 {
        100.0
    }
    fn set_pan(&mut self, _handle: HostHandle, pan: i32) {
        self.calls.push(format!("pan {pan}"));
    }
    fn pan(&self, _handle: HostHandle) -> i32 {
        0
    }
    fn set_speed(&mut self, _handle: HostHandle, speed: f64) {
        self.calls.push(format!("speed {speed}"));
    }
    fn speed(&self, _handle: HostHandle) -> f64 {
        1.0
    }
    fn seek(&mut self, _handle: HostHandle, ms: i64) {
        self.calls.push(format!("seek {ms}"));
    }
    fn position(&self, _handle: HostHandle) -> f64 {
        0.0
    }
    fn duration(&self, _handle: HostHandle) -> f64 {
        0.0
    }
    fn is_playing(&self, _handle: HostHandle) -> bool {
        false
    }
    fn is_finished(&self, _handle: HostHandle) -> bool {
        false
    }
}

/// Attaches a recording host to the world and returns the list of its calls.
fn recording(world: &Rc<World>) -> Calls {
    let calls = Calls::default();
    world.state::<SoundHostSlot>().attach(Box::new(Recording {
        calls: calls.clone(),
        next: 0,
    }));
    calls
}

#[test]
fn default_host_is_silent_but_reads_back_what_scripts_set() {
    let tree = Tree::new("snd-default");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Sounds/a.ogg", "x");
    let _stage = tree.stage(
        &world,
        "s",
        r#"
        local s = SOUND:CreateSFX("Sounds/a.ogg")
        debugLog(tostring(s.Loaded) .. " " .. tostring(s.Path ~= ""))
        s:SetVolumePercent(42.9)
        s:SetPan(-30)
        s:SetSpeed(1.5)
        s:SetLoop(true)
        s:Play()
        s:SetTimestampMs(1500)
        debugLog(string.format("%g|%d|%g|%s|%g|%s", s:GetVolumePercent(), s:GetPan(), s:GetSpeed(),
            tostring(s:GetLoop()), s:GetTimestampMs(), tostring(s.IsPlaying)))
        "#,
    );
    let lines = logs(&world);
    assert!(lines.contains(&"true true".to_string()), "{lines:?}");
    assert!(
        lines.contains(&"42|-30|1.5|true|1500|false".to_string()),
        "{lines:?}"
    );
    assert_eq!(world.notice_count(), 0);
}

#[test]
fn calls_made_before_the_host_exists_apply_in_csharp_order_when_it_attaches() {
    let tree = Tree::new("snd-queue");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Sounds/a.ogg", "x");
    world.state::<SoundHostSlot>().detach();
    let _stage = tree.stage(
        &world,
        "s",
        r#"
        local s = SOUND:CreateBGM("Sounds/a.ogg")
        s:SetTimestampMs(1500)
        s:Play()
        s:SetVolumePercent(30.7)
        s:SetLoop(true)
        s:SetPan(-20)
        s:SetSpeed(1.5)
        debugLog("before:" .. tostring(s.Loaded) .. "," .. string.format("%g", s:GetVolumePercent())
            .. "," .. string.format("%g", s:GetTimestampMs()) .. "," .. tostring(s:IsFinished()))
        "#,
    );
    let lines = logs(&world);
    assert!(
        lines.contains(&"before:false,100,0,false".to_string()),
        "{lines:?}"
    );

    let calls = recording(&world);
    assert_eq!(
        calls.take(),
        vec![
            "load a.ogg",
            "loop true",
            "volume 30",
            "pan -20",
            "speed 1.5",
            "play loop=true",
            "seek 1500"
        ]
    );
}

#[test]
fn playback_controls_map_to_the_host_and_pause_keeps_the_position() {
    let tree = Tree::new("snd-controls");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Sounds/a.ogg", "x");
    let calls = recording(&world);
    let _stage = tree.stage(
        &world,
        "s",
        r#"
        local s = SOUND:CreateSFX("Sounds/a.ogg")
        s:Play()
        s:Pause()
        s:Resume()
        s:Stop()
        s:SetTimestampMs(2000)
        s:Reset()
        s:Start()
        "#,
    );
    assert_eq!(
        calls.take(),
        vec![
            "load a.ogg",
            "play loop=false",
            "pause",
            "resume loop=false",
            "stop",
            "seek 2000",
            "seek 0",
            "play loop=false",
        ]
    );
}

#[test]
fn a_bgm_started_during_a_transition_waits_for_the_release_and_keeps_its_position() {
    let tree = Tree::new("snd-hold");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Sounds/a.ogg", "x");
    let calls = recording(&world);
    world.state::<SoundHostSlot>().set_holds_new_bgm(true);
    let _stage = tree.stage(
        &world,
        "s",
        r#"
        local bgm = SOUND:CreateBGM("Sounds/a.ogg")
        bgm:Play()
        bgm:SetTimestampMs(500)
        local sfx = SOUND:CreateSFX("Sounds/a.ogg")
        sfx:Play()
        debugLog("held:" .. tostring(bgm.IsPlaying) .. "," .. string.format("%g", bgm:GetTimestampMs())
            .. "," .. tostring(sfx.IsPlaying))
        "#,
    );
    assert!(logs(&world).contains(&"held:true,500,false".to_string()));
    assert_eq!(
        calls.take(),
        vec!["load a.ogg", "load a.ogg", "play loop=false"]
    );

    // The transition clears its hold before it releases the held BGM (CStageTransition: _phase = Idle, then ReleaseHeld).
    world.state::<SoundHostSlot>().set_holds_new_bgm(false);
    world.state::<SoundHostSlot>().release_held();
    assert_eq!(calls.take(), vec!["play loop=false", "seek 500"]);
}

#[test]
fn drop_held_forgets_the_held_bgm_without_playing_it() {
    let tree = Tree::new("snd-drop");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Sounds/a.ogg", "x");
    let calls = recording(&world);
    world.state::<SoundHostSlot>().set_holds_new_bgm(true);
    let _stage = tree.stage(&world, "s", r#"SOUND:CreateBGM("Sounds/a.ogg"):Play()"#);
    world.state::<SoundHostSlot>().drop_held();
    world.state::<SoundHostSlot>().release_held();
    assert_eq!(calls.take(), vec!["load a.ogg"]);
}

#[test]
fn a_missing_file_is_loaded_but_silent_and_relative_escapes_are_empty_objects() {
    let tree = Tree::new("snd-missing");
    let world = tree.world();
    let calls = recording(&world);
    let absolute = tree.path("Songs/outside.ogg");
    let script = format!(
        r#"
        local m = SOUND:CreateSFX("Sounds/nope.ogg")
        debugLog("missing:" .. tostring(m.Loaded) .. "," .. tostring(m.IsPlaying) .. "," .. string.format("%g", m.DurationMs))
        m:Play()
        local e = SOUND:CreateSFX("../../../../x.ogg")
        local f = SOUND:CreateSFXFromAbsolutePath([==[{}]==])
        e:Play()
        debugLog("refused:" .. tostring(e.Loaded) .. "," .. tostring(f.Loaded) .. "," .. tostring(e.Path == ""))
        "#,
        absolute.display()
    );
    let _stage = tree.stage(&world, "s", &script);
    let lines = logs(&world);
    assert!(
        lines.contains(&"missing:true,false,0".to_string()),
        "{lines:?}"
    );
    // C# `CreateSoundFromAbsolutePath` accepts any absolute path (LuaSound.cs:151-152); a missing one
    // is a warning and an object with no buffer, not a refused path.
    assert!(
        lines.contains(&"refused:false,true,true".to_string()),
        "{lines:?}"
    );
    assert!(
        lines.iter().filter(|l| l.contains("not found")).count() >= 2,
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|l| l.contains("leaves the skin folder")),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.contains("outside the skin")),
        "{lines:?}"
    );
    assert_eq!(world.notice_count(), 0, "missing assets are not errors");
    assert!(
        calls.take().is_empty(),
        "a missing file never reaches the host"
    );
}

/// The song select's preview loads the song's ogg from the content root's `Songs`, outside the skin
/// and `Global` (on device: `files/Songs/Global`). It must reach the host, as in C#.
#[test]
fn an_absolute_sound_outside_the_skin_loads_and_plays() {
    let tree = Tree::new("snd-absolute-outside");
    let world = tree.world();
    tree.write("Songs/song.ogg", "x");
    let calls = recording(&world);
    let audio = tree.path("Songs/song.ogg");
    let script = format!(
        r#"
        local s = SOUND:CreatePreviewFromAbsolutePath([==[{}]==])
        debugLog("loaded:" .. tostring(s.Loaded))
        s:Play()
        "#,
        audio.display()
    );
    let _stage = tree.stage(&world, "s", &script);
    assert!(logs(&world).contains(&"loaded:true".to_string()));
    assert_eq!(calls.take(), vec!["load song.ogg", "play loop=false"]);
}

#[test]
fn relative_paths_resolve_against_the_module_folder_and_absolute_paths_inside_the_skin_load() {
    let tree = Tree::new("snd-paths");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Sounds/a.ogg", "x");
    let calls = recording(&world);
    let absolute = tree.path("skin/Modules/Stages/s/Sounds/a.ogg");
    let script = format!(
        r#"
        local rel = SOUND:CreateSFX("Sounds/a.ogg")
        local abs = SOUND:CreateSFXFromAbsolutePath([==[{}]==])
        debugLog("paths:" .. tostring(rel.Loaded) .. "," .. tostring(abs.Loaded) .. "," .. rel.Path:sub(-5))
        "#,
        absolute.display()
    );
    let _stage = tree.stage(&world, "s", &script);
    assert!(logs(&world).contains(&"paths:true,true,a.ogg".to_string()));
    assert_eq!(calls.take(), vec!["load a.ogg", "load a.ogg"]);
}

#[test]
fn a_decode_failure_is_reported_and_leaves_the_sound_unloaded() {
    let tree = Tree::new("snd-decode");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Sounds/bad.ogg", "x");
    let calls = recording(&world);
    let _stage = tree.stage(
        &world,
        "s",
        r#"
        local b = SOUND:CreateVoice("Sounds/bad.ogg")
        debugLog("bad:" .. tostring(b.Loaded))
        b:Play()
        "#,
    );
    assert!(logs(&world).contains(&"bad:false".to_string()));
    let notices = world.drain_notices();
    assert!(
        notices
            .iter()
            .any(|n| n.message.contains("Lua Sound failed to load")
                && n.message.contains("unsupported codec")),
        "{notices:?}"
    );
    assert!(calls.take().is_empty());
}

#[test]
fn dispose_releases_the_host_handle_and_leaves_the_handle_inert() {
    let tree = Tree::new("snd-dispose");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Sounds/a.ogg", "x");
    let calls = recording(&world);
    let _stage = tree.stage(
        &world,
        "s",
        r#"
        local s = SOUND:CreateSFX("Sounds/a.ogg")
        s:Play()
        s:Dispose()
        s:Play()
        s:SetVolumePercent(10)
        debugLog("disposed:" .. tostring(s.Loaded) .. "," .. tostring(s.Path == "") .. "," .. tostring(s.IsPlaying))
        "#,
    );
    assert!(logs(&world).contains(&"disposed:false,true,false".to_string()));
    assert_eq!(
        calls.take(),
        vec!["load a.ogg", "play loop=false", "release"]
    );
}
