//! CActImplClearAnimation/EndAnimeScript normal 1P ending, reference 56904e4.
//! The original Lua selects and positions every frame; Rust supplies its clock.
use crate::lua::{LuaDrawCommand, LuaScript, LuaScriptError};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use tja_core::PlayResultTja;
use tja_render::{Frame, Texture};

pub const END_DURATION_MS: f64 = 300.0 * 22.0;

pub struct EndingSkin {
    root: PathBuf,
    script: Option<LuaScript>,
    commands: Vec<LuaDrawCommand>,
    textures: HashMap<String, Texture>,
    last_ms: f64,
}

impl EndingSkin {
    pub fn available(dir: &Path) -> bool {
        dir.join("Graphics/5_Game/9_End/Clear/Script.lua").is_file()
    }

    pub fn new(dir: &Path) -> Self {
        Self {
            root: dir.join("Graphics/5_Game/9_End"),
            script: None,
            commands: Vec::new(),
            textures: HashMap::new(),
            last_ms: 0.0,
        }
    }

    pub fn draw(
        &mut self,
        frame: &mut Frame,
        scale: f32,
        elapsed_ms: f64,
        result: &PlayResultTja,
    ) -> Result<(), LuaScriptError> {
        if self.script.is_none() {
            let mode = if !result.cleared {
                "ClearFailed"
            } else if result.all_perfect {
                "AllPerfect"
            } else if result.full_combo {
                "FullCombo"
            } else {
                "Clear"
            };
            let mut script = LuaScript::load(&self.root.join(mode).join("Script.lua"))?;
            script.set_result_context(1, false, &[result.cleared], &[result.gauge as f32])?;
            script.init_into(&mut self.commands)?;
            // registration is lazy for these image sequences; a frame
            // resolves on draw and only that frame remains cached (no 60+ PNG preload).
            // Keep init's blend/scale/opacity commands; discarding all init
            // commands loses the legacy additive clear-text effect.
            self.commands
                .retain(|command| !matches!(command, LuaDrawCommand::AddGraph { .. }));
            script.draw_commands(frame, &self.commands, scale, &mut self.textures)?;
            self.commands.clear();
            script.begin_end_anime(0)?;
            self.script = Some(script);
        }
        let script = self.script.as_mut().unwrap();
        let elapsed = elapsed_ms.max(self.last_ms);
        let delta = ((elapsed - self.last_ms) / 1000.0) as f32;
        self.last_ms = elapsed;
        script.end_frame_into(delta, 0, &mut self.commands)?;
        script.draw_commands(frame, &self.commands, scale, &mut self.textures)?;
        // DrawGraph is the sequence frame. Stateful shared textures (bg.png)
        // stay alive; old numbered frames are released on the raster worker.
        self.textures.retain(|name, _| {
            name == "bg.png"
                || self.commands.iter().any(|command| match command {
                    LuaDrawCommand::DrawGraph { filename, .. }
                    | LuaDrawCommand::DrawRectGraph { filename, .. }
                    | LuaDrawCommand::DrawGraphCenter { filename, .. }
                    | LuaDrawCommand::DrawGraphRectCenter { filename, .. } => filename == name,
                    _ => false,
                })
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_normal_ending_scripts_accept_the_player_argument_and_draw_assets() {
        let dir = Path::new("../../app/src/main/assets/open-taiko");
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
                cleared,
                full_combo,
                all_perfect,
                gauge: 100.0,
                score: 0,
                perfect: 1,
                good: 0,
                bad: 0,
                roll_hits: 0,
                mine: 0,
                mine_avoid: 0,
                max_combo: 1,
                total_notes: 1,
                branch: 0,
                dan_exam_results: Vec::new(),
                dan_failed_segment: -1,
                dan_failure_song_title: None,
                dan_overall_status: None,
                tower_failed: false,
                tower_lives_remaining: -1,
                tower_lives_max: -1,
            };
            for ms in [0.0, 300.0, 1200.0, 2000.0, 4000.0, 6500.0] {
                frame.fill(0);
                skin.draw(&mut frame, 0.5, ms, &result).unwrap();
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
