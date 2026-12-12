//! SHARED: the process-wide stores (LuaSharedResourceFunc / LuaSharedResource), through real Lua
//! stages. Two stages of one World share the stores; the recording host lists the sound calls.

mod common;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use common::{logs, two_tone_png, Tree};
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
        self.next += 1;
        self.calls.push(format!(
            "load {}",
            path.file_name().unwrap().to_string_lossy()
        ));
        Ok(HostHandle(self.next))
    }
    fn release(&mut self, _handle: HostHandle) {
        self.calls.push("release".to_string());
    }
    fn play(&mut self, _handle: HostHandle, _looping: bool) {
        self.calls.push("play".to_string());
    }
    fn resume(&mut self, _handle: HostHandle, _looping: bool) {
        self.calls.push("resume".to_string());
    }
    fn stop(&mut self, _handle: HostHandle) {
        self.calls.push("stop".to_string());
    }
    fn pause(&mut self, _handle: HostHandle) {
        self.calls.push("pause".to_string());
    }
    fn set_loop(&mut self, _handle: HostHandle, _looping: bool) {}
    fn set_volume(&mut self, _handle: HostHandle, _percent: i32) {}
    fn volume(&self, _handle: HostHandle) -> f64 {
        100.0
    }
    fn set_pan(&mut self, _handle: HostHandle, _pan: i32) {}
    fn pan(&self, _handle: HostHandle) -> i32 {
        0
    }
    fn set_speed(&mut self, _handle: HostHandle, _speed: f64) {}
    fn speed(&self, _handle: HostHandle) -> f64 {
        1.0
    }
    fn seek(&mut self, _handle: HostHandle, _ms: i64) {}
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
fn shared_strings_are_visible_to_every_script_of_the_world() {
    let tree = Tree::new("shared-strings");
    let world = tree.world();
    tree.stage(&world, "a", r#"SHARED:SetSharedString("k", "v1")"#);
    tree.stage(
        &world,
        "b",
        r#"debugLog(SHARED:GetSharedString("k") .. "|" .. SHARED:GetSharedString("missing") .. "|")"#,
    );
    assert!(logs(&world).contains(&"v1||".to_string()));
}

#[test]
fn a_shared_sound_is_loaded_once_and_every_script_gets_the_same_one() {
    let tree = Tree::new("shared-once");
    let world = tree.world();
    tree.write("skin/Modules/Stages/a/Sounds/a.ogg", "x");
    let calls = recording(&world);
    tree.stage(
        &world,
        "a",
        r#"
        SHARED:SetSharedSFX("hit", "Sounds/a.ogg", function(s)
            debugLog("created:" .. tostring(s.Loaded) .. "," .. s.Path:sub(-5))
        end)
        "#,
    );
    tree.stage(
        &world,
        "b",
        r#"
        local h = SHARED:GetSharedSound("hit")
        debugLog("shared:" .. tostring(h.Loaded) .. "," .. h.Path:sub(-5))
        "#,
    );
    let lines = logs(&world);
    assert!(
        lines.contains(&"created:true,a.ogg".to_string()),
        "onCreate runs with the new sound: {lines:?}"
    );
    assert!(
        lines.contains(&"shared:true,a.ogg".to_string()),
        "{lines:?}"
    );
    assert_eq!(
        calls.take(),
        vec!["load a.ogg"],
        "GetSharedSound never loads"
    );
}

#[test]
fn reloading_a_shared_sound_swaps_it_in_and_disposes_the_previous_one() {
    let tree = Tree::new("shared-reload");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Sounds/a.ogg", "x");
    tree.write("skin/Modules/Stages/s/Sounds/b.ogg", "x");
    let calls = recording(&world);
    tree.stage(
        &world,
        "s",
        r#"
        SHARED:SetSharedSFX("k", "Sounds/a.ogg")
        local old = SHARED:GetSharedSound("k")
        SHARED:SetSharedSFX("k", "Sounds/b.ogg")
        local now = SHARED:GetSharedSound("k")
        debugLog("old:" .. tostring(old.Loaded) .. " new:" .. tostring(now.Loaded) .. "," .. now.Path:sub(-5))
        "#,
    );
    assert!(logs(&world).contains(&"old:false new:true,b.ogg".to_string()));
    assert_eq!(calls.take(), vec!["load a.ogg", "load b.ogg", "release"]);
}

#[test]
fn a_queued_load_that_a_newer_one_overtook_is_dropped_before_it_shows() {
    let tree = Tree::new("shared-stale");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Sounds/a.ogg", "x");
    tree.write("skin/Modules/Stages/s/Sounds/b.ogg", "x");
    world.state::<SoundHostSlot>().detach();
    tree.stage(
        &world,
        "s",
        r#"
        SHARED:SetSharedSFX("k", "Sounds/a.ogg")
        SHARED:SetSharedSFX("k", "Sounds/b.ogg")
        debugLog("pending:" .. tostring(SHARED:GetSharedSound("k").Loaded))
        "#,
    );
    assert!(logs(&world).contains(&"pending:false".to_string()));

    let calls = recording(&world);
    assert_eq!(calls.take(), vec!["load a.ogg", "release", "load b.ogg"]);
}

#[test]
fn a_shared_sound_outlives_the_script_that_made_it_but_its_own_sounds_do_not() {
    let tree = Tree::new("shared-outlive");
    let world = tree.world();
    tree.write("skin/Modules/Stages/a/Sounds/a.ogg", "x");
    tree.write("skin/Modules/Stages/a/Sounds/b.ogg", "x");
    let calls = recording(&world);
    // The stage handle is dropped at once: its Lua VM is gone when the next line runs.
    tree.stage(
        &world,
        "a",
        r#"
        SHARED:SetSharedSFX("k", "Sounds/a.ogg")
        local own = SOUND:CreateSFX("Sounds/b.ogg")
        own:Play()
        "#,
    );
    assert_eq!(
        calls.take(),
        vec!["load a.ogg", "load b.ogg", "play", "release"]
    );

    tree.stage(
        &world,
        "b",
        r#"debugLog("k:" .. tostring(SHARED:GetSharedSound("k").Loaded))"#,
    );
    assert!(logs(&world).contains(&"k:true".to_string()));
    assert_eq!(calls.take(), Vec::<String>::new());
}

#[test]
fn clearing_a_shared_sound_disposes_it_and_leaves_an_empty_key() {
    let tree = Tree::new("shared-clear");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Sounds/a.ogg", "x");
    let calls = recording(&world);
    tree.stage(
        &world,
        "s",
        r#"
        SHARED:SetSharedSFX("k", "Sounds/a.ogg")
        SHARED:ClearSharedSound("k")
        debugLog("cleared:" .. tostring(SHARED:GetSharedSound("k").Loaded))
        "#,
    );
    assert!(logs(&world).contains(&"cleared:false".to_string()));
    assert_eq!(calls.take(), vec!["load a.ogg", "release"]);
}

#[test]
fn a_missing_shared_sound_name_is_an_empty_object_that_ignores_calls() {
    let tree = Tree::new("shared-missing");
    let world = tree.world();
    let calls = recording(&world);
    tree.stage(
        &world,
        "s",
        r#"
        SHARED:GetSharedSound("Move"):Play()
        SHARED:GetSharedSound("Move"):SetVolumePercent(10)
        debugLog(tostring(SHARED:GetSharedSound("Move").Loaded) .. ","
            .. string.format("%g", SHARED:GetSharedSound("Move"):GetVolumePercent()))
        "#,
    );
    assert!(logs(&world).contains(&"false,100".to_string()));
    assert_eq!(world.notice_count(), 0);
    assert!(calls.take().is_empty());
}

#[test]
fn shared_textures_come_from_the_texture_loader_and_clear_to_empty() {
    let tree = Tree::new("shared-tex");
    let world = tree.world();
    two_tone_png(&tree.path("skin/Modules/Stages/a/two.png"));
    // Set and poll in one state: `onCreate` belongs to the Lua that asked for the texture.
    tree.stage(
        &world,
        "a",
        r#"
        SHARED:SetSharedTexture("tex", "two.png", function(t)
            debugLog("cb:" .. t.Width .. "x" .. t.Height)
        end)
        local t
        for _ = 1, 100000 do
            t = SHARED:GetSharedTexture("tex")
            if t.Width > 0 then break end
        end
        debugLog("tex:" .. t.Width .. "x" .. t.Height .. "," .. tostring(t.Loaded))
        SHARED:ClearSharedTexture("tex")
        debugLog("cleared:" .. SHARED:GetSharedTexture("tex").Width)
        debugLog("none:" .. SHARED:GetSharedTexture("none").Width)
        "#,
    );
    let lines = logs(&world);
    assert!(lines.contains(&"cb:4x2".to_string()), "{lines:?}");
    assert!(lines.contains(&"tex:4x2,true".to_string()), "{lines:?}");
    assert!(lines.contains(&"cleared:-1".to_string()), "{lines:?}");
    assert!(lines.contains(&"none:-1".to_string()), "{lines:?}");
}

/// C# `CreateTextureFromAbsolutePath` (LuaTexture.cs:220-240) takes any absolute path; the song
/// select's jacket lives in the content root's `Songs`, outside the skin and `Global`.
#[test]
fn absolute_shared_textures_load_inside_and_outside_the_skin() {
    let tree = Tree::new("shared-abs-tex");
    let world = tree.world();
    let inside = tree.path("skin/Textures/abs.png");
    let outside = tree.path("outside.png");
    two_tone_png(&inside);
    two_tone_png(&outside);
    let script = format!(
        r#"
        SHARED:SetSharedTextureUsingAbsolutePath("out", [==[{}]==])
        SHARED:SetSharedTextureUsingAbsolutePath("in", [==[{}]==])
        "#,
        outside.display(),
        inside.display()
    );
    tree.stage(&world, "s", &script);
    std::thread::sleep(std::time::Duration::from_millis(200));
    tree.stage(
        &world,
        "r",
        r#"
        debugLog("out:" .. SHARED:GetSharedTexture("out").Width)
        debugLog("in:" .. SHARED:GetSharedTexture("in").Width)
        "#,
    );
    let lines = logs(&world);
    assert!(lines.contains(&"out:4".to_string()), "{lines:?}");
    assert!(lines.contains(&"in:4".to_string()), "{lines:?}");
    assert!(
        !lines.iter().any(|l| l.contains("outside the skin")),
        "{lines:?}"
    );
}

#[test]
fn an_error_in_an_on_create_callback_is_reported_and_does_not_stop_the_script() {
    let tree = Tree::new("shared-cb-error");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Sounds/a.ogg", "x");
    tree.stage(
        &world,
        "s",
        r#"
        SHARED:SetSharedSFX("e", "Sounds/a.ogg", function(s) error("boom") end)
        debugLog("after")
        "#,
    );
    assert!(logs(&world).contains(&"after".to_string()));
    let notices = world.drain_notices();
    assert!(
        notices
            .iter()
            .any(|n| n.message.contains("onCreate") && n.message.contains("boom")),
        "{notices:?}"
    );
}
