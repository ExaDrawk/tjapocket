//! VIDEO (LuaVideo.cs): a handle always comes back; a file that cannot play never hangs the script.

mod common;

use std::path::Path;
use std::sync::{Arc, Mutex};

use common::{logs, Tree};
use tja_lua::api::sound::{HostHandle, SoundGroup, SoundHost, SoundHostSlot};

/// A host whose played position is set by the test: the video's clock must read it, not a timer.
struct ClockHost {
    position: Arc<Mutex<f64>>,
    volume: i32,
}

impl SoundHost for ClockHost {
    fn load(&mut self, _path: &Path, _group: SoundGroup) -> Result<HostHandle, String> {
        Ok(HostHandle(1))
    }
    fn release(&mut self, _handle: HostHandle) {}
    fn play(&mut self, _handle: HostHandle, _looping: bool) {}
    fn resume(&mut self, _handle: HostHandle, _looping: bool) {}
    fn stop(&mut self, _handle: HostHandle) {
        *self.position.lock().unwrap() = 0.0;
    }
    fn pause(&mut self, _handle: HostHandle) {}
    fn set_loop(&mut self, _handle: HostHandle, _looping: bool) {}
    fn set_volume(&mut self, _handle: HostHandle, percent: i32) {
        self.volume = percent;
    }
    fn volume(&self, _handle: HostHandle) -> f64 {
        f64::from(self.volume)
    }
    fn set_pan(&mut self, _handle: HostHandle, _pan: i32) {}
    fn pan(&self, _handle: HostHandle) -> i32 {
        0
    }
    fn set_speed(&mut self, _handle: HostHandle, _speed: f64) {}
    fn speed(&self, _handle: HostHandle) -> f64 {
        1.0
    }
    fn seek(&mut self, _handle: HostHandle, ms: i64) {
        *self.position.lock().unwrap() = ms as f64;
    }
    fn position(&self, _handle: HostHandle) -> f64 {
        *self.position.lock().unwrap()
    }
    fn duration(&self, _handle: HostHandle) -> f64 {
        1000.0
    }
    fn is_playing(&self, _handle: HostHandle) -> bool {
        true
    }
    fn is_finished(&self, _handle: HostHandle) -> bool {
        false
    }
}

#[test]
fn the_video_clock_follows_its_audio_track_not_a_timer() {
    // CVideoDecoder.msPlayPosition (:657-698): with audio, the position is what the sound played.
    let tree = Tree::new("video-audio-clock");
    let world = tree.world();
    let position = Arc::new(Mutex::new(700.0));
    world.state::<SoundHostSlot>().attach(Box::new(ClockHost {
        position: position.clone(),
        volume: 100,
    }));
    tree.write("skin/Modules/Stages/s/clip.mp4", "");
    tree.stage(
        &world,
        "s",
        r#"
        local v = VIDEO:CreateVideo("clip.mp4", true)
        debugLog(string.format("%.0f,%.1f,%s", v:GetTimestampMs(), v:GetPlayPosition(), tostring(v.HasAudio)))
        v:SetTimestampMs(250)
        debugLog(string.format("%.0f", v:GetTimestampMs()))
        v:SetVolumePercent(40)
        debugLog(string.format("%.0f", v:GetVolumePercent()))
        "#,
    );
    let lines = logs(&world);
    // The picture clock is 0 at this point (no time passed), but the script reads the audio's 700.
    assert!(lines.contains(&"700,0.7,true".to_string()), "{lines:?}");
    assert!(
        lines.contains(&"250".to_string()),
        "a seek moves the sound: {lines:?}"
    );
    assert!(
        lines.contains(&"40".to_string()),
        "volume reaches the sound: {lines:?}"
    );
}

#[test]
fn a_missing_video_is_an_empty_handle_that_reports_finished() {
    let tree = Tree::new("video-missing");
    let world = tree.world();
    tree.stage(
        &world,
        "s",
        r#"
        local v = VIDEO:CreateVideo("nope.mp4")
        debugLog(v.Width .. "," .. v.Height .. "," .. v.Duration .. "," .. tostring(v:IsFinished()))
        debugLog(tostring(v.Texture.Loaded) .. "," .. v:GetTimestampMs() .. "," .. v:GetSpeed())
        v:Start()
        v:SetTimestampMs(500)
        v:SetSpeed(2)
        debugLog(v:GetPlayPosition() .. "," .. v:GetPlaySpeed() .. "," .. tostring(v.HasAudio))
        "#,
    );
    let lines = logs(&world);
    let notices = world.drain_notices();
    assert!(
        lines.contains(&"-1,-1,1.0,true".to_string()),
        "{lines:?} {notices:?}"
    );
    assert!(lines.contains(&"false,0.0,1.0".to_string()), "{lines:?}");
    assert!(lines.contains(&"0.0,1.0,false".to_string()), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.contains("was not found")),
        "{lines:?}"
    );
}

#[test]
fn a_video_outside_the_skin_folder_is_refused() {
    let tree = Tree::new("video-escape");
    let world = tree.world();
    tree.stage(
        &world,
        "s",
        r#"
        local v = VIDEO:CreateVideo("../../../../outside.mp4")
        debugLog(tostring(v:IsFinished()))
        "#,
    );
    let lines = logs(&world);
    assert!(lines.contains(&"true".to_string()), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.contains("outside the skin folder")),
        "{lines:?}"
    );
}

/// An existing file that cannot be decoded is an empty handle: the script continues, no hang.
/// (Without a decoder on this target even a valid MP4 takes this path; a broken file takes it
/// on every target.)
#[cfg(feature = "video")]
#[test]
fn an_undecodable_video_is_an_empty_handle_and_the_script_continues() {
    let tree = Tree::new("video-play");
    tree.write("skin/Modules/Stages/s/clip.mp4", "not an mp4");
    let world = tree.world();
    tree.stage(
        &world,
        "s",
        r#"
        local v = VIDEO:CreateVideo("clip.mp4")
        debugLog(v.Width .. "x" .. v.Height)
        v:Start()
        v:SetTimestampMs(500)
        -- debugLog takes a string (CLuaScript.cs:385 DebugLog(string)); NLua rejects a boolean argument.
        debugLog(tostring(v:IsFinished()))
        "#,
    );
    let lines = logs(&world);
    assert!(lines.iter().any(|l| l.starts_with("-1x-1")), "{lines:?}");
    assert!(lines.contains(&"true".to_string()), "{lines:?}");
}
