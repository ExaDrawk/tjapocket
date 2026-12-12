//! The cutscene ROActivity hosted in Rust (`CStageCutScene.cs:21-150` drives the skin's `cutscene`
//! ROActivity: `activate(paths, fadeOutSeconds)`, `update()` until it answers "finished", `draw()`,
//! `deactivate()`).
//!
//! The skin's Lua is not changed. Which files play and in what order is decided by `cutscene.rs`
//! (the trigger and requirement checks); this host only runs the activity that plays them: the
//! videos with their audio, the pause popup, and the fade to black for the outro.
//!
//! `open` fails when the skin has no `cutscene` ROActivity; the caller then skips the cutscene, the
//! same way C# does when the skin lacks it (CStageCutScene.cs:38-39).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{MultiValue, Value};
use tja_lua::api::config::ConfigStore;
use tja_lua::api::input::{InputFrame, InputState, Pad, PadSet};
use tja_lua::modules::{ModuleHandle, ModuleStore};
use tja_lua::{ModuleRegistry, World};
use tja_render::gpu::GpuFrameRecorder;
use tja_render::Frame;

use crate::lua_dan::{LOGICAL_HEIGHT, LOGICAL_WIDTH};
use crate::lua_process::LuaProcess;
use crate::lua_sound::SharedBank;

/// The frame step the World clock advances by when the host gives no delta (60 fps).
const FRAME_SECONDS: f32 = 1.0 / 60.0;

/// What one frame of the cutscene answered (`CStageCutScene.Draw`: "finished" once, then Continue).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutSceneStep {
    Continue,
    Finished,
}

/// One running cutscene ROActivity. Not `Send` (the World is single-threaded).
pub struct LuaCutScene {
    /// Kept alive for the screen's life: the World and the VMs belong to it.
    _process: Rc<LuaProcess>,
    world: Rc<World>,
    _registry: ModuleRegistry,
    module: ModuleHandle,
    audio: SharedBank,
    logical: Vec<u32>,
    started_ms: Option<f64>,
    last_ms: Option<f64>,
    held: PadSet,
    pending_pressed: PadSet,
    finished: bool,
}

impl LuaCutScene {
    /// Loads the skin's modules and finds its `cutscene` ROActivity. `global` is the OpenTaiko
    /// `Global` folder the skin's modules read from.
    pub fn open(skin: &Path, global: &Path, lang: &str) -> Result<LuaCutScene, String> {
        // Checked before the load: a skin without the activity keeps the cutscene skipped.
        if !skin
            .join("Modules")
            .join("ROActivities")
            .join("cutscene")
            .is_dir()
        {
            return Err("the skin has no cutscene ROActivity".to_string());
        }
        let process = LuaProcess::standalone(skin, global, lang, None);
        let world = process.world.clone();
        let store = world.state::<ConfigStore>();
        store.set_language(&world.env().lang);
        store.set_auto_status(0, false);
        let registry = ModuleRegistry::new(world.clone());
        process.run_load_to_end();
        let module = world
            .state::<ModuleStore>()
            .roactivity("cutscene", false)
            .ok_or_else(|| "the skin has no cutscene ROActivity".to_string())?;
        let audio = process.audio.clone();
        Ok(LuaCutScene {
            _process: process,
            world,
            _registry: registry,
            module,
            audio,
            logical: vec![0; LOGICAL_WIDTH * LOGICAL_HEIGHT],
            started_ms: None,
            last_ms: None,
            held: PadSet::EMPTY,
            pending_pressed: PadSet::EMPTY,
            finished: false,
        })
    }

    /// `activate(pathArray, fadeOutSeconds)` (CStageCutScene.cs:41-42). `fade_seconds` is 0.6 for an
    /// outro (the fade to black before song select) and 0 for an intro (CStageCutScene.cs:18-19, 42).
    /// An empty list is valid and finishes at once, as the script does.
    pub fn activate(&mut self, paths: &[PathBuf], fade_seconds: f64) -> Result<(), String> {
        let lua = self.module.borrow().vm.lua.clone();
        let table = lua.create_table().map_err(|error| error.to_string())?;
        table
            .set("Length", paths.len() as i64)
            .map_err(|error| error.to_string())?;
        for (index, path) in paths.iter().enumerate() {
            // C# arrays are 0-based; the script reads `pathArray[i]` for i = 0 .. Length-1.
            table
                .set(index as i64, path.to_string_lossy().into_owned())
                .map_err(|error| error.to_string())?;
        }
        self.finished = false;
        self.started_ms = None;
        self.last_ms = None;
        self.module
            .borrow_mut()
            .activate_yieldable((table, fade_seconds));
        Ok(())
    }

    /// Whether the activity has answered "finished".
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// One frame at `now_ms` (the host clock): `update()` then `draw()`, the order of
    /// `CStageCutScene.Draw` (:129-141). Returns Finished from the frame the script answers it.
    pub fn step(&mut self, now_ms: f64) -> CutSceneStep {
        self.step_frame(now_ms, None)
    }

    /// One frame recorded for the GPU present path: the same script step, but the drawing
    /// goes into `recorder` instead of the CPU logical frame (no blit).
    pub fn step_gpu(&mut self, recorder: &mut GpuFrameRecorder, now_ms: f64) -> CutSceneStep {
        self.step_frame(now_ms, Some(recorder))
    }

    fn step_frame(&mut self, now_ms: f64, gpu: Option<&mut GpuFrameRecorder>) -> CutSceneStep {
        if self.finished {
            return CutSceneStep::Finished;
        }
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
            .unwrap_or_else(|error| error.into_inner())
            .script_ms = (now_ms - started).max(0.0);

        let world = self.world.clone();
        let module = self.module.clone();
        let mut frame = match gpu {
            Some(recorder) => Frame::new_gpu(recorder, 0.0, 0.0),
            None => Frame::new(&mut self.logical, LOGICAL_WIDTH, LOGICAL_HEIGHT),
        };
        frame.pixels.fill(0);
        let answer = world.scope_frame(&mut frame, || {
            let answer = module.borrow_mut().update(MultiValue::new());
            module.borrow_mut().draw(MultiValue::new());
            answer
        });
        // The script's trace lines (the video clock record) go to the debug log, not to a notice.
        for line in self.world.drain_logs() {
            crate::debug_log::log("TjaLuaCutScene", &line);
        }
        let crashed = self.module.borrow().is_crashed();
        if crashed {
            crate::debug_log::log(
                "TjaLuaCutScene",
                "the cutscene script stopped after an error",
            );
        }
        let finished = crashed
            || matches!(
                answer.as_ref().and_then(|values| values.front()),
                Some(Value::String(text)) if text.as_bytes() == b"finished"
            );
        if finished {
            self.finished = true;
            CutSceneStep::Finished
        } else {
            CutSceneStep::Continue
        }
    }

    /// A pad went down or up (a press between two frames is kept for the next one).
    pub fn pad(&mut self, pad: Pad, down: bool) {
        if down {
            self.held.insert(pad);
            self.pending_pressed.insert(pad);
        } else {
            self.held.remove(pad);
        }
    }

    /// `deactivate()`: frees the videos (the script's own cleanup). The module stays loaded.
    pub fn close(&mut self) {
        self.module.borrow_mut().deactivate(());
    }

    /// The last frame drawn, 0xAARRGGBB at the logical size.
    pub fn logical(&self) -> &[u32] {
        &self.logical
    }

    /// The voice bank the device's output thread mixes.
    pub fn audio(&self) -> SharedBank {
        self.audio.clone()
    }

    /// The errors and notices the Lua side raised since the last call.
    pub fn notices(&self) -> Vec<String> {
        self.world
            .drain_notices()
            .into_iter()
            .map(|n| format!("{}: {}", n.script, n.message))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Open-World Memories skin and its Global folder, as the publish tree has them. The tests
    /// skip when the folder is absent (the same rule as `owm_roactivity_probe`).
    fn owm_paths() -> Option<(PathBuf, PathBuf)> {
        let root = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR").map(PathBuf::from)?;
        let root = match root.canonicalize() {
            Ok(path) => {
                let text = path.to_string_lossy();
                PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
            }
            Err(_) => root,
        };
        let skin = root.join("System").join("Open-World Memories");
        let global = root.join("Global");
        (skin
            .join("Modules")
            .join("ROActivities")
            .join("cutscene")
            .is_dir()
            && global.is_dir())
        .then_some((skin, global))
    }

    fn missing_videos() -> Vec<PathBuf> {
        let base = std::env::temp_dir().join("tjapocket-no-such-video");
        vec![base.join("intro-a.mp4"), base.join("intro-b.mp4")]
    }

    #[test]
    fn a_skin_without_the_cutscene_activity_is_refused_before_loading() {
        let missing = std::env::temp_dir().join("tja-no-cutscene-skin");
        let error = LuaCutScene::open(&missing, &missing, "ja")
            .err()
            .expect("refused");
        assert!(error.contains("cutscene"), "{error}");
    }

    #[test]
    fn missing_videos_play_through_in_order_and_then_finish() {
        let Some((skin, global)) = owm_paths() else {
            eprintln!("skip: the Open-World Memories skin is not present");
            return;
        };
        let mut cutscene =
            LuaCutScene::open(&skin, &global, "ja").expect("the skin has a cutscene");
        cutscene.activate(&missing_videos(), 0.0).expect("activate");
        // Each missing file answers IsFinished at once, so the list runs out within a few frames.
        let mut finished_at = None;
        for frame in 0..30 {
            if cutscene.step(f64::from(frame) * 1000.0 / 60.0) == CutSceneStep::Finished {
                finished_at = Some(frame);
                break;
            }
        }
        assert!(finished_at.is_some(), "the cutscene finishes");
        assert!(cutscene.is_finished());
        let errors: Vec<String> = cutscene
            .notices()
            .into_iter()
            .filter(|n| n.contains("cutscene") || n.contains("Video"))
            .collect();
        assert!(errors.is_empty(), "no script errors: {errors:?}");
        cutscene.close();
    }

    /// The GPU present path records the cutscene's drawing instead of filling the CPU frame:
    /// the same script step, with a recorder, produces draw commands and finishes as usual.
    #[test]
    fn the_gpu_path_records_the_cutscene_draws() {
        let Some((skin, global)) = owm_paths() else {
            eprintln!("skip: the Open-World Memories skin is not present");
            return;
        };
        let mut cutscene =
            LuaCutScene::open(&skin, &global, "ja").expect("the skin has a cutscene");
        cutscene.activate(&missing_videos(), 0.0).expect("activate");
        let mut recorder = GpuFrameRecorder::new(LOGICAL_WIDTH, LOGICAL_HEIGHT);
        let mut draws = 0;
        let mut frames = 0;
        for frame in 0..30 {
            frames += 1;
            recorder.clear();
            if cutscene.step_gpu(&mut recorder, f64::from(frame) * 1000.0 / 60.0)
                == CutSceneStep::Finished
            {
                draws += recorder.draws.len();
                break;
            }
            draws += recorder.draws.len();
        }
        assert!(frames > 0);
        assert!(draws > 0, "the GPU path records the cutscene's draws");
        cutscene.close();
    }

    /// A real video (set `TJA_CUTSCENE_VIDEO` to an mp4) plays on the audio clock and finishes; the
    /// notices and the drawn frame are printed. The device runs the same script.
    #[test]
    fn a_real_video_cutscene_finishes_and_draws() {
        let Some((skin, global)) = owm_paths() else {
            eprintln!("skip: the Open-World Memories skin is not present");
            return;
        };
        let Some(video_path) = std::env::var_os("TJA_CUTSCENE_VIDEO") else {
            eprintln!("skip: TJA_CUTSCENE_VIDEO is not set");
            return;
        };
        let mut cutscene =
            LuaCutScene::open(&skin, &global, "ja").expect("the skin has a cutscene");
        cutscene
            .activate(&[PathBuf::from(video_path)], 0.0)
            .expect("activate");
        let mut block = vec![0.0f32; 960 * 2];
        let mut finished_at = None;
        let mut drawn = [false; 8];
        for frame in 0..1800 {
            let now = frame as f64 * 1000.0 / 60.0;
            if cutscene.step(now) == CutSceneStep::Finished {
                finished_at = Some(now);
                break;
            }
            cutscene
                .audio()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .mix(&mut block);
            if cutscene.logical().iter().any(|&p| p != 0) {
                drawn[(frame / 60).min(7)] = true;
            }
        }
        let notices = cutscene.notices();
        eprintln!("finished at {finished_at:?}; drawn per second: {drawn:?}; notices: {notices:?}");
        assert!(finished_at.is_some(), "the video cutscene finishes");
        assert!(drawn[0], "the cutscene drew something");
        cutscene.close();
    }

    #[test]
    fn the_outro_fade_holds_the_finish_for_its_seconds() {
        let Some((skin, global)) = owm_paths() else {
            eprintln!("skip: the Open-World Memories skin is not present");
            return;
        };
        let mut cutscene =
            LuaCutScene::open(&skin, &global, "ja").expect("the skin has a cutscene");
        cutscene.activate(&missing_videos(), 0.6).expect("activate");
        let mut finished_ms = None;
        for frame in 0..400 {
            let now = f64::from(frame) * 1000.0 / 60.0;
            if cutscene.step(now) == CutSceneStep::Finished {
                finished_ms = Some(now);
                break;
            }
        }
        // C# fades for OUTRO_FADE_SECONDS (0.6 s) after the last video before it hands back (:18-19).
        let finished_ms = finished_ms.expect("the fade ends");
        assert!(
            finished_ms >= 600.0,
            "finished after the fade, at {finished_ms} ms"
        );
        assert!(
            finished_ms < 1000.0,
            "not much later than the fade, at {finished_ms} ms"
        );
    }
}
