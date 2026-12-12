//! tja-render: CPU rasterizer for the vertical slice. Produces ARGB8888
//! pixels for the platform shell to blit. Layout values come exclusively
//! from the config INI (OpenTaiko 1920x1080 defaults) — never from code.
//! The GPU (wgpu) path replaces the blit later; the scene model stays.

mod blend_ops;
mod blend_table;
pub mod font;
pub mod gpu;
pub mod ini;
mod scene;
pub mod sprite;
mod texture_blit;

pub use blend_ops::{blend_colors, blend_colors_with_mode, premultiply_argb, straight_argb};
pub use scene::{
    bar_x, draw_gameplay, draw_judge_frame, note_motion_per_second, note_position, note_x,
    show_roll_body, BalloonActorDraw, ComboAnimation, ComboAnimationFrame, FlyingNoteDraw,
    GameplayLayer, GogoEffectDraw, HitEffectDraw, HitImpactDraw, JudgePopupDraw, KusudamaDraw,
    NoteDraw, RollHudDraw, RunnerDraw, SceneState, GAMEPLAY_DRAW_ORDER,
};

pub(crate) use blend_ops::blend_opaque_dst_premultiplied;
use blend_ops::{blend, blue, green, red};

use blend_table::blend_opaque_dst;

pub use font::{decimal_digits, draw_decimal, draw_text};
use ini::Ini;
use std::ops::Deref;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use tja_core::{ScrollMode, TjaBar, TjaCourse, TjaNote};

/// OpenTaiko's gameplay layout in the 1920x1080 skin space. Every field is a
/// config default; the INI in the app asset overrides any of them.
#[derive(Debug, Clone)]
pub struct GameplayLayout {
    /// Skin resolution the coordinates are expressed in the skin resolution.
    pub resolution_x: f32,
    pub resolution_y: f32,
    /// Top edge of the lane texture (Game_Lane_Y in the skin space).
    pub lane_y: f32,
    /// Horizontal note origin (Game_ScrollField_X in the skin space).
    pub judge_x: f32,
    /// Top-left Y of the Notes.png cell at the judge point. OpenTaiko draws
    /// gameplay note cells from this origin rather than centering them.
    pub note_y: f32,
    /// Center of OpenTaiko's persistent judge frame.
    pub judge_frame_x: f32,
    pub judge_frame_y: f32,
    /// Pixels a note travels per beat at scroll=1 (OpenTaiko Game_Notes_Interval).
    pub px_per_beat: f32,
    pub note_radius: f32,
    pub big_note_radius: f32,
    pub note_color_don: u32,
    pub note_color_kat: u32,
    pub lane_color: u32,
    pub bar_color: u32,
    pub background_color: u32,
    pub drum_cx: f32,
    pub drum_cy: f32,
    pub drum_radius: f32,
    pub drum_face_color: u32,
    pub drum_rim_color: u32,
    pub drum_flash_frames: u32,
    /// Combo counter position in skin space (above the judge circle).
    pub combo_x: f32,
    pub combo_y: f32,
    /// OpenTaiko Config.ini MinComboDrums; only the display is gated.
    pub min_displayed_combo: u32,
    /// OpenTaiko displays ADLIB sprites only when the selected puchichara
    /// enables its ShowAdlib effect. TJA Pocket exposes that skin overlay.
    pub show_adlib: bool,
    /// OpenTaiko stealth: 0 visible, 1 SENotes only, 2 fully hidden.
    pub stealth: u8,
    /// OpenTaiko Config.ini `BigNotesJudge`; disabled by default.
    pub judge_big_notes: bool,
    /// OpenTaiko Config.ini `BigNotesWaitTime`, constrained to 1..100 ms.
    pub big_note_wait_ms: f64,
}

impl Default for GameplayLayout {
    fn default() -> Self {
        GameplayLayout {
            resolution_x: 1920.0,
            resolution_y: 1080.0,
            lane_y: 287.0,
            judge_x: 523.0,
            note_y: 286.0,
            judge_frame_x: 619.5,
            judge_frame_y: 384.0,
            px_per_beat: 360.0,
            note_radius: 97.5,
            big_note_radius: 97.5,
            note_color_don: 0xFFE63C28,
            note_color_kat: 0xFF2FA8DC,
            lane_color: 0xFF101010,
            bar_color: 0xFF9C9C9C,
            background_color: 0xFF201818,
            drum_cx: 960.0,
            drum_cy: 1030.0,
            drum_radius: 434.5,
            drum_face_color: 0xFFFFFFFF,
            drum_rim_color: 0xFF222222,
            drum_flash_frames: 6,
            combo_x: 546.0,
            combo_y: 150.0,
            min_displayed_combo: 10,
            show_adlib: false,
            stealth: 0,
            judge_big_notes: false,
            big_note_wait_ms: 50.0,
        }
    }
}

impl GameplayLayout {
    pub fn displayed_combo(&self, actual_combo: u32) -> u32 {
        if actual_combo >= self.min_displayed_combo {
            actual_combo
        } else {
            0
        }
    }

    /// Uniform scale for aspect-fit blitting into a differently sized buffer
    /// (Aspect fit, never stretch).
    pub fn scaled(&self, factor: f32) -> GameplayLayout {
        let mut out = self.clone();
        for value in [
            &mut out.resolution_x,
            &mut out.resolution_y,
            &mut out.lane_y,
            &mut out.judge_x,
            &mut out.note_y,
            &mut out.judge_frame_x,
            &mut out.judge_frame_y,
            &mut out.px_per_beat,
            &mut out.note_radius,
            &mut out.big_note_radius,
            &mut out.drum_cx,
            &mut out.drum_cy,
            &mut out.drum_radius,
        ] {
            *value *= factor;
        }
        out
    }

    pub fn from_ini(text: &str) -> GameplayLayout {
        GameplayLayout::from_ini_with_overlay(text, None)
    }

    pub fn from_ini_with_overlay(text: &str, overlay: Option<&str>) -> GameplayLayout {
        let ini = Ini::with_overlay(text, overlay);
        GameplayLayout::from_ini_values(&ini, GameplayLayout::default())
    }

    /// Parse a layout using skin-derived defaults, while keeping explicit
    /// Gameplay/TjaPocket keys at higher priority.
    pub fn from_ini_with_defaults(text: &str, defaults: GameplayLayout) -> GameplayLayout {
        GameplayLayout::from_ini_values(&Ini::parse(text), defaults)
    }

    fn from_ini_values(ini: &Ini, d: GameplayLayout) -> GameplayLayout {
        GameplayLayout {
            resolution_x: ini.f32("Gameplay", "resolution_x", d.resolution_x),
            resolution_y: ini.f32("Gameplay", "resolution_y", d.resolution_y),
            lane_y: ini.f32("Gameplay", "lane_y", d.lane_y),
            judge_x: ini.f32("Gameplay", "judge_x", d.judge_x),
            note_y: ini.f32("Gameplay", "note_y", d.note_y),
            judge_frame_x: ini.f32("Gameplay", "judge_frame_x", d.judge_frame_x),
            judge_frame_y: ini.f32("Gameplay", "judge_frame_y", d.judge_frame_y),
            px_per_beat: ini.f32("Gameplay", "px_per_beat", d.px_per_beat),
            note_radius: ini.f32("Gameplay", "note_radius", d.note_radius),
            big_note_radius: ini.f32("Gameplay", "big_note_radius", d.big_note_radius),
            note_color_don: ini.u32_hex("Gameplay", "note_color_don", d.note_color_don),
            note_color_kat: ini.u32_hex("Gameplay", "note_color_kat", d.note_color_kat),
            lane_color: ini.u32_hex("Gameplay", "lane_color", d.lane_color),
            bar_color: ini.u32_hex("Gameplay", "bar_color", d.bar_color),
            background_color: ini.u32_hex("Gameplay", "background_color", d.background_color),
            drum_cx: ini.f32(
                "TjaPocket",
                "touch_drum_cx",
                ini.f32("Gameplay", "drum_cx", d.drum_cx),
            ),
            drum_cy: ini.f32(
                "TjaPocket",
                "touch_drum_cy",
                ini.f32("Gameplay", "drum_cy", d.drum_cy),
            ),
            drum_radius: ini.f32(
                "TjaPocket",
                "touch_drum_radius",
                ini.f32("Gameplay", "drum_radius", d.drum_radius),
            ),
            drum_face_color: ini.u32_hex("Gameplay", "drum_face_color", d.drum_face_color),
            drum_rim_color: ini.u32_hex("Gameplay", "drum_rim_color", d.drum_rim_color),
            drum_flash_frames: ini.f32("Gameplay", "drum_flash_frames", d.drum_flash_frames as f32)
                as u32,
            combo_x: ini.f32("Gameplay", "combo_x", d.combo_x),
            combo_y: ini.f32("Gameplay", "combo_y", d.combo_y),
            min_displayed_combo: ini
                .get("TjaPocket", "min_displayed_combo")
                .or_else(|| ini.get("System", "MinComboDrums"))
                .and_then(|value| value.parse::<u32>().ok())
                .filter(|value| (1..=99_999).contains(value))
                .unwrap_or(d.min_displayed_combo),
            show_adlib: ini
                .get("TjaPocket", "show_adlib")
                .map(|value| value == "1" || value.eq_ignore_ascii_case("true"))
                .unwrap_or(d.show_adlib),
            stealth: d.stealth,
            judge_big_notes: ini
                .get("TjaPocket", "judge_big_notes")
                .map(|value| value == "1" || value.eq_ignore_ascii_case("true"))
                .unwrap_or(d.judge_big_notes),
            big_note_wait_ms: {
                let wait_ms = ini.f32("TjaPocket", "big_note_wait_ms", d.big_note_wait_ms as f32);
                if wait_ms.is_finite() {
                    wait_ms.clamp(1.0, 100.0) as f64
                } else {
                    d.big_note_wait_ms
                }
            },
        }
    }
}

/// Premultiplied ARGB8888 pixel buffer in the skin resolution space: every colour
/// channel is already multiplied by its alpha, so a transparent layer pixel may
/// carry additive light. Straight-alpha consumers convert with `straight_argb`.
pub struct Frame<'a> {
    pub pixels: &'a mut [u32],
    pub width: usize,
    pub height: usize,
    /// Logical coordinate of the viewport's top-left pixel. Full frames use
    /// (0, 0); cropped lane frames keep the OpenTaiko 1920x1080 coordinates
    /// while storing only the visible band.
    pub origin_x: f32,
    pub origin_y: f32,
    /// Per-actor texture/text opacity. This is applied by each primitive,
    /// rather than fading an already flattened opaque screenshot.
    draw_opacity: f32,
    /// Active scissor rectangle in frame pixels (x0, y0, x1, y1 exclusive),
    /// OpenTaiko's `GRAPHICS:SetClip`.
    clip: Option<[i32; 4]>,
    /// Work buffer of the general (scaled / fractional) blit: the column taps of the current sprite.
    /// It belongs to the drawing context, so it keeps its capacity across the draws of a frame.
    column_taps: Vec<(usize, usize, f32)>,
    /// When set, drawing calls append to this GPU command list instead of
    /// touching `pixels`. `pixels` is then an empty slice: a direct pixel write
    /// through it fails loudly instead of silently diverging from the GPU output.
    gpu: Option<&'a mut gpu::GpuFrameRecorder>,
    /// A GPU frame whose scaled sprites should use linear sampling, because
    /// the CPU path it mirrors resamples non-1:1 sprites bilinearly (the result
    /// screen). Unit-scale and exact 3:2 sprites stay nearest.
    gpu_linear_scaled: bool,
}

impl<'a> Frame<'a> {
    pub fn new(pixels: &'a mut [u32], width: usize, height: usize) -> Frame<'a> {
        Frame::new_viewport(pixels, width, height, 0.0, 0.0)
    }

    pub fn new_viewport(
        pixels: &'a mut [u32],
        width: usize,
        height: usize,
        origin_x: f32,
        origin_y: f32,
    ) -> Frame<'a> {
        blend_table::warm();
        Frame {
            pixels,
            width,
            height,
            origin_x,
            origin_y,
            draw_opacity: 1.0,
            clip: None,
            // One reservation per drawing context: no sprite has more columns than the frame is wide.
            column_taps: Vec::with_capacity(width),
            gpu: None,
            gpu_linear_scaled: false,
        }
    }

    /// Frame that records drawing into a GPU command list instead of writing
    /// pixels. `pixels` is empty: only the primitives implemented by the GPU
    /// path may be used, and a direct pixel write panics instead of diverging.
    pub fn new_gpu(
        recorder: &'a mut gpu::GpuFrameRecorder,
        origin_x: f32,
        origin_y: f32,
    ) -> Frame<'a> {
        let width = recorder.width;
        let height = recorder.height;
        Frame {
            pixels: &mut [],
            width,
            height,
            origin_x,
            origin_y,
            draw_opacity: 1.0,
            clip: None,
            column_taps: Vec::new(),
            gpu: Some(recorder),
            gpu_linear_scaled: false,
        }
    }

    /// Ask the GPU recorder to sample scaled sprites linearly (see the field).
    pub fn set_gpu_linear_scaled(&mut self, value: bool) {
        self.gpu_linear_scaled = value;
    }

    pub fn gpu_linear_scaled(&self) -> bool {
        self.gpu_linear_scaled
    }

    pub fn is_gpu(&self) -> bool {
        self.gpu.is_some()
    }

    /// Whether this frame also rasterizes on the CPU. A pure GPU frame has an
    /// empty pixel buffer; a tee frame (parity tests) has both.
    pub fn rasterizes(&self) -> bool {
        !self.pixels.is_empty()
    }

    /// The active scissor rectangle, if any (a draw memo must not assume it covers the whole
    /// destination quad).
    pub fn clip_rect(&self) -> Option<[i32; 4]> {
        self.clip
    }

    /// Frame that both records into a GPU command list and rasterizes on the
    /// CPU. Each drawing call runs once and feeds both outputs, so they cannot
    /// diverge by timing or animation state (the CPU/GPU parity tests).
    pub fn new_gpu_tee(
        recorder: &'a mut gpu::GpuFrameRecorder,
        pixels: &'a mut [u32],
        width: usize,
        height: usize,
        origin_x: f32,
        origin_y: f32,
    ) -> Frame<'a> {
        let mut frame = Frame::new_viewport(pixels, width, height, origin_x, origin_y);
        frame.gpu = Some(recorder);
        frame
    }

    /// Record a command when this frame is GPU-backed. Returns true when the
    /// caller must skip its CPU rasterization: that is a pure GPU frame only.
    /// A tee frame records and keeps rasterizing.
    fn record_gpu(&mut self, command: gpu::GpuCommand) -> bool {
        if let Some(recorder) = self.gpu.as_mut() {
            recorder.push(command, self.clip);
            return self.pixels.is_empty();
        }
        false
    }

    /// Record a textured quad directly (used by CPU fallbacks that rasterize
    /// into a scratch buffer, such as glyph text).
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub fn record_sprite(
        &mut self,
        texture: Texture,
        src: [f32; 4],
        dst: gpu::GpuSpriteDst,
        opacity: f32,
        tint: Option<u32>,
        blend: BlendMode,
        filter: gpu::GpuFilter,
        text: bool,
    ) -> bool {
        self.record_gpu(gpu::GpuCommand::Sprite {
            texture,
            src,
            dst,
            opacity,
            tint,
            blend,
            filter,
            text,
        })
    }

    pub fn draw_opacity(&self) -> f32 {
        self.draw_opacity
    }

    /// Restrict every following draw to a rectangle in logical (skin) pixels,
    /// like OpenTaiko's `GRAPHICS:SetClip`. A new call replaces the previous
    /// rectangle; `with_clip` restores the outer one on return.
    pub fn set_clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
            self.clear_clip();
            return;
        }
        let x0 = (x - self.origin_x).floor().clamp(0.0, self.width as f32) as i32;
        let y0 = (y - self.origin_y).floor().clamp(0.0, self.height as f32) as i32;
        let x1 = (x + w - self.origin_x).ceil().clamp(0.0, self.width as f32) as i32;
        let y1 = (y + h - self.origin_y)
            .ceil()
            .clamp(0.0, self.height as f32) as i32;
        self.clip = (x0 < x1 && y0 < y1).then_some([x0, y0, x1, y1]);
    }

    pub fn clear_clip(&mut self) {
        self.clip = None;
    }

    /// Run `draw` inside a clip rectangle and restore the previous one after.
    pub fn with_clip<R>(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        draw: impl FnOnce(&mut Frame) -> R,
    ) -> R {
        let previous = self.clip;
        self.set_clip(x, y, w, h);
        let result = draw(self);
        self.clip = previous;
        result
    }

    /// Whether a pixel centre is inside the active clip.
    pub fn clip_allows(&self, x: i32, y: i32) -> bool {
        match self.clip {
            None => true,
            Some([x0, y0, x1, y1]) => x >= x0 && y >= y0 && x < x1 && y < y1,
        }
    }

    /// Destination pixel bounds clamped to the active clip. `None` when the
    /// rectangle is entirely clipped away.
    fn clip_dest(&self, x0: f32, x1: f32, y0: f32, y1: f32) -> Option<(f32, f32, f32, f32)> {
        let Some([cx0, cy0, cx1, cy1]) = self.clip else {
            return (x0 < x1 && y0 < y1).then_some((x0, x1, y0, y1));
        };
        let x0 = x0.max(cx0 as f32);
        let y0 = y0.max(cy0 as f32);
        let x1 = x1.min(cx1 as f32);
        let y1 = y1.min(cy1 as f32);
        (x0 < x1 && y0 < y1).then_some((x0, x1, y0, y1))
    }

    /// Integer pixel span clamped to the active clip.
    fn clip_span(
        &self,
        x0: usize,
        x1: usize,
        y0: usize,
        y1: usize,
    ) -> Option<(usize, usize, usize, usize)> {
        let Some([cx0, cy0, cx1, cy1]) = self.clip else {
            return Some((x0, x1, y0, y1));
        };
        let x0 = x0.max(cx0.max(0) as usize);
        let y0 = y0.max(cy0.max(0) as usize);
        let x1 = x1.min(cx1.max(0) as usize);
        let y1 = y1.min(cy1.max(0) as usize);
        (x0 < x1 && y0 < y1).then_some((x0, x1, y0, y1))
    }

    pub fn with_opacity<R>(&mut self, opacity: f32, draw: impl FnOnce(&mut Frame) -> R) -> R {
        let previous = self.draw_opacity;
        self.draw_opacity *= if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let result = draw(self);
        self.draw_opacity = previous;
        result
    }

    pub fn fill(&mut self, color: u32) {
        if self.record_gpu(gpu::GpuCommand::Fill { color }) {
            return;
        }
        self.pixels.fill(premultiply_argb(color));
    }

    pub fn set(&mut self, x: i32, y: i32, color: u32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        if !self.clip_allows(x, y) {
            return;
        }
        if self.record_gpu(gpu::GpuCommand::Set {
            x,
            y,
            color,
            opacity: self.draw_opacity,
        }) {
            return;
        }
        let pixel = &mut self.pixels[y as usize * self.width + x as usize];
        *pixel = if self.draw_opacity == 1.0 {
            premultiply_argb(color)
        } else {
            blend_colors(
                *pixel,
                red(color),
                green(color),
                blue(color),
                (color >> 24) as f32 / 255.0 * self.draw_opacity,
            )
        };
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        let x0 = (x - self.origin_x).max(0.0) as i32;
        let y0 = (y - self.origin_y).max(0.0) as i32;
        let x1 = ((x + w - self.origin_x).min(self.width as f32)) as i32;
        let y1 = ((y + h - self.origin_y).min(self.height as f32)) as i32;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let Some((x0, x1, y0, y1)) = self.clip_span(
            x0.max(0) as usize,
            x1.max(0) as usize,
            y0.max(0) as usize,
            y1.max(0) as usize,
        ) else {
            return;
        };
        if self.record_gpu(gpu::GpuCommand::SolidRect {
            x: x0 as i32,
            y: y0 as i32,
            w: (x1 - x0) as i32,
            h: (y1 - y0) as i32,
            color,
            opacity: self.draw_opacity,
        }) {
            return;
        }
        for yy in y0..y1 {
            let row_start = yy * self.width;
            let row = &mut self.pixels[row_start + x0..row_start + x1];
            if self.draw_opacity == 1.0 {
                row.fill(premultiply_argb(color));
            } else {
                let alpha = (color >> 24) as f32 / 255.0 * self.draw_opacity;
                for pixel in row {
                    *pixel = blend_colors(*pixel, red(color), green(color), blue(color), alpha);
                }
            }
        }
    }

    /// Scanline circle: alpha-composites over what is already drawn.
    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: u32) {
        if radius <= 0.0 {
            return;
        }
        let clip = self.clip;
        let (clip_x0, clip_x1, clip_y0, clip_y1) = clip.map_or(
            (0, self.width as i32 - 1, 0, self.height as i32 - 1),
            |[x0, y0, x1, y1]| (x0, x1 - 1, y0, y1 - 1),
        );
        let cx = cx - self.origin_x;
        let cy = cy - self.origin_y;
        let y0 = (cy - radius).floor().max(0.0).max(clip_y0 as f32) as i32;
        let y1 = ((cy + radius).ceil() as i32)
            .min(self.height as i32 - 1)
            .min(clip_y1);
        let alpha = ((color >> 24) & 0xFF) as f32 / 255.0 * self.draw_opacity;
        let (nr, ng, nb) = (red(color), green(color), blue(color));
        if self.record_gpu(gpu::GpuCommand::Circle {
            cx,
            cy,
            radius,
            color,
            opacity: self.draw_opacity,
        }) {
            return;
        }
        let radius_squared = radius * radius;
        for yy in y0..=y1 {
            let dy = yy as f32 - cy;
            let half_width = (radius_squared - dy * dy).sqrt();
            if !half_width.is_finite() || half_width < 0.0 {
                continue;
            }
            let x0 = (cx - half_width).ceil().max(0.0).max(clip_x0 as f32) as i32;
            let x1 = ((cx + half_width).floor() as i32)
                .min(self.width as i32 - 1)
                .min(clip_x1);
            if x0 > x1 {
                continue;
            }
            let row_start = yy as usize * self.width;
            let row = &mut self.pixels[row_start..row_start + self.width];
            if alpha == 1.0 {
                row[x0 as usize..=x1 as usize].fill(premultiply_argb(color));
            } else {
                for pixel in &mut row[x0 as usize..=x1 as usize] {
                    *pixel = blend(*pixel, nr, ng, nb, alpha);
                }
            }
        }
    }
}

/// Blend modes exposed by OpenTaiko's `ScriptBGFunc.SetBlendMode`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlendMode {
    #[default]
    Normal = 0,
    Add = 1,
    Multi = 2,
    Sub = 3,
    Screen = 4,
}

/// RGBA texture decoded from a skin asset. Pixels are straight-alpha ARGB u32.
#[derive(Clone, Debug)]
pub struct Texture(Arc<TextureStorage>);

/// Shared immutable backing for textures loaded into multiple gameplay layers.
///
/// Exposing read-only fields through [`Texture`] keeps existing draw call
/// sites terse while allowing retained, lane, and result skins to share the
/// same decoded pixels and alpha index.
#[doc(hidden)]
#[derive(Debug)]
pub struct TextureStorage {
    /// Process-unique identity, never reused after the storage is freed.
    ///
    /// GPU texture caches key their textures by this instead of the `Arc`
    /// address: an address is reused once the allocation is freed, which would
    /// hand a cached GPU texture to an unrelated image. The id also lets a
    /// cache drop its CPU-side reference without the key becoming unsafe.
    id: u64,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    /// True when every pixel is either fully transparent or fully opaque.
    /// OpenTaiko's PNG sheets commonly use this mask style, so the hot blit
    /// path can skip floating-point alpha blending without changing pixels.
    pub binary_alpha: bool,
    /// True when every source pixel is opaque, allowing the common full
    /// background path to skip the alpha branch as well as the blend.
    pub opaque: bool,
    alpha_row_offsets: Vec<usize>,
    alpha_spans: Vec<AlphaSpan>,
    alpha_spans_indexed: bool,
    fullscreen_three_to_two: OnceLock<Box<[u32]>>,
    tiled_three_to_two: OnceLock<Option<Box<[u32]>>>,
    /// Report category (see [`TextureOrigin`]); `u8::MAX` until a creation site tags it.
    report_origin: AtomicU8,
}

/// Where a decoded texture came from, for the memory report. Only the first tag of a
/// storage counts (clones share it), so a later wrapper does not relabel its source.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureOrigin {
    /// No creation site tagged it.
    Other = 0,
    /// Decoded from a skin image file by the skin file cache (`tja_skin::texture::from_file`).
    SkinFile = 1,
    /// Built by a Lua texture API from pixels (canvas, shared entry without a path).
    LuaImage = 2,
    /// Baked by the Lua `TEXT` API.
    LuaText = 3,
    /// A Lua canvas' backing image.
    Canvas = 4,
    /// A Lua character animation frame.
    Character = 5,
    /// A Lua video frame.
    Video = 6,
    /// A baked string-text layer of the Rust text renderer.
    FontText = 7,
}

const TEXTURE_ORIGIN_COUNT: usize = 8;
const TEXTURE_ORIGIN_NAMES: [&str; TEXTURE_ORIGIN_COUNT] = [
    "other",
    "skinFile",
    "luaImage",
    "luaText",
    "canvas",
    "character",
    "video",
    "fontText",
];

static LIVE_ORIGIN_BYTES: [AtomicUsize; TEXTURE_ORIGIN_COUNT] =
    [const { AtomicUsize::new(0) }; TEXTURE_ORIGIN_COUNT];
static LIVE_ORIGIN_COUNT: [AtomicUsize; TEXTURE_ORIGIN_COUNT] =
    [const { AtomicUsize::new(0) }; TEXTURE_ORIGIN_COUNT];

/// One line per category: the heap bytes and storage count still alive, for the memory report.
pub fn live_texture_origins() -> String {
    TEXTURE_ORIGIN_NAMES
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let bytes = LIVE_ORIGIN_BYTES[index].load(Ordering::Relaxed);
            let count = LIVE_ORIGIN_COUNT[index].load(Ordering::Relaxed);
            format!("{name}={:.1}MiB/{count}", bytes as f64 / 1048576.0)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl Deref for Texture {
    type Target = TextureStorage;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Clone, Copy, Debug)]
struct AlphaSpan {
    start: usize,
    end: usize,
    opaque: bool,
}

/// Tint alpha is intentionally independent of sprite opacity in OpenTaiko.
/// White RGB is the identity operation and must not disable the copy/span
/// fast paths on large genre and difficulty backgrounds.
fn non_identity_tint(tint: Option<u32>) -> Option<u32> {
    tint.filter(|color| color & 0x00FF_FFFF != 0x00FF_FFFF)
}

/// OpenTaiko's tint multiply at the 8-bit write: `round(texel * tint / 255)`.
/// The GPU shader multiplies in float and the framebuffer rounds on write,
/// so integer truncation is one step too dark (pixel-comparison REPORT §2.1).
#[inline]
fn tint_mul(texel: u32, tint: u32) -> u32 {
    (texel * tint + 127) / 255
}

/// A straight-alpha texel tinted by `tint`; the texel's own alpha is kept.
#[inline]
fn tint_texel(texel: u32, tint: u32) -> u32 {
    let alpha = texel >> 24;
    (alpha << 24)
        | (tint_mul(red(texel), red(tint)) << 16)
        | (tint_mul(green(texel), green(tint)) << 8)
        | tint_mul(blue(texel), blue(tint))
}

/// Compositing alpha of a tinted texel: `tex.a/255 * tint.a/255`, as the
/// shader computes it. A tint with a zero high byte is this codebase's
/// `SetColor(r, g, b)` form (alpha unset), which OpenTaiko treats as opaque;
/// it keeps the old "white alpha = no change" behaviour instead of erasing
/// the sprite.
#[inline]
fn tint_alpha(texel: u32, tint: u32) -> f32 {
    let tint_alpha = tint >> 24;
    let tint_alpha = if tint_alpha == 0 { 255 } else { tint_alpha } as f32 / 255.0;
    ((texel >> 24) as f32 / 255.0) * tint_alpha
}

// Alpha-composite a filtered (float) texel, rounding once on write like the
// 8-bit framebuffer.

/// The subtexel fraction of a minified sprite, quantized to the GPU's 1/256
/// weight grid (round to nearest). The texel-centre convention itself stays
/// `u * size - 0.5`: alternatives (`u * size`, `u * (size - 1)`) fit far worse
/// on the PC captures (49-73% instead of 95%).
#[inline]
fn subtexel_weight(fraction: f32) -> f32 {
    ((fraction * 256.0) + 0.5).floor() * (1.0 / 256.0)
}

#[inline]
fn is_minified(dw: f32, dh: f32, sw: usize, sh: usize) -> bool {
    dw < sw as f32 || dh < sh as f32
}

#[inline]
fn copy_three_to_two(source: &[u32], destination: &mut [u32], pairs: usize, odd_adjust: bool) {
    debug_assert!(pairs <= source.len() / 3);
    debug_assert!(pairs <= destination.len() / 2);

    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::{uint32x4x2_t, vld3q_u32, vst2q_u32};

        let vector_pairs = pairs / 4 * 4;
        let mut pair = 0;
        // SAFETY: each vector load reads 12 words and the interleaved store
        // writes 8; the slice-length assertions above bound both operations.
        unsafe {
            while pair < vector_pairs {
                let triplets = vld3q_u32(source.as_ptr().add(pair * 3));
                let second = if odd_adjust { triplets.2 } else { triplets.1 };
                vst2q_u32(
                    destination.as_mut_ptr().add(pair * 2),
                    uint32x4x2_t(triplets.0, second),
                );
                pair += 4;
            }
        }
        for pair in vector_pairs..pairs {
            destination[pair * 2] = source[pair * 3];
            destination[pair * 2 + 1] = source[pair * 3 + 1 + usize::from(odd_adjust)];
        }
    }

    #[cfg(not(target_arch = "aarch64"))]
    for pair in 0..pairs {
        destination[pair * 2] = source[pair * 3];
        destination[pair * 2 + 1] = source[pair * 3 + 1 + usize::from(odd_adjust)];
    }
}

impl Texture {
    // `AlphaSpan` currently occupies 24 bytes on 64-bit targets. Cap its
    // retained index to roughly 1/64 of source pixels; highly fragmented masks
    // fall back to the allocation-free pixel scan instead of growing metadata
    // without bound. Revisit only if profiling shows those fallback textures
    // are on the gameplay hot path.
    const MAX_SPANS_PER_PIXELS: usize = 64;
    const MIN_ALPHA_SPANS: usize = 64;

    /// Build a texture and index its nontransparent row spans once at load
    /// time. Sprite sheets are mostly transparent, so hot-path blits can skip
    /// empty columns and bulk-copy opaque runs without changing any pixels.
    pub fn from_argb(width: usize, height: usize, pixels: Vec<u32>) -> Texture {
        assert_eq!(
            pixels.len(),
            width
                .checked_mul(height)
                .expect("texture dimensions overflow")
        );
        let mut binary_alpha = true;
        let mut opaque = true;
        let mut alpha_row_offsets = Vec::with_capacity(height + 1);
        let mut alpha_spans = Vec::new();
        let mut alpha_spans_indexed = true;
        let max_alpha_spans =
            (pixels.len() / Self::MAX_SPANS_PER_PIXELS).max(Self::MIN_ALPHA_SPANS);

        for y in 0..height {
            alpha_row_offsets.push(alpha_spans.len());
            let row = &pixels[y * width..(y + 1) * width];
            let mut x = 0;
            while x < width {
                let alpha = row[x] >> 24;
                binary_alpha &= alpha == 0 || alpha == 0xFF;
                opaque &= alpha == 0xFF;
                if alpha == 0 {
                    x += 1;
                    continue;
                }

                let span_opaque = alpha == 0xFF;
                let start = x;
                x += 1;
                while x < width {
                    let next_alpha = row[x] >> 24;
                    if next_alpha == 0 || (next_alpha == 0xFF) != span_opaque {
                        break;
                    }
                    binary_alpha &= next_alpha == 0xFF;
                    if !span_opaque {
                        opaque = false;
                    }
                    x += 1;
                }
                if alpha_spans_indexed {
                    if alpha_spans.len() < max_alpha_spans {
                        alpha_spans.push(AlphaSpan {
                            start,
                            end: x,
                            opaque: span_opaque,
                        });
                    } else {
                        alpha_spans_indexed = false;
                    }
                }
            }
        }
        alpha_row_offsets.push(alpha_spans.len());
        if opaque || !alpha_spans_indexed {
            alpha_row_offsets.clear();
            alpha_spans.clear();
            alpha_spans_indexed = false;
        }

        static NEXT_TEXTURE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT_TEXTURE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        LIVE_TEXTURE_COUNT.fetch_add(1, Ordering::Relaxed);
        LIVE_TEXTURE_BYTES.fetch_add(
            pixels.len() * std::mem::size_of::<u32>()
                + alpha_spans.len() * std::mem::size_of::<AlphaSpan>()
                + alpha_row_offsets.len() * std::mem::size_of::<usize>(),
            Ordering::Relaxed,
        );
        Texture(Arc::new(TextureStorage {
            id,
            width,
            height,
            pixels,
            binary_alpha,
            opaque,
            alpha_row_offsets,
            alpha_spans,
            alpha_spans_indexed,
            fullscreen_three_to_two: OnceLock::new(),
            tiled_three_to_two: OnceLock::new(),
            report_origin: AtomicU8::new(u8::MAX),
        }))
    }

    /// Tags the storage for the memory report (first tag wins; clones share it).
    #[doc(hidden)]
    pub fn set_report_origin(&self, origin: TextureOrigin) {
        let tag = origin as u8;
        if self
            .0
            .report_origin
            .compare_exchange(u8::MAX, tag, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            LIVE_ORIGIN_BYTES[tag as usize].fetch_add(self.0.retained_bytes(), Ordering::Relaxed);
            LIVE_ORIGIN_COUNT[tag as usize].fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Reuse decoded backing when another renderer layer loads the same skin.
    #[doc(hidden)]
    pub fn from_shared_storage(storage: Arc<TextureStorage>) -> Texture {
        Texture(storage)
    }

    /// Weak file-cache handle; the cache must not keep an unused skin alive.
    #[doc(hidden)]
    pub fn shared_storage(&self) -> Arc<TextureStorage> {
        Arc::clone(&self.0)
    }

    /// A weak handle to the same decoded pixels: a holder that only caches (a Lua texture
    /// handle, a shared-resource entry) can keep this instead of the image, so the file cache
    /// stays the one owner and its budget bounds the decoded memory.
    #[doc(hidden)]
    pub fn downgrade(&self) -> std::sync::Weak<TextureStorage> {
        Arc::downgrade(&self.0)
    }

    /// The image behind a weak handle, if it is still alive.
    #[doc(hidden)]
    pub fn from_weak(weak: &std::sync::Weak<TextureStorage>) -> Option<Texture> {
        weak.upgrade().map(Texture)
    }

    /// Heap bytes retained by this texture's decoded pixels and alpha index,
    /// for the skin file cache's memory budget.
    #[doc(hidden)]
    pub fn retained_bytes(&self) -> usize {
        self.0.retained_bytes()
    }
}

/// Live decoded CPU textures (count, heap bytes), for the memory report.
///
/// Counted per `TextureStorage`, so clones of one texture are one entry: the
/// number is the pixels actually alive, not the number of handles.
static LIVE_TEXTURE_COUNT: AtomicUsize = AtomicUsize::new(0);
static LIVE_TEXTURE_BYTES: AtomicUsize = AtomicUsize::new(0);

pub fn live_texture_stats() -> (usize, usize) {
    (
        LIVE_TEXTURE_COUNT.load(Ordering::Relaxed),
        LIVE_TEXTURE_BYTES.load(Ordering::Relaxed),
    )
}

impl Drop for TextureStorage {
    fn drop(&mut self) {
        let bytes = self.retained_bytes();
        LIVE_TEXTURE_COUNT.fetch_sub(1, Ordering::Relaxed);
        LIVE_TEXTURE_BYTES.fetch_sub(bytes, Ordering::Relaxed);
        let tag = self.report_origin.load(Ordering::Relaxed) as usize;
        if tag < TEXTURE_ORIGIN_COUNT {
            LIVE_ORIGIN_BYTES[tag].fetch_sub(bytes, Ordering::Relaxed);
            LIVE_ORIGIN_COUNT[tag].fetch_sub(1, Ordering::Relaxed);
        }
    }
}

impl TextureStorage {
    /// Process-unique identity of this storage, stable across clones.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Approximate heap footprint of the decoded storage, excluding the
    /// `Arc` header itself: pixels, span index and row offsets.
    pub fn retained_bytes(&self) -> usize {
        self.pixels.len() * std::mem::size_of::<u32>()
            + self.alpha_spans.len() * std::mem::size_of::<AlphaSpan>()
            + self.alpha_row_offsets.len() * std::mem::size_of::<usize>()
    }
}

impl Texture {
    /// Draws an opaque 3:2 texture tiled horizontally at a source-pixel offset.
    /// Returns false when this exact nearest-neighbour path does not apply.
    #[doc(hidden)]
    pub fn blit_tiled_three_to_two(
        &self,
        frame: &mut Frame,
        scroll: f32,
        second_tile_x: f32,
    ) -> bool {
        if frame.is_gpu() {
            // The generic blit that the caller falls back to draws the same
            // pixels through the GPU command list.
            return false;
        }
        if !self.opaque
            || !self.width.is_multiple_of(3)
            || !self.height.is_multiple_of(3)
            || self.width / 3 * 2 != frame.width
            || self.height / 3 * 2 != frame.height
            || frame.draw_opacity() != 1.0
            || !scroll.is_finite()
            || scroll < 0.0
            || scroll >= self.width as f32
            || !second_tile_x.is_finite()
        {
            return false;
        }

        let Some(pixel_count) = frame.width.checked_mul(frame.height) else {
            return false;
        };
        // Keep the six-phase cache at 720p or below; larger frames
        // use the existing resampler to bound each texture's extra memory.
        if pixel_count > 1280 * 720 || frame.pixels.len() < pixel_count {
            return false;
        }

        let cache = self.0.tiled_three_to_two.get_or_init(|| {
            let cache_len = pixel_count.checked_mul(6)?;
            let mut cache = Vec::new();
            cache.try_reserve_exact(cache_len).ok()?;
            cache.resize(cache_len, 0);

            for variant in 0..6 {
                let source_x_offset = variant / 2;
                let odd_phase = variant % 2;
                let variant_start = variant * pixel_count;
                for y in 0..frame.height {
                    let source_y = y / 2 * 3 + y % 2;
                    let source_row_start = source_y * self.width;
                    let target_row_start = variant_start + y * frame.width;
                    for x in 0..frame.width {
                        let source_x = x / 2 * 3
                            + x % 2
                            + source_x_offset
                            + usize::from(x % 2 == 1) * odd_phase;
                        let source_x = if source_x >= self.width {
                            source_x - self.width
                        } else {
                            source_x
                        };
                        cache[target_row_start + x] = self.pixels[source_row_start + source_x];
                    }
                }
            }
            Some(cache.into_boxed_slice())
        });
        let Some(cache) = cache.as_deref() else {
            return false;
        };

        let whole_scroll = scroll.floor() as usize;
        let variant = whole_scroll % 3 * 2 + usize::from(scroll.fract() >= 0.5);
        let variant_start = variant * pixel_count;
        let shift = (whole_scroll / 3 * 2) % frame.width;
        for y in 0..frame.height {
            let row_start = variant_start + y * frame.width;
            let source_row = &cache[row_start..row_start + frame.width];
            let target_start = y * frame.width;
            let target_row = &mut frame.pixels[target_start..target_start + frame.width];
            let first_len = frame.width - shift;
            target_row[..first_len].copy_from_slice(&source_row[shift..]);
            if shift != 0 {
                target_row[first_len..].copy_from_slice(&source_row[..shift]);
            }
            if second_tile_x >= 0.0 && second_tile_x < frame.width as f32 {
                let second_start = second_tile_x as usize;
                let second_row_start = y * frame.width;
                let second_row = &cache[second_row_start..second_row_start + frame.width];
                target_row[second_start..]
                    .copy_from_slice(&second_row[..frame.width - second_start]);
            }
        }
        true
    }

    /// Prepares the bounded 3:2 tiled cache on a loading thread before drawing.
    #[doc(hidden)]
    pub fn prepare_tiled_three_to_two(&self) -> bool {
        if !self.opaque || !self.width.is_multiple_of(3) || !self.height.is_multiple_of(3) {
            return false;
        }
        let width = self.width / 3 * 2;
        let height = self.height / 3 * 2;
        let Some(pixel_count) = width.checked_mul(height) else {
            return false;
        };
        if pixel_count > 1280 * 720 {
            return false;
        }
        let mut pixels = vec![0; pixel_count];
        let mut frame = Frame::new(&mut pixels, width, height);
        self.blit_tiled_three_to_two(&mut frame, 0.0, width as f32)
    }

    /// Solid-colour texture (used for empty fallbacks).
    pub fn solid(width: usize, height: usize, color: u32) -> Texture {
        Texture::from_argb(width, height, vec![color; width * height])
    }
}

#[cfg(test)]
mod tests;
