//! Result screen skin: textures + layout values from ResultConfig.ini, drawn
//! per OpenTaiko CStage結果画面 / CActResultParameterPanel (reference commit
//! `56904e4`). Coordinates are in the skin's 1920x1080 space.

#![allow(clippy::items_after_test_module)]

use tja_core::{clear_gauge_threshold, PlayResultTja};
use tja_render::font::GlyphFont;
use tja_render::{Frame, Texture};

use crate::config::SkinConfig;
use crate::fonts::SkinFonts;
use crate::lua::{LuaDrawCommand, LuaScript, LuaScriptError};
use crate::numbers;
use crate::texture;

pub struct ResultSkin {
    pub background: Texture,
    /// OpenTaiko's 1P result background layer. The Lua result scene draws
    /// this over the neutral gradient before the panel and effects.
    pub background_layer: Option<Texture>,
    /// Clear-state background that fades in after the soul gauge animation.
    pub background_clear_layer: Option<Texture>,
    pub shine: Option<Texture>,
    pub panel: Texture,
    pub header: Option<Texture>,
    /// Count digits: 11 columns x 2 rows (row 0 = small digits).
    pub number: Texture,
    /// Score digits: 10 columns x 1 row.
    pub score_number: Texture,
    pub gauge_base: Option<Texture>,
    pub gauge_fill: Texture,
    pub gauge_fill_rect: (u32, u32, u32, u32),
    pub gauge_frame: Option<Texture>,
    pub gauge_clear_base: Option<Texture>,
    pub gauge_clear: Option<Texture>,
    pub rainbow: Vec<Texture>,
    pub soul_text: Option<Texture>,
    pub soul_fire: Option<Texture>,
    pub difficulty_bar: Option<Texture>,
    pub score_rank_effect: Option<Texture>,
    pub crown_effect: Option<Texture>,
    /// OpenTaiko's result mod icon strip uses this 37x37 Auto badge at the
    /// eighth slot when automatic play is active.
    pub auto_icon: Option<Texture>,
    pub values: HashMap<String, String>,
    title_font: Option<GlyphFont>,
    /// The SimpleStyle result background/effect scene is authored as
    /// OpenTaiko Script.lua.  Keep its VM and texture cache separate from the
    /// result panel renderer so the script cannot mutate panel state.
    result_script: Option<LuaScript>,
    script_commands: Vec<LuaDrawCommand>,
    script_textures: HashMap<String, Texture>,
    script_last_ms: Option<f64>,
    script_disabled: bool,
}

use std::collections::HashMap;

fn load_rainbow(dir: &std::path::Path) -> Vec<Texture> {
    let mut entries = std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let index = path.file_stem()?.to_str()?.parse::<usize>().ok()?;
            Some((index, path))
        })
        .collect::<Vec<_>>();
    entries.sort_by_key(|(index, _)| *index);
    entries
        .into_iter()
        .filter_map(|(_, path)| texture::from_file(&path).ok())
        .collect()
}

/// Execute the result background phases into one persistent command buffer.
/// Drawing each phase before reuse keeps the original Lua order without
/// allocating/concatenating a new command vector on every result frame.
#[allow(clippy::too_many_arguments)]
fn draw_lua_result(
    script: &mut LuaScript,
    commands: &mut Vec<LuaDrawCommand>,
    textures: &mut HashMap<String, Texture>,
    frame: &mut Frame,
    scale: f32,
    delta_seconds: f32,
) -> Result<(), LuaScriptError> {
    script.init_into(commands)?;
    script.draw_commands(frame, commands, scale, textures)?;

    script.update_into(delta_seconds, commands)?;
    script.draw_commands(frame, commands, scale, textures)?;

    script.draw_into(commands)?;
    script.draw_commands(frame, commands, scale, textures)?;
    Ok(())
}

impl ResultSkin {
    pub fn load(dir: &std::path::Path) -> Result<ResultSkin, String> {
        let config = SkinConfig::load(dir)?;
        let base = dir.join("Graphics/6_Result");
        let title_font = SkinFonts::load(dir, &config).main;
        let result_script = if base.join("Script.lua").is_file() {
            match LuaScript::load(&base.join("Script.lua")) {
                Ok(script) => Some(script),
                Err(error) => {
                    eprintln!("tja-skin result Lua script: {error}");
                    None
                }
            }
        } else {
            None
        };
        Ok(ResultSkin {
            background: texture::from_file(&base.join("Background.png"))
                .map_err(|e| e.to_string())?,
            background_layer: texture::from_file(&base.join("Background_0.png")).ok(),
            background_clear_layer: texture::from_file(&base.join("Background_1.png")).ok(),
            shine: texture::from_file(&base.join("Shine.png")).ok(),
            panel: texture::from_file(&base.join("Panel.png")).map_err(|e| e.to_string())?,
            header: texture::from_file(&base.join("Header.png")).ok(),
            number: texture::from_file(&base.join("Number.png")).map_err(|e| e.to_string())?,
            score_number: texture::from_file(&base.join("Score_Number.png"))
                .map_err(|e| e.to_string())?,
            gauge_base: texture::from_file(&base.join("Gauge_Base.png")).ok(),
            gauge_fill: texture::from_file(&base.join("Gauge.png")).map_err(|e| e.to_string())?,
            gauge_fill_rect: config.rect4("Result_Gauge_Rect", (0, 0, 730, 54)),
            gauge_frame: texture::from_file(&base.join("Gauge_Frame.png")).ok(),
            gauge_clear_base: texture::from_file(&base.join("Gauge_Clear_Base.png")).ok(),
            gauge_clear: texture::from_file(&base.join("Gauge_Clear.png")).ok(),
            rainbow: load_rainbow(&base.join("Rainbow")),
            soul_text: texture::from_file(&base.join("Soul_Text.png")).ok(),
            soul_fire: texture::from_file(&base.join("Result_Soul_Fire.png")).ok(),
            difficulty_bar: texture::from_file(&base.join("DifficultyBar.png")).ok(),
            score_rank_effect: texture::from_file(&base.join("ScoreRankEffect.png")).ok(),
            crown_effect: texture::from_file(&base.join("CrownEffect.png")).ok(),
            auto_icon: texture::from_file(&dir.join("Graphics/5_Game/21_ModIcons/Auto.png")).ok(),
            values: config.values_snapshot(),
            title_font,
            result_script,
            script_commands: Vec::new(),
            script_textures: HashMap::new(),
            script_last_ms: None,
            script_disabled: false,
        })
    }

    fn draw_script_background(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
        elapsed_ms: f64,
    ) -> bool {
        if self.script_disabled {
            return false;
        }
        let Some(script) = self.result_script.as_mut() else {
            return false;
        };

        let mut clears = [false; 5];
        clears[0] = result.cleared;
        let mut gauges = [0.0_f32; 5];
        gauges[0] = result.gauge as f32;
        let delta_time = self
            .script_last_ms
            .map(|previous| ((elapsed_ms - previous).max(0.0) / 1000.0).min(0.1) as f32)
            .unwrap_or(0.0);
        let draw_result = (|| {
            script.set_result_context(1, false, &clears, &gauges)?;
            draw_lua_result(
                script,
                &mut self.script_commands,
                &mut self.script_textures,
                frame,
                gs,
                delta_time,
            )
        })();
        match draw_result {
            Ok(()) => {
                self.script_last_ms = Some(elapsed_ms);
                true
            }
            Err(error) => {
                eprintln!("tja-skin result Lua draw: {error}");
                self.script_disabled = true;
                false
            }
        }
    }

    fn pos(&self, key: &str, player: usize) -> (f32, f32) {
        let x = self
            .values
            .get(&format!("{key}_X"))
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0);
        let y = self
            .values
            .get(&format!("{key}_Y"))
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0);
        (x, y)
    }

    fn interval(&self, key: &str) -> f32 {
        self.values
            .get(key)
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0)
    }

    fn scalar(&self, key: &str, default: f32) -> f32 {
        self.values
            .get(key)
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(default)
    }

    /// Draw the whole result screen into `frame` (already scaled to buffer).
    /// `gs` = global skin-space → buffer scale.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
        title: &str,
        course_index: i32,
        course_level: i32,
        elapsed_ms: f64,
        anim: f32,
        auto_play: bool,
    ) {
        // Count-up animation: numbers roll from 0 to their final value
        // (OpenTaiko's CActResultParameterPanel counter, sliced to one phase).
        let anim_count = |v: i64| -> i64 { (v as f32 * anim.clamp(0.0, 1.0)).round() as i64 };
        let score = anim_count(result.score);
        let perfect = anim_count(result.perfect);
        let good = anim_count(result.good);
        let bad = anim_count(result.bad);
        let roll_hits = anim_count(result.roll_hits);
        let max_combo = anim_count(result.max_combo);
        let p = 0usize; // 1P

        // background + panel + header
        let scripted_background = self.draw_script_background(frame, gs, result, elapsed_ms);
        if !scripted_background {
            self.background.blit(
                frame,
                0,
                0,
                self.background.width,
                self.background.height,
                0.0,
                0.0,
                frame.width as f32,
                frame.height as f32,
            );
            let result_background = if result.cleared {
                self.background_clear_layer
                    .as_ref()
                    .or(self.background_layer.as_ref())
            } else {
                self.background_layer.as_ref()
            };
            if let Some(background) = result_background {
                background.blit(
                    frame,
                    0,
                    0,
                    background.width,
                    background.height,
                    0.0,
                    0.0,
                    frame.width as f32,
                    frame.height as f32,
                );
            }
            if result.cleared {
                if let Some(shine) = &self.shine {
                    let shine_time = elapsed_ms.rem_euclid(1000.0);
                    let quadrant = shine_time.rem_euclid(500.0);
                    let shine_x = [1327.0, 1882.0, 1087.0, 1335.0, 1737.0, 1710.0];
                    let shine_y = [975.0, 607.0, 967.0, 630.0, 303.0, 877.0];
                    let shine_size = [0.44, 0.60, 0.40, 0.15, 0.35, 0.60];
                    for i in 0..shine_x.len() {
                        let active =
                            (i < 2 && shine_time < 500.0) || (i >= 2 && shine_time >= 500.0);
                        if !active {
                            continue;
                        }
                        let opacity: f32 = if (100.0..=400.0).contains(&quadrant) {
                            1.0
                        } else {
                            (quadrant.min(500.0 - quadrant) / 100.0).clamp(0.0, 1.0) as f32
                        };
                        let size = shine_size[i] * gs;
                        let width = shine.width as f32 * size;
                        let height = shine.height as f32 * size;
                        shine.blit_with_opacity(
                            frame,
                            0,
                            0,
                            shine.width,
                            shine.height,
                            (shine_x[i] * gs) - width / 2.0,
                            (shine_y[i] * gs) - height / 2.0,
                            width,
                            height,
                            opacity,
                        );
                    }
                }
            }
        }
        self.panel.blit(
            frame,
            0,
            0,
            self.panel.width,
            self.panel.height,
            0.0,
            0.0,
            frame.width as f32,
            frame.height as f32,
        );
        if let Some(header) = &self.header {
            header.blit(
                frame,
                0,
                0,
                header.width,
                header.height,
                0.0,
                0.0,
                header.width as f32 * gs,
                header.height as f32 * gs,
            );
        }

        // CActResultSongBar: title at the configured centre anchor with the
        // same bounded size used by OpenTaiko for long song names.
        let title_base_size = self.scalar("Result_MusicName_FontSize", 25.0) * gs;
        let title_max_width = self.scalar("Result_MusicName_MaxSize", 660.0) * gs;
        let title_x = self.scalar("Result_MusicName_X", 640.0) * gs;
        let title_y = self.scalar("Result_MusicName_Y", 30.0) * gs;
        if let Some(font) = self.title_font.as_mut() {
            let measured = font.measure_text(title, title_base_size);
            let size = if measured > title_max_width && measured > 0.0 {
                (title_base_size * title_max_width / measured).max(1.0)
            } else {
                title_base_size
            };
            numbers::draw_outlined_text(
                font,
                frame,
                title,
                title_x,
                title_y,
                size,
                0xFFFFFFFF,
                0xFF000000,
                2.0 * gs,
            );
        }

        // difficulty bar
        if let Some(bar) = &self.difficulty_bar {
            let (bx, by) = self.pos("Result_DifficultyBar", p);
            let dims: Vec<f32> = self
                .values
                .get("Result_DifficultyBar_Size")
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().parse::<f32>().unwrap_or(0.0))
                        .collect()
                })
                .unwrap_or_default();
            let source_w = dims.first().copied().unwrap_or(277.0);
            let source_h_f = dims.get(1).copied().unwrap_or(81.0);
            let dw = source_w * gs;
            let dh = source_h_f * gs;
            let source_y = (course_index.clamp(0, 4) as f32 * source_h_f).round() as usize;
            let source_h = (source_h_f.round() as usize).min(bar.height.saturating_sub(source_y));
            if source_h > 0 {
                bar.blit(
                    frame,
                    0,
                    source_y,
                    bar.width,
                    source_h,
                    bx * gs,
                    by * gs,
                    dw,
                    dh,
                );
            }
        }

        // Soul gauge: this follows OpenTaiko's HGaugeMethods layers.  The
        // result skin's Gauge_Frame is an opaque lower-half mask and is not
        // composited here; OpenTaiko's result path relies on the base/fill
        // sheets and the panel for that frame.
        let (gx, gy) = self.pos("Result_Gauge", p);
        let (base_x, base_y) = (self.gauge_base_x(p), self.gauge_base_y(p));
        let (rx, ry, rw, rh) = self.gauge_fill_rect;
        let percent = (result.gauge as f32).clamp(0.0, 100.0);
        let norma = clear_gauge_threshold(course_index, course_level) as f32;
        let clear_start = (rw as f32 * ((norma - 2.0).max(0.0) / 100.0))
            .round()
            .clamp(0.0, rw as f32) as usize;
        let fill_w = ((percent / 2.0).floor() * (rw as f32 / 50.0))
            .round()
            .clamp(0.0, rw as f32) as usize;

        if let Some(base) = &self.gauge_base {
            base.blit(
                frame,
                rx as usize,
                ry as usize,
                rw as usize,
                rh as usize,
                base_x * gs,
                base_y * gs,
                rw as f32 * gs,
                rh as f32 * gs,
            );
        }
        if result.cleared {
            if let Some(base) = &self.gauge_clear_base {
                if clear_start < rw as usize {
                    let width = rw as usize - clear_start;
                    base.blit(
                        frame,
                        rx as usize + clear_start,
                        ry as usize,
                        width,
                        rh as usize,
                        (base_x + clear_start as f32) * gs,
                        base_y * gs,
                        width as f32 * gs,
                        rh as f32 * gs,
                    );
                }
            }
        }

        let normal_width = if result.cleared {
            fill_w.min(clear_start)
        } else {
            fill_w
        };
        if normal_width > 0 {
            self.gauge_fill.blit(
                frame,
                rx as usize,
                ry as usize,
                normal_width,
                rh as usize,
                gx * gs,
                gy * gs,
                normal_width as f32 * gs,
                rh as f32 * gs,
            );
        }
        if result.cleared && fill_w > clear_start {
            if let Some(clear_texture) = &self.gauge_clear {
                let width = fill_w - clear_start;
                clear_texture.blit(
                    frame,
                    rx as usize + clear_start,
                    ry as usize,
                    width,
                    rh as usize,
                    (gx + clear_start as f32) * gs,
                    gy * gs,
                    width as f32 * gs,
                    rh as f32 * gs,
                );
            }
        }

        // A full normal gauge switches to the animated Rainbow sheet.
        if percent >= 100.0 && !self.rainbow.is_empty() {
            let index = ((elapsed_ms.max(0.0) / 33.0).floor() as usize) % self.rainbow.len();
            let (rainbow_x, rainbow_y) = self.pos("Result_Gauge_Rainbow", p);
            let texture = &self.rainbow[index];
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                rainbow_x * gs,
                rainbow_y * gs,
                texture.width as f32 * gs,
                texture.height as f32 * gs,
            );
        }

        // Clear text, soul flame and soul mark use the dedicated result
        // positions from ResultConfig.ini. OpenTaiko center-anchors the soul
        // sprites while the clear text is top-left anchored.
        if result.cleared {
            let (tx, ty) = self.pos("Result_Gauge_ClearText", p);
            let rect = self.rect("Result_Gauge_ClearText_Clear_Rect", (42, 35, 42, 20));
            blit_rect_scaled(&self.gauge_fill, frame, rect, tx * gs, ty * gs, gs);

            if percent >= 100.0 {
                if let Some(texture) = &self.soul_fire {
                    let cell_w = (texture.width / 8).max(1);
                    let fire_frame = ((elapsed_ms.max(0.0) / 33.0).floor() as usize) % 8;
                    let (fx, fy) = self.pos("Result_Soul_Fire", p);
                    texture.blit(
                        frame,
                        fire_frame * cell_w,
                        0,
                        cell_w,
                        texture.height,
                        (fx - cell_w as f32 / 2.0) * gs,
                        (fy - texture.height as f32 / 2.0) * gs,
                        cell_w as f32 * gs,
                        texture.height as f32 * gs,
                    );
                }
            }
            if let Some(texture) = &self.soul_text {
                let cell_h = (texture.height / 2).max(1);
                let (sx, sy) = self.pos("Result_Soul_Text", p);
                texture.blit(
                    frame,
                    0,
                    0,
                    texture.width,
                    cell_h,
                    (sx - texture.width as f32 / 2.0) * gs,
                    (sy - cell_h as f32 / 2.0) * gs,
                    texture.width as f32 * gs,
                    cell_h as f32 * gs,
                );
            }
        }

        // score digits (Result_Score_Number: 10 columns). OpenTaiko uses the
        // configured y as the top edge of each cell.
        let score_interval = self.interval("Result_Score_Number_Interval");
        let score_cell = self.score_number.width as f32 / 10.0;
        let score_h = self.score_number.height as f32;
        self.draw_number_right(
            frame,
            &self.score_number,
            score,
            10,
            self.pos("Result_Score", p).0 * gs,
            self.pos("Result_Score", p).1 * gs,
            score_interval * gs,
            score_cell * gs,
            score_h * gs,
            0,
        );

        // judgement counts (Result_Number: 11 columns x 2 rows, small row 0)
        let num_cell_w = self.number.width as f32 / 11.0;
        let num_cell_h = self.number.height as f32 / 2.0;
        let count_interval = self.interval("Result_Number_Interval");
        let rows: [(&str, i64); 5] = [
            ("Result_Perfect", perfect),
            ("Result_Good", good),
            ("Result_Miss", bad),
            ("Result_Roll", roll_hits),
            ("Result_MaxCombo", max_combo),
        ];
        for (key, value) in rows {
            let (cx, cy) = self.pos(key, p);
            self.draw_count_digits(
                frame,
                value,
                cx * gs,
                cy * gs,
                count_interval * gs,
                num_cell_w * gs,
                num_cell_h * gs,
            );
        }

        // Result rank and crown are sprite sheets in the SimpleStyle system
        // skin.  Keep the result state deterministic: S for all-perfect, A
        // for full-combo, and B/C for cleared/failed runs.
        if let Some(texture) = &self.score_rank_effect {
            let rank = if result.all_perfect {
                5
            } else if result.full_combo {
                4
            } else if result.cleared {
                3
            } else {
                2
            };
            let cell_w = (texture.width / 7).max(1);
            let cell_h = (texture.height / 4).max(1);
            let (x, y) = self.pos("Result_ScoreRankEffect", p);
            texture.blit(
                frame,
                rank * cell_w,
                0,
                cell_w,
                cell_h,
                (x - cell_w as f32 / 2.0) * gs,
                (y - cell_h as f32 / 2.0) * gs,
                cell_w as f32 * gs,
                cell_h as f32 * gs,
            );
        }
        if let Some(texture) = &self.crown_effect {
            let crown_column = if result.all_perfect {
                3
            } else if result.full_combo {
                1
            } else {
                0
            };
            let cell_w = (texture.width / 4).max(1);
            let cell_h = (texture.height / 4).max(1);
            let (x, y) = self.pos("Result_CrownEffect", p);
            texture.blit(
                frame,
                crown_column * cell_w,
                0,
                cell_w,
                cell_h,
                (x - cell_w as f32 / 2.0) * gs,
                (y - cell_h as f32 / 2.0) * gs,
                cell_w as f32 * gs,
                cell_h as f32 * gs,
            );
        }

        // CActResultModIcons draws the Auto icon after the nameplate.  The
        // reference skin places slot 7 at (32 + 7*30, 678) in 1920x1080
        // space; keep the icon's native 37x37 footprint and let the caller's
        // scale match the rest of the result scene.
        if auto_play {
            if let Some(icon) = &self.auto_icon {
                icon.blit(
                    frame,
                    0,
                    0,
                    icon.width,
                    icon.height,
                    242.0 * gs,
                    678.0 * gs,
                    icon.width as f32 * gs,
                    icon.height as f32 * gs,
                );
            }
        }
    }

    fn rect(&self, key: &str, default: (u32, u32, u32, u32)) -> (u32, u32, u32, u32) {
        let mut values = self
            .values
            .get(key)
            .map(|value| {
                value
                    .split(',')
                    .filter_map(|item| item.trim().parse::<u32>().ok())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if values.len() < 4 {
            return default;
        }
        (
            values.remove(0),
            values.remove(0),
            values.remove(0),
            values.remove(0),
        )
    }

    fn gauge_base_x(&self, player: usize) -> f32 {
        self.values
            .get("Result_Gauge_Base_X")
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0)
    }

    fn gauge_base_y(&self, player: usize) -> f32 {
        self.values
            .get("Result_Gauge_Base_Y")
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0)
    }

    /// Score digits: right-anchored centre-based runs like tスコア文字表示.
    #[allow(clippy::too_many_arguments)]
    fn draw_number_right(
        &self,
        frame: &mut Frame,
        tex: &Texture,
        value: i64,
        columns: usize,
        x: f32,
        y: f32,
        interval: f32,
        cell_w: f32,
        cell_h: f32,
        _row: usize,
    ) {
        let mut digits = [0u8; 20];
        let digit_count = split_digits(value, &mut digits);
        for (j, d) in digits[..digit_count].iter().enumerate() {
            let dx = x - interval * j as f32 - cell_w / 2.0;
            let dy = y;
            tex.blit(
                frame,
                (*d as usize) * (tex.width / columns),
                0,
                tex.width / columns,
                tex.height,
                dx,
                dy,
                cell_w,
                cell_h,
            );
        }
    }

    /// Count digits: small row of Number.png with the OpenTaiko right shift.
    #[allow(clippy::too_many_arguments)]
    fn draw_count_digits(
        &self,
        frame: &mut Frame,
        value: i64,
        x: f32,
        y: f32,
        interval: f32,
        cell_w: f32,
        cell_h: f32,
    ) {
        let mut digits = [0u8; 20];
        let digit_count = split_digits(value, &mut digits);
        let right_shift = cell_w * 2.0;
        for (j, d) in digits[..digit_count].iter().enumerate() {
            let cx = x - interval * j as f32 + right_shift;
            let cy = y;
            self.number.blit(
                frame,
                (*d as usize) * (self.number.width / 11),
                0,
                self.number.width / 11,
                self.number.height / 2,
                cx - cell_w / 2.0,
                cy,
                cell_w,
                cell_h,
            );
        }
    }
}

fn split_digits(mut value: i64, out: &mut [u8; 20]) -> usize {
    // Least-significant digit first (CConversion.SeparateDigits order).
    if value < 0 {
        value = 0;
    }
    let mut len = 0;
    loop {
        out[len] = (value % 10) as u8;
        len += 1;
        value /= 10;
        if value == 0 || len == out.len() {
            break;
        }
    }
    len
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_clear_result_draws_gauge_layers() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        if !dir.exists() {
            return;
        }
        let mut skin = ResultSkin::load(dir).unwrap();
        assert!(
            skin.result_script.is_some(),
            "bundled SimpleStyle result script missing"
        );
        assert_eq!(skin.gauge_fill.width, 730);
        assert_eq!(skin.gauge_clear.as_ref().map(|t| t.width), Some(730));
        let mut pixels = vec![0u32; 1920 * 1080];
        let mut frame = Frame::new(&mut pixels, 1920, 1080);
        let result = PlayResultTja {
            score: 0,
            perfect: 1,
            good: 0,
            bad: 0,
            roll_hits: 0,
            mine: 0,
            mine_avoid: 0,
            max_combo: 1,
            gauge: 100.0,
            cleared: true,
            total_notes: 1,
            branch: 0,
            full_combo: true,
            all_perfect: true,
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_overall_status: None,
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        skin.draw(&mut frame, 1.0, &result, "test", 1, 5, 0.0, 1.0, false);
        assert!(!skin.script_disabled, "bundled result script failed");
        assert!(
            !skin.script_textures.is_empty(),
            "result script drew no assets"
        );
        assert_ne!(pixels[220 * 1920 + 100], 0xFF00_0000);
        assert!(pixels.iter().any(|pixel| {
            let r = (pixel >> 16) & 0xff;
            let g = (pixel >> 8) & 0xff;
            let b = pixel & 0xff;
            r > 180 && g > 80 && b < 100
        }));
    }

    #[test]
    fn bundled_clear_result_draws_gauge_at_android_render_scale() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        if !dir.exists() {
            return;
        }
        let mut skin = ResultSkin::load(dir).unwrap();
        let mut pixels = vec![0u32; 960 * 540];
        let mut frame = Frame::new(&mut pixels, 960, 540);
        let result = PlayResultTja {
            score: 0,
            perfect: 1,
            good: 0,
            bad: 0,
            roll_hits: 0,
            mine: 0,
            mine_avoid: 0,
            max_combo: 1,
            gauge: 100.0,
            cleared: true,
            total_notes: 1,
            branch: 0,
            full_combo: true,
            all_perfect: true,
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_overall_status: None,
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        skin.draw(&mut frame, 0.5, &result, "test", 1, 5, 0.0, 1.0, false);
        let probe = pixels[120 * 960 + 50];
        assert_ne!(probe, 0xFF00_0000, "gauge probe={probe:#010x}");
        let yellow = pixels
            .iter()
            .filter(|pixel| {
                let r = (**pixel >> 16) & 0xff;
                let g = (**pixel >> 8) & 0xff;
                let b = **pixel & 0xff;
                r > 180 && g > 80 && b < 100
            })
            .count();
        assert!(yellow > 1000, "yellow gauge pixels={yellow}");
    }
}

fn blit_rect_scaled(
    texture: &Texture,
    frame: &mut Frame,
    rect: (u32, u32, u32, u32),
    x: f32,
    y: f32,
    scale: f32,
) {
    let sx = (rect.0 as usize).min(texture.width);
    let sy = (rect.1 as usize).min(texture.height);
    let sw = (rect.2 as usize).min(texture.width.saturating_sub(sx));
    let sh = (rect.3 as usize).min(texture.height.saturating_sub(sy));
    if sw == 0 || sh == 0 {
        return;
    }
    texture.blit(
        frame,
        sx,
        sy,
        sw,
        sh,
        x,
        y,
        sw as f32 * scale,
        sh as f32 * scale,
    );
}
