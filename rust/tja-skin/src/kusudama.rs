//! Regular 1P CActImplBalloon/KusudamaScript lifecycle. Skin pixels/scripts stay intact.
use crate::lua::{
    trim_texture_cache, LuaDrawCommand, LuaScript, LuaScriptError, ResolvedLuaDraw, TextureMetadata,
};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
};
use tja_render::{Frame, KusudamaDraw, Texture};

const STEP_MS: f64 = 1000.0 / 60.0;
const CACHE_BYTES: usize = 48 * 1024 * 1024;

pub(crate) struct KusudamaSkin {
    path: PathBuf,
    script: Option<LuaScript>,
    commands: Vec<LuaDrawCommand>,
    textures: HashMap<String, Texture>,
    metadata: HashMap<String, TextureMetadata>,
    recent: VecDeque<String>,
    note: Option<(u32, f64)>,
    last_ms: f64,
    result_sent: bool,
}

impl KusudamaSkin {
    #[allow(dead_code)]
    pub fn new(dir: &Path) -> Option<Self> {
        let packs =
            super::PackFiles::for_pack(&dir.join("Graphics/5_Game/Notes Skin (Taiko)"), None);
        Self::new_with_pack(dir, &packs)
    }

    pub fn new_with_pack(dir: &Path, packs: &super::PackFiles) -> Option<Self> {
        let folder = packs
            .dir("Kusudama")
            .unwrap_or_else(|| dir.join("Graphics/5_Game/11_Balloon/Kusudama"));
        let path = folder.join("Script.lua");
        path.is_file().then(|| Self {
            path,
            script: None,
            commands: Vec::new(),
            textures: HashMap::new(),
            metadata: HashMap::new(),
            recent: VecDeque::new(),
            note: None,
            last_ms: 0.0,
            result_sent: false,
        })
    }

    fn tick(&mut self, delta_ms: f64) -> Result<(), LuaScriptError> {
        let script = self.script.as_mut().unwrap();
        script.frame_into((delta_ms / 1000.0) as f32, &mut self.commands)?;
        script.apply_state_commands(&self.commands, &mut self.textures)
    }

    fn advance_to(&mut self, target: f64, exact: bool) -> Result<(), LuaScriptError> {
        // A paused display has no audio-clock delta. A large discontinuity
        // must fail the optional effect rather than block judgement indefinitely.
        if target - self.last_ms > 10_000.0 {
            return Err(LuaScriptError::Runtime(
                "Kusudama clock discontinuity exceeds 10 seconds".into(),
            ));
        }
        while self.last_ms + STEP_MS <= target + 0.000_001 {
            self.tick(STEP_MS)?;
            self.last_ms += STEP_MS;
        }
        if exact && target > self.last_ms {
            self.tick(target - self.last_ms)?;
            self.last_ms = target;
        }
        Ok(())
    }

    fn prepare(&mut self, gauge: f32, clear: bool, bpm: f32) -> Result<(), LuaScriptError> {
        if self.script.is_none() {
            let mut script = LuaScript::load(&self.path)?;
            script.set_game_context(1, false, &[clear], &[gauge], &[bpm])?;
            script.init_into(&mut self.commands)?;
            // Registration is metadata only here. The shared bridge retains
            // init's blend/scale state without decoding all 126MiB of images.
            script.apply_state_commands(&self.commands, &mut self.textures)?;
            script.visit_metadata_draws(&self.commands, 1.0, &mut self.metadata, |_| {})?;
            self.commands.clear();
            self.script = Some(script);
        }
        Ok(())
    }

    /// Called during stage loading. Preserve the initialized VM/state and read
    /// only PNG headers so Android can upload all registered graphs before play.
    pub fn gpu_assets(&mut self) -> Result<Vec<(String, PathBuf)>, LuaScriptError> {
        self.prepare(0.0, false, 120.0)?;
        let script = self.script.as_ref().unwrap();
        // Includes AddGraph entries that are invisible until a later phase.
        let names = self.metadata.keys().cloned().collect::<Vec<_>>();
        let mut assets = names
            .into_iter()
            .map(|filename| {
                let path = crate::lua::resolve_asset_path(script.script_dir(), &filename)?;
                Ok((filename, path))
            })
            .collect::<Result<Vec<_>, LuaScriptError>>()?;
        assets.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(assets)
    }

    pub fn visit_sprites(
        &mut self,
        scale: f32,
        visit: impl for<'a> FnMut(ResolvedLuaDraw<'a, TextureMetadata>),
    ) -> Result<(), LuaScriptError> {
        self.script.as_ref().unwrap().visit_metadata_draws(
            &self.commands,
            scale,
            &mut self.metadata,
            visit,
        )
    }

    pub fn update(
        &mut self,
        cue: KusudamaDraw,
        gauge: f32,
        clear: bool,
        bpm: f32,
    ) -> Result<bool, LuaScriptError> {
        if !cue.now_ms.is_finite() || !cue.start_time_ms.is_finite() {
            return Err(LuaScriptError::Runtime("non-finite Kusudama clock".into()));
        }
        self.prepare(gauge, clear, bpm)?;
        self.script
            .as_ref()
            .unwrap()
            .set_game_context(1, false, &[clear], &[gauge], &[bpm])?;
        if cue.now_ms < cue.start_time_ms {
            return Ok(false);
        }
        if self.note != Some((cue.note_id, cue.start_time_ms)) {
            self.note = Some((cue.note_id, cue.start_time_ms));
            self.last_ms = 0.0;
            self.result_sent = false;
            self.script.as_mut().unwrap().kusudama_event(None)?;
            self.tick(0.0)?;
        }
        let elapsed = (cue.now_ms - cue.start_time_ms).max(self.last_ms);
        if let Some((popped, at)) = cue.outcome.filter(|_| !self.result_sent) {
            if !at.is_finite() || at < cue.start_time_ms || at > cue.now_ms {
                return Err(LuaScriptError::Runtime(
                    "invalid Kusudama result time".into(),
                ));
            }
            self.advance_to(at - cue.start_time_ms, true)?;
            self.script.as_mut().unwrap().kusudama_event(Some(popped))?;
            self.last_ms = at - cue.start_time_ms;
            self.result_sent = true;
        }
        self.advance_to(elapsed, false)?;
        let script = self.script.as_mut().unwrap();
        script.draw_into(&mut self.commands)?;
        script.apply_state_commands(&self.commands, &mut self.textures)?;
        let visible = script.has_visible_draws(&self.commands);
        if !visible && self.result_sent {
            self.textures.clear();
            self.recent.clear();
        }
        Ok(visible)
    }

    pub fn draw(&mut self, frame: &mut Frame, scale: f32) -> Result<(), LuaScriptError> {
        self.script.as_ref().unwrap().draw_commands(
            frame,
            &self.commands,
            scale,
            &mut self.textures,
        )?;
        trim_texture_cache(
            &mut self.textures,
            &mut self.recent,
            &self.commands,
            16,
            CACHE_BYTES,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_pack_kusudama_folder_uses_the_same_skins_legacy_folder() {
        let root = std::env::temp_dir().join(format!("tja-pack-kusu-{}", std::process::id()));
        let pack = root.join("Graphics/5_Game/Notes Skin (Taiko)/1");
        let legacy = root.join("Graphics/5_Game/11_Balloon/Kusudama");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("Script.lua"), "function init() end").unwrap();
        assert!(KusudamaSkin::new(&root).unwrap().path.starts_with(&legacy));
        std::fs::create_dir_all(pack.join("Kusudama")).unwrap();
        assert!(
            KusudamaSkin::new(&root).is_none(),
            "an existing pack folder takes precedence"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn current_world_uses_the_pack_kusudama_script_and_lifecycle() {
        let Some(path) = std::env::var_os("TJA_POCKET_CURRENT_WORLD_SKIN") else {
            return;
        };
        let mut effect =
            KusudamaSkin::new(Path::new(&path)).expect("current pack has a kusudama script");
        assert!(effect
            .path
            .ends_with("Notes Skin (Taiko)/1/Kusudama/Script.lua"));
        let assets = effect.gpu_assets().unwrap();
        assert!(assets.iter().any(|(name, _)| name == "Kusudama.png"));
        let mut cue = KusudamaDraw {
            note_id: 1,
            start_time_ms: 0.0,
            now_ms: 0.0,
            outcome: None,
        };
        effect.update(cue, 50.0, false, 120.0).unwrap();
        cue.now_ms = 500.0;
        assert!(effect.update(cue, 50.0, false, 120.0).unwrap());
        cue.now_ms = 800.0;
        cue.outcome = Some((true, 700.0));
        assert!(effect.update(cue, 50.0, false, 120.0).unwrap());
    }

    #[test]
    fn original_kusudama_gpu_commands_do_not_decode_pixels() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        if !root.is_dir() {
            eprintln!("skip: the open-taiko asset is not present");
            return;
        }
        let mut effect = KusudamaSkin::new(&root).unwrap();
        let start = std::time::Instant::now();
        let assets = effect.gpu_assets().unwrap();
        assert!(!assets.is_empty());
        assert!(assets.iter().any(|(name, _)| name == "Effect_0.png"));
        assert!(effect.textures.is_empty());
        println!(
            "Kusu GPU prepare: {:.3}ms, {} PNG headers, 0 decoded pixel bytes",
            start.elapsed().as_secs_f64() * 1000.0,
            assets.len()
        );
        let mut times = Vec::new();
        let mut saw_additive = false;
        for popped in [true, false] {
            let mut visible_frames = 0;
            for frame in 0..180 {
                let now = frame as f64 * STEP_MS;
                let start = std::time::Instant::now();
                effect
                    .update(
                        KusudamaDraw {
                            note_id: if popped { 1 } else { 2 },
                            start_time_ms: 0.0,
                            now_ms: now,
                            outcome: (now >= 700.0).then_some((popped, 700.0)),
                        },
                        80.0,
                        true,
                        180.0,
                    )
                    .unwrap();
                let mut count = 0;
                effect
                    .visit_sprites(1.0, |resolved| match resolved {
                        ResolvedLuaDraw::Sprite { texture, draw, .. } => {
                            assert!(draw.source.0 + draw.source.2 <= texture.width);
                            assert!(draw.source.1 + draw.source.3 <= texture.height);
                            if draw.opacity > 0.0 {
                                count += 1;
                                saw_additive |= draw.blend_mode == tja_render::BlendMode::Add;
                            }
                        }
                        _ => panic!("reference Kusudama must be representable as sprites"),
                    })
                    .unwrap();
                visible_frames += usize::from(count > 0);
                times.push(start.elapsed().as_secs_f64() * 1000.0);
                assert!(
                    effect.textures.is_empty(),
                    "GPU path decoded a PNG at frame {frame}"
                );
            }
            assert!(visible_frames > 20);
        }
        assert!(
            saw_additive,
            "preserve Add blend for Android to composite over the actual backdrop"
        );
        times.sort_by(|a, b| a.total_cmp(b));
        println!(
            "Kusu GPU commands: {} frames, host p95={:.3}ms max={:.3}ms, 0 decoded pixel bytes",
            times.len(),
            times[times.len() * 95 / 100],
            times.last().unwrap()
        );
    }

    #[test]
    fn mirrored_kusudama_metadata_keeps_flip_without_decoding_the_image() {
        let (_root, mut effect) = fixture();
        effect
            .update(
                KusudamaDraw {
                    note_id: 1,
                    start_time_ms: 0.0,
                    now_ms: 0.0,
                    outcome: None,
                },
                80.0,
                true,
                120.0,
            )
            .unwrap();
        effect
            .script
            .as_ref()
            .unwrap()
            .apply_state_commands(
                &[LuaDrawCommand::SetScale {
                    x: -2.0,
                    y: 2.0,
                    filename: "idle.png".into(),
                }],
                &mut effect.textures,
            )
            .unwrap();
        let mut count = 0;
        effect
            .visit_sprites(1.0, |resolved| {
                if let ResolvedLuaDraw::Sprite { draw, .. } = resolved {
                    count += 1;
                    assert!(draw.flip_x);
                    assert!(draw.destination.2 > 0.0 && draw.destination.3 > 0.0);
                }
            })
            .unwrap();
        assert_eq!(count, 1);
        assert!(
            effect.textures.is_empty(),
            "metadata must not decode the mirrored sprite"
        );
    }

    fn fixture() -> (PathBuf, KusudamaSkin) {
        let root = std::env::temp_dir().join(format!(
            "kusu-script-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = root.join("Graphics/5_Game/11_Balloon/Kusudama");
        std::fs::create_dir_all(&path).unwrap();
        let png=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple/Graphics/5_Game/11_Balloon/Kusudama/Kusudama_Number.png");
        for name in ["idle.png", "pop.png", "miss.png"] {
            std::fs::copy(&png, path.join(name)).unwrap();
        }
        std::fs::write(
            path.join("Script.lua"),
            r#"
local state, age, heads = 0, 0, 0
function init()
    for _,name in ipairs({'idle.png','pop.png','miss.png'}) do func:AddGraph(name) end
    func:SetScale(2,2,'idle.png')
    func:SetBlendMode('Add','pop.png')
end
function kusuIn() state=1 age=0 heads=heads+1 end
function kusuBroke() assert(heads>0) state=2 age=0 end
function kusuMiss() assert(heads>0) state=3 age=0 end
function update() age=age+deltaTime if state>1 and age>=0.3 then state=0 end end
function draw()
    if state==1 then func:DrawGraphCenter(22,22,'idle.png') end
    if state==2 then func:DrawGraph(30,20,'pop.png') end
    if state==3 then func:DrawGraph(40,20,'miss.png') end
end
"#,
        )
        .unwrap();
        let effect = KusudamaSkin::new(&root).unwrap();
        (root, effect)
    }

    #[test]
    fn lifecycle_keeps_init_state_and_replays_a_result_even_without_a_head_frame() {
        let (_root, mut effect) = fixture();
        let mut cue = KusudamaDraw {
            note_id: 1,
            start_time_ms: 1000.0,
            now_ms: 500.0,
            outcome: None,
        };
        assert!(!effect.update(cue, 80.0, true, 180.0).unwrap());
        assert!(
            effect.textures.is_empty(),
            "lookahead init must not decode PNGs"
        );
        for (name, color) in [
            ("idle.png", 0xFFFF0000),
            ("pop.png", 0xFF0000FF),
            ("miss.png", 0xFF00FF00),
        ] {
            effect
                .textures
                .insert(name.into(), Texture::solid(2, 2, color));
        }
        cue.now_ms = 1100.0;
        assert!(effect.update(cue, 80.0, true, 180.0).unwrap());
        let mut pixels = vec![0; 64 * 64];
        effect
            .draw(&mut Frame::new(&mut pixels, 64, 64), 1.0)
            .unwrap();
        assert_eq!(pixels[20 * 64 + 20], 0xFFFF0000);
        assert_eq!(pixels.iter().filter(|pixel| **pixel != 0).count(), 16);
        cue.now_ms = 1300.0;
        effect.update(cue, 80.0, true, 180.0).unwrap();
        cue.outcome = Some((true, 1250.0));
        cue.now_ms = 1350.0;
        assert!(effect.update(cue, 80.0, true, 180.0).unwrap());
        effect
            .script
            .as_ref()
            .unwrap()
            .visit_resolved_draws(&effect.commands, 1.0, &mut effect.textures, |command| {
                if let crate::lua::ResolvedLuaDraw::Sprite { draw, .. } = command {
                    assert_eq!(draw.blend_mode, tja_render::BlendMode::Add);
                }
            })
            .unwrap();
        pixels.fill(0xFF100000);
        effect
            .draw(&mut Frame::new(&mut pixels, 64, 64), 1.0)
            .unwrap();
        assert_eq!(
            pixels[20 * 64 + 30],
            0xFF1000FF,
            "init's Add blend must survive lazy loading"
        );
        cue.now_ms = 1551.0;
        assert!(!effect.update(cue, 80.0, true, 180.0).unwrap());
        assert!(
            effect.textures.is_empty(),
            "completed effect releases decoded pixels"
        );

        let (_root, mut skipped) = fixture();
        cue = KusudamaDraw {
            note_id: 2,
            start_time_ms: 1000.0,
            now_ms: 1450.0,
            outcome: Some((false, 1300.0)),
        };
        assert!(skipped.update(cue, 80.0, true, 180.0).unwrap());
        skipped
            .textures
            .insert("miss.png".into(), Texture::solid(2, 2, 0xFF00FF00));
        pixels.fill(0);
        skipped
            .draw(&mut Frame::new(&mut pixels, 64, 64), 1.0)
            .unwrap();
        assert_eq!(
            pixels[20 * 64 + 40],
            0xFF00FF00,
            "missing the head frame must not skip kusuIn/kusuMiss"
        );
    }

    #[test]
    fn original_script_renders_enter_idle_success_and_miss_with_bounded_retained_pixels() {
        let root = Path::new("../../app/src/main/assets/open-taiko");
        if !root.is_dir() {
            eprintln!("skip: the open-taiko asset is not present");
            return;
        }
        let mut effect = KusudamaSkin::new(root).unwrap();
        let output =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/build/verification/kusudama-lua");
        std::fs::create_dir_all(&output).unwrap();
        let mut pixels = vec![0; 1280 * 720];
        for (name, cue) in [
            (
                "enter",
                KusudamaDraw {
                    note_id: 1,
                    start_time_ms: 0.0,
                    now_ms: 200.0,
                    outcome: None,
                },
            ),
            (
                "idle",
                KusudamaDraw {
                    note_id: 1,
                    start_time_ms: 0.0,
                    now_ms: 600.0,
                    outcome: None,
                },
            ),
            (
                "success",
                KusudamaDraw {
                    note_id: 1,
                    start_time_ms: 0.0,
                    now_ms: 900.0,
                    outcome: Some((true, 700.0)),
                },
            ),
            (
                "miss",
                KusudamaDraw {
                    note_id: 2,
                    start_time_ms: 2000.0,
                    now_ms: 2400.0,
                    outcome: Some((false, 2200.0)),
                },
            ),
        ] {
            let started = std::time::Instant::now();
            assert!(effect.update(cue, 80.0, true, 120.0).unwrap(), "{name}");
            pixels.fill(0xFF303030);
            effect
                .draw(&mut Frame::new(&mut pixels, 1280, 720), 2.0 / 3.0)
                .unwrap();
            assert!(
                pixels.iter().any(|pixel| *pixel != 0xFF303030),
                "{name} has no visible script pixels"
            );
            assert!(
                effect
                    .textures
                    .values()
                    .map(|texture| texture.pixels.len() * 4)
                    .sum::<usize>()
                    <= CACHE_BYTES
            );
            println!(
                "Kusudama host {name}: {:.3}ms, retained decoded pixels {} bytes",
                started.elapsed().as_secs_f64() * 1000.0,
                effect
                    .textures
                    .values()
                    .map(|texture| texture.pixels.len() * 4)
                    .sum::<usize>()
            );
            std::fs::write(
                output.join(format!("{name}.argb")),
                pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_le_bytes())
                    .collect::<Vec<_>>(),
            )
            .unwrap();
        }
        assert!(!effect
            .update(
                KusudamaDraw {
                    note_id: 2,
                    start_time_ms: 2000.0,
                    now_ms: 3000.0,
                    outcome: Some((false, 2200.0))
                },
                80.0,
                true,
                120.0
            )
            .unwrap());
        assert!(effect.textures.is_empty());
    }
}
