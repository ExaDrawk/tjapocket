use super::*;

pub(crate) struct TowerFloorSet {
    name: String,
    bases: Vec<Texture>,
    decorations: Vec<Texture>,
    top: Option<Texture>,
}

pub(crate) struct TowerGameplaySkin {
    pub(crate) sky: Option<Texture>,
    pub(crate) miss: Option<Texture>,
    pub(crate) floors: Vec<TowerFloorSet>,
    pub(crate) standing: Vec<Texture>,
    pub(crate) climbing: Vec<Texture>,
    pub(crate) running: Vec<Texture>,
    pub(crate) soul: Option<Texture>,
    pub(crate) fire: Option<Texture>,
    pub(crate) sky_pos: (f32, f32),
    pub(crate) sky_size: (f32, f32),
    pub(crate) body_pos: (f32, f32),
    pub(crate) deco_pos: (f32, f32),
    pub(crate) floor_move: (f32, f32),
    pub(crate) don_pos: (f32, f32),
    pub(crate) don_move: (f32, f32),
    pub(crate) miss_pos: (f32, f32),
    pub(crate) floor_number_pos: (f32, f32),
    pub(crate) life_number_pos: (f32, f32),
    pub(crate) soul_pos: (f32, f32),
    pub(crate) fire_pos: (f32, f32),
}

impl TowerGameplaySkin {
    pub(crate) fn load(dir: &std::path::Path, config: &SkinConfig) -> Self {
        let point = |key: &str, default: (f32, f32)| {
            let mut values = config
                .get(key)
                .into_iter()
                .flat_map(|value| value.split(','))
                .filter_map(|value| value.trim().parse::<f32>().ok());
            (
                values.next().unwrap_or(default.0),
                values.next().unwrap_or(default.1),
            )
        };
        let single = |key: &str, default: f32| {
            config
                .get(key)
                .and_then(|value| value.trim().parse::<f32>().ok())
                .unwrap_or(default)
        };
        let mut floors = std::fs::read_dir(dir.join("Graphics/5_Game/20_Tower/Tower_Floors"))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .collect::<Vec<_>>();
        floors.sort_by_key(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .parse::<usize>()
                .unwrap_or(usize::MAX)
        });
        let floors = floors
            .into_iter()
            .map(|entry| {
                let path = entry.path();
                TowerFloorSet {
                    name: entry.file_name().to_string_lossy().into_owned(),
                    bases: numbered_texture_frames(&path.join("Base"), "Base"),
                    decorations: numbered_texture_frames(&path.join("Deco"), "Deco"),
                    top: texture::from_file(&path.join("Top.png")).ok(),
                }
            })
            .collect();
        let actor = dir.join("Graphics/5_Game/20_Tower/Tower_Don/0");
        let sky_size = point("Game_Tower_Sky_Gradient_Size", (1280.0, 316.0));
        Self {
            sky: texture::from_file(&dir.join("Graphics/5_Game/20_Tower/Sky_Gradient.png")).ok(),
            miss: texture::from_file(&dir.join("Graphics/5_Game/20_Tower/Miss.png")).ok(),
            floors,
            standing: numbered_texture_frames(&actor.join("Standing"), "Standing"),
            climbing: numbered_texture_frames(&actor.join("Climbing"), "Climbing"),
            running: numbered_texture_frames(&actor.join("Running"), "Running"),
            soul: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Soul.png")).ok(),
            fire: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Fire.png")).ok(),
            sky_pos: point("Game_Tower_Sky_Gradient", (0.0, 360.0)),
            sky_size,
            body_pos: point("Game_Tower_Floors_Body", (640.0, 676.0)),
            deco_pos: point("Game_Tower_Floors_Deco", (460.0, 640.0)),
            floor_move: point("Game_Tower_Floors_Move", (0.0, 288.0)),
            don_pos: point("Game_Tower_Don", (590.0, 648.0)),
            don_move: point("Game_Tower_Don_Move", (300.0, 0.0)),
            miss_pos: point("Game_Tower_Miss", (640.0, 520.0)),
            floor_number_pos: point("Game_Tower_Floor_Number", (556.0, 84.0)),
            life_number_pos: point("Game_Tower_Life_Number", (996.0, 106.0)),
            soul_pos: (
                single("Gauge_Soul_X_Tower", 958.0),
                single("Gauge_Soul_Y_Tower", 95.0),
            ),
            fire_pos: (
                single("Gauge_Soul_Fire_X_Tower", 886.0),
                single("Gauge_Soul_Fire_Y_Tower", 22.0),
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        floor: i64,
        total_floors: i64,
        floor_progress: f32,
        tower_type: Option<&str>,
        lives: i64,
        max_lives: i64,
        miss_elapsed_ms: Option<f32>,
        combo: Option<&Texture>,
    ) {
        if let Some(sky) = &self.sky {
            let width = self.sky_size.0.min(sky.width as f32);
            let height = self.sky_size.1.min(sky.height as f32);
            if width > 0.0 && height > 0.0 {
                sky.blit(
                    frame,
                    0,
                    0,
                    width as usize,
                    height as usize,
                    self.sky_pos.0 * gs,
                    self.sky_pos.1 * gs,
                    width * gs,
                    height * gs,
                );
            }
        }

        if !self.floors.is_empty() {
            let tower = tower_type
                .and_then(|name| self.floors.iter().position(|set| set.name == name))
                .or_else(|| tower_type.and_then(|name| name.parse::<usize>().ok()))
                .and_then(|index| self.floors.get(index))
                .unwrap_or(&self.floors[0]);
            let measure = floor.saturating_sub(1).max(0) as usize;
            let next_progress = floor_progress.clamp(0.0, 1.0);
            let x_move = self.floor_move.0 * next_progress;
            let y_move = self.floor_move.1 * next_progress;
            let base_offset = if measure == 0 && tower.bases.len() > 1 {
                1
            } else {
                0
            };
            let deco_offset = if measure == 0 && tower.decorations.len() > 1 {
                1
            } else {
                0
            };
            let base_index = (measure / 10 + base_offset) % tower.bases.len().max(1);
            let deco_index = (measure + deco_offset) % tower.decorations.len().max(1);
            if floor >= total_floors.max(1) {
                if let Some(top) = &tower.top {
                    draw_tower_bottom_center(
                        frame,
                        top,
                        self.body_pos.0 + x_move,
                        self.body_pos.1 + y_move,
                        gs,
                    );
                }
            } else if let Some(base) = tower.bases.get(base_index) {
                draw_tower_bottom_center(
                    frame,
                    base,
                    self.body_pos.0 + x_move,
                    self.body_pos.1 + y_move,
                    gs,
                );
            }
            if let Some(deco) = tower.decorations.get(deco_index) {
                draw_tower_bottom_center(
                    frame,
                    deco,
                    self.deco_pos.0 + x_move,
                    self.deco_pos.1 + y_move,
                    gs,
                );
            }
            if measure + 1 < total_floors.max(0) as usize {
                let next_base = ((measure + 1) / 10) % tower.bases.len().max(1);
                let next_deco = (measure + 1) % tower.decorations.len().max(1);
                let reveal = (self.floor_move.1 * (1.0 - next_progress)).round().max(0.0) as usize;
                if let Some(base) = tower.bases.get(next_base) {
                    if reveal < base.height {
                        let crop_height = base.height - reveal;
                        base.blit(
                            frame,
                            0,
                            reveal,
                            base.width,
                            crop_height,
                            (self.body_pos.0 - self.floor_move.0 + x_move
                                - base.width as f32 / 2.0)
                                * gs,
                            (self.body_pos.1 - self.floor_move.1 + y_move - crop_height as f32)
                                * gs,
                            base.width as f32 * gs,
                            crop_height as f32 * gs,
                        );
                    }
                }
                if let Some(deco) = tower.decorations.get(next_deco) {
                    draw_tower_bottom_center(
                        frame,
                        deco,
                        self.deco_pos.0 - self.floor_move.0 + x_move,
                        self.deco_pos.1 - self.floor_move.1 + y_move,
                        gs,
                    );
                }
            }

            let climbing = next_progress < 0.55;
            let running = (0.55..0.82).contains(&next_progress);
            let frames = if climbing {
                &self.climbing
            } else if running {
                &self.running
            } else {
                &self.standing
            };
            if !frames.is_empty() {
                let anim_time = if climbing {
                    next_progress as f64 / 0.55 * 1000.0
                } else if running {
                    (next_progress as f64 - 0.55) / 0.27 * 500.0
                } else {
                    now_ms / 200.0
                };
                let frame_index = (anim_time.max(0.0) / 125.0) as usize % frames.len();
                let don = &frames[frame_index];
                let travel = if climbing {
                    (next_progress / 0.55).clamp(0.0, 1.0)
                } else if running {
                    ((next_progress - 0.55) / 0.27).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                draw_tower_bottom_center(
                    frame,
                    don,
                    self.don_pos.0 + self.don_move.0 * travel,
                    self.don_pos.1 + self.don_move.1 * travel,
                    gs,
                );
            }
        }

        if let (Some(soul), Some(fire)) = (&self.soul, &self.fire) {
            let fire_width = (fire.width / 8).max(1);
            let fire_frame = (now_ms.max(0.0) / 50.0) as usize % 8;
            fire.blit(
                frame,
                fire_frame * fire_width,
                0,
                fire_width,
                fire.height,
                self.fire_pos.0 * gs,
                self.fire_pos.1 * gs,
                fire_width as f32 * gs,
                fire.height as f32 * gs,
            );
            let cell_height = (soul.height / 2).max(1);
            soul.blit(
                frame,
                0,
                cell_height,
                soul.width,
                cell_height,
                self.soul_pos.0 * gs,
                self.soul_pos.1 * gs,
                soul.width as f32 * gs,
                cell_height as f32 * gs,
            );
        }
        if let (Some(miss), Some(elapsed)) = (&self.miss, miss_elapsed_ms.filter(|ms| *ms < 1000.0))
        {
            let opacity = ((1000.0 - elapsed).min(255.0) / 255.0).clamp(0.0, 1.0);
            miss.blit_with_opacity(
                frame,
                0,
                0,
                miss.width,
                miss.height,
                (self.miss_pos.0 - miss.width as f32 / 2.0) * gs,
                (self.miss_pos.1 - miss.height as f32) * gs,
                miss.width as f32 * gs,
                miss.height as f32 * gs,
                opacity,
            );
        }
        if let Some(combo) = combo {
            draw_tower_counter(
                frame,
                combo,
                floor.max(1),
                self.floor_number_pos,
                1.4,
                0xFFFF_9933,
                gs,
                -1.0,
            );
            let lives = lives.clamp(0, 999);
            let life_color = if max_lives > 0 && lives as f32 / max_lives as f32 > 0.5 {
                0xFF33_FF33
            } else if max_lives > 0 && lives as f32 / max_lives as f32 >= 0.2 {
                0xFFFFFF33
            } else {
                0xFFFF3333
            };
            draw_tower_counter(
                frame,
                combo,
                lives,
                self.life_number_pos,
                1.1,
                life_color,
                gs,
                1.0,
            );
        }
    }
}

fn draw_tower_bottom_center(frame: &mut Frame, texture: &Texture, x: f32, y: f32, gs: f32) {
    texture.blit(
        frame,
        0,
        0,
        texture.width,
        texture.height,
        (x - texture.width as f32 / 2.0) * gs,
        (y - texture.height as f32) * gs,
        texture.width as f32 * gs,
        texture.height as f32 * gs,
    );
}

pub(crate) fn numbered_texture_frames(directory: &std::path::Path, prefix: &str) -> Vec<Texture> {
    let mut files = std::fs::read_dir(directory)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let stem = path.file_stem()?.to_str()?;
            let index = stem.strip_prefix(prefix)?.parse::<usize>().ok()?;
            Some((index, path))
        })
        .collect::<Vec<_>>();
    files.sort_by_key(|(index, _)| *index);
    files
        .into_iter()
        .filter_map(|(_, path)| texture::from_file(&path).ok())
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn draw_tower_counter(
    frame: &mut Frame,
    texture: &Texture,
    value: i64,
    anchor: (f32, f32),
    scale: f32,
    tint: u32,
    gs: f32,
    direction: f32,
) {
    let cell_width = texture.width / 10;
    if cell_width == 0 || texture.height == 0 {
        return;
    }
    let text = value.max(0).to_string();
    let digit_count = text.len();
    for (index, byte) in text.bytes().enumerate() {
        let Some(digit) = byte.checked_sub(b'0').map(usize::from) else {
            continue;
        };
        let x =
            anchor.0 + direction * (cell_width as f32 - 8.0) * (digit_count - index) as f32 * scale;
        texture.blit_tinted(
            frame,
            digit * cell_width,
            0,
            cell_width,
            texture.height,
            x * gs,
            anchor.1 * gs,
            cell_width as f32 * scale * gs,
            texture.height as f32 * scale * gs,
            tint,
        );
    }
}

pub(crate) struct GameplayBackgroundCache {
    pub(crate) pixels: Vec<u32>,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) last_ms: Option<f64>,
    pub(crate) gauge: f32,
    pub(crate) is_clear: bool,
    pub(crate) is_gogo: bool,
    pub(crate) bpm: f32,
    pub(crate) course_index: i32,
    /// Bumped whenever `pixels` is redrawn; the GPU texture is reused until it changes.
    pub(crate) generation: u64,
    pub(crate) gpu_layer: Option<(u64, Texture)>,
}

pub(crate) struct GameplayStaticCache {
    pub(crate) pixels: Vec<u32>,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) last_ms: Option<f64>,
    /// Bumped whenever `pixels` is redrawn; the GPU texture is reused until it changes.
    pub(crate) generation: u64,
    pub(crate) gpu_layer: Option<(u64, Texture)>,
}

/// Composite a cached CPU layer into `frame` without changing what is drawn.
/// The CPU path keeps the original pixel copy; the GPU path records the layer
/// as one full-frame sprite, uploading it again only when the cache redraws.
pub(crate) fn composite_cached_layer(
    frame: &mut Frame,
    pixels: &[u32],
    generation: u64,
    layer: &mut Option<(u64, Texture)>,
) {
    if frame.rasterizes() {
        frame.pixels.copy_from_slice(pixels);
    }
    record_cached_layer(frame, pixels, generation, layer);
}

pub(crate) fn record_cached_layer(
    frame: &mut Frame,
    pixels: &[u32],
    generation: u64,
    layer: &mut Option<(u64, Texture)>,
) {
    if !frame.is_gpu() {
        return;
    }
    let texture = match layer {
        Some((cached, texture)) if *cached == generation => texture.clone(),
        _ => {
            let texture = Texture::from_argb(frame.width, frame.height, pixels.to_vec());
            *layer = Some((generation, texture.clone()));
            texture
        }
    };
    frame.record_sprite(
        texture,
        [0.0, 0.0, frame.width as f32, frame.height as f32],
        GpuSpriteDst {
            center_x: frame.width as f32 / 2.0,
            center_y: frame.height as f32 / 2.0,
            width: frame.width as f32,
            height: frame.height as f32,
            rotation_degrees: 0.0,
            flip_x: false,
        },
        1.0,
        None,
        BlendMode::Normal,
        GpuFilter::Nearest,
        // `pixels` are premultiplied ARGB already: composite them exactly as
        // the CPU scratch surface left them (same flag as the text layers).
        true,
    );
}

pub(crate) struct DanCertificateExams {
    pub(crate) plate_position: Option<(f32, f32)>,
    /// `TjaPocket_SkinFormat=opentaiko-0.5`: v0.5.3 rules for the bar rainbow.
    pub(crate) legacy_format: bool,
    pub(crate) skin_root: std::path::PathBuf,
    pub(crate) plate: std::sync::OnceLock<Option<dan_result::DanPlate>>,
    /// The selected course's `Dan_Plate.png` (Dan_Cert.cs:323, legacy format only).
    pub(crate) course_plate: Option<Texture>,
    pub(crate) course_plate_dir: Option<std::path::PathBuf>,
    pub(crate) base: Option<Texture>,
    pub(crate) base_small: Option<Texture>,
    pub(crate) mini_base: Option<Texture>,
    pub(crate) gauge_base: Option<Texture>,
    pub(crate) gauges: [Option<Texture>; 4],
    pub(crate) rainbow: Vec<Texture>,
    pub(crate) number: Option<Texture>,
    pub(crate) small_number: Option<Texture>,
    pub(crate) mini_number: Option<Texture>,
    pub(crate) dan_icon: Option<Texture>,
    pub(crate) exam_symbol: Option<Texture>,
    pub(crate) small_exam_symbol: Option<Texture>,
    pub(crate) exam_type: Option<Texture>,
    pub(crate) exam_range: Option<Texture>,
    pub(crate) failed: Option<Texture>,
    /// `Game_Gauge_Rainbow_Timer`: frames of the rainbow cross-fade.
    pub(crate) rainbow_timer: f32,
    /// Per-exam gauge flash/amount counters and the rainbow animation.
    pub(crate) anim: DanExamAnimation,
    pub(crate) bar_size: (u32, u32),
    pub(crate) number_size: (u32, u32),
    pub(crate) small_number_size: (u32, u32),
    pub(crate) mini_number_size: (u32, u32),
    pub(crate) exam_type_size: (u32, u32),
    pub(crate) exam_range_size: (u32, u32),
    pub(crate) exam_font_size: f32,
    pub(crate) song_title_x: Vec<f32>,
    pub(crate) song_title_y: Vec<f32>,
    pub(crate) song_subtitle: (f32, f32),
    pub(crate) song_title_size: f32,
    pub(crate) song_subtitle_size: f32,
    pub(crate) song_title_max_width: f32,
    pub(crate) song_subtitle_max_width: f32,
    pub(crate) x: Vec<f32>,
    pub(crate) y: Vec<f32>,
    pub(crate) base_offset_x: Vec<f32>,
    pub(crate) base_offset_y: Vec<f32>,
    pub(crate) small_base_offset_x: Vec<f32>,
    pub(crate) small_base_offset_y: Vec<f32>,
    pub(crate) dan_offset: (f32, f32),
    pub(crate) dan_icon_offset: (f32, f32),
    pub(crate) dan_icon_mini_offset: (f32, f32),
    pub(crate) dan_icon_title_offset: (f32, f32),
    pub(crate) dan_icon_title_size: f32,
    pub(crate) dan_icon_colors: Vec<u32>,
    pub(crate) number_offset: (f32, f32),
    pub(crate) exam_offset: (f32, f32),
    pub(crate) padding: f32,
    pub(crate) number_padding: f32,
    pub(crate) small_number_padding: f32,
    pub(crate) exam_range_padding: f32,
    pub(crate) number_scale: f32,
    pub(crate) exam_number_scale: f32,
}

/// Dan_Cert.cs `Exam.ReachStatus`: the live prediction the gauge is drawn from.
/// The order matches the C# enum so `>=` comparisons keep their meaning.
/// Dan_Cert reach status, shared with the core (single source of truth).
use tja_core::DanReachStatus;

/// The exam's displayed amount for the number sheets.
///
/// Uses the engine's integer `Dan_C.Amount` when the live row is available, so
/// `n 未満` exams show the remaining allowance exactly as PC does.
pub(crate) fn dan_displayed_amount(
    exam: &tja_core::DanExamResult,
    live: Option<&tja_core::DanExamLive>,
) -> f64 {
    match live {
        Some(live) => live.displayed_amount(&exam.exam),
        None => {
            let red = exam.exam.red_value.max(0) as f64;
            if exam.exam.less {
                (red - exam.value).max(0.0)
            } else {
                exam.value.max(0.0)
            }
        }
    }
}

/// The fallback inputs for callers that only have an exam row (the result
/// screen, tests): treat the row as final, which is the PC result semantics.
fn dan_final_live(exam: &tja_core::DanExamResult) -> tja_core::DanExamLive {
    tja_core::DanExamLive {
        amount: exam.value as i64,
        after_last_chip: true,
        ..Default::default()
    }
}

/// OpenTaiko's `CTexture.color4 = white` flash layer: the sprite's alpha mask
/// painted white over the same cells, which a multiplicative tint cannot do.
#[allow(clippy::too_many_arguments)]
pub(crate) fn blit_alpha_white(
    frame: &mut Frame,
    texture: &Texture,
    sw: usize,
    sh: usize,
    dx: f32,
    dy: f32,
    dw: f32,
    dh: f32,
    opacity: f32,
) {
    if texture.blit_alpha_white_gpu(frame, 0, 0, sw, sh, dx, dy, dw, dh, opacity) {
        return;
    }
    if opacity.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
        || sw == 0
        || sh == 0
        || dw.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
        || dh.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
    {
        return;
    }
    let sw = sw.min(texture.width);
    let sh = sh.min(texture.height);
    if sw == 0 || sh == 0 {
        return;
    }
    let opacity = (opacity.clamp(0.0, 1.0) * frame.draw_opacity()).clamp(0.0, 1.0);
    if opacity == 0.0 {
        return;
    }
    let left = (dx - frame.origin_x).round() as i64;
    let top = (dy - frame.origin_y).round() as i64;
    let x0 = left.max(0);
    let y0 = top.max(0);
    let x1 = (((dx - frame.origin_x) + dw).ceil() as i64).min(frame.width as i64);
    let y1 = (((dy - frame.origin_y) + dh).ceil() as i64).min(frame.height as i64);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for y in y0..y1 {
        let sy = ((((y - top) as f32 / dh) * sh as f32) as usize).min(sh - 1);
        for x in x0..x1 {
            if !frame.clip_allows(x as i32, y as i32) {
                continue;
            }
            let sx = ((((x - left) as f32 / dw) * sw as f32) as usize).min(sw - 1);
            let texel = texture.pixels[sy * texture.width + sx];
            let alpha = ((texel >> 24) & 0xFF) as f32 / 255.0 * opacity;
            if alpha <= 0.0 {
                continue;
            }
            let index = y as usize * frame.width + x as usize;
            frame.pixels[index] =
                tja_render::blend_colors(frame.pixels[index], 255, 255, 255, alpha);
        }
    }
}

/// `Dan_Cert.ScoreScale`: the number's Y growth after a value change.
const DAN_SCORE_SCALE: [f32; 12] = [
    0.000, 0.111, 0.222, 0.185, 0.148, 0.129, 0.111, 0.074, 0.065, 0.033, 0.015, 0.000,
];

fn dan_set_flash_speed(state: &mut DanSlotAnimation, reach: DanReachStatus) {
    let speed = reach.flash_speed();
    if speed > 0.0 {
        // Danger keeps the gauge steady for one Timer_Gauge span first.
        state.flash_begin = if reach == DanReachStatus::Danger {
            -400.0
        } else {
            0.0
        };
        state.flash = state.flash_begin;
        state.flash_speed = speed;
    } else {
        state.flash = 0.0;
        state.flash_begin = 0.0;
        state.flash_speed = 0.0;
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct DanSlotAnimation {
    /// `Timer_Gauge` (0..400ms) while the 400ms white flash plays.
    timer_gauge: Option<f32>,
    /// `ctGaugeFlashLoop` (0..1000).
    flash: f32,
    flash_begin: f32,
    flash_speed: f32,
    /// `Timer_Amount` (0..11) while the digit pop plays.
    amount: Option<f32>,
    last_value: Option<f64>,
    reach: Option<DanReachStatus>,
}

/// OpenTaiko `CCounter` as `Dan_Cert` drives its rainbow counters.
///
/// `Start(number)` creates the counter at the segment's clock origin, and each
/// `TickLoop` brings the value up to the clock (whole ms, like `NowTimeMs`). The
/// 0.7.0.7 and 0.5.3 sources catch up a long gap differently, so `legacy` selects
/// the rule of the skin's format: 0.7.0.7 `TickLoop` (CCounter.cs:190-243) or
/// 0.5.3 `t進行Loop` (CCounter.cs:194-210).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RainbowCounter {
    pub(crate) begin: i32,
    pub(crate) end: i32,
    pub(crate) interval_ms: f64,
    pub(crate) value: i32,
    /// `msNowTime`: the clock time the value has been advanced to.
    pub(crate) last_ms: f64,
    pub(crate) legacy: bool,
}

impl RainbowCounter {
    /// `new CCounter(begin, end, interval, timer)` created at clock `start_ms`.
    pub(crate) fn start(
        begin: i32,
        end: i32,
        interval_ms: f64,
        start_ms: f64,
        legacy: bool,
    ) -> Self {
        Self {
            begin,
            end,
            interval_ms,
            value: begin,
            last_ms: start_ms,
            legacy,
        }
    }

    /// `CCounter.cs:194-210` (0.5.3): step once per whole interval of the gap.
    /// `CCounter.cs:190-207` (0.7.0.7): up to eight steps, then `TickLoopJump`.
    pub(crate) fn tick_loop(&mut self, now_ms: f64) {
        // Without an interval the counter never runs (a default, not yet started one).
        if self.interval_ms <= 0.0 {
            return;
        }
        if now_ms < self.last_ms {
            self.last_ms = now_ms;
        }
        if self.legacy {
            while now_ms - self.last_ms >= self.interval_ms {
                self.step();
                self.last_ms += self.interval_ms;
            }
            return;
        }
        for _ in 0..8 {
            if now_ms - self.last_ms < self.interval_ms {
                return;
            }
            self.step();
            self.last_ms += self.interval_ms;
        }
        // `TickLoopJump` (CCounter.cs:233-243): the whole gap adds `steps % period` once,
        // and an overflow past `EndValue` resets to `BeginValue` instead of wrapping.
        if now_ms - self.last_ms < self.interval_ms {
            return;
        }
        let period = (self.end + 1 - self.begin).max(1) as i64;
        let steps = ((now_ms - self.last_ms) / self.interval_ms) as i64;
        self.value += (steps % period) as i32;
        if self.value > self.end {
            self.value = self.begin;
        }
        self.last_ms += steps as f64 * self.interval_ms;
    }

    /// `if (++n現在の値 > n終了値) n現在の値 = n開始値;` (both formats).
    fn step(&mut self) {
        self.value += 1;
        if self.value > self.end {
            self.value = self.begin;
        }
    }
}

#[derive(Default)]
pub(crate) struct DanExamAnimation {
    pub(crate) clock_ms: f32,
    pub(crate) last_elapsed_ms: Option<f64>,
    pub(crate) last_segment: Option<usize>,
    pub(crate) slots: [DanSlotAnimation; 7],
    /// Settled reach status per `(exam slot, song index)`.
    pub(crate) history: Vec<((usize, usize), DanReachStatus)>,
    /// `Dan_Cert.ctRainbowAnime` / `ctRainbowOpacity`, created by `Start(number)` per segment.
    pub(crate) rainbow_anime: RainbowCounter,
    pub(crate) rainbow_opacity: RainbowCounter,
    /// v0.5 format: keep the previous flash wrap (the 0.7 CCounter period is not used there).
    pub(crate) legacy_flash_wrap: bool,
}

/// One frame of the counters a single exam row draws with.
#[derive(Clone, Copy, Default)]
pub(crate) struct DanRowAnimation {
    pub(crate) reach: DanReachStatus,
    /// The bar is drawn rainbow: 0.7 uses the reach status, v0.5.3 `legacy_bar_better`.
    pub(crate) bar_better: bool,
    pub(crate) gauge_row: usize,
    /// `whiteFlashValue` on `Timer_Gauge`.
    pub(crate) white_flash: f32,
    /// `gaugeOpacity / 255`, the row fade included by the caller.
    pub(crate) gauge_opacity: f32,
    /// `DanC_Failed` alpha from `Timer_Gauge` (0..1).
    pub(crate) failed_opacity: f32,
    /// `DrawNumber` overrides every digit to gray.
    pub(crate) gray: bool,
    /// `reachStatus == Failure` alone: the condition number uses this without
    /// the displayed-amount zero check.
    pub(crate) gray_failure: bool,
    pub(crate) scale_jump: f32,
}

impl DanExamAnimation {
    /// Advance the animation clock. A rewind of the segment time is ignored so
    /// a repeated or reset frame does not move the counters backwards; a long
    /// gap (a skipped frame, or a host render between two requested times)
    /// advances them by the whole elapsed span like Dan_Cert's sound timer.
    pub(crate) fn advance_clock(&mut self, elapsed_ms: f64) -> f32 {
        let dt = match self.last_elapsed_ms {
            Some(previous) if elapsed_ms >= previous => {
                (elapsed_ms - previous).min(10_000.0) as f32
            }
            Some(_) => 0.0,
            None => 0.0,
        };
        self.last_elapsed_ms = Some(elapsed_ms);
        self.clock_ms += dt;
        dt
    }

    /// Returns true on the frame the medley segment changes.
    pub(crate) fn note_segment(&mut self, segment: usize) -> bool {
        let changed = self.last_segment != Some(segment);
        self.last_segment = Some(segment);
        changed
    }

    pub(crate) fn tick_slot(
        &mut self,
        slot: usize,
        song: usize,
        exam: &tja_core::DanExamResult,
        live: Option<&tja_core::DanExamLive>,
        dt: f32,
        reset_flash: bool,
    ) {
        let fallback;
        let live = match live {
            Some(live) => live,
            None => {
                fallback = dan_final_live(exam);
                &fallback
            }
        };
        let previous_reach = self.reach_for(slot, song);
        let reach = tja_core::update_dan_reach(&exam.exam, live, previous_reach);
        self.remember_reach(slot, song, reach);
        let Some(state) = self.slots.get_mut(slot.saturating_sub(1)) else {
            return;
        };
        let rounded = live.amount;
        if state
            .last_value
            .is_some_and(|value| (value.round() as i64) != rounded)
        {
            // Dan_C.Update restarts Timer_Amount (at once) on a value change.
            state.amount = Some(if state.amount.is_some() { 1.0 } else { 0.0 });
        }
        state.last_value = Some(live.amount as f64);
        match state.reach {
            Some(previous) if previous != reach && previous != DanReachStatus::Unknown => {
                state.timer_gauge = Some(0.0);
                dan_set_flash_speed(state, reach);
            }
            None if reset_flash => dan_set_flash_speed(state, reach),
            _ => {}
        }
        if reset_flash && state.reach.is_some() {
            // Update(resetFlash: true) restarts the blink without a white flash.
            dan_set_flash_speed(state, reach);
        }
        state.reach = Some(reach);

        if let Some(gauge) = state.timer_gauge.as_mut() {
            *gauge = (*gauge + dt).min(400.0);
            if *gauge >= 400.0 {
                state.timer_gauge = None; // CCounter.Stop at EndValue
            }
        }
        if state.flash_speed > 0.0 {
            // CCounter.TickLoop (FDK/src/00.Common/CCounter.cs:190): the count steps once per
            // msInterval (1 / speed) and wraps from EndValue to BeginValue on the next step, so
            // the period is (1001 - begin) steps: 500.5 ms at speed 2, 1401 ms for Danger.
            // Resetting to begin at the wrap dropped one frame per cycle (516.7 ms period).
            // The PC flash fits 500.5 ms (pc_flash_period.py: rms 0.007 vs 0.121 at 516.7).
            let advanced = state.flash + dt * state.flash_speed;
            if self.legacy_flash_wrap {
                state.flash = advanced;
                while state.flash > 1000.0 {
                    state.flash = state.flash_begin;
                }
            } else {
                let period = 1001.0 - state.flash_begin;
                state.flash = state.flash_begin + (advanced - state.flash_begin).rem_euclid(period);
            }
        }
        if let Some(amount) = state.amount.as_mut() {
            *amount = (*amount + dt / 12.0).min(11.0);
            if *amount >= 11.0 {
                state.amount = None;
            }
        }
    }

    /// Keep the settled reach status of every exam row `Dan_Cert` has shown so
    /// the mini gauges of earlier songs keep their colour.
    fn remember_reach(&mut self, slot: usize, song: usize, reach: DanReachStatus) {
        let key = (slot, song);
        if let Some(entry) = self
            .history
            .iter_mut()
            .find(|(existing, _)| *existing == key)
        {
            entry.1 = reach;
            return;
        }
        if self.history.len() >= 32 {
            self.history.remove(0);
        }
        self.history.push((key, reach));
    }

    pub(crate) fn reach_for(&self, slot: usize, song: usize) -> DanReachStatus {
        self.history
            .iter()
            .find(|((existing_slot, existing_song), _)| {
                *existing_slot == slot && *existing_song == song
            })
            .map(|(_, reach)| *reach)
            .unwrap_or(DanReachStatus::Unknown)
    }

    /// Resolve one exam's draw counters.
    pub(crate) fn row(
        &self,
        slot: usize,
        exam: &tja_core::DanExamResult,
        reach: DanReachStatus,
        live: Option<&tja_core::DanExamLive>,
    ) -> DanRowAnimation {
        let state = self
            .slots
            .get(slot.saturating_sub(1))
            .copied()
            .unwrap_or_default();
        let timer = state.timer_gauge.unwrap_or(0.0);
        let white_flash = if state.timer_gauge.is_none() {
            0.0
        } else {
            ((400.0 - timer) / 315.0).clamp(0.0, 1.0)
        };
        let mut white_flash = white_flash;
        let mut gauge_opacity = 1.0f32;
        if reach == DanReachStatus::Failure {
            gauge_opacity = 0.0;
        } else if state.flash_speed > 0.0 {
            let loop_flash =
                (1.0 + (2.0 * std::f32::consts::PI * state.flash.max(0.0) / 1000.0).cos()) / 2.0;
            if reach == DanReachStatus::Danger {
                gauge_opacity = loop_flash;
            } else {
                white_flash = white_flash.max(loop_flash);
            }
        }
        DanRowAnimation {
            reach,
            bar_better: false,
            gauge_row: reach.gauge_texture_row(exam.exam.less),
            white_flash,
            gauge_opacity,
            failed_opacity: if reach == DanReachStatus::Failure {
                (timer / 85.0).min(1.0)
            } else {
                0.0
            },
            gray: dan_displayed_amount(exam, live).round().max(0.0) == 0.0
                || reach == DanReachStatus::Failure,
            gray_failure: reach == DanReachStatus::Failure,
            scale_jump: state
                .amount
                .map_or(0.0, |amount| DAN_SCORE_SCALE[(amount as usize).min(11)]),
        }
    }

    /// `Dan_Cert.Start(number)`: both rainbow counters are created for the segment,
    /// at its clock origin (the engine's `dan_segment_clock_start`, which the
    /// render snapshot's `elapsed_ms` is measured from).
    pub(crate) fn start_rainbow(&mut self, frames: usize, timer: f32, legacy: bool) {
        // `new CCounter(0, Math.Max(1, Game_Gauge_Dan_Rainbow_Ptn) - 1, 30, Timer)`.
        self.rainbow_anime = RainbowCounter::start(0, frames.max(1) as i32 - 1, 30.0, 0.0, legacy);
        // `new CCounter(0, Game_Gauge_Rainbow_Timer - 1, 1, Timer)`.
        self.rainbow_opacity =
            RainbowCounter::start(0, (timer.round() as i32 - 1).max(0), 1.0, 0.0, legacy);
    }

    /// One `TickLoop` of both counters for a drawn frame that has a rainbow row.
    /// C# calls `TickLoop` per rainbow row, but the calls share one clock value,
    /// so the second and later calls change nothing: one call per frame is the
    /// same as one per row, and the row count does not change the speed.
    pub(crate) fn tick_rainbow(&mut self, elapsed_ms: f64) {
        // C# `NowTimeMs` is a whole millisecond.
        let now_ms = elapsed_ms.floor();
        let (before_value, before_ms) = (self.rainbow_anime.value, self.rainbow_anime.last_ms);
        self.rainbow_anime.tick_loop(now_ms);
        // Each drawn step of the rainbow index (interval 30 ms).
        if self.rainbow_anime.value != before_value {
            let after_value = self.rainbow_anime.value;
            let after_ms = self.rainbow_anime.last_ms;
            trace::emit(|| {
                format!(
                    "step now_ms={now_ms:.0} last_ms {before_ms:.0}->{after_ms:.0} value {before_value}->{after_value}"
                )
            });
        }
        self.rainbow_opacity.tick_loop(now_ms);
    }

    pub(crate) fn rainbow_index(&self, frames: usize) -> usize {
        if frames == 0 {
            return 0;
        }
        (self.rainbow_anime.value.max(0) as usize).min(frames - 1)
    }

    pub(crate) fn rainbow_base(&self, frames: usize) -> usize {
        if frames == 0 {
            return 0;
        }
        let index = self.rainbow_index(frames);
        if index == frames - 1 {
            0
        } else {
            index
        }
    }

    /// `ctRainbowOpacity.CurrentValue * 255 / EndValue` (integer division, as C#), as 0..1.
    pub(crate) fn rainbow_crossfade(&self) -> f32 {
        let end = self.rainbow_opacity.end.max(1);
        let byte = (self.rainbow_opacity.value.max(0) * 255 / end).clamp(0, 255);
        byte as f32 / 255.0
    }
}

/// `TitleTextureKey` fits these labels into a 1000px budget they never reach;
/// keep the same "never scaled" result with a finite bound.
pub(crate) const INFINITY_LIMIT: f32 = 1_000_000.0;

/// One exam row's `Dan_Cert.DrawExam` origins in skin resolution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DanRowLayout {
    pub(crate) bar_x: f32,
    pub(crate) bar_y: f32,
    pub(crate) lower_y: f32,
}

/// `Dan_Cert.IsAnimating`: set by `Start` and cleared when `Counter_Text` ends
/// (`Dan_Cert.cs:63,749`). `CActPlayPanelString.Draw` returns early while it is
/// set (`CActPlayPanelString.cs:186`), so the game panel is hidden under the
/// dan curtain and song title.
pub fn dan_certificate_animating(first_segment: bool, segment_elapsed_ms: f64) -> bool {
    // First song: Counter_Wait 2299 + Counter_Text 2899. Later songs add
    // Counter_In 999 (`Dan_Cert.cs:33-35,678,715-716`).
    let end = if first_segment { 5198.0 } else { 6197.0 };
    (0.0..end).contains(&segment_elapsed_ms)
}

/// `Dan_Cert` `Counter_Text`: the song title runs for 2899ms from the end of
/// `Counter_Wait` and fades out from 2000 over half-speed steps.
pub(crate) fn dan_song_title_opacity(first_segment: bool, segment_elapsed_ms: f64) -> Option<f32> {
    let start = if first_segment { 2299.0 } else { 3299.0 };
    let counter = segment_elapsed_ms - start;
    if !(0.0..=2899.0).contains(&counter) {
        return None;
    }
    Some(if counter > 2000.0 {
        ((2899.0 - counter) / 900.0).clamp(0.0, 1.0) as f32
    } else {
        1.0
    })
}

// CSkin.cs:6808-6820 DaniSelect_DanIcon_Color (Color.Red … Color.Black).
pub(crate) fn open_taiko_dan_icon_colors() -> Vec<u32> {
    vec![
        0xFFFF_0000,
        0xFF00_8000,
        0xFF00_00FF,
        0xFFFF_00FF,
        0xFFFF_FF00,
        0xFF00_FFFF,
        0xFFA5_2A2A,
        0xFF80_8080,
        0xFF00_6400,
        0xFF00_0000,
    ]
}

// CSkin.cs:7299-7300 Game_DanC_Title_X / Game_DanC_Title_Y: [0] without a
// subtitle, [1] with one (Dan_Cert.cs:741-743).
pub(crate) const DAN_C_TITLE_X_DEFAULT: [f32; 2] = [806.0, 806.0];
pub(crate) const DAN_C_TITLE_Y_DEFAULT: [f32; 2] = [257.0, 237.0];
