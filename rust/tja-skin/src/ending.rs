//! CActImplClearAnimation/EndAnimeScript normal 1P ending, reference 56904e4.
//! The original Lua selects and positions every frame; Rust supplies its clock.
#[cfg(test)]
use crate::lua::graph_name;
use crate::lua::{
    trim_texture_cache, LuaDrawCommand, LuaScript, LuaScriptError, ResolvedLuaDraw, TextureMetadata,
};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
};
use tja_core::{DanExamStatus, PlayResultTja};
use tja_render::{Frame, Texture};

pub const END_DURATION_MS: f64 = 300.0 * 22.0;
pub const RESULT_FADE_OUT_MS: f64 = 100.0 * 30.0;
const CACHE_TEXTURE_LIMIT: usize = 8;
const CACHE_PIXEL_BYTES_LIMIT: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy)]
pub struct EndingTiming {
    pub hold_ms: f64,
    pub fade_ms: f64,
}
impl EndingTiming {
    pub fn load(dir: &Path) -> Self {
        let config = crate::config::SkinConfig::load(dir).unwrap_or_default();
        let duration = |key, default| {
            config
                .get(key)
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(default)
        };
        Self {
            hold_ms: duration("Game_End_Hold_MS", END_DURATION_MS),
            fade_ms: duration("Game_End_Fade_MS", RESULT_FADE_OUT_MS),
        }
    }
    pub fn total_ms(self) -> f64 {
        self.hold_ms + self.fade_ms
    }
    fn alpha(self, elapsed_ms: f64) -> f32 {
        let counter = ((elapsed_ms - self.hold_ms).max(0.0) / (self.fade_ms / 100.0))
            .floor()
            .min(100.0) as u32;
        (counter * 255 / 100) as f32 / 255.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndingMode {
    Failed,
    Clear,
    FullCombo,
    AllPerfect,
    DanFailed,
    DanRedPass,
    DanRedFullCombo,
    DanRedPerfect,
    DanGoldPass,
    DanGoldFullCombo,
    DanGoldPerfect,
    TowerDropout,
    TowerPass,
    TowerFullCombo,
    TowerPerfect,
}

impl EndingMode {
    pub fn modes_for_course(course_index: i32) -> &'static [EndingMode] {
        match course_index {
            5 => &[
                EndingMode::DanFailed,
                EndingMode::DanRedPass,
                EndingMode::DanRedFullCombo,
                EndingMode::DanRedPerfect,
                EndingMode::DanGoldPass,
                EndingMode::DanGoldFullCombo,
                EndingMode::DanGoldPerfect,
            ],
            6 => &[
                EndingMode::TowerDropout,
                EndingMode::TowerPass,
                EndingMode::TowerFullCombo,
                EndingMode::TowerPerfect,
            ],
            _ => &[
                EndingMode::Failed,
                EndingMode::Clear,
                EndingMode::FullCombo,
                EndingMode::AllPerfect,
            ],
        }
    }

    pub fn for_result(course_index: i32, result: &PlayResultTja) -> EndingMode {
        if course_index == 6 {
            if result.tower_failed {
                EndingMode::TowerDropout
            } else if result.all_perfect {
                EndingMode::TowerPerfect
            } else if result.full_combo {
                EndingMode::TowerFullCombo
            } else {
                EndingMode::TowerPass
            }
        } else if course_index == 5 {
            match (
                result.dan_overall_status,
                result.all_perfect,
                result.full_combo,
            ) {
                (Some(DanExamStatus::Failure) | None, _, _) => EndingMode::DanFailed,
                (Some(DanExamStatus::BetterSuccess), true, _) => EndingMode::DanGoldPerfect,
                (Some(DanExamStatus::BetterSuccess), _, true) => EndingMode::DanGoldFullCombo,
                (Some(DanExamStatus::BetterSuccess), _, _) => EndingMode::DanGoldPass,
                (Some(DanExamStatus::Success), true, _) => EndingMode::DanRedPerfect,
                (Some(DanExamStatus::Success), _, true) => EndingMode::DanRedFullCombo,
                (Some(DanExamStatus::Success), _, _) => EndingMode::DanRedPass,
            }
        } else if !result.cleared {
            EndingMode::Failed
        } else if result.all_perfect {
            EndingMode::AllPerfect
        } else if result.full_combo {
            EndingMode::FullCombo
        } else {
            EndingMode::Clear
        }
    }

    pub fn script_candidates(self) -> &'static [&'static str] {
        match self {
            EndingMode::Failed => &["ClearFailed"],
            EndingMode::Clear => &["Clear"],
            EndingMode::FullCombo => &["FullCombo"],
            EndingMode::AllPerfect => &["AllPerfect"],
            EndingMode::DanFailed => &["Dan_Fail", "ClearFailed"],
            EndingMode::DanRedPass => &["Dan_Red_Pass", "Clear"],
            EndingMode::DanRedFullCombo => &["Dan_Red_FullCombo", "FullCombo"],
            EndingMode::DanRedPerfect => &["Dan_Red_Perfect", "AllPerfect"],
            EndingMode::DanGoldPass => &["Dan_Gold_Pass", "Dan_Red_Pass", "Clear"],
            EndingMode::DanGoldFullCombo => {
                &["Dan_Gold_FullCombo", "Dan_Red_FullCombo", "FullCombo"]
            }
            EndingMode::DanGoldPerfect => &["Dan_Gold_Perfect", "Dan_Red_Perfect", "AllPerfect"],
            EndingMode::TowerDropout => &["Tower_Dropout", "ClearFailed"],
            EndingMode::TowerPass => &["Tower_TopReached_Pass", "Clear"],
            EndingMode::TowerFullCombo => &["Tower_TopReached_FullCombo", "FullCombo"],
            EndingMode::TowerPerfect => &["Tower_TopReached_Perfect", "AllPerfect"],
        }
    }

    /// Ordered sound paths mirror OpenTaiko's specialized sound followed by
    /// the same fallback sounds used by its end-animation stage.
    pub fn sound_candidates(self) -> &'static [&'static str] {
        match self {
            EndingMode::Failed => &["Sounds/Failed"],
            EndingMode::Clear => &["Sounds/Clear"],
            EndingMode::FullCombo => &["Sounds/FullCombo"],
            EndingMode::AllPerfect => &["Sounds/AllPerfect"],
            EndingMode::DanFailed => &["Sounds/Dan/Dan_Fail", "Sounds/Failed"],
            EndingMode::DanRedPass => &["Sounds/Dan/Dan_Red_Pass", "Sounds/Clear"],
            EndingMode::DanRedFullCombo => &["Sounds/Dan/Dan_Red_FullCombo", "Sounds/FullCombo"],
            EndingMode::DanRedPerfect => &["Sounds/Dan/Dan_Red_Perfect", "Sounds/AllPerfect"],
            EndingMode::DanGoldPass => &[
                "Sounds/Dan/Dan_Gold_Pass",
                "Sounds/Dan/Dan_Red_Pass",
                "Sounds/Clear",
            ],
            EndingMode::DanGoldFullCombo => &[
                "Sounds/Dan/Dan_Gold_FullCombo",
                "Sounds/Dan/Dan_Red_FullCombo",
                "Sounds/FullCombo",
            ],
            EndingMode::DanGoldPerfect => &[
                "Sounds/Dan/Dan_Gold_Perfect",
                "Sounds/Dan/Dan_Red_Perfect",
                "Sounds/AllPerfect",
            ],
            EndingMode::TowerDropout => &["Sounds/Tower/Tower_Dropout", "Sounds/Failed"],
            EndingMode::TowerPass => &["Sounds/Tower/Tower_TopReached_Pass", "Sounds/Clear"],
            EndingMode::TowerFullCombo => &[
                "Sounds/Tower/Tower_TopReached_FullCombo",
                "Sounds/FullCombo",
            ],
            EndingMode::TowerPerfect => {
                &["Sounds/Tower/Tower_TopReached_Perfect", "Sounds/AllPerfect"]
            }
        }
    }
}

type PreparedEndingGpu = (
    LuaScript,
    HashMap<String, TextureMetadata>,
    HashMap<String, u16>,
);

pub struct EndingSkin {
    timing: EndingTiming,
    root: PathBuf,
    script: Option<LuaScript>,
    commands: Vec<LuaDrawCommand>,
    textures: HashMap<String, Texture>,
    recent_textures: VecDeque<String>,
    last_ms: f64,
    fade_tile: Option<Texture>,
    fade_path: PathBuf,
    gpu_paths: Vec<PathBuf>,
    metadata: HashMap<String, TextureMetadata>,
    gpu_slots: HashMap<String, u16>,
    prepared_gpu: HashMap<EndingMode, PreparedEndingGpu>,
    gpu_fade_slot: Option<u16>,
}

/// `CActImplClearAnimation.Activate/UpdateClearAnimation` chooses a course
/// specific animation first, then falls back through the regular clear
/// animation. Keep the fallback order identical so skins can omit special
/// Dan/Tower scripts without losing their ending scene.
impl EndingSkin {
    pub fn available(dir: &Path) -> bool {
        dir.join("Graphics/5_Game/9_End/Clear/Script.lua").is_file()
    }

    pub fn new(dir: &Path) -> Self {
        Self {
            timing: EndingTiming::load(dir),
            root: dir.join("Graphics/5_Game/9_End"),
            script: None,
            commands: Vec::new(),
            textures: HashMap::new(),
            recent_textures: VecDeque::with_capacity(CACHE_TEXTURE_LIMIT),
            last_ms: 0.0,
            fade_tile: crate::texture::from_file(&dir.join("Graphics/Tile_Black.png")).ok(),
            fade_path: dir.join("Graphics/Tile_Black.png"),
            gpu_paths: Vec::new(),
            metadata: HashMap::new(),
            gpu_slots: HashMap::new(),
            prepared_gpu: HashMap::new(),
            gpu_fade_slot: None,
        }
    }

    fn script_path(&self, mode: EndingMode) -> PathBuf {
        mode.script_candidates()
            .iter()
            .map(|name| self.root.join(name).join("Script.lua"))
            .find(|path| path.is_file())
            .unwrap_or_else(|| self.root.join("Clear/Script.lua"))
    }

    /// Read all registered PNG headers during song loading. Android uploads
    /// their original pixels before play; the ending never decodes a new PNG.
    pub fn gpu_assets(&mut self, course_index: i32) -> Result<&[PathBuf], LuaScriptError> {
        let mut paths = std::collections::BTreeSet::new();
        for &mode in EndingMode::modes_for_course(course_index) {
            let path = self.script_path(mode);
            let mut script = LuaScript::load(&path)?;
            let clear = !matches!(
                mode,
                EndingMode::Failed | EndingMode::DanFailed | EndingMode::TowerDropout
            );
            script.set_result_context(1, false, &[clear], &[if clear { 100.0 } else { 0.0 }])?;
            let mut commands = Vec::new();
            let mut metadata = HashMap::new();
            script.init_into(&mut commands)?;
            script.visit_metadata_draws(&commands, 1.0, &mut metadata, |_| {})?;
            for name in metadata.keys() {
                paths.insert(crate::lua::resolve_asset_path(script.script_dir(), name)?);
            }
            // Compile the actual VM now, but leave init uncalled so the real
            // result context and non-idempotent user init run exactly once.
            self.prepared_gpu
                .insert(mode, (LuaScript::load(&path)?, metadata, HashMap::new()));
        }
        if self.fade_tile.is_some() {
            paths.insert(
                self.fade_path
                    .canonicalize()
                    .map_err(|e| LuaScriptError::Io(e.to_string()))?,
            );
        }
        self.gpu_paths = paths.into_iter().collect();
        for (script, metadata, slots) in self.prepared_gpu.values_mut() {
            for name in metadata.keys() {
                let path = crate::lua::resolve_asset_path(script.script_dir(), name)?;
                if let Some(index) = self.gpu_paths.iter().position(|p| p == &path) {
                    slots.insert(name.clone(), index as u16);
                }
            }
        }
        self.gpu_fade_slot = self
            .gpu_paths
            .iter()
            .position(|p| p == &self.fade_path)
            .map(|i| i as u16);
        if self.gpu_fade_slot.is_none() && self.fade_tile.is_some() {
            let path = self
                .fade_path
                .canonicalize()
                .map_err(|e| LuaScriptError::Io(e.to_string()))?;
            self.gpu_fade_slot = self
                .gpu_paths
                .iter()
                .position(|p| p == &path)
                .map(|i| i as u16);
        }
        Ok(&self.gpu_paths)
    }

    fn prepare(
        &mut self,
        result: &PlayResultTja,
        course_index: i32,
    ) -> Result<bool, LuaScriptError> {
        if self.script.is_none() {
            let mode = EndingMode::for_result(course_index, result);
            let mut script =
                if let Some((script, metadata, slots)) = self.prepared_gpu.remove(&mode) {
                    self.metadata = metadata;
                    self.gpu_slots = slots;
                    script
                } else {
                    LuaScript::load(&self.script_path(mode))?
                };
            script.set_result_context(1, false, &[result.cleared], &[result.gauge as f32])?;
            script.init_into(&mut self.commands)?;
            // registration is lazy for these image sequences; a frame
            // resolves on draw; a bounded recent-frame cache avoids 60+ PNG preload.
            // Keep init's blend/scale/opacity commands; discarding all init
            // commands loses the legacy additive clear-text effect.
            self.commands
                .retain(|command| !matches!(command, LuaDrawCommand::AddGraph { .. }));
            script.apply_state_commands(&self.commands, &mut self.textures)?;
            script.begin_end_anime(0)?;
            self.script = Some(script);
            return Ok(true);
        }
        Ok(false)
    }

    fn advance(&mut self, elapsed_ms: f64) -> Result<(), LuaScriptError> {
        let script = self.script.as_mut().unwrap();
        let elapsed = elapsed_ms.max(self.last_ms);
        let delta = ((elapsed - self.last_ms) / 1000.0) as f32;
        self.last_ms = elapsed;
        script.end_frame_into(delta, 0, &mut self.commands)?;
        Ok(())
    }

    fn visit_gpu_commands(
        &mut self,
        scale: f32,
        emit: &mut impl FnMut(crate::GameplaySpriteDraw) -> bool,
    ) -> Result<bool, LuaScriptError> {
        let script = self.script.as_ref().unwrap();
        let slots = &mut self.gpu_slots;
        let paths = &self.gpu_paths;
        let mut supported = true;
        script.visit_metadata_draws(&self.commands, scale, &mut self.metadata, |resolved| {
            let ResolvedLuaDraw::Sprite { filename, draw, .. } = resolved else {
                supported = false;
                return;
            };
            if draw.opacity <= 0.0 {
                return;
            }
            let slot = slots.get(filename).copied().or_else(|| {
                let path = crate::lua::resolve_asset_path(script.script_dir(), filename).ok()?;
                let slot = paths.iter().position(|p| p == &path)? as u16;
                slots.insert(filename.to_owned(), slot);
                Some(slot)
            });
            let Some(slot) = slot else {
                supported = false;
                return;
            };
            if draw.blend_mode == tja_render::BlendMode::Sub {
                supported = false;
                return;
            }
            supported &= emit(crate::GameplaySpriteDraw {
                texture: crate::GameplaySpriteTexture::EndingLua,
                dynamic_texture_index: Some(slot),
                source: draw.source,
                destination: draw.destination,
                opacity: draw.opacity,
                tint: draw.tint.unwrap_or(0xFFFF_FFFF),
                anchor_time_ms: 0.0,
                velocity: (0.0, 0.0),
                rotation_degrees: draw.rotation_degrees,
                flip_x: draw.flip_x,
                blend_mode: draw.blend_mode,
            });
        })?;
        Ok(supported)
    }

    pub fn visit_gpu(
        &mut self,
        scale: f32,
        elapsed_ms: f64,
        result: &PlayResultTja,
        course: i32,
        resolution: (f32, f32),
        mut emit: impl FnMut(crate::GameplaySpriteDraw) -> bool,
    ) -> Result<bool, LuaScriptError> {
        if self.prepare(result, course)? && !self.visit_gpu_commands(scale, &mut emit)? {
            return Ok(false);
        }
        self.advance(elapsed_ms)?;
        if !self.visit_gpu_commands(scale, &mut emit)? {
            return Ok(false);
        }
        let alpha = self.timing.alpha(elapsed_ms);
        if alpha > 0.0 {
            if let Some(tile) = self.fade_tile.as_ref() {
                let Some(slot) = self.gpu_fade_slot else {
                    return Ok(false);
                };
                let mut draw = crate::static_gameplay_sprite(
                    crate::GameplaySpriteTexture::EndingLua,
                    (0, 0, tile.width, tile.height),
                    (0.0, 0.0, resolution.0, resolution.1),
                    alpha,
                );
                draw.dynamic_texture_index = Some(slot);
                return Ok(emit(draw));
            }
        }
        Ok(true)
    }

    pub fn draw(
        &mut self,
        frame: &mut Frame,
        scale: f32,
        elapsed_ms: f64,
        result: &PlayResultTja,
        course_index: i32,
    ) -> Result<(), LuaScriptError> {
        if self.prepare(result, course_index)? {
            self.script.as_ref().unwrap().draw_commands(
                frame,
                &self.commands,
                scale,
                &mut self.textures,
            )?;
        }
        self.advance(elapsed_ms)?;
        let script = self.script.as_ref().unwrap();
        script.draw_commands(frame, &self.commands, scale, &mut self.textures)?;
        self.trim_texture_cache();
        // Gameplay's actFOClear is CActFIFOResult: 0..100 at 30ms.
        // It covers the whole composition, including the ending text.
        let alpha = self.timing.alpha(elapsed_ms);
        if alpha > 0.0 {
            if let Some(tile) = &self.fade_tile {
                tile.blit_with_opacity(
                    frame,
                    0,
                    0,
                    tile.width,
                    tile.height,
                    0.0,
                    0.0,
                    frame.width as f32,
                    frame.height as f32,
                    alpha,
                );
            }
        }
        Ok(())
    }

    fn trim_texture_cache(&mut self) {
        trim_texture_cache(
            &mut self.textures,
            &mut self.recent_textures,
            &self.commands,
            CACHE_TEXTURE_LIMIT,
            CACHE_PIXEL_BYTES_LIMIT,
        );
    }
}

#[cfg(test)]
fn result_fade_out_alpha(elapsed_ms: f64) -> f32 {
    EndingTiming {
        hold_ms: END_DURATION_MS,
        fade_ms: RESULT_FADE_OUT_MS,
    }
    .alpha(elapsed_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pocket_short_ending_covers_the_stage_before_handoff() {
        let timing = EndingTiming::load(Path::new("../../app/src/main/assets/skins/pocket-simple"));
        assert_eq!(timing.total_ms(), 2150.0);
        assert_eq!(timing.alpha(1800.0), 0.0);
        assert!(timing.alpha(1975.0) > 0.49);
        assert_eq!(timing.alpha(timing.total_ms()), 1.0);
        let original = EndingTiming::load(Path::new("../../app/src/main/assets/skins/jpn-nijiiro"));
        assert_eq!(original.total_ms(), END_DURATION_MS + RESULT_FADE_OUT_MS);
    }

    #[test]
    fn nijiiro_gpu_ending_preserves_cpu_script_pixels_without_runtime_png_decoding() {
        let root = Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
        if !root.is_dir() {
            eprintln!("skip: the jpn-nijiiro asset is not present");
            return;
        }
        let song = tja_core::parse_with(
            "BPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
            tja_core::ParseOptions::new("ending.tja"),
        )
        .unwrap();
        let engine =
            tja_core::GameEngine::new(song.courses[0].clone(), tja_core::GameSettings::default());
        let mut result = engine.result();
        result.cleared = true;
        result.full_combo = true;
        result.all_perfect = true;
        let mut cpu = EndingSkin::new(root);
        let mut gpu = EndingSkin::new(root);
        let paths = gpu.gpu_assets(3).unwrap().to_vec();
        assert!(paths.len() > 100);
        assert!(
            gpu.textures.is_empty(),
            "asset registration must only read headers"
        );
        let mut textures = HashMap::new();
        for time in [
            0.0, 33.0, 500.0, 1155.0, 2013.0, 4000.0, 6600.0, 8100.0, 9599.0,
        ] {
            let mut expected = vec![0; 1280 * 720];
            let mut actual = vec![0; 1280 * 720];
            cpu.draw(
                &mut Frame::new(&mut expected, 1280, 720),
                1.0,
                time,
                &result,
                3,
            )
            .unwrap();
            assert!(gpu
                .visit_gpu(1.0, time, &result, 3, (1280.0, 720.0), |draw| {
                    let slot = draw.dynamic_texture_index.unwrap() as usize;
                    let tex = textures
                        .entry(slot)
                        .or_insert_with(|| crate::texture::from_file(&paths[slot]).unwrap());
                    crate::draw_texture_gameplay_sprite(
                        &mut Frame::new(&mut actual, 1280, 720),
                        tex,
                        draw,
                    )
                })
                .unwrap());
            assert_eq!(actual, expected, "ending at {time}ms");
            assert!(
                gpu.textures.is_empty(),
                "GPU frame decoded PNG pixels at {time}ms"
            );
        }
        assert!(
            !gpu.visit_gpu(1.0, 9599.0, &result, 3, (1280.0, 720.0), |_| false)
                .unwrap(),
            "insufficient output capacity must request CPU fallback"
        );
    }

    #[test]
    fn gpu_ending_compiles_before_play_and_initializes_the_real_vm_once() {
        let root =
            std::env::temp_dir().join(format!("tjapocket-ending-prewarm-{}", std::process::id()));
        let folder = root.join("Graphics/5_Game/9_End/Clear");
        std::fs::create_dir_all(&folder).unwrap();
        let script = folder.join("Script.lua");
        std::fs::write(&script,"local initialized=0\nfunction init() initialized=initialized+1; func:AddGraph('frame.png') end\nfunction draw(player) func:DrawGraph(initialized,0,'frame.png') end\n").unwrap();
        let file = std::fs::File::create(folder.join("frame.png")).unwrap();
        let mut encoder = png::Encoder::new(file, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[255, 0, 0, 255])
            .unwrap();
        let mut ending = EndingSkin::new(&root);
        ending.gpu_assets(3).unwrap();
        // Reading/compiling the script at the transition would now fail.
        std::fs::remove_file(script).unwrap();
        let song = tja_core::parse_with(
            "BPM:120\nCOURSE:Oni\n#START\n1,\n#END",
            tja_core::ParseOptions::new("ending.tja"),
        )
        .unwrap();
        let result =
            tja_core::GameEngine::new(song.courses[0].clone(), tja_core::GameSettings::default())
                .result();
        let mut draws = Vec::new();
        assert!(ending
            .visit_gpu(1., 0., &result, 3, (1280., 720.), |d| {
                draws.push(d);
                true
            })
            .unwrap());
        assert!(
            draws.iter().all(|d| d.destination.0 == 1.),
            "init must run once on the actual VM"
        );
        assert!(!draws.is_empty());
        assert!(ending.textures.is_empty());
        assert_eq!(
            root.parent().unwrap().canonicalize().unwrap(),
            std::env::temp_dir().canonicalize().unwrap()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn result_exit_fades_the_complete_stage_over_source_100_ticks() {
        assert_eq!(result_fade_out_alpha(END_DURATION_MS), 0.0);
        assert_eq!(result_fade_out_alpha(END_DURATION_MS + 29.0), 0.0);
        assert_eq!(result_fade_out_alpha(END_DURATION_MS + 30.0), 2.0 / 255.0);
        assert_eq!(
            result_fade_out_alpha(END_DURATION_MS + 1500.0),
            127.0 / 255.0
        );
        assert_eq!(
            result_fade_out_alpha(END_DURATION_MS + RESULT_FADE_OUT_MS),
            1.0
        );
    }

    #[test]
    fn full_combo_loop_reuses_decoded_frames_and_preserves_pixels() {
        use std::sync::Arc;
        let song = tja_core::parse_with(
            "BPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
            tja_core::ParseOptions::new("ending.tja"),
        )
        .unwrap();
        let engine =
            tja_core::GameEngine::new(song.courses[0].clone(), tja_core::GameSettings::default());
        let mut result = engine.result();
        result.cleared = true;
        result.full_combo = true;
        result.all_perfect = false;
        if !Path::new("../../app/src/main/assets/skins/jpn-nijiiro").is_dir() {
            eprintln!("skip: the jpn-nijiiro asset is not present");
            return;
        }
        let mut skin = EndingSkin::new(Path::new("../../app/src/main/assets/skins/jpn-nijiiro"));
        let mut pixels = vec![0; 1280 * 720];
        skin.draw(
            &mut Frame::new(&mut pixels, 1280, 720),
            1.0,
            2300.0,
            &result,
            3,
        )
        .unwrap();
        let first = pixels.clone();
        let backing = Arc::downgrade(&skin.textures["loop_1.png"].shared_storage());
        for time in [2330.0, 2360.0, 2390.0] {
            pixels.fill(0);
            skin.draw(
                &mut Frame::new(&mut pixels, 1280, 720),
                1.0,
                time,
                &result,
                3,
            )
            .unwrap();
            assert!(
                skin.textures.contains_key("loop_1.png"),
                "recent loop frame was evicted"
            );
        }
        let original = backing
            .upgrade()
            .expect("loop frame was discarded and decoded again");
        assert!(Arc::ptr_eq(
            &original,
            &skin.textures["loop_1.png"].shared_storage()
        ));
        assert_eq!(pixels, first, "repeated loop frame pixels differ");
        assert!(skin.textures.len() <= CACHE_TEXTURE_LIMIT);
    }

    #[test]
    fn repeated_full_combo_loop_avoids_reload_without_changing_output() {
        use std::time::Instant;
        let song = tja_core::parse_with(
            "BPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
            tja_core::ParseOptions::new("ending.tja"),
        )
        .unwrap();
        let engine =
            tja_core::GameEngine::new(song.courses[0].clone(), tja_core::GameSettings::default());
        let mut result = engine.result();
        result.cleared = true;
        result.full_combo = true;
        result.all_perfect = false;
        let dir = Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
        if !dir.is_dir() {
            eprintln!("skip: the jpn-nijiiro asset is not present");
            return;
        }
        let run = |evict_old_frames: bool| {
            let mut skin = EndingSkin::new(dir);
            let mut pixels = vec![0; 1280 * 720];
            let mut hashes = Vec::new();
            let mut missing = 0;
            let mut times = Vec::new();
            for index in 0..123 {
                pixels.fill(0);
                let time = 2300.0 + index as f64 * 30.0;
                let name = format!("loop_{}.png", (time / 30.0).floor() as usize % 3);
                if index >= 3 && !skin.textures.contains_key(&name) {
                    missing += 1;
                }
                let start = Instant::now();
                skin.draw(
                    &mut Frame::new(&mut pixels, 1280, 720),
                    1.0,
                    time,
                    &result,
                    3,
                )
                .unwrap();
                if evict_old_frames {
                    skin.textures.retain(|name, _| {
                        skin.commands
                            .iter()
                            .any(|command| graph_name(command) == Some(name.as_str()))
                    });
                    skin.recent_textures
                        .retain(|name| skin.textures.contains_key(name));
                }
                if index >= 3 {
                    times.push(start.elapsed().as_secs_f64() * 1000.0);
                }
                hashes.push(pixels.iter().fold(0u64, |hash, pixel| {
                    hash.wrapping_mul(31).wrapping_add(*pixel as u64)
                }));
            }
            times.sort_by(f64::total_cmp);
            (
                hashes,
                missing,
                times.iter().sum::<f64>() / times.len() as f64,
                times[114],
            )
        };
        let before = run(true);
        let after = run(false);
        assert_eq!(after.0, before.0, "cache policy changed ending pixels");
        assert_eq!(
            before.1, 120,
            "old policy should miss every revisited loop frame"
        );
        assert_eq!(after.1, 0, "warmed loop should reuse every decoded frame");
        println!("ending cache host probe (not device FPS): old mean/P95={:.4}/{:.4}ms misses={}, recent mean/P95={:.4}/{:.4}ms misses={}",
            before.2,before.3,before.1,after.2,after.3,after.1);
    }

    #[test]
    fn ending_cache_bounds_inactive_pixels_and_keeps_required_large_frames() {
        let mut skin = EndingSkin::new(Path::new("unused"));
        for i in 0..10 {
            skin.textures
                .insert(format!("{i}.png"), Texture::solid(1024, 1024, 0));
        }
        skin.commands.push(LuaDrawCommand::DrawGraph {
            x: 0.0,
            y: 0.0,
            filename: "9.png".into(),
        });
        skin.trim_texture_cache();
        assert!(skin.textures.contains_key("9.png"));
        assert!(skin.textures.len() <= CACHE_TEXTURE_LIMIT);
        assert!(
            skin.textures
                .values()
                .map(|t| t.pixels.len() * 4)
                .sum::<usize>()
                <= CACHE_PIXEL_BYTES_LIMIT
        );
        skin.textures
            .insert("large.png".into(), Texture::solid(2049, 2049, 0));
        skin.commands = vec![LuaDrawCommand::DrawGraph {
            x: 0.0,
            y: 0.0,
            filename: "large.png".into(),
        }];
        skin.trim_texture_cache();
        assert_eq!(skin.textures.len(), 1);
        assert!(skin.textures.contains_key("large.png"));
    }

    #[test]
    fn ending_mode_uses_dan_and_tower_specific_scripts_before_normal_fallbacks() {
        let mut result = PlayResultTja {
            regular: Default::default(),
            dan_notes_total: 0,
            rank_ceiling: 1_000_000,
            cleared: true,
            all_perfect: false,
            full_combo: false,
            gauge: 100.0,
            score: 0,
            perfect: 1,
            good: 0,
            bad: 0,
            roll_hits: 0,
            adlib: 0,
            mine: 0,
            mine_avoid: 0,
            max_combo: 1,
            total_notes: 1,
            branch: 0,
            dan_song_results: Vec::new(),
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_song_reached: None,
            dan_overall_status: Some(DanExamStatus::BetterSuccess),
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        assert_eq!(
            EndingMode::for_result(5, &result).script_candidates(),
            &["Dan_Gold_Pass", "Dan_Red_Pass", "Clear"]
        );

        result.dan_overall_status = Some(DanExamStatus::Failure);
        assert_eq!(
            EndingMode::for_result(5, &result).script_candidates(),
            &["Dan_Fail", "ClearFailed"]
        );

        result.dan_overall_status = None;
        result.tower_lives_max = 5;
        result.tower_failed = true;
        assert_eq!(
            EndingMode::for_result(6, &result).script_candidates(),
            &["Tower_Dropout", "ClearFailed"]
        );

        result.tower_failed = false;
        result.full_combo = true;
        assert_eq!(
            EndingMode::for_result(6, &result).script_candidates(),
            &["Tower_TopReached_FullCombo", "FullCombo"]
        );
    }

    #[test]
    fn normal_endings_choose_full_combo_before_clear_and_clear_after_a_bad() {
        let mut result = PlayResultTja {
            regular: Default::default(),
            dan_notes_total: 0,
            rank_ceiling: 1_000_000,
            cleared: true,
            all_perfect: false,
            full_combo: true,
            gauge: 100.0,
            score: 0,
            perfect: 90,
            good: 5,
            bad: 0,
            roll_hits: 0,
            adlib: 0,
            mine: 0,
            mine_avoid: 0,
            max_combo: 95,
            total_notes: 95,
            branch: 0,
            dan_song_results: Vec::new(),
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_song_reached: None,
            dan_overall_status: None,
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        // Good notes keep a full combo (0.7.0.7 CActImplClearAnimation.cs:82-91), so the
        // FullCombo sound wins over Clear.
        assert_eq!(EndingMode::for_result(0, &result), EndingMode::FullCombo);
        assert_eq!(
            EndingMode::for_result(0, &result).sound_candidates(),
            &["Sounds/FullCombo"]
        );
        assert_eq!(
            EndingMode::for_result(0, &result).script_candidates(),
            &["FullCombo"]
        );

        // A bad note breaks the combo but the play still cleared: Clear.
        result.full_combo = false;
        result.good = 3;
        result.bad = 2;
        assert_eq!(EndingMode::for_result(0, &result), EndingMode::Clear);
        assert_eq!(
            EndingMode::for_result(0, &result).sound_candidates(),
            &["Sounds/Clear"]
        );

        result.good = 0;
        result.bad = 0;
        result.full_combo = true;
        result.all_perfect = true;
        assert_eq!(EndingMode::for_result(0, &result), EndingMode::AllPerfect);
        assert_eq!(
            EndingMode::for_result(0, &result).sound_candidates(),
            &["Sounds/AllPerfect"]
        );

        result.cleared = false;
        result.all_perfect = false;
        result.full_combo = false;
        assert_eq!(EndingMode::for_result(0, &result), EndingMode::Failed);
        assert_eq!(
            EndingMode::for_result(0, &result).sound_candidates(),
            &["Sounds/Failed"]
        );
    }

    #[test]
    fn original_normal_ending_scripts_accept_the_player_argument_and_draw_assets() {
        let dir = Path::new("../../app/src/main/assets/open-taiko");
        if !dir.is_dir() {
            eprintln!("skip: the open-taiko asset is not present");
            return;
        }
        assert!(EndingSkin::available(dir));
        for (cleared, full_combo, all_perfect) in [
            (false, false, false),
            (true, false, false),
            (true, true, false),
            (true, true, true),
        ] {
            let mut skin = EndingSkin::new(dir);
            let mut pixels = vec![0; 960 * 540];
            let mut frame = Frame::new(&mut pixels, 960, 540);
            let result = PlayResultTja {
                regular: Default::default(),
                dan_notes_total: 0,
                rank_ceiling: 1_000_000,
                cleared,
                full_combo,
                all_perfect,
                gauge: 100.0,
                score: 0,
                perfect: 1,
                good: 0,
                bad: 0,
                roll_hits: 0,
                adlib: 0,
                mine: 0,
                mine_avoid: 0,
                max_combo: 1,
                total_notes: 1,
                branch: 0,
                dan_song_results: Vec::new(),
                dan_exam_results: Vec::new(),
                dan_failed_segment: -1,
                dan_failure_song_title: None,
                dan_song_reached: None,
                dan_overall_status: None,
                tower_failed: false,
                tower_lives_remaining: -1,
                tower_lives_max: -1,
            };
            for ms in [0.0, 300.0, 1200.0, 2000.0, 4000.0, 6500.0] {
                frame.fill(0);
                skin.draw(&mut frame, 0.5, ms, &result, 3).unwrap();
                assert!(
                    skin.textures.len() <= 8,
                    "sequence cache grew without bound"
                );
            }
            assert!(
                frame.pixels.iter().any(|pixel| *pixel != 0),
                "ending script drew nothing"
            );
        }
    }

    #[test]
    fn nijiiro_original_ending_assets_are_not_treated_as_missing_without_lua() {
        let dir = Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
        if !dir.is_dir() {
            eprintln!("skip: the jpn-nijiiro asset is not present");
            return;
        }
        assert!(EndingSkin::available(dir));
        for mode in ["Clear", "ClearFailed", "FullCombo", "AllPerfect"] {
            let mut script = LuaScript::load(
                &dir.join("Graphics/5_Game/9_End")
                    .join(mode)
                    .join("Script.lua"),
            )
            .unwrap();
            script
                .set_result_context(1, false, &[true], &[100.0])
                .unwrap();
            let mut commands = Vec::new();
            script.init_into(&mut commands).unwrap();
            script.begin_end_anime(0).unwrap();
            let mut textures = HashMap::new();
            let mut pixels = vec![0; 1280 * 720];
            let mut frame = Frame::new(&mut pixels, 1280, 720);
            for elapsed in [0.0, 0.374, 0.6, 1.122, 2.07, 6.5] {
                script.end_frame_into(elapsed, 0, &mut commands).unwrap();
                script
                    .draw_commands(&mut frame, &commands, 1.0, &mut textures)
                    .unwrap();
            }
            assert!(
                frame.pixels.iter().any(|pixel| *pixel != 0),
                "{mode} is absent"
            );
        }
    }
}
