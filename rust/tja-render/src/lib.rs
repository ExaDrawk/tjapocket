//! tja-render: CPU rasterizer for the vertical slice. Produces ARGB8888
//! pixels for the platform shell to blit. Layout values come exclusively
//! from the config INI (OpenTaiko 1920x1080 defaults) — never from code.
//! The GPU (wgpu) path replaces the blit later; the scene model stays.

pub mod font;
pub mod ini;

pub use font::{decimal_digits, draw_decimal, draw_text};
use ini::Ini;
use std::ops::Deref;
use std::sync::{Arc, OnceLock};
use tja_core::{ScrollMode, TjaBar, TjaCourse, TjaNote};

/// OpenTaiko's gameplay layout in the 1920x1080 skin space. Every field is a
/// config default; the INI in the app asset overrides any of them.
#[derive(Debug, Clone)]
pub struct GameplayLayout {
    /// Skin resolution the coordinates are expressed in (PLAN #4).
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
        if actual_combo >= self.min_displayed_combo { actual_combo } else { 0 }
    }

    /// Uniform scale for aspect-fit blitting into a differently sized buffer
    /// (PLAN #4: aspect fit, never stretch).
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
            min_displayed_combo: ini.get("TjaPocket", "min_displayed_combo")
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

/// ARGB8888 pixel buffer in the skin resolution space.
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
        Frame {
            pixels,
            width,
            height,
            origin_x,
            origin_y,
            draw_opacity: 1.0,
        }
    }

    pub fn draw_opacity(&self) -> f32 {
        self.draw_opacity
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
        self.pixels.fill(color);
    }

    pub fn set(&mut self, x: i32, y: i32, color: u32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let pixel = &mut self.pixels[y as usize * self.width + x as usize];
        *pixel = if self.draw_opacity == 1.0 {
            color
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
        let (x0, x1, y0, y1) = (x0 as usize, x1 as usize, y0 as usize, y1 as usize);
        for yy in y0..y1 {
            let row_start = yy * self.width;
            let row = &mut self.pixels[row_start + x0..row_start + x1];
            if self.draw_opacity == 1.0 {
                row.fill(color);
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
        let cx = cx - self.origin_x;
        let cy = cy - self.origin_y;
        let y0 = (cy - radius).floor().max(0.0) as i32;
        let y1 = ((cy + radius).ceil() as i32).min(self.height as i32 - 1);
        let alpha = ((color >> 24) & 0xFF) as f32 / 255.0 * self.draw_opacity;
        let (nr, ng, nb) = (red(color), green(color), blue(color));
        let radius_squared = radius * radius;
        for yy in y0..=y1 {
            let dy = yy as f32 - cy;
            let half_width = (radius_squared - dy * dy).sqrt();
            if !half_width.is_finite() || half_width < 0.0 {
                continue;
            }
            let x0 = (cx - half_width).ceil().max(0.0) as i32;
            let x1 = ((cx + half_width).floor() as i32).min(self.width as i32 - 1);
            if x0 > x1 {
                continue;
            }
            let row_start = yy as usize * self.width;
            let row = &mut self.pixels[row_start..row_start + self.width];
            if alpha == 1.0 {
                row[x0 as usize..=x1 as usize].fill(color);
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

        Texture(Arc::new(TextureStorage {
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
        }))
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

    /// Draws an opaque 3:2 texture tiled horizontally at a source-pixel offset.
    /// Returns false when this exact nearest-neighbour path does not apply.
    #[doc(hidden)]
    pub fn blit_tiled_three_to_two(
        &self,
        frame: &mut Frame,
        scroll: f32,
        second_tile_x: f32,
    ) -> bool {
        if !self.opaque
            || self.width % 3 != 0
            || self.height % 3 != 0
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
            let Some(cache_len) = pixel_count.checked_mul(6) else {
                return None;
            };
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
        if !self.opaque || self.width % 3 != 0 || self.height % 3 != 0 {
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

    /// Nearest-neighbour scaled blit of the source rect onto the frame.
    /// Per-pixel alpha compositing; realtime-safe (no allocation).
    #[allow(clippy::too_many_arguments)]
    pub fn blit(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
    ) {
        self.blit_with_opacity(frame, sx, sy, sw, sh, dx, dy, dw, dh, 1.0);
    }

    /// Nearest-neighbour blit with an additional opacity multiplier.
    /// Unlike `blit`, this path composites the source alpha so scene
    /// transitions can fade without replacing the pixels below them.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_with_opacity(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
    ) {
        self.blit_with_opacity_and_tint(frame, sx, sy, sw, sh, dx, dy, dw, dh, opacity, None);
    }

    /// Nearest-neighbour blit rotated around the destination center.  The
    /// inverse transform keeps the source lookup allocation-free, which is
    /// sufficient for OpenTaiko Lua particle sprites until the GPU batch path
    /// replaces the CPU rasterizer.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rotated_with_opacity_and_tint(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
        angle_degrees: f32,
        opacity: f32,
        tint: Option<u32>,
    ) {
        self.blit_rotated_with_opacity_and_tint_flip(
            frame,
            sx,
            sy,
            sw,
            sh,
            center_x,
            center_y,
            dw,
            dh,
            angle_degrees,
            opacity,
            tint,
            false,
        );
    }

    /// Rotated blit with an optional horizontal source flip, matching
    /// OpenTaiko CTexture's flipX path used by stretched roll bodies.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rotated_with_opacity_and_tint_flip(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
        angle_degrees: f32,
        opacity: f32,
        tint: Option<u32>,
        flip_x: bool,
    ) {
        self.blit_rotated_with_opacity_tint_blend_flip(
            frame,
            sx,
            sy,
            sw,
            sh,
            center_x,
            center_y,
            dw,
            dh,
            angle_degrees,
            opacity,
            tint,
            BlendMode::Normal,
            flip_x,
        );
    }

    /// Rotated blit with an OpenTaiko-compatible sprite blend mode.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rotated_with_opacity_tint_blend(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
        angle_degrees: f32,
        opacity: f32,
        tint: Option<u32>,
        blend_mode: BlendMode,
    ) {
        self.blit_rotated_with_opacity_tint_blend_flip(
            frame,
            sx,
            sy,
            sw,
            sh,
            center_x,
            center_y,
            dw,
            dh,
            angle_degrees,
            opacity,
            tint,
            blend_mode,
            false,
        );
    }

    /// Apply local horizontal mirroring before screen-space rotation, with
    /// the same blend modes as the unmirrored sprite path.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rotated_with_opacity_tint_blend_flip(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
        angle_degrees: f32,
        opacity: f32,
        tint: Option<u32>,
        blend_mode: BlendMode,
        flip_x: bool,
    ) {
        if angle_degrees == 0.0 {
            self.blit_axis_aligned_with_opacity_tint_blend_flip(
                frame, sx, sy, sw, sh, center_x, center_y, dw, dh, opacity, tint, blend_mode,
                flip_x,
            );
            return;
        }
        if dw <= 0.0
            || dh <= 0.0
            || sw == 0
            || sh == 0
            || !center_x.is_finite()
            || !center_y.is_finite()
            || !dw.is_finite()
            || !dh.is_finite()
            || !angle_degrees.is_finite()
        {
            return;
        }
        let opacity = opacity.clamp(0.0, 1.0) * frame.draw_opacity();
        let tint = non_identity_tint(tint);
        if opacity == 0.0 {
            return;
        }
        let sx = sx.min(self.width);
        let sy = sy.min(self.height);
        let sw = sw.min(self.width.saturating_sub(sx));
        let sh = sh.min(self.height.saturating_sub(sy));
        if sw == 0 || sh == 0 {
            return;
        }
        let radians = angle_degrees.to_radians();
        let (sin, cos) = radians.sin_cos();
        let center_x = center_x - frame.origin_x;
        let center_y = center_y - frame.origin_y;
        let half_w = dw / 2.0;
        let half_h = dh / 2.0;
        let bound_x = half_w * cos.abs() + half_h * sin.abs();
        let bound_y = half_w * sin.abs() + half_h * cos.abs();
        let x_start = (center_x - bound_x).floor().max(0.0) as usize;
        let y_start = (center_y - bound_y).floor().max(0.0) as usize;
        let x_end = (center_x + bound_x).ceil().min(frame.width as f32) as usize;
        let y_end = (center_y + bound_y).ceil().min(frame.height as f32) as usize;
        if x_start >= x_end || y_start >= y_end {
            return;
        }

        for y in y_start..y_end {
            for x in x_start..x_end {
                let dx = x as f32 + 0.5 - center_x;
                let dy = y as f32 + 0.5 - center_y;
                let local_x = cos * dx + sin * dy;
                let local_y = -sin * dx + cos * dy;
                let u = local_x / dw + 0.5;
                let v = local_y / dh + 0.5;
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    continue;
                }
                let source_u = if flip_x { 1.0 - u } else { u };
                let source_x = sx + ((source_u * sw as f32) as usize).min(sw - 1);
                let source_y = sy + ((v * sh as f32) as usize).min(sh - 1);
                let source = self.pixels[source_y * self.width + source_x];
                let alpha_byte = (source >> 24) & 0xFF;
                if alpha_byte == 0 {
                    continue;
                }
                let color = tint.map_or(source, |tint| {
                    let r = red(source) * red(tint) / 255;
                    let g = green(source) * green(tint) / 255;
                    let b = blue(source) * blue(tint) / 255;
                    (alpha_byte << 24) | (r << 16) | (g << 8) | b
                });
                let alpha = (alpha_byte as f32 / 255.0) * opacity;
                let index = y * frame.width + x;
                frame.pixels[index] = blend_colors_with_mode(
                    frame.pixels[index],
                    red(color),
                    green(color),
                    blue(color),
                    alpha,
                    blend_mode,
                );
            }
        }
    }

    /// Fast path for the overwhelmingly common horizontal OpenTaiko roll:
    /// it keeps identical pixel-center sampling without evaluating a 2D
    /// inverse rotation for every pixel in the stretched body rectangle.
    #[allow(clippy::too_many_arguments)]
    fn blit_axis_aligned_with_opacity_tint_blend_flip(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
        tint: Option<u32>,
        blend_mode: BlendMode,
        flip_x: bool,
    ) {
        if dw <= 0.0
            || dh <= 0.0
            || sw == 0
            || sh == 0
            || !center_x.is_finite()
            || !center_y.is_finite()
            || !dw.is_finite()
            || !dh.is_finite()
        {
            return;
        }
        let opacity = opacity.clamp(0.0, 1.0) * frame.draw_opacity();
        let tint = non_identity_tint(tint);
        if opacity == 0.0 {
            return;
        }
        let sx = sx.min(self.width);
        let sy = sy.min(self.height);
        let sw = sw.min(self.width.saturating_sub(sx));
        let sh = sh.min(self.height.saturating_sub(sy));
        if sw == 0 || sh == 0 {
            return;
        }

        let center_x = center_x - frame.origin_x;
        let center_y = center_y - frame.origin_y;
        if flip_x
            && blend_mode == BlendMode::Normal
            && opacity == 1.0
            && tint.is_none()
            && dw >= sw as f32 * 2.0
        {
            self.blit_horizontal_flip_spans(frame, sx, sy, sw, sh, center_x, center_y, dw, dh);
            return;
        }
        let half_w = dw / 2.0;
        let half_h = dh / 2.0;
        let x_start = (center_x - half_w).floor().max(0.0) as usize;
        let y_start = (center_y - half_h).floor().max(0.0) as usize;
        let x_end = (center_x + half_w).ceil().min(frame.width as f32) as usize;
        let y_end = (center_y + half_h).ceil().min(frame.height as f32) as usize;
        if x_start >= x_end || y_start >= y_end {
            return;
        }

        let opaque_copy = blend_mode == BlendMode::Normal && opacity == 1.0 && tint.is_none();
        for y in y_start..y_end {
            let dy = y as f32 + 0.5 - center_y;
            let v = dy / dh + 0.5;
            if !(0.0..1.0).contains(&v) {
                continue;
            }
            let source_y = sy + ((v * sh as f32) as usize).min(sh - 1);
            for x in x_start..x_end {
                let dx = x as f32 + 0.5 - center_x;
                let u = dx / dw + 0.5;
                if !(0.0..1.0).contains(&u) {
                    continue;
                }
                let source_u = if flip_x { 1.0 - u } else { u };
                let source_x = sx + ((source_u * sw as f32) as usize).min(sw - 1);
                let source = self.pixels[source_y * self.width + source_x];
                let alpha_byte = (source >> 24) & 0xFF;
                if alpha_byte == 0 {
                    continue;
                }
                let index = y * frame.width + x;
                if opaque_copy && alpha_byte == 0xFF {
                    frame.pixels[index] = source;
                    continue;
                }
                let color = tint.map_or(source, |tint| {
                    let r = red(source) * red(tint) / 255;
                    let g = green(source) * green(tint) / 255;
                    let b = blue(source) * blue(tint) / 255;
                    (alpha_byte << 24) | (r << 16) | (g << 8) | b
                });
                let alpha = (alpha_byte as f32 / 255.0) * opacity;
                frame.pixels[index] = blend_colors_with_mode(
                    frame.pixels[index],
                    red(color),
                    green(color),
                    blue(color),
                    alpha,
                    blend_mode,
                );
            }
        }
    }

    /// The flat roll body is a horizontally flipped cell stretched over many
    /// destination pixels. Iterate source columns once and fill each sampled
    /// span, skipping transparent columns entirely instead of inverse-mapping
    /// every destination pixel. The general rotated path remains the fallback.
    #[allow(clippy::too_many_arguments)]
    fn blit_horizontal_flip_spans(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
    ) {
        let half_w = dw / 2.0;
        let half_h = dh / 2.0;
        let x_start = (center_x - half_w).floor().max(0.0) as usize;
        let y_start = (center_y - half_h).floor().max(0.0) as usize;
        let x_end = (center_x + half_w).ceil().min(frame.width as f32) as usize;
        let y_end = (center_y + half_h).ceil().min(frame.height as f32) as usize;
        if x_start >= x_end || y_start >= y_end {
            return;
        }

        let source_width = sw as f32;
        for y in y_start..y_end {
            let v = (y as f32 + 0.5 - center_y) / dh + 0.5;
            if !(0.0..1.0).contains(&v) {
                continue;
            }
            let source_y = sy + ((v * sh as f32) as usize).min(sh - 1);
            let destination_row = y * frame.width;
            for source_x in 0..sw {
                // For flip-X, the source column's inverse-sampled destination
                // interval is lower < x <= upper; floor+1 preserves the
                // generic pixel-center nearest-neighbour boundary exactly.
                let lower = center_x - 0.5 + dw * (0.5 - (source_x + 1) as f32 / source_width);
                let upper = center_x - 0.5 + dw * (0.5 - source_x as f32 / source_width);
                let span_start = (lower.floor() as isize)
                    .saturating_add(1)
                    .max(x_start as isize)
                    .min(x_end as isize) as usize;
                let span_end = (upper.floor() as isize)
                    .saturating_add(1)
                    .max(x_start as isize)
                    .min(x_end as isize) as usize;
                if span_start >= span_end {
                    continue;
                }

                let source = self.pixels[source_y * self.width + sx + source_x];
                let alpha_byte = (source >> 24) & 0xFF;
                if alpha_byte == 0 {
                    continue;
                }
                let destination =
                    &mut frame.pixels[destination_row + span_start..destination_row + span_end];
                if alpha_byte == 0xFF {
                    destination.fill(source);
                } else {
                    let r = red(source);
                    let g = green(source);
                    let b = blue(source);
                    let alpha = alpha_byte as f32 / 255.0;
                    for pixel in destination {
                        *pixel = blend(*pixel, r, g, b, alpha);
                    }
                }
            }
        }
    }

    /// Blit a grayscale OpenTaiko sprite with the same multiplicative tint
    /// used by Android's `PorterDuff.Mode.MULTIPLY` path.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_tinted(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        tint: u32,
    ) {
        self.blit_with_opacity_and_tint(frame, sx, sy, sw, sh, dx, dy, dw, dh, 1.0, Some(tint));
    }

    /// Blit a tinted sprite while applying an additional opacity multiplier.
    /// This is used by OpenTaiko's animated genre backdrop fade.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_tinted_with_opacity(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
        tint: u32,
    ) {
        self.blit_with_opacity_and_tint(frame, sx, sy, sw, sh, dx, dy, dw, dh, opacity, Some(tint));
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_with_opacity_and_tint(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
        tint: Option<u32>,
    ) {
        self.blit_with_opacity_tint_blend(
            frame,
            sx,
            sy,
            sw,
            sh,
            dx,
            dy,
            dw,
            dh,
            opacity,
            tint,
            BlendMode::Normal,
        );
    }

    /// Nearest-neighbour blit with tint, opacity, and an OpenTaiko sprite
    /// blend mode.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_with_opacity_tint_blend(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
        tint: Option<u32>,
        blend_mode: BlendMode,
    ) {
        if !dx.is_finite()
            || !dy.is_finite()
            || !dw.is_finite()
            || !dh.is_finite()
            || !opacity.is_finite()
            || dw <= 0.0
            || dh <= 0.0
            || sw == 0
            || sh == 0
            || sx >= self.width
            || sy >= self.height
        {
            return;
        }
        // Legacy soul sheets deliberately address transparent texture padding.
        // Clip source storage while preserving the original sampling ratio.
        let clipped_sw = sw.min(self.width - sx);
        let clipped_sh = sh.min(self.height - sy);
        let dw = dw * (clipped_sw as f32 / sw as f32);
        let dh = dh * (clipped_sh as f32 / sh as f32);
        let sw = clipped_sw;
        let sh = clipped_sh;
        let opacity = opacity.clamp(0.0, 1.0) * frame.draw_opacity();
        let tint = non_identity_tint(tint);
        if opacity == 0.0 {
            return;
        }
        let dx = dx - frame.origin_x;
        let dy = dy - frame.origin_y;
        let x0 = dx.max(0.0);
        let y0 = dy.max(0.0);
        let x1 = (dx + dw).min(frame.width as f32);
        let y1 = (dy + dh).min(frame.height as f32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }

        // OpenTaiko's 1920x1080 skin is normally rendered at 1:1 on the
        // Android device.  Keep the exact nearest-neighbour clipping semantics, but
        // remove the per-pixel float stepping for the overwhelmingly common
        // unit-scale sprite blits.  This is especially important for the
        // tiled SimpleStyle background (dozens of 492x231 copies per frame).
        // Fades and tint use the same row spans and source coordinates.
        if blend_mode == BlendMode::Normal
            && (dw - sw as f32).abs() < f32::EPSILON
            && (dh - sh as f32).abs() < f32::EPSILON
        {
            let x_start = x0 as usize;
            let y_start = y0 as usize;
            let x_count = (x1 - x0).ceil() as usize;
            let y_count = (y1 - y0).ceil() as usize;
            let source_x_start = sx + ((x0 - dx).max(0.0) as usize);
            let source_y_start = sy + ((y0 - dy).max(0.0) as usize);
            if source_x_start + x_count <= self.width && source_y_start + y_count <= self.height {
                let copy_opaque = opacity == 1.0 && tint.is_none();
                let compose = |dst: u32, source: u32| {
                    let alpha = source >> 24;
                    if alpha == 0 {
                        return dst;
                    }
                    let color = tint.map_or(source, |tint| {
                        (alpha << 24)
                            | (red(source) * red(tint) / 255) << 16
                            | (green(source) * green(tint) / 255) << 8
                            | (blue(source) * blue(tint) / 255)
                    });
                    if alpha == 255 && opacity == 1.0 {
                        color
                    } else {
                        blend(
                            dst,
                            red(color),
                            green(color),
                            blue(color),
                            alpha as f32 / 255.0 * opacity,
                        )
                    }
                };
                if self.opaque && copy_opaque {
                    for row in 0..y_count {
                        let source_start = (source_y_start + row) * self.width + source_x_start;
                        let target_start = (y_start + row) * frame.width + x_start;
                        let source = &self.pixels[source_start..source_start + x_count];
                        let target = &mut frame.pixels[target_start..target_start + x_count];
                        target.copy_from_slice(source);
                    }
                } else if self.alpha_spans_indexed {
                    // Notes.png and most skin sprites contain large
                    // transparent margins plus opaque interiors. Traverse
                    // only nontransparent runs and memcpy fully opaque
                    // spans; blend just antialiased pixels.
                    let source_x_end = source_x_start + x_count;
                    for row in 0..y_count {
                        let source_y = source_y_start + row;
                        let row_start = self.alpha_row_offsets[source_y];
                        let row_end = self.alpha_row_offsets[source_y + 1];
                        let row_spans = &self.alpha_spans[row_start..row_end];
                        let first = row_spans.partition_point(|span| span.end <= source_x_start);
                        for span in &row_spans[first..] {
                            if span.start >= source_x_end {
                                break;
                            }
                            let span_start = span.start.max(source_x_start);
                            let span_end = span.end.min(source_x_end);
                            if span_start >= span_end {
                                continue;
                            }
                            let offset = span_start - source_x_start;
                            let destination_start =
                                (y_start + row) * frame.width + x_start + offset;
                            let length = span_end - span_start;
                            let source_start = source_y * self.width + span_start;
                            let source = &self.pixels[source_start..source_start + length];
                            let target =
                                &mut frame.pixels[destination_start..destination_start + length];
                            if span.opaque && copy_opaque {
                                target.copy_from_slice(source);
                            } else {
                                for (dst, &color) in target.iter_mut().zip(source) {
                                    *dst = compose(*dst, color);
                                }
                            }
                        }
                    }
                } else {
                    for row in 0..y_count {
                        let source_start = (source_y_start + row) * self.width + source_x_start;
                        let target_start = (y_start + row) * frame.width + x_start;
                        let source = &self.pixels[source_start..source_start + x_count];
                        let target = &mut frame.pixels[target_start..target_start + x_count];
                        for (dst, &color) in target.iter_mut().zip(source) {
                            *dst = compose(*dst, color);
                        }
                    }
                }
                return;
            }
        }

        let xr = sw as f32 / dw;
        let yr = sh as f32 / dh;
        // The clipped bounds are already valid frame coordinates. Iterating
        // integer pixels avoids float loop counters and the second bounds
        // check in Frame::set; this is the hot path for the animated skin
        // background on the Android software renderer.
        let x_start = x0 as usize;
        let y_start = y0 as usize;
        let x_count = (x1 - x0).ceil() as usize;
        let y_count = (y1 - y0).ceil() as usize;
        let opaque =
            blend_mode == BlendMode::Normal && opacity == 1.0 && tint.is_none() && self.opaque;
        let binary_alpha = blend_mode == BlendMode::Normal
            && opacity == 1.0
            && tint.is_none()
            && self.binary_alpha;
        let fullscreen_three_to_two = dx == 0.0
            && dy == 0.0
            && dw == frame.width as f32
            && dh == frame.height as f32
            && x0 == 0.0
            && y0 == 0.0
            && x1 == frame.width as f32
            && y1 == frame.height as f32
            && frame.width % 2 == 0
            && frame.height % 2 == 0
            && self.width == frame.width + frame.width / 2
            && self.height == frame.height + frame.height / 2
            && sx == 0
            && sy == 0
            && sw == self.width
            && sh == self.height;
        // A 1920x1080 menu background is shown in a 1280x720 SurfaceView on
        // 720p devices. Preserve the exact nearest-neighbour 3:2 samples and
        // avoid float stepping for both opaque backgrounds and sparse HUDs.
        if opaque && fullscreen_three_to_two {
            frame
                .pixels
                .copy_from_slice(self.fullscreen_three_to_two.get_or_init(|| {
                    let width = self.width / 3 * 2;
                    let height = self.height / 3 * 2;
                    let mut scaled = vec![0; width * height];
                    for y in (0..height).step_by(2) {
                        let source_y = y / 2 * 3;
                        for row_offset in 0..2 {
                            let source_row_start = (source_y + row_offset) * self.width;
                            let source_row =
                                &self.pixels[source_row_start..source_row_start + self.width];
                            let target_row_start = (y + row_offset) * width;
                            let target_row =
                                &mut scaled[target_row_start..target_row_start + width];
                            copy_three_to_two(source_row, target_row, width / 2, false);
                        }
                    }
                    scaled.into_boxed_slice()
                }));
            return;
        }
        if blend_mode == BlendMode::Normal
            && opacity == 1.0
            && tint.is_none()
            && self.alpha_spans_indexed
            && fullscreen_three_to_two
        {
            for y in 0..frame.height {
                let source_y = y / 2 * 3 + y % 2;
                let row_start = self.alpha_row_offsets[source_y];
                let row_end = self.alpha_row_offsets[source_y + 1];
                let destination_row_start = y * frame.width;
                for span in &self.alpha_spans[row_start..row_end] {
                    let destination_x_start = (span.start * 2 + 2) / 3;
                    let destination_x_end = (span.end * 2 + 2) / 3;
                    for x in destination_x_start..destination_x_end {
                        let source_x = x / 2 * 3 + x % 2;
                        let color = self.pixels[source_y * self.width + source_x];
                        let destination = &mut frame.pixels[destination_row_start + x];
                        if span.opaque {
                            *destination = color;
                        } else {
                            *destination = blend(
                                *destination,
                                red(color),
                                green(color),
                                blue(color),
                                (color >> 24) as f32 / 255.0,
                            );
                        }
                    }
                }
            }
            return;
        }
        if blend_mode == BlendMode::Normal
            && self.alpha_spans_indexed
            && dw * 1.5 == sw as f32
            && dh * 1.5 == sh as f32
        {
            // Scaled sprite sheets commonly contain long transparent gaps.
            // Map only their indexed source spans into the destination, while
            // retaining the same nearest-neighbour samples as the full scan.
            let source_x = ((x0 - dx) * 1.5).max(0.0);
            let source_y = ((y0 - dy) * 1.5).max(0.0);
            let source_x_base = source_x as usize;
            let source_y_base = source_y as usize;
            let source_x_odd_adjust = source_x - source_x_base as f32 >= 0.5;
            let source_y_odd_adjust = source_y - source_y_base as f32 >= 0.5;
            let first_sample_at_least = |target: usize| {
                let source_delta = target.saturating_sub(source_x_base);
                let pair_start = source_delta / 3 * 2;
                let remainder = source_delta % 3;
                let extra = if source_x_odd_adjust {
                    usize::from(remainder != 0)
                } else {
                    remainder
                };
                pair_start.saturating_add(extra).min(x_count)
            };
            let last_x = x_count - 1;
            let last_source_x_offset = last_x / 2 * 3
                + if last_x % 2 == 1 {
                    1 + usize::from(source_x_odd_adjust)
                } else {
                    0
                };
            let visible_source_x_start = sx + source_x_base.min(sw - 1);
            let visible_source_x_end = sx
                + source_x_base
                    .saturating_add(last_source_x_offset)
                    .min(sw - 1)
                + 1;

            for row in 0..y_count {
                let pair = row / 2;
                let source_y_offset =
                    pair * 3 + row % 2 + usize::from(row % 2 == 1 && source_y_odd_adjust);
                let source_row = sy + (source_y_base + source_y_offset).min(sh - 1);
                let span_start = self.alpha_row_offsets[source_row];
                let span_end = self.alpha_row_offsets[source_row + 1];
                let row_spans = &self.alpha_spans[span_start..span_end];
                let first_span =
                    row_spans.partition_point(|span| span.end <= visible_source_x_start);
                let destination_row = (y_start + row) * frame.width + x_start;
                for span in &row_spans[first_span..] {
                    if span.start >= visible_source_x_end {
                        break;
                    }
                    let source_start = span.start.saturating_sub(sx);
                    let source_end = span.end.saturating_sub(sx).min(sw);
                    if source_start >= source_end {
                        continue;
                    }
                    let destination_start = first_sample_at_least(source_start);
                    let destination_end = if source_end == sw {
                        x_count
                    } else {
                        first_sample_at_least(source_end)
                    };
                    if destination_start >= destination_end {
                        continue;
                    }
                    let mut x = destination_start;
                    while x < destination_end {
                        let pair = x / 2;
                        let source_x_offset = source_x_base
                            + pair * 3
                            + usize::from(x % 2 == 1) * (1 + usize::from(source_x_odd_adjust));
                        let source_column = sx + source_x_offset.min(sw - 1);
                        let color = self.pixels[source_row * self.width + source_column];
                        let alpha = color >> 24;
                        let color = tint.map_or(color, |tint| {
                            (alpha << 24)
                                | (red(color) * red(tint) / 255) << 16
                                | (green(color) * green(tint) / 255) << 8
                                | (blue(color) * blue(tint) / 255)
                        });
                        let destination = &mut frame.pixels[destination_row + x];
                        *destination = if alpha == 0xFF && opacity == 1.0 {
                            color
                        } else {
                            blend_colors_with_mode(
                                *destination,
                                red(color),
                                green(color),
                                blue(color),
                                (alpha as f32 / 255.0) * opacity,
                                BlendMode::Normal,
                            )
                        };
                        x += 1;
                    }
                }
            }
            return;
        }
        if self.opaque
            && opacity == 1.0
            && blend_mode == BlendMode::Normal
            && dw * 1.5 == sw as f32
            && dh * 1.5 == sh as f32
        {
            // Keep the exact nearest-neighbour sample pattern for opaque
            // 3:2-scaled images, including fractional scrolling offsets.
            let source_x = ((x0 - dx) * 1.5).max(0.0);
            let source_y = ((y0 - dy) * 1.5).max(0.0);
            let source_x_base = source_x as usize;
            let source_y_base = source_y as usize;
            let source_x_odd_adjust = source_x - source_x_base as f32 >= 0.5;
            let source_y_odd_adjust = source_y - source_y_base as f32 >= 0.5;
            let apply_tint = |color: u32, tint: u32| {
                (color & 0xFF00_0000)
                    | (red(color) * red(tint) / 255) << 16
                    | (green(color) * green(tint) / 255) << 8
                    | (blue(color) * blue(tint) / 255)
            };
            for row in 0..y_count {
                let source_y_offset =
                    row / 2 * 3 + row % 2 + usize::from(row % 2 == 1 && source_y_odd_adjust);
                let source_row = (sy + (source_y_base + source_y_offset).min(sh - 1)) * self.width;
                let destination_row = (y_start + row) * frame.width + x_start;
                let pair_count = x_count / 2;
                if let Some(tint) = tint {
                    for pair in 0..pair_count {
                        let source_pair = source_x_base + pair * 3;
                        let first_x = sx + source_pair.min(sw - 1);
                        let second_x = sx
                            + (source_pair + if source_x_odd_adjust { 2 } else { 1 }).min(sw - 1);
                        let destination_pair = destination_row + pair * 2;
                        frame.pixels[destination_pair] =
                            apply_tint(self.pixels[source_row + first_x], tint);
                        frame.pixels[destination_pair + 1] =
                            apply_tint(self.pixels[source_row + second_x], tint);
                    }
                    if x_count % 2 == 1 {
                        let source_x = sx + (source_x_base + pair_count * 3).min(sw - 1);
                        frame.pixels[destination_row + pair_count * 2] =
                            apply_tint(self.pixels[source_row + source_x], tint);
                    }
                } else {
                    // SIMD consumes complete triplets, including the unused
                    // third pixel. Keep a partial triplet on the scalar tail.
                    let safe_pairs = pair_count.min(sw.saturating_sub(source_x_base) / 3);
                    let vectorized_pairs = if safe_pairs >= 4 {
                        let source_start = source_row + sx + source_x_base;
                        copy_three_to_two(
                            &self.pixels[source_start..],
                            &mut frame.pixels[destination_row..destination_row + safe_pairs * 2],
                            safe_pairs,
                            source_x_odd_adjust,
                        );
                        safe_pairs
                    } else {
                        0
                    };
                    for pair in vectorized_pairs..pair_count {
                        let source_pair = source_x_base + pair * 3;
                        let first_x = sx + source_pair.min(sw - 1);
                        let second_x = sx
                            + (source_pair + if source_x_odd_adjust { 2 } else { 1 }).min(sw - 1);
                        let destination_pair = destination_row + pair * 2;
                        frame.pixels[destination_pair] = self.pixels[source_row + first_x];
                        frame.pixels[destination_pair + 1] = self.pixels[source_row + second_x];
                    }
                    if x_count % 2 == 1 {
                        let source_x = sx + (source_x_base + pair_count * 3).min(sw - 1);
                        frame.pixels[destination_row + pair_count * 2] =
                            self.pixels[source_row + source_x];
                    }
                }
            }
            return;
        }
        if dw * 1.5 == sw as f32 && dh * 1.5 == sh as f32 {
            // Highly fragmented masks exceed the bounded alpha-span index.
            // Keep their fallback allocation-free, but use the exact 3:2
            // nearest-neighbour sequence instead of float stepping per pixel.
            let source_x = ((x0 - dx) * 1.5).max(0.0);
            let source_y = ((y0 - dy) * 1.5).max(0.0);
            let source_x_base = source_x as usize;
            let source_y_base = source_y as usize;
            let source_x_odd_adjust = source_x - source_x_base as f32 >= 0.5;
            let source_y_odd_adjust = source_y - source_y_base as f32 >= 0.5;
            let draw_sample = |source_index: usize, destination: &mut u32| {
                let source = self.pixels[source_index];
                let alpha = source >> 24;
                if alpha == 0 {
                    return;
                }
                let color = tint.map_or(source, |tint| {
                    (alpha << 24)
                        | (red(source) * red(tint) / 255) << 16
                        | (green(source) * green(tint) / 255) << 8
                        | (blue(source) * blue(tint) / 255)
                });
                *destination = if alpha == 0xFF && opacity == 1.0 && blend_mode == BlendMode::Normal
                {
                    color
                } else {
                    blend_colors_with_mode(
                        *destination,
                        red(color),
                        green(color),
                        blue(color),
                        (alpha as f32 / 255.0) * opacity,
                        blend_mode,
                    )
                };
            };
            let pair_count = x_count / 2;
            for row in 0..y_count {
                let source_y_offset =
                    row / 2 * 3 + row % 2 + usize::from(row % 2 == 1 && source_y_odd_adjust);
                let source_row =
                    (sy + source_y_base.saturating_add(source_y_offset).min(sh - 1)) * self.width;
                let destination_row = (y_start + row) * frame.width + x_start;
                for pair in 0..pair_count {
                    let source_pair = source_x_base.saturating_add(pair * 3);
                    let first_x = source_pair.min(sw - 1);
                    let second_x = source_pair
                        .saturating_add(1 + usize::from(source_x_odd_adjust))
                        .min(sw - 1);
                    draw_sample(
                        source_row + sx + first_x,
                        &mut frame.pixels[destination_row + pair * 2],
                    );
                    draw_sample(
                        source_row + sx + second_x,
                        &mut frame.pixels[destination_row + pair * 2 + 1],
                    );
                }
                if x_count % 2 == 1 {
                    let source_x = source_x_base.saturating_add(pair_count * 3).min(sw - 1);
                    draw_sample(
                        source_row + sx + source_x,
                        &mut frame.pixels[destination_row + pair_count * 2],
                    );
                }
            }
            return;
        }
        if blend_mode == BlendMode::Normal && self.alpha_spans_indexed && !opaque && x_count <= 2048 {
            // Preserve the accumulated float samples exactly, then reuse them
            // across rows. Indexed sprites skip transparent gaps at any scale,
            // including the result clouds' 0.65 scale. Wider views retain the
            // existing scan; the bounded stack buffer avoids hot-path allocation.
            let mut columns = [0usize; 2048];
            let columns = &mut columns[..x_count];
            let mut source_x = ((x0 - dx) * xr).max(0.0);
            for column in columns.iter_mut() {
                *column = sx + (source_x as usize).min(sw - 1);
                source_x += xr;
            }
            let mut source_y = ((y0 - dy) * yr).max(0.0);
            for row in 0..y_count {
                let source_row = sy + (source_y as usize).min(sh - 1);
                let spans = &self.alpha_spans[self.alpha_row_offsets[source_row]
                    ..self.alpha_row_offsets[source_row + 1]];
                let destination_row = (y_start + row) * frame.width + x_start;
                for span in spans {
                    let start = columns.partition_point(|&column| column < span.start);
                    let end = columns.partition_point(|&column| column < span.end);
                    for x in start..end {
                        let color = self.pixels[source_row * self.width + columns[x]];
                        let alpha = color >> 24;
                        let color = tint.map_or(color, |tint| {
                            (alpha << 24) | (red(color) * red(tint) / 255) << 16
                                | (green(color) * green(tint) / 255) << 8
                                | (blue(color) * blue(tint) / 255)
                        });
                        let destination = &mut frame.pixels[destination_row + x];
                        *destination = if alpha == 0xFF && opacity == 1.0 {
                            color
                        } else {
                            blend_colors_with_mode(*destination, red(color), green(color), blue(color),
                                alpha as f32 / 255.0 * opacity, BlendMode::Normal)
                        };
                    }
                }
                source_y += yr;
            }
            return;
        }
        if opaque {
            // Opaque textures can skip alpha inspection and blending at every
            // scale. Keep the same float nearest-neighbour sample sequence as
            // the general compositor, but write each sampled pixel directly.
            let mut source_y = ((y0 - dy) * yr).max(0.0);
            for row in 0..y_count {
                let source_row = (sy + (source_y as usize).min(sh - 1)) * self.width + sx;
                let destination_row = (y_start + row) * frame.width + x_start;
                let mut source_x = ((x0 - dx) * xr).max(0.0);
                for destination in &mut frame.pixels[destination_row..destination_row + x_count] {
                    let source_column = (source_x as usize).min(sw - 1);
                    *destination = self.pixels[source_row + source_column];
                    source_x += xr;
                }
                source_y += yr;
            }
            return;
        }
        if binary_alpha {
            // Carry source coordinates forward instead of recomputing the
            // same subtraction/multiply for every pixel of the animated
            // SimpleStyle background.
            let mut source_y = ((y0 - dy) * yr).max(0.0);
            for y_offset in 0..y_count {
                let y = y_start + y_offset;
                let sy_i = sy + (source_y as usize).min(sh - 1);
                let mut source_x = ((x0 - dx) * xr).max(0.0);
                for x_offset in 0..x_count {
                    let x = x_start + x_offset;
                    let sx_i = sx + (source_x as usize).min(sw - 1);
                    let color = self.pixels[sy_i * self.width + sx_i];
                    if opaque || color >> 24 == 0xFF {
                        frame.pixels[y * frame.width + x] = color;
                    }
                    source_x += xr;
                }
                source_y += yr;
            }
            return;
        }
        let mut source_y = ((y0 - dy) * yr).max(0.0);
        for y_offset in 0..y_count {
            let y = y_start + y_offset;
            let sy_i = sy + (source_y as usize).min(sh - 1);
            let mut source_x = ((x0 - dx) * xr).max(0.0);
            for x_offset in 0..x_count {
                let x = x_start + x_offset;
                let sx_i = sx + (source_x as usize).min(sw - 1);
                let color = self.pixels[sy_i * self.width + sx_i];
                let a = (color >> 24) & 0xFF;
                if a == 0 {
                    source_x += xr;
                    continue;
                }
                let color = tint.map_or(color, |tint| {
                    let r = red(color) * red(tint) / 255;
                    let g = green(color) * green(tint) / 255;
                    let b = blue(color) * blue(tint) / 255;
                    (a << 24) | (r << 16) | (g << 8) | b
                });
                let alpha = (a as f32 / 255.0) * opacity;
                let index = y * frame.width + x;
                frame.pixels[index] = if a == 0xFF && opacity == 1.0 && blend_mode == BlendMode::Normal {
                    color
                } else {
                    blend_colors_with_mode(
                        frame.pixels[index],
                        red(color),
                        green(color),
                        blue(color),
                        alpha,
                        blend_mode,
                    )
                };
                source_x += xr;
            }
            source_y += yr;
        }
    }
}

fn red(c: u32) -> u32 {
    (c >> 16) & 0xFF
}

fn green(c: u32) -> u32 {
    (c >> 8) & 0xFF
}

fn blue(c: u32) -> u32 {
    c & 0xFF
}

pub fn blend_colors(dst: u32, r: u32, g: u32, b: u32, alpha: f32) -> u32 {
    blend_colors_with_mode(dst, r, g, b, alpha, BlendMode::Normal)
}

fn blend(dst: u32, r: u32, g: u32, b: u32, alpha: f32) -> u32 {
    if alpha <= 0.0 {
        return dst;
    }
    if dst >> 24 != 255 {
        // Retained foreground layers start transparent. Forcing alpha=255
        // here turns antialiased text/effect edges into opaque black halos.
        let alpha = alpha.clamp(0.0, 1.0);
        let retained = (dst >> 24) as f32 / 255.0 * (1.0 - alpha);
        let out_alpha = alpha + retained;
        if out_alpha <= 0.0 {
            return 0;
        }
        let channel = |old: u32, new: u32| {
            ((old as f32 * retained + new as f32 * alpha) / out_alpha)
                .round()
                .clamp(0.0, 255.0) as u32
        };
        return ((out_alpha * 255.0).round() as u32) << 24
            | channel(red(dst), r) << 16
            | channel(green(dst), g) << 8
            | channel(blue(dst), b);
    }
    let dr = (red(dst) as f32 * (1.0 - alpha) + r as f32 * alpha) as u32;
    let dg = (green(dst) as f32 * (1.0 - alpha) + g as f32 * alpha) as u32;
    let db = (blue(dst) as f32 * (1.0 - alpha) + b as f32 * alpha) as u32;
    0xFF00_0000 | (dr.min(255) << 16) | (dg.min(255) << 8) | db.min(255)
}

/// Android's locked RGBA_8888 Bitmap storage uses premultiplied channels.
/// CPU Frame and Java setPixels input stay straight-alpha ARGB.
#[inline]
pub fn premultiply_argb(pixel: u32) -> u32 {
    let alpha = pixel >> 24;
    if alpha == 255 {
        return pixel;
    }
    if alpha == 0 {
        return 0;
    }
    let channel = |value: u32| (value * alpha + 127) / 255;
    alpha << 24 | channel(red(pixel)) << 16 | channel(green(pixel)) << 8 | channel(blue(pixel))
}

pub fn blend_colors_with_mode(
    dst: u32,
    r: u32,
    g: u32,
    b: u32,
    alpha: f32,
    mode: BlendMode,
) -> u32 {
    if mode == BlendMode::Normal {
        return blend(dst, r, g, b, alpha);
    }
    let alpha = alpha.clamp(0.0, 1.0);
    let blend_channel = |destination: u32, source: u32| -> u32 {
        let destination = destination as f32;
        let source = source as f32;
        let value = match mode {
            BlendMode::Normal => destination * (1.0 - alpha) + source * alpha,
            BlendMode::Add => destination + source * alpha,
            BlendMode::Multi => {
                destination * (1.0 - alpha) + (destination * source / 255.0) * alpha
            }
            BlendMode::Sub => destination - source * alpha,
            BlendMode::Screen => {
                let screen = 255.0 - (255.0 - destination) * (255.0 - source) / 255.0;
                destination * (1.0 - alpha) + screen * alpha
            }
        };
        value.clamp(0.0, 255.0).round() as u32
    };
    0xFF00_0000
        | (blend_channel(red(dst), r) << 16)
        | (blend_channel(green(dst), g) << 8)
        | blend_channel(blue(dst), b)
}

/// Note snapshot the scene draws (plain data so any engine snapshot can feed it).
#[derive(Clone, Copy, Debug)]
pub struct NoteDraw {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub don: bool,
}

/// One OpenTaiko FlyingNotes animation currently in flight.
#[derive(Clone, Copy, Debug)]
pub struct FlyingNoteDraw {
    pub elapsed_ms: f32,
    pub column: usize,
}

/// One OpenTaiko CActImplChipEffects animation after a flying note arrives.
#[derive(Clone, Copy, Debug)]
pub struct HitEffectDraw {
    pub elapsed_ms: f32,
    pub column: usize,
}

/// CActImplFireworks at the judgement point, separate from soul arrival FX.
#[derive(Clone, Copy, Debug)]
pub struct HitImpactDraw {
    pub face_frame: Option<usize>,
    pub small_frame: Option<usize>,
    pub big_frame: Option<usize>,
    pub good: bool,
    pub big: bool,
    pub position_offset: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JudgePopupDraw {
    pub row: usize,
    pub elapsed_ms: f32,
}

/// One gameplay frame's drawable state.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct RunnerDraw {pub x:f32,pub elapsed_ms:f32,pub miss:bool,pub seed:u32}

#[derive(Clone)]
pub struct SceneState {
    /// Independent training background clock; notes continue to use audio time.
    pub training_background_ms: Option<f64>,
    pub runners: Vec<RunnerDraw>,
    /// (previous route, target route, audio-clock age in milliseconds).
    pub branch: Option<(i32, i32, f32)>,
    pub judge_popups: Vec<JudgePopupDraw>,
    /// Authored-coordinate JPOS displacement, shared by all queued popups.
    pub judge_position_offset: (f32,f32),
    pub notes: Vec<NoteDraw>,
    pub flying_notes: Vec<FlyingNoteDraw>,
    pub hit_effects: Vec<HitEffectDraw>,
    pub hit_impacts: Vec<HitImpactDraw>,
    /// Bar-line x positions at the current clock time.
    pub bars: Vec<f32>,
    /// Audio-clock pixels/second for each matching bar position.
    pub bar_velocities: Vec<f32>,
    pub branch_bars: Vec<bool>,
    pub don_flash: bool,
    pub kat_flash: bool,
    /// OpenTaiko Mtaiko pad brightness in Don-left, Don-right, Ka-left,
    /// Ka-right order. Each pad decays independently after an input.
    /// Input order: Don-left, Don-right, Ka-left, Ka-right. The skin renderer
    /// reorders these four independent counters to OpenTaiko's draw order.
    pub taiko_pad_brightness: [u8; 4],
    /// LaneFlash draw order: red, blue, then the successful-hit yellow layer.
    pub lane_flash_opacity: [u8; 3],
    /// GOGO time active (lane background swap).
    pub gogo: bool,
    pub gogo_effect: Option<GogoEffectDraw>,
    /// Current combo count (0 hides the counter).
    pub combo: u32,
    /// CStage Chara_MissCount, independent of score counters and rolls.
    pub character_misses: u32,
    pub combo_animation: ComboAnimationFrame,
    pub combo_balloon: Option<(i64,f32)>,
    /// Current score shown by the gameplay skin.
    pub score: u64,
    /// CActImplScore bounce counter age (13ms steps); absent before any add.
    pub score_pulse_elapsed_ms: Option<f32>,
    /// Ages of independently triggered CActImplScoreRank counters.
    pub score_rank_elapsed_ms: [Option<f32>; 7],
    /// Most recent score increment and its audio-clock age.
    pub score_add: u64,
    pub score_add_elapsed_ms: f32,
    /// Soul gauge percentage in OpenTaiko's 0..100 space.
    pub gauge: f32,
    /// OpenTaiko chip/soul effect age measured on the audio clock.
    pub hit_effect_elapsed_ms: f32,
    /// Notes.png column used by the hit effect (the same lane column as the
    /// flying note which reached the soul gauge).
    pub hit_effect_column: usize,
    /// Live judgement totals used by OpenTaiko's gameplay judge meter.
    pub perfect: i64,
    pub good: i64,
    pub bad: i64,
    pub mine: i64,
    pub roll_hits: i64,
    pub firework_flights: Vec<FlyingNoteDraw>,
    pub roll_hud: Option<RollHudDraw>,
    pub balloon_actor: Option<BalloonActorDraw>,
    pub kusudama: Option<KusudamaDraw>,
}

/// Frozen CAct演奏Combo共通 counters, shared by CPU and sprite rendering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComboAnimationFrame {
    pub bounce_tick: u8,
    pub effect_tick: u8,
}

impl Default for ComboAnimationFrame {
    fn default() -> Self {
        Self { bounce_tick: 12, effect_tick: 0 }
    }
}

/// Advance the source's 12 ms bounce and 16 ms/36-step sparkle on song time.
/// Sampling is read-only; extra display callbacks cannot change either phase.
pub struct ComboAnimation {
    epoch_ms: f64,
    boundary_ms: f64,
    bounce_tick: u8,
}

impl ComboAnimation {
    pub fn new(epoch_ms: f64) -> Self {
        Self { epoch_ms, boundary_ms: epoch_ms, bounce_tick: 0 }
    }

    fn bounce_steps(&self, time_ms: f64) -> f64 {
        ((time_ms - self.boundary_ms).max(0.0) / 12.0).floor()
    }

    pub fn note_hit(&mut self, time_ms: f64) {
        let steps = self.bounce_steps(time_ms);
        // Setting CurrentValue in the original does not reset the timer's
        // fractional phase. A hit while running restarts at 1, otherwise 0.
        self.bounce_tick = if self.bounce_tick as f64 + steps < 12.0 { 1 } else { 0 };
        self.boundary_ms += steps * 12.0;
    }

    pub fn frame(&self, time_ms: f64) -> ComboAnimationFrame {
        ComboAnimationFrame {
            bounce_tick: (self.bounce_tick as f64 + self.bounce_steps(time_ms)).min(12.0) as u8,
            effect_tick: (((time_ms - self.epoch_ms).max(0.0) / 16.0).floor() % 36.0) as u8,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RollHudDraw {
    pub kind: tja_core::NoteType,
    pub hits: i64,
    pub total: i32,
    pub frame_elapsed_ms: f32,
    pub hit_elapsed_ms: f32,
    /// JPOS displacement in the authored skin coordinate space.
    pub position_offset: (f32, f32),
}

/// One audio-clocked GOGO cue, shared by CPU and sprite renderers. The splash
/// outlives its range; the looping fire phase belongs to stage activation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GogoEffectDraw {
    pub elapsed_ms: f64,
    pub animation_ms: f64,
    /// JPOS displacement in authored skin coordinates.
    pub position_offset: (f32, f32),
}
#[derive(Clone, Copy, Debug)]
pub struct BalloonActorDraw {
    pub kind: tja_core::NoteType,
    pub phase: usize,
    pub elapsed_ms: f32,
    /// Time since the note head; Kusudama's 0..1000 entry counter ticks at 0.4ms.
    pub entry_elapsed_ms: f32,
    pub position_offset: (f32, f32),
}

/// The note head and its result survive missed display frames; renderers own
/// the Lua VM and never run script/image work in the judgement/audio callback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KusudamaDraw {
    pub note_id: u32,
    pub start_time_ms: f64,
    pub now_ms: f64,
    pub outcome: Option<(bool, f64)>,
}

/// Stable gameplay draw order shared by the CPU renderer and future GPU
/// backends.  Keeping this as data makes visual-regression audits able to
/// compare layer order without duplicating the renderer's comments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameplayLayer {
    Background,
    Lane,
    Bars,
    Notes,
    Combo,
    Judge,
    Drum,
}

pub const GAMEPLAY_DRAW_ORDER: [GameplayLayer; 7] = [
    GameplayLayer::Background,
    GameplayLayer::Lane,
    GameplayLayer::Judge,
    GameplayLayer::Bars,
    GameplayLayer::Notes,
    GameplayLayer::Combo,
    GameplayLayer::Drum,
];

impl SceneState {
    pub fn empty() -> SceneState {
        SceneState {
            training_background_ms: None,
            branch: None,
            runners: Vec::new(),
            judge_popups: Vec::new(),
            judge_position_offset: (0.0,0.0),
            notes: Vec::new(),
            flying_notes: Vec::new(),
            hit_effects: Vec::new(),
            hit_impacts: Vec::new(),
            bars: Vec::new(),
            bar_velocities: Vec::new(),
            branch_bars: Vec::new(),
            don_flash: false,
            kat_flash: false,
            taiko_pad_brightness: [0; 4],
            lane_flash_opacity: [0; 3],
            gogo: false,
            gogo_effect: None,
            combo: 0,
            character_misses: 0,
            combo_animation: ComboAnimationFrame::default(),
            combo_balloon:None,
            score: 0,
            score_rank_elapsed_ms: [None; 7],
            score_add: 0,
            score_pulse_elapsed_ms: None,
            score_add_elapsed_ms: 0.0,
            gauge: 0.0,
            hit_effect_elapsed_ms: -1.0,
            hit_effect_column: 1,
            perfect: 0,
            good: 0,
            bad: 0,
            mine: 0,
            roll_hits: 0,
            firework_flights: Vec::with_capacity(32),
            roll_hud: None,
            balloon_actor: None,
            kusudama: None,
        }
    }

    /// Clear only the per-frame contents while retaining the backing storage.
    /// The gameplay renderer calls this from its hot path; keeping capacity
    /// here avoids a fresh allocation on every frame.
    pub fn clear(&mut self) {
        self.runners.clear();
        self.judge_popups.clear();
        self.judge_position_offset = (0.0,0.0);
        self.notes.clear();
        self.flying_notes.clear();
        self.hit_effects.clear();
        self.hit_impacts.clear();
        self.bars.clear();
        self.bar_velocities.clear();
        self.branch_bars.clear();
        self.don_flash = false;
        self.kat_flash = false;
        self.taiko_pad_brightness = [0; 4];
        self.lane_flash_opacity = [0; 3];
        self.gogo = false;
        self.gogo_effect = None;
        self.combo = 0;
        self.combo_animation = ComboAnimationFrame::default();
        self.combo_balloon=None;
        self.score = 0;
        self.score_rank_elapsed_ms = [None; 7];
        self.score_add = 0;
        self.score_pulse_elapsed_ms = None;
        self.score_add_elapsed_ms = 0.0;
        self.gauge = 0.0;
        self.hit_effect_elapsed_ms = -1.0;
        self.hit_effect_column = 1;
        self.perfect = 0;
        self.good = 0;
        self.bad = 0;
        self.mine = 0;
        self.roll_hits = 0;
        self.firework_flights.clear();
        self.roll_hud = None;
        self.balloon_actor = None;
        self.kusudama = None;
    }

    /// CAct演奏Combo共通: a miss or mine overrides the good/all-perfect guide.
    pub fn combo_guide_index(&self) -> usize {
        if self.bad > 0 || self.mine > 0 {
            0
        } else if self.good > 0 {
            1
        } else {
            2
        }
    }
}

/// Draw one gameplay frame per OpenTaiko's draw order:
/// background → lane → bar lines → notes → judge frame → drum → hit flash.
pub fn draw_gameplay(frame: &mut Frame, layout: &GameplayLayout, state: &SceneState) {
    let lane_height = layout.note_radius * 2.0 + 24.0;
    for layer in GAMEPLAY_DRAW_ORDER {
        match layer {
            GameplayLayer::Background => frame.fill(layout.background_color),
            GameplayLayer::Lane => frame.fill_rect(
                0.0,
                layout.lane_y - lane_height / 2.0,
                layout.resolution_x,
                lane_height,
                layout.lane_color,
            ),
            GameplayLayer::Bars => {
                for x in &state.bars {
                    frame.fill_rect(
                        *x,
                        layout.lane_y - lane_height / 2.0,
                        3.0,
                        lane_height,
                        layout.bar_color,
                    );
                }
            }
            GameplayLayer::Notes => {
                for note in &state.notes {
                    let color = if note.don {
                        layout.note_color_don
                    } else {
                        layout.note_color_kat
                    };
                    frame.fill_circle(note.x, note.y, note.radius, color);
                }
            }
            GameplayLayer::Combo => {
                // Temporary font drawing until Combo textures land: dark
                // outline offsets keep it readable over the lane.
                let combo = layout.displayed_combo(state.combo);
                if combo > 0 {
                    let (cx, cy, cs) = (layout.combo_x, layout.combo_y, 4.0);
                    for (ox, oy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)] {
                        draw_decimal(frame, combo, cx + ox, cy + oy, cs, 0xFF000000);
                    }
                    draw_decimal(frame, combo, cx, cy, cs, 0xFFFFFFFF);
                }
            }
            GameplayLayer::Judge => {
                draw_judge_frame(frame, layout);
            }
            GameplayLayer::Drum => {
                // Daijiro-style lower drum (config-placed mobile overlay).
                let flash = state.don_flash || state.kat_flash;
                let flash_grow = if flash { 14.0 } else { 0.0 };
                frame.fill_circle(
                    layout.drum_cx,
                    layout.drum_cy,
                    layout.drum_radius + flash_grow / 2.0,
                    layout.drum_rim_color,
                );
                let face_color = if flash {
                    blend(layout.drum_face_color, 0xFF, 0xD0, 0x60, 0.45)
                } else {
                    layout.drum_face_color
                };
                frame.fill_circle(
                    layout.drum_cx,
                    layout.drum_cy,
                    layout.drum_radius - 14.0 + flash_grow,
                    face_color,
                );
            }
        }
    }
}

/// OpenTaiko's persistent double-ring judge frame. The bundled SimpleStyle
/// skin does not ship a Judge_Frame texture, so keep the same geometry as its
/// 720p reference asset in the shared renderer instead of dropping the target
/// marker entirely.
pub fn draw_judge_frame(frame: &mut Frame, layout: &GameplayLayout) {
    let outer = (layout.note_radius - 8.0).max(1.0);
    let outer_hole = (outer - 8.0).max(1.0);
    let inner = (layout.note_radius - 33.0).max(1.0);
    let inner_hole = (inner - 7.0).max(1.0);
    frame.fill_circle(
        layout.judge_frame_x,
        layout.judge_frame_y,
        outer,
        0xFF727272,
    );
    frame.fill_circle(
        layout.judge_frame_x,
        layout.judge_frame_y,
        outer_hole,
        layout.lane_color,
    );
    frame.fill_circle(
        layout.judge_frame_x,
        layout.judge_frame_y,
        inner,
        0xFF9A9A9A,
    );
    frame.fill_circle(
        layout.judge_frame_x,
        layout.judge_frame_y,
        inner_hole,
        layout.lane_color,
    );
}

/// x of a chip at `chip_time` judged at `now`, per OpenTaiko normal scroll
/// (one beat = px_per_beat at scroll 1).
pub fn note_x(
    layout: &GameplayLayout,
    chip_time_ms: f64,
    now_ms: f64,
    bpm: f64,
    scroll: f32,
) -> f32 {
    let beats = (chip_time_ms - now_ms) * bpm / 60000.0;
    layout.judge_x + (beats as f32) * layout.px_per_beat * scroll
}

/// OpenTaiko's bar-line position uses the bar's captured scroll cursor rather
/// than assuming that every bar is normal time-based scroll. This matters for
/// `#HBSCROLL`, `#BMSCROLL`, and charts that change BPM/scroll between bars.
pub fn bar_x(
    layout: &GameplayLayout,
    course: &TjaCourse,
    bar: &TjaBar,
    now_ms: f64,
    current_branch: i32,
) -> f32 {
    let branch = if (0..=2).contains(&bar.branch) {
        bar.branch
    } else {
        current_branch
    };
    let n4 = match bar.scroll_mode {
        ScrollMode::Bm | ScrollMode::Hb => {
            (bar.scroll_position - course.musical_position_at(now_ms, branch)) / 16.0
        }
        ScrollMode::Normal => (bar.time_ms - now_ms) * bar.bpm / 240_000.0,
    };
    let scroll = if matches!(bar.scroll_mode, ScrollMode::Bm) {
        1.0
    } else {
        bar.scroll as f64
    };
    let distance = (n4 * scroll * 4.0 * layout.px_per_beat as f64) as f32;
    layout.judge_x + distance.trunc()
}

/// OpenTaiko's `NotesManager.GetNoteX/GetNoteY` plus the eight `#DIRECTION`
/// transforms used by `CStage演奏ドラム画面`.  Keeping this calculation in the
/// renderer makes the Rust scene consume the parser's BM/HB musical clock and
/// the note-local scroll metadata instead of silently falling back to normal
/// time-based movement. The returned point is the top-left of the note cell,
/// matching OpenTaiko's `DrawNoteTexture(..., center=false)` path.
pub fn note_position(
    layout: &GameplayLayout,
    course: &TjaCourse,
    note: &TjaNote,
    now_ms: f64,
    branch: i32,
) -> (f32, f32) {
    let scroll = note.scroll as f64;
    let time_delta = note.time_ms - now_ms;
    let mut horizontal_n4 = match note.scroll_mode {
        ScrollMode::Bm | ScrollMode::Hb => {
            (note.scroll_position - course.musical_position_at(now_ms, branch)) / 16.0
        }
        ScrollMode::Normal => time_delta * note.bpm / 240_000.0,
    };
    if matches!(note.scroll_mode, ScrollMode::Bm) {
        horizontal_n4 *= 1.0;
    } else {
        horizontal_n4 *= scroll;
    }

    // OpenTaiko/TJAP3's #SUDDEN keeps a hittable chip at its move offset until
    // it is allowed to travel. This is only the horizontal component; vertical
    // movement continues from the real note time.
    if note.sudden && note.sudden_move_ms.is_finite() && now_ms < note.time_ms - note.sudden_move_ms
    {
        let move_ms = note.sudden_move_ms.max(0.0);
        horizontal_n4 = move_ms * note.bpm / 240_000.0
            * if matches!(note.scroll_mode, ScrollMode::Bm) {
                1.0
            } else {
                scroll
            };
    }

    let vertical_n4 = if matches!(note.scroll_mode, ScrollMode::Bm) {
        0.0
    } else {
        // OpenTaiko CTja passes SCROLL_Y as the independent GetNoteY speed;
        // the horizontal SCROLL multiplier is not applied to the Y axis.
        time_delta * note.bpm / 240_000.0 * note.scroll_y as f64
    };
    // OpenTaiko's `Game_Notes_Interval` is expressed per 16th-note unit
    // (`getN4Beats`), while the Rust layout stores the quarter-note distance.
    // Convert both axes to the same quarter-note pixel distance.
    let mut dx = (horizontal_n4 * 4.0 * layout.px_per_beat as f64) as f32;
    let mut dy = (vertical_n4 * 4.0 * layout.px_per_beat as f64) as f32;
    match note.scroll_direction {
        1 => (dx, dy) = (0.0, -dx),
        2 => (dx, dy) = (0.0, dx),
        3 => (dx, dy) = (dx, -dx),
        4 => (dx, dy) = (dx, dx),
        5 => (dx, dy) = (-dx, 0.0),
        6 => (dx, dy) = (-dx, -dx),
        7 => (dx, dy) = (-dx, dx),
        _ => {}
    }
    // CTja.UpdateScrolledChipPosition casts each chip's relative pixel
    // distance to int before adding the skin's integer scroll-field origin.
    (layout.judge_x + dx.trunc(), layout.note_y + dy.trunc())
}

/// OpenTaiko's chip displacement over one second, including SCROLL_Y and
/// DIRECTION. Roll culling uses the head BPM for the shared music-clock delta
/// and the head/tail chip's own scroll state, matching HideObscuringRoll.
pub fn note_motion_per_second(
    layout: &GameplayLayout,
    bpm: f64,
    reference_bpm: f64,
    scroll: f32,
    scroll_y: f32,
    mode: ScrollMode,
    direction: i32,
) -> (f32, f32) {
    let horizontal_scale = if mode == ScrollMode::Bm {
        1.0
    } else {
        scroll as f64
    };
    let musical_delta = -4.0 * reference_bpm / 60.0;
    let horizontal_n4 = match mode {
        ScrollMode::Normal => -1000.0 * bpm / 240_000.0 * horizontal_scale,
        ScrollMode::Bm | ScrollMode::Hb => musical_delta * horizontal_scale / 16.0,
    };
    let vertical_n4 = match mode {
        ScrollMode::Bm => 0.0,
        ScrollMode::Normal => -1000.0 * bpm / 240_000.0 * scroll_y as f64,
        ScrollMode::Hb => musical_delta * scroll_y as f64 / 16.0,
    };
    let mut dx = (horizontal_n4 * 4.0 * layout.px_per_beat as f64) as f32;
    let mut dy = (vertical_n4 * 4.0 * layout.px_per_beat as f64) as f32;
    match direction {
        1 => (dx, dy) = (0.0, -dx),
        2 => (dx, dy) = (0.0, dx),
        3 => (dx, dy) = (dx, -dx),
        4 => (dx, dy) = (dx, dx),
        5 => (dx, dy) = (-dx, 0.0),
        6 => (dx, dy) = (-dx, -dx),
        7 => (dx, dy) = (-dx, dx),
        _ => {}
    }
    (dx.trunc(), dy.trunc())
}

/// OpenTaiko CStage演奏ドラム画面.HideObscuringRoll. Judging rolls and
/// fully visible rolls are kept; an off-tip roll crossing the judge point is
/// hidden only when its current translation cannot move the body away.
#[allow(clippy::too_many_arguments)]
pub fn show_roll_body(
    head: (f32, f32),
    tail: (f32, f32),
    head_motion: (f32, f32),
    tail_motion: (f32, f32),
    now_ms: f64,
    start_ms: f64,
    end_ms: f64,
    resolution: (f32, f32),
    note_size: (f32, f32),
    judge_origin: (f32, f32),
) -> bool {
    if (start_ms..=end_ms).contains(&now_ms) {
        return true;
    }
    let (min_x, max_x) = (head.0.min(tail.0), head.0.max(tail.0));
    let (min_y, max_y) = (head.1.min(tail.1), head.1.max(tail.1));
    if !(min_x < resolution.0
        && max_x > -note_size.0
        && min_y < resolution.1
        && max_y > -note_size.1)
    {
        return true;
    }
    let in_screen = |point: (f32, f32)| {
        point.0 > -note_size.0
            && point.0 < resolution.0
            && point.1 > -note_size.1
            && point.1 < resolution.1
    };
    if in_screen(head) && in_screen(tail) {
        return true;
    }
    let (dx, dy) = (tail.0 - head.0, tail.1 - head.1);
    let length = dx.hypot(dy);
    if length <= f32::EPSILON {
        return false;
    }
    let unit = (dx / length, dy / length);
    let from_head = (judge_origin.0 - head.0, judge_origin.1 - head.1);
    let projection = from_head.0 * unit.0 + from_head.1 * unit.1;
    let position = projection.clamp(0.0, length) / length;
    let movement = (
        head_motion.0 + (tail_motion.0 - head_motion.0) * position,
        head_motion.1 + (tail_motion.1 - head_motion.1) * position,
    );
    let normal = (dy / length, -dx / length);
    let movement_away = if position > 0.0 && position < 1.0 {
        (movement.0 * normal.0 + movement.1 * normal.1).abs()
    } else {
        movement.0.hypot(movement.1)
    };
    movement_away >= (note_size.0.max(note_size.1) + 1.0) / 2.0
}

#[cfg(test)]
mod tests {
    #[test]
    fn fully_opaque_sprites_preserve_each_blend_mode_at_generic_and_three_to_two_scales() {
        use super::{blend_colors_with_mode, BlendMode, Frame, Texture};
        let destination=0xFF204060;
        let source=0xFF507090;
        for mode in [BlendMode::Normal,BlendMode::Add,BlendMode::Multi,BlendMode::Sub,BlendMode::Screen] {
            let expected=blend_colors_with_mode(destination,0x50,0x70,0x90,1.0,mode);
            for size in [2.0,3.0,4.0,6.0] {
                let texture=Texture::solid(3,3,source);
                let mut pixels=vec![destination;8*8];
                texture.blit_with_opacity_tint_blend(&mut Frame::new(&mut pixels,8,8),0,0,3,3,
                    1.0,1.0,size,size,1.0,None,mode);
                assert_eq!(pixels[2*8+2],expected,"{mode:?} at size {size}");
                assert_eq!(pixels[0],destination);
            }
        }
    }

    #[test]
    fn mirrored_sprite_rotates_after_its_local_horizontal_flip() {
        let texture = Texture::from_argb(2, 2, vec![0xFFFF0000, 0xFF00FF00, 0xFF0000FF, 0xFFFFFFFF]);
        let mut pixels = vec![0; 8 * 8];
        texture.blit_rotated_with_opacity_and_tint_flip(
            &mut Frame::new(&mut pixels, 8, 8), 0, 0, 2, 2,
            4.0, 4.0, 2.0, 2.0, 90.0, 1.0, None, true,
        );
        assert_eq!([pixels[3 * 8 + 3], pixels[3 * 8 + 4], pixels[4 * 8 + 3], pixels[4 * 8 + 4]],
            [0xFFFFFFFF, 0xFF00FF00, 0xFF0000FF, 0xFFFF0000]);
    }

    #[test]
    fn mirrored_sprites_preserve_all_blend_modes_with_and_without_rotation() {
        let texture=Texture::from_argb(2,2,vec![0xFF806040,0x80705030,0xFF406080,0x80903070]);
        let flipped=Texture::from_argb(2,2,vec![0x80705030,0xFF806040,0x80903070,0xFF406080]);
        for mode in [BlendMode::Normal,BlendMode::Add,BlendMode::Multi,BlendMode::Sub,BlendMode::Screen] {
            for angle in [0.0,90.0,37.0] {
                let mut actual=vec![0xFF204060;16*16];
                let mut expected=actual.clone();
                texture.blit_rotated_with_opacity_tint_blend_flip(&mut Frame::new(&mut actual,16,16),
                    0,0,2,2,8.0,8.0,4.0,6.0,angle,0.5,Some(0xFFE0C0A0),mode,true);
                flipped.blit_rotated_with_opacity_tint_blend(&mut Frame::new(&mut expected,16,16),
                    0,0,2,2,8.0,8.0,4.0,6.0,angle,0.5,Some(0xFFE0C0A0),mode);
                assert_eq!(actual,expected,"{mode:?}, angle {angle}");
            }
        }
    }

    #[test]
    fn png_padding_and_partial_source_rectangles_never_escape_storage() {
        let texture = Texture::solid(8, 4, 0xFFFF0000);
        for scale in [0.5, 1.0, 1.5] {
            let mut pixels = vec![0; 32 * 16];
            let mut frame = Frame::new(&mut pixels, 32, 16);
            texture.blit(&mut frame, 8, 0, 1, 4, 0.0, 0.0, scale, 4.0 * scale);
            assert!(frame.pixels.iter().all(|pixel| *pixel == 0));
            texture.blit(
                &mut frame,
                usize::MAX,
                usize::MAX,
                usize::MAX,
                usize::MAX,
                0.0,
                0.0,
                4.0,
                4.0,
            );
            texture.blit(&mut frame, 6, 0, 4, 4, 0.0, 0.0, 4.0 * scale, 4.0 * scale);
            assert_eq!(frame.pixels[0], 0xFFFF0000);
            assert_eq!(frame.pixels[(2.0 * scale).ceil() as usize], 0);
        }
    }
    use super::*;

    #[test]
    fn three_to_two_copy_preserves_even_and_fractional_samples() {
        for odd_adjust in [false, true] {
            for pairs in [0, 1, 3, 4, 5, 8, 9] {
                let source: Vec<u32> = (0..pairs * 3)
                    .map(|index| 0xFF00_0000 | index as u32)
                    .collect();
                let mut destination = vec![0; pairs * 2];
                copy_three_to_two(&source, &mut destination, pairs, odd_adjust);
                let expected: Vec<_> = (0..pairs)
                    .flat_map(|pair| {
                        [
                            source[pair * 3],
                            source[pair * 3 + 1 + usize::from(odd_adjust)],
                        ]
                    })
                    .collect();
                assert_eq!(destination, expected, "pairs={pairs}, odd={odd_adjust}");
            }
        }
    }

    #[test]
    fn scaled_opaque_blit_matches_generic_reference_when_clipped() {
        let width = 19;
        let height = 15;
        let texture = Texture::from_argb(
            width,
            height,
            (0..width * height)
                .map(|index| 0xFF00_0000 | (index as u32 * 0x0003_0507 & 0x00FF_FFFF))
                .collect(),
        );
        assert!(texture.opaque);

        for (dx, dy, dw, dh) in [
            (-1.25, 2.25, 11.3, 9.7),
            (2.75, -1.5, 10.1, 8.4),
            (8.125, 7.75, 12.25, 9.5),
        ] {
            let initial: Vec<u32> = (0..23 * 17)
                .map(|index| 0xFF10_2030 | (index as u32 * 0x0001_0307 & 0x000F_0F0F))
                .collect();
            let mut optimized = initial.clone();
            let mut reference = initial;
            {
                let mut frame = Frame::new(&mut optimized, 23, 17);
                texture.blit(&mut frame, 2, 1, 15, 12, dx, dy, dw, dh);
            }
            {
                let mut frame = Frame::new(&mut reference, 23, 17);
                reference_scaled_blit(
                    &mut frame, &texture, 2, 1, 15, 12, dx, dy, dw, dh, 1.0, None,
                );
            }
            assert_eq!(optimized, reference, "clipped opaque blit at ({dx}, {dy})");
        }
    }

    #[test]
    fn retained_layers_preserve_alpha_without_black_edges() {
        let red_half = blend_colors(0, 255, 0, 0, 0.5);
        assert_eq!(red_half, 0x80FF0000);
        let stacked = blend_colors(red_half, 0, 255, 0, 0.5);
        assert!((stacked >> 24) >= 191 && (stacked >> 24) <= 192);
        assert_eq!(premultiply_argb(0x80332211), 0x801A1109);
        assert_eq!(premultiply_argb(0xAA0000FF), 0xAA0000AA);
        assert_eq!(premultiply_argb(0x0000FFFF), 0);
        assert_eq!(premultiply_argb(0xFF123456), 0xFF123456);
        assert_eq!(
            blend_colors(0xFF0000FF, 255, 0, 0, 0.5),
            0xFF7F007F,
            "opaque composition retains its existing pixel contract"
        );
    }

    #[test]
    fn identity_white_tint_matches_untinted_copy_spans_and_rotated_blits() {
        let texture = Texture::from_argb(
            3,
            2,
            vec![
                0xFF123456, 0x80765432, 0, 0xFFFFFFFF, 0xFF334455, 0x20445566,
            ],
        );
        assert_eq!(non_identity_tint(Some(0xFFFFFFFF)), None);
        assert_eq!(non_identity_tint(Some(0x00FFFFFF)), None);
        assert_eq!(non_identity_tint(Some(0xFF808080)), Some(0xFF808080));
        for white in [0xFFFFFFFF, 0x00FFFFFF] {
            for opacity in [0.5, 1.0] {
                for scale in [1.0, 1.5] {
                    let mut plain = [0xFF102030; 80];
                    let mut tinted = plain;
                    texture.blit_with_opacity(
                        &mut Frame::new(&mut plain, 10, 8),
                        0,
                        0,
                        3,
                        2,
                        0.0,
                        0.0,
                        3.0 * scale,
                        2.0 * scale,
                        opacity,
                    );
                    texture.blit_tinted_with_opacity(
                        &mut Frame::new(&mut tinted, 10, 8),
                        0,
                        0,
                        3,
                        2,
                        0.0,
                        0.0,
                        3.0 * scale,
                        2.0 * scale,
                        opacity,
                        white,
                    );
                    assert_eq!(plain, tinted);
                }
                for angle in [0.0, 27.0] {
                    for flip in [false, true] {
                        let mut plain = [0xFF102030; 80];
                        let mut tinted = plain;
                        texture.blit_rotated_with_opacity_and_tint_flip(
                            &mut Frame::new(&mut plain, 10, 8),
                            0,
                            0,
                            3,
                            2,
                            5.0,
                            4.0,
                            3.0,
                            2.0,
                            angle,
                            opacity,
                            None,
                            flip,
                        );
                        texture.blit_rotated_with_opacity_and_tint_flip(
                            &mut Frame::new(&mut tinted, 10, 8),
                            0,
                            0,
                            3,
                            2,
                            5.0,
                            4.0,
                            3.0,
                            2.0,
                            angle,
                            opacity,
                            Some(white),
                            flip,
                        );
                        assert_eq!(plain, tinted);
                    }
                }
            }
        }
    }

    #[test]
    fn scoped_actor_opacity_composites_each_overlapping_texture_and_restores_state() {
        let red_texture = Texture::solid(1, 1, 0xFFFF0000);
        let green_texture = Texture::solid(1, 1, 0xFF00FF00);
        let mut pixels = [0xFF0000FF; 2];
        let mut frame = Frame::new(&mut pixels, 2, 1);
        frame.with_opacity(0.5, |frame| {
            red_texture.blit(frame, 0, 0, 1, 1, 0.0, 0.0, 1.0, 1.0);
            green_texture.blit(frame, 0, 0, 1, 1, 0.0, 0.0, 1.0, 1.0);
            frame.with_opacity(0.5, |frame| {
                red_texture.blit(frame, 0, 0, 1, 1, 1.0, 0.0, 1.0, 1.0);
            });
            assert_eq!(frame.draw_opacity(), 0.5);
        });
        assert_eq!(frame.draw_opacity(), 1.0);
        let red_over_blue = blend_colors(0xFF0000FF, 255, 0, 0, 0.5);
        assert_eq!(pixels[0], blend_colors(red_over_blue, 0, 255, 0, 0.5));
        assert_eq!(pixels[1], blend_colors(0xFF0000FF, 255, 0, 0, 0.25));
    }

    #[test]
    fn scoped_opacity_matches_explicit_rotated_and_axis_aligned_sprite_opacity() {
        let texture = Texture::from_argb(2, 2, vec![0x80FF0000, 0xFF00FF00, 0xFFFFFFFF, 0]);
        for angle in [0.0, 27.0] {
            for flip_x in [false, true] {
                let mut scoped = [0xFF102030; 64];
                let mut explicit = scoped;
                Frame::new(&mut scoped, 8, 8).with_opacity(0.5, |frame| {
                    texture.blit_rotated_with_opacity_and_tint_flip(
                        frame, 0, 0, 2, 2, 4.0, 4.0, 4.0, 4.0, angle, 0.8, None, flip_x,
                    );
                });
                texture.blit_rotated_with_opacity_and_tint_flip(
                    &mut Frame::new(&mut explicit, 8, 8),
                    0,
                    0,
                    2,
                    2,
                    4.0,
                    4.0,
                    4.0,
                    4.0,
                    angle,
                    0.4,
                    None,
                    flip_x,
                );
                assert_eq!(scoped, explicit, "angle={angle}, flip={flip_x}");
            }
        }
    }
    use tja_core::NoteType;

    #[allow(clippy::too_many_arguments)]
    fn reference_unit_scale_blit(
        frame: &mut Frame,
        texture: &Texture,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
    ) {
        let x0 = dx.max(0.0);
        let y0 = dy.max(0.0);
        let x1 = (dx + sw as f32).min(frame.width as f32);
        let y1 = (dy + sh as f32).min(frame.height as f32);
        let x_start = x0 as usize;
        let y_start = y0 as usize;
        let x_count = (x1 - x0).ceil() as usize;
        let y_count = (y1 - y0).ceil() as usize;
        let source_x_start = sx + ((x0 - dx).max(0.0) as usize);
        let source_y_start = sy + ((y0 - dy).max(0.0) as usize);
        for row in 0..y_count {
            let source_start = (source_y_start + row) * texture.width + source_x_start;
            let target_start = (y_start + row) * frame.width + x_start;
            for column in 0..x_count {
                let color = texture.pixels[source_start + column];
                let alpha = color >> 24;
                if alpha == 0 {
                    continue;
                }
                let destination = &mut frame.pixels[target_start + column];
                if alpha == 0xFF {
                    *destination = color;
                } else {
                    *destination = blend(
                        *destination,
                        red(color),
                        green(color),
                        blue(color),
                        alpha as f32 / 255.0,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn reference_scaled_blit(
        frame: &mut Frame,
        texture: &Texture,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
        tint: Option<u32>,
    ) {
        let xr = sw as f32 / dw;
        let yr = sh as f32 / dh;
        let opacity = opacity.clamp(0.0, 1.0) * frame.draw_opacity();
        let tint = non_identity_tint(tint);
        let x0 = dx.max(0.0);
        let y0 = dy.max(0.0);
        let x1 = (dx + dw).min(frame.width as f32);
        let y1 = (dy + dh).min(frame.height as f32);
        let x_start = x0 as usize;
        let y_start = y0 as usize;
        let x_count = (x1 - x0).ceil() as usize;
        let y_count = (y1 - y0).ceil() as usize;
        let mut source_y = ((y0 - dy) * yr).max(0.0);
        for row in 0..y_count {
            let sy_i = sy + (source_y as usize).min(sh - 1);
            let mut source_x = ((x0 - dx) * xr).max(0.0);
            for column in 0..x_count {
                let sx_i = sx + (source_x as usize).min(sw - 1);
                let color = texture.pixels[sy_i * texture.width + sx_i];
                let alpha = color >> 24;
                if alpha != 0 {
                    let color = tint.map_or(color, |tint| {
                        (alpha << 24)
                            | (red(color) * red(tint) / 255) << 16
                            | (green(color) * green(tint) / 255) << 8
                            | (blue(color) * blue(tint) / 255)
                    });
                    let destination =
                        &mut frame.pixels[(y_start + row) * frame.width + x_start + column];
                    *destination = if alpha == 0xFF && opacity == 1.0 {
                        color
                    } else {
                        blend_colors_with_mode(
                            *destination,
                            red(color),
                            green(color),
                            blue(color),
                            (alpha as f32 / 255.0) * opacity,
                            BlendMode::Normal,
                        )
                    };
                }
                source_x += xr;
            }
            source_y += yr;
        }
    }

    #[test]
    fn arbitrary_scale_indexed_spans_preserve_accumulated_samples() {
        let source: Vec<u32> = (0..256 * 12).map(|index| {
            let x = index % 256;
            let alpha = if (32..70).contains(&x) { 255 }
                else if (155..178).contains(&x) { 127 } else { 0 };
            (alpha << 24) | ((index as u32 * 0x010307) & 0x00FFFFFF)
        }).collect();
        let texture = Texture::from_argb(256, 12, source);
        assert!(texture.alpha_spans_indexed);
        for (scale_x, scale_y) in [(0.65, 0.65), (0.43, 1.3), (1.7, 3.5), (0.1, 0.37)] {
            for (dx, dy) in [(-13.75, -1.25), (7.3, 2.7), (200.25, 46.5)] {
                for opacity in [0.37, 1.0] {
                    for tint in [None, Some(0xFF80C060)] {
                        let mut actual = vec![0xFF193357; 211 * 51];
                        let mut expected = actual.clone();
                        texture.blit_with_opacity_tint_blend(&mut Frame::new(&mut actual, 211, 51),
                            8, 2, 244, 9, dx, dy, 244.0 * scale_x, 9.0 * scale_y,
                            opacity, tint, BlendMode::Normal);
                        reference_scaled_blit(&mut Frame::new(&mut expected, 211, 51), &texture,
                            8, 2, 244, 9, dx, dy, 244.0 * scale_x, 9.0 * scale_y, opacity, tint);
                        assert_eq!(actual, expected, "scale={scale_x},{scale_y} position={dx},{dy} opacity={opacity} tint={tint:?}");
                    }
                }
            }
        }
    }

    fn reference_fill_rect(frame: &mut Frame, x: f32, y: f32, w: f32, h: f32, color: u32) {
        let x0 = (x - frame.origin_x).max(0.0) as i32;
        let y0 = (y - frame.origin_y).max(0.0) as i32;
        let x1 = ((x + w - frame.origin_x).min(frame.width as f32)) as i32;
        let y1 = ((y + h - frame.origin_y).min(frame.height as f32)) as i32;
        for yy in y0..y1 {
            for xx in x0..x1 {
                frame.set(xx, yy, color);
            }
        }
    }

    fn reference_fill_circle(frame: &mut Frame, cx: f32, cy: f32, radius: f32, color: u32) {
        if radius <= 0.0 {
            return;
        }
        let cx = cx - frame.origin_x;
        let cy = cy - frame.origin_y;
        let y0 = (cy - radius).floor().max(0.0) as i32;
        let y1 = ((cy + radius).ceil() as i32).min(frame.height as i32 - 1);
        let alpha = ((color >> 24) & 0xFF) as f32 / 255.0;
        let (nr, ng, nb) = (red(color), green(color), blue(color));
        for yy in y0..=y1 {
            let dy = yy as f32 - cy;
            let half_width = (radius * radius - dy * dy).sqrt();
            if !half_width.is_finite() || half_width < 0.0 {
                continue;
            }
            let x0 = (cx - half_width).ceil().max(0.0) as i32;
            let x1 = ((cx + half_width).floor() as i32).min(frame.width as i32 - 1);
            for xx in x0..=x1 {
                let idx = yy as usize * frame.width + xx as usize;
                frame.pixels[idx] = blend(frame.pixels[idx], nr, ng, nb, alpha);
            }
        }
    }

    #[test]
    fn notes_approach_the_judge_line_over_time() {
        let layout = GameplayLayout::default();
        let x_future = note_x(&layout, 1000.0, 500.0, 120.0, 1.0);
        let x_now = note_x(&layout, 1000.0, 1000.0, 120.0, 1.0);
        assert!(x_future > layout.judge_x);
        assert_eq!(x_now, layout.judge_x);
        // 500ms at 120bpm = exactly one beat
        assert!((x_future - layout.judge_x - layout.px_per_beat).abs() < 1e-3);
    }

    #[test]
    fn normal_bar_position_matches_note_timing() {
        let layout = GameplayLayout::default();
        let course = TjaCourse::default();
        let bar = TjaBar {
            time_ms: 1000.0,
            bpm: 120.0,
            ..TjaBar::at(1000.0, true)
        };
        assert!(
            (bar_x(&layout, &course, &bar, 500.0, 0) - note_x(&layout, 1000.0, 500.0, 120.0, 1.0))
                .abs()
                < 1e-3
        );
    }

    #[test]
    fn note_and_bar_distances_use_opentaiko_integer_chip_positions() {
        let layout = GameplayLayout::default();
        let course = TjaCourse::default();
        let mut note = TjaNote::at(1234.567, NoteType::Don);
        note.bpm = 123.0;
        note.scroll = 1.17;
        note.scroll_y = 0.35;
        let (x, y) = note_position(&layout, &course, &note, 321.987, -1);
        assert_eq!((x - layout.judge_x).fract(), 0.0);
        assert_eq!((y - layout.note_y).fract(), 0.0);

        let bar = TjaBar {
            time_ms: 1234.567,
            bpm: 123.0,
            scroll: 1.17,
            ..TjaBar::at(1234.567, true)
        };
        assert_eq!(
            (bar_x(&layout, &course, &bar, 321.987, -1) - layout.judge_x).fract(),
            0.0
        );
    }

    #[test]
    fn complex_scroll_y_is_independent_of_horizontal_scroll() {
        let layout = GameplayLayout::default();
        let course = TjaCourse::default();
        let mut note = TjaNote::at(1000.0, NoteType::Don);
        note.bpm = 120.0;
        note.scroll = 2.0;
        note.scroll_y = 3.0;
        let (x, y) = note_position(&layout, &course, &note, 0.0, -1);
        assert_eq!(x - layout.judge_x, 1440.0);
        assert_eq!(y - layout.note_y, 2160.0);
    }

    #[test]
    fn note_motion_per_second_matches_opentaiko_scroll_modes() {
        let layout = GameplayLayout::default();
        assert_eq!(
            note_motion_per_second(&layout, 120.0, 120.0, 2.0, 3.0, ScrollMode::Normal, 0),
            (-1440.0, -2160.0)
        );
        assert_eq!(
            note_motion_per_second(&layout, 120.0, 120.0, 2.0, 3.0, ScrollMode::Bm, 0),
            (-720.0, 0.0)
        );
        assert_eq!(
            note_motion_per_second(&layout, 120.0, 120.0, 2.0, 3.0, ScrollMode::Hb, 0),
            (-1440.0, -2160.0)
        );
    }

    #[test]
    fn screen_obscuring_rolls_follow_opentaiko_hide_rule() {
        let args = (
            (-200.0, 286.0),
            (2200.0, 286.0),
            1500.0,
            2000.0,
            (1920.0, 1080.0),
            (195.0, 195.0),
            (523.0, 286.0),
        );
        assert!(!show_roll_body(
            args.0,
            args.1,
            (-300.0, 0.0),
            (-300.0, 0.0),
            args.2,
            args.3,
            3000.0,
            args.4,
            args.5,
            args.6,
        ));
        assert!(show_roll_body(
            args.0,
            args.1,
            (0.0, -300.0),
            (0.0, -300.0),
            args.2,
            args.3,
            3000.0,
            args.4,
            args.5,
            args.6,
        ));
        assert!(show_roll_body(
            args.0,
            args.1,
            (-300.0, 0.0),
            (-300.0, 0.0),
            2500.0,
            args.3,
            3000.0,
            args.4,
            args.5,
            args.6,
        ));
        assert!(show_roll_body(
            (200.0, 286.0),
            (1700.0, 286.0),
            (-300.0, 0.0),
            (-300.0, 0.0),
            args.2,
            args.3,
            3000.0,
            args.4,
            args.5,
            args.6,
        ));
    }

    #[test]
    fn circle_rasterizer_stays_inside_bounds() {
        let mut px = vec![0xFF00_0000_u32; 100 * 100];
        {
            let mut frame = Frame::new(&mut px, 100, 100);
            frame.fill_circle(50.0, 50.0, 30.0, 0xFFFF0000);
            frame.fill_circle(-10.0, 50.0, 30.0, 0xFF00FF00); // clipped
        }
        let reds = px.iter().filter(|&&p| p == 0xFFFF0000).count();
        assert!(reds > 1000 && reds < 100 * 100);
        // clipped circle drew nothing off-screen (no panic is the real check)
    }

    #[test]
    fn optimized_primitives_preserve_reference_pixels() {
        let initial = 0xFF12_3456;
        let mut optimized = vec![initial; 31 * 23];
        let mut reference = optimized.clone();
        {
            let mut frame = Frame::new_viewport(&mut optimized, 31, 23, 10.0, 20.0);
            frame.fill_rect(-5.0, 17.0, 12.0, 8.0, 0xFFEEDDCC);
            frame.fill_rect(13.25, 21.5, 8.75, 4.5, 0xFF102030);
            frame.fill_circle(19.0, 27.0, 6.5, 0xFFCC3311);
            frame.fill_circle(8.0, 21.0, 7.0, 0x8011AAEE);
        }
        {
            let mut frame = Frame::new_viewport(&mut reference, 31, 23, 10.0, 20.0);
            reference_fill_rect(&mut frame, -5.0, 17.0, 12.0, 8.0, 0xFFEEDDCC);
            reference_fill_rect(&mut frame, 13.25, 21.5, 8.75, 4.5, 0xFF102030);
            reference_fill_circle(&mut frame, 19.0, 27.0, 6.5, 0xFFCC3311);
            reference_fill_circle(&mut frame, 8.0, 21.0, 7.0, 0x8011AAEE);
        }
        assert_eq!(optimized, reference);
    }

    #[test]
    fn texture_opacity_composites_source_alpha() {
        let mut px = vec![0xFF00_00FFu32];
        let texture = Texture::solid(1, 1, 0x80FF_0000);
        {
            let mut frame = Frame::new(&mut px, 1, 1);
            texture.blit_with_opacity(&mut frame, 0, 0, 1, 1, 0.0, 0.0, 1.0, 1.0, 1.0);
        }
        let red = (px[0] >> 16) & 0xFF;
        let blue = px[0] & 0xFF;
        assert!((127..=128).contains(&red));
        assert!((126..=128).contains(&blue));
    }

    #[test]
    fn unit_scale_blit_keeps_nearest_clipping() {
        let texture = Texture::solid(3, 2, 0xFFFF_0000);
        let mut px = vec![0xFF00_00FFu32; 5 * 4];
        {
            let mut frame = Frame::new(&mut px, 5, 4);
            texture.blit(&mut frame, 0, 0, 3, 2, 1.25, 1.5, 3.0, 2.0);
        }
        for y in 0..4 {
            for x in 0..5 {
                let expected = if (1..4).contains(&x) && (1..3).contains(&y) {
                    0xFFFF_0000
                } else {
                    0xFF00_00FF
                };
                assert_eq!(px[y * 5 + x], expected, "pixel ({x},{y})");
            }
        }
    }

    #[test]
    fn opaque_fullscreen_three_to_two_blit_keeps_nearest_samples() {
        let texture = Texture::from_argb(6, 6, (0..36).map(|pixel| 0xFF00_0000 | pixel).collect());
        let mut pixels = vec![0; 4 * 4];
        {
            let mut frame = Frame::new(&mut pixels, 4, 4);
            texture.blit(&mut frame, 0, 0, 6, 6, 0.0, 0.0, 4.0, 4.0);
        }

        let samples = [0, 1, 3, 4];
        let expected = samples
            .iter()
            .flat_map(|&y| samples.iter().map(move |&x| 0xFF00_0000 | (y * 6 + x)))
            .collect::<Vec<_>>();
        assert_eq!(pixels, expected);

        let mut repeated = vec![0xFF12_3456; 4 * 4];
        {
            let mut frame = Frame::new(&mut repeated, 4, 4);
            texture.blit(&mut frame, 0, 0, 6, 6, 0.0, 0.0, 4.0, 4.0);
        }
        assert_eq!(repeated, expected);
    }

    #[test]
    fn tiled_three_to_two_blit_matches_fractional_scroll_reference() {
        let texture = Texture::from_argb(
            48,
            27,
            (0..48 * 27)
                .map(|pixel| 0xFF00_0000 | pixel as u32)
                .collect(),
        );
        assert!(texture.prepare_tiled_three_to_two());
        let width = 32;
        let height = 18;
        let tile_width = texture.width as f32 * 1080.0 / texture.height as f32;
        let gs = height as f32 / 1080.0;
        for scroll in [0.0, 0.25, 0.49, 0.5, 0.99, 1.0, 1.5, 2.9, 3.0, 47.99] {
            let initial = vec![0xFF12_3456; width * height];
            let mut optimized = initial.clone();
            let mut reference = initial;
            let logical_scroll = scroll * tile_width / texture.width as f32;
            let source_scroll = logical_scroll * texture.width as f32 / tile_width;
            let first_tile_x = -logical_scroll;
            let second_tile_x = first_tile_x + tile_width;
            {
                let mut frame = Frame::new(&mut optimized, width, height);
                assert!(texture.blit_tiled_three_to_two(
                    &mut frame,
                    source_scroll,
                    second_tile_x * gs,
                ));
            }
            {
                let mut frame = Frame::new(&mut reference, width, height);
                for x in [first_tile_x, second_tile_x] {
                    texture.blit_tinted_with_opacity(
                        &mut frame,
                        0,
                        0,
                        texture.width,
                        texture.height,
                        x * gs,
                        0.0,
                        tile_width * gs,
                        1080.0 * gs,
                        1.0,
                        0xFFFF_FFFF,
                    );
                }
            }
            if optimized != reference {
                let index = optimized
                    .iter()
                    .zip(&reference)
                    .position(|(optimized, reference)| optimized != reference)
                    .unwrap();
                panic!(
                    "scroll={scroll}, pixel=({}, {}), optimized={:#X}, reference={:#X}",
                    index % width,
                    index / width,
                    optimized[index],
                    reference[index]
                );
            }
        }
    }

    #[test]
    fn indexed_alpha_fullscreen_three_to_two_blit_matches_nearest_samples() {
        let mut source = vec![0; 24 * 24];
        for y in 0..24 {
            source[y * 24] = 0x80FF_0000;
            source[y * 24 + 1] = 0x40CC_0000;
            source[y * 24 + 6] = 0xFF00_FF00;
            source[y * 24 + 7] = 0xFF00_8800;
        }
        let texture = Texture::from_argb(24, 24, source);
        assert!(texture.alpha_spans_indexed);

        let initial = vec![0xFF12_3456; 16 * 16];
        let mut pixels = initial.clone();
        {
            let mut frame = Frame::new(&mut pixels, 16, 16);
            texture.blit(&mut frame, 0, 0, 24, 24, 0.0, 0.0, 16.0, 16.0);
        }

        let mut expected = initial;
        for y in 0..16 {
            let source_y = y / 2 * 3 + y % 2;
            for x in 0..16 {
                let source_x = x / 2 * 3 + x % 2;
                let color = texture.pixels[source_y * texture.width + source_x];
                let alpha = color >> 24;
                if alpha == 0xFF {
                    expected[y * 16 + x] = color;
                } else if alpha != 0 {
                    expected[y * 16 + x] = blend(
                        expected[y * 16 + x],
                        red(color),
                        green(color),
                        blue(color),
                        alpha as f32 / 255.0,
                    );
                }
            }
        }
        assert_eq!(pixels, expected);
    }

    #[test]
    fn scrolling_opaque_three_to_two_blit_matches_general_compositor() {
        let opaque = Texture::from_argb(
            6,
            6,
            (0..36)
                .map(|index| 0xFF00_0000 | ((index as u32 * 0x0003_0507) & 0x00FF_FFFF))
                .collect(),
        );
        let cases = [
            (-0.25, 0.0, 0x00FF_FFFF),
            (-0.35, 0.0, 0x00BD_79A3),
            (-1.75, 0.0, 0xFF33_7AC1),
            (3.75, 0.0, 0x00C0_F060),
        ];

        for (dx, dy, tint) in cases {
            let initial: Vec<u32> = (0..4 * 4)
                .map(|index| 0xFF00_0000 | ((index as u32 * 0x0007_0B0D) & 0x00FF_FFFF))
                .collect();
            let mut optimized = initial.clone();
            let mut reference = initial;
            {
                let mut frame = Frame::new(&mut optimized, 4, 4);
                opaque
                    .blit_tinted_with_opacity(&mut frame, 0, 0, 6, 6, dx, dy, 4.0, 4.0, 1.0, tint);
            }
            {
                let mut frame = Frame::new(&mut reference, 4, 4);
                reference_scaled_blit(
                    &mut frame,
                    &opaque,
                    0,
                    0,
                    6,
                    6,
                    dx,
                    dy,
                    4.0,
                    4.0,
                    1.0,
                    Some(tint),
                );
            }
            assert_eq!(optimized, reference, "scroll at ({dx}, {dy})");
        }
    }

    #[test]
    fn three_to_two_partial_triplets_never_read_past_the_last_source_row() {
        for width in [13,14,31,32,1280] {
            let texture=Texture::solid(width,3,0xFF123456);
            for dx in [0.0,-0.25] {
                let dw=width as f32/1.5;
                let frame_width=dw.ceil() as usize+2;
                let mut actual=vec![0xFFABCDEF;frame_width*3];
                let mut expected=actual.clone();
                texture.blit(&mut Frame::new(&mut actual,frame_width,3),0,0,width,3,dx,0.0,dw,2.0);
                reference_scaled_blit(&mut Frame::new(&mut expected,frame_width,3),&texture,
                    0,0,width,3,dx,0.0,dw,2.0,1.0,None);
                assert_eq!(actual,expected,"width={width}, dx={dx}");
            }
        }
    }

    #[test]
    fn scaled_three_to_two_alpha_spans_match_general_compositor() {
        let mut source = vec![0; 16 * 14];
        for y in 0..14 {
            for x in 3..13 {
                let alpha = if y % 3 == 0 && (8..10).contains(&x) {
                    0x80
                } else {
                    0xFF
                };
                source[y * 16 + x] =
                    (alpha << 24) | ((y as u32 * 16 + x as u32) * 0x0003_0507 & 0x00FF_FFFF);
            }
        }
        let texture = Texture::from_argb(16, 14, source);
        assert!(texture.alpha_spans_indexed);

        let cases = [
            (-1.25, 0.25, 1.0, 0x00FF_FFFF),
            (-0.35, 1.3, 0.6, 0x00BD_79A3),
            (-0.33333334, 0.5, 0.8, 0x00CC_8833),
            (-0.3, 2.75, 0.9, 0xFF33_AA71),
            (-1.5, 1.25, 0.7, 0x0077_BBDD),
            (3.75, -0.45, 1.0, 0xFF33_7AC1),
        ];
        for (dx, dy, opacity, tint) in cases {
            let initial: Vec<u32> = (0..11 * 10)
                .map(|index| 0xFF00_0000 | ((index as u32 * 0x0007_0B0D) & 0x00FF_FFFF))
                .collect();
            let mut optimized = initial.clone();
            let mut reference = initial;
            {
                let mut frame = Frame::new(&mut optimized, 11, 10);
                texture.blit_tinted_with_opacity(
                    &mut frame, 2, 1, 12, 12, dx, dy, 8.0, 8.0, opacity, tint,
                );
            }
            {
                let mut frame = Frame::new(&mut reference, 11, 10);
                reference_scaled_blit(
                    &mut frame,
                    &texture,
                    2,
                    1,
                    12,
                    12,
                    dx,
                    dy,
                    8.0,
                    8.0,
                    opacity,
                    Some(tint),
                );
            }
            assert_eq!(
                optimized, reference,
                "scaled alpha blit at ({dx}, {dy}) with opacity {opacity}"
            );
        }
    }

    #[test]
    fn scaled_three_to_two_fragmented_alpha_matches_general_compositor() {
        let width = 24;
        let height = 24;
        let pixels = (0..width * height)
            .map(|index| {
                let x = index % width;
                let alpha = match x % 3 {
                    0 => 0,
                    1 => 0x80,
                    _ => 0xFF,
                };
                (alpha << 24) | (index as u32 * 0x0003_0507 & 0x00FF_FFFF)
            })
            .collect();
        let texture = Texture::from_argb(width, height, pixels);
        assert!(!texture.alpha_spans_indexed);

        let cases = [
            (-1.25, 0.25, 1.0, 0x00FF_FFFF),
            (-0.35, 1.3, 0.6, 0x00BD_79A3),
            (-0.33333334, 0.5, 0.8, 0x00CC_8833),
            (3.75, -0.45, 1.0, 0xFF33_7AC1),
        ];
        for (dx, dy, opacity, tint) in cases {
            let initial: Vec<u32> = (0..20 * 18)
                .map(|index| 0xFF00_0000 | ((index as u32 * 0x0007_0B0D) & 0x00FF_FFFF))
                .collect();
            let mut optimized = initial.clone();
            let mut reference = initial;
            {
                let mut frame = Frame::new(&mut optimized, 20, 18);
                texture.blit_tinted_with_opacity(
                    &mut frame, 0, 0, width, height, dx, dy, 16.0, 16.0, opacity, tint,
                );
            }
            {
                let mut frame = Frame::new(&mut reference, 20, 18);
                reference_scaled_blit(
                    &mut frame,
                    &texture,
                    0,
                    0,
                    width,
                    height,
                    dx,
                    dy,
                    16.0,
                    16.0,
                    opacity,
                    Some(tint),
                );
            }
            assert_eq!(
                optimized, reference,
                "fragmented scaled alpha blit at ({dx}, {dy}) with opacity {opacity}"
            );
        }
    }

    #[test]
    fn unit_scale_partial_alpha_blit_matches_general_compositor() {
        let texture = Texture::from_argb(
            2,
            2,
            vec![0x80FF_0000, 0x0000_FFFF, 0xFF00_FF00, 0x4000_00FF],
        );
        let initial = vec![0xFF12_3456; 4 * 4];
        let mut optimized = initial.clone();
        let mut reference = initial;
        {
            let mut frame = Frame::new(&mut optimized, 4, 4);
            texture.blit(&mut frame, 0, 0, 2, 2, 0.25, 1.25, 2.0, 2.0);
        }
        {
            let mut frame = Frame::new(&mut reference, 4, 4);
            reference_scaled_blit(
                &mut frame, &texture, 0, 0, 2, 2, 0.25, 1.25, 2.0, 2.0, 1.0, None,
            );
        }
        assert_eq!(optimized, reference);
    }

    #[test]
    fn unit_scale_fades_and_tint_keep_reference_pixels() {
        for mask in 0..3 {
            let texture = Texture::from_argb(
                32,
                16,
                (0..512)
                    .map(|i| {
                        let alpha = match mask {
                            0 => 255,
                            1 => {
                                if i % 2 == 0 {
                                    255
                                } else {
                                    0
                                }
                            }
                            _ => [0, 64, 128, 255][i % 32 / 8],
                        };
                        (alpha << 24) | ((i as u32 * 0x030719) & 0xFFFFFF)
                    })
                    .collect(),
            );
            for opacity in [0.2, 0.5, 0.996, 1.0] {
                for tint in [None, Some(0xFFFFFF), Some(0x39A7DC)] {
                    for (x, y) in [(-2.5, 1.25), (12.25, -3.5)] {
                        let initial: Vec<_> = (0..40 * 24)
                            .map(|i| {
                                ([0, 64, 128, 255][i % 4] << 24)
                                    | ((i as u32 * 0x070311) & 0xFFFFFF)
                            })
                            .collect();
                        let mut actual = initial.clone();
                        let mut expected = initial;
                        texture.blit_with_opacity_tint_blend(
                            &mut Frame::new(&mut actual, 40, 24),
                            0,
                            0,
                            32,
                            16,
                            x,
                            y,
                            32.0,
                            16.0,
                            opacity,
                            tint,
                            BlendMode::Normal,
                        );
                        reference_scaled_blit(
                            &mut Frame::new(&mut expected, 40, 24),
                            &texture,
                            0,
                            0,
                            32,
                            16,
                            x,
                            y,
                            32.0,
                            16.0,
                            opacity,
                            tint,
                        );
                        assert_eq!(
                            actual, expected,
                            "mask={mask} opacity={opacity} tint={tint:?} at {x},{y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn transparent_span_blit_matches_pixel_reference_when_clipped() {
        let width = 13;
        let height = 11;
        let source = (0..width * height)
            .map(|index| {
                let x = index % width;
                let y = index / width;
                let alpha = match x {
                    0..=1 => 0,
                    2..=3 => {
                        if y % 2 == 0 {
                            0x20
                        } else {
                            0x80
                        }
                    }
                    4..=7 => 0xFF,
                    8 => 0,
                    9..=10 => {
                        if y % 2 == 0 {
                            0xFE
                        } else {
                            0x40
                        }
                    }
                    _ => 0xFF,
                };
                ((alpha as u32) << 24)
                    | (((index * 29) as u32 & 0xFF) << 16)
                    | (((index * 17) as u32 & 0xFF) << 8)
                    | ((index * 11) as u32 & 0xFF)
            })
            .collect();
        let texture = Texture::from_argb(width, height, source);
        assert!(texture.alpha_spans_indexed);
        let cases = [
            (-2.5, 1.25, 2, 1, 10, 9),
            (6.25, -3.5, 1, 2, 11, 8),
            (17.5, 12.25, 4, 0, 9, 10),
        ];

        for (dx, dy, sx, sy, sw, sh) in cases {
            let initial: Vec<u32> = (0..23 * 17)
                .map(|index| 0xFF00_0000 | ((index as u32 * 0x010307) & 0x00FF_FFFF))
                .collect();
            let mut optimized = initial.clone();
            let mut reference = initial;
            {
                let mut frame = Frame::new(&mut optimized, 23, 17);
                texture.blit(&mut frame, sx, sy, sw, sh, dx, dy, sw as f32, sh as f32);
            }
            {
                let mut frame = Frame::new(&mut reference, 23, 17);
                reference_unit_scale_blit(&mut frame, &texture, sx, sy, sw, sh, dx, dy);
            }
            assert_eq!(optimized, reference, "clipped blit at ({dx}, {dy})");
        }
    }

    #[test]
    fn fragmented_alpha_mask_uses_bounded_fallback_with_identical_pixels() {
        let width = 32;
        let height = 16;
        let source = (0..width * height)
            .map(|index| {
                let alpha = if index % width % 2 == 0 { 0xFF } else { 0 };
                ((alpha as u32) << 24) | ((index as u32) & 0x00FF_FFFF)
            })
            .collect();
        let texture = Texture::from_argb(width, height, source);
        assert!(texture.binary_alpha);
        assert!(!texture.alpha_spans_indexed);
        assert!(texture.alpha_spans.is_empty());
        assert!(texture.alpha_row_offsets.is_empty());

        let initial: Vec<u32> = (0..31 * 23)
            .map(|index| 0xFF10_2030 | ((index as u32 * 31) & 0x000F_0F0F))
            .collect();
        let mut optimized = initial.clone();
        let mut reference = initial;
        {
            let mut frame = Frame::new(&mut optimized, 31, 23);
            texture.blit(
                &mut frame,
                0,
                0,
                width,
                height,
                -2.25,
                2.5,
                width as f32,
                height as f32,
            );
        }
        {
            let mut frame = Frame::new(&mut reference, 31, 23);
            reference_unit_scale_blit(&mut frame, &texture, 0, 0, width, height, -2.25, 2.5);
        }
        assert_eq!(optimized, reference);
    }

    #[test]
    fn texture_rotation_keeps_sprite_centered() {
        let mut px = vec![0xFF00_0000u32; 7 * 7];
        let texture = Texture::solid(3, 1, 0xFFFF_0000);
        {
            let mut frame = Frame::new(&mut px, 7, 7);
            texture.blit_rotated_with_opacity_and_tint(
                &mut frame, 0, 0, 3, 1, 3.5, 3.5, 3.0, 1.0, 90.0, 1.0, None,
            );
        }
        assert_eq!(px[2 * 7 + 3], 0xFFFF_0000);
        assert_eq!(px[3 * 7 + 3], 0xFFFF_0000);
        assert_eq!(px[4 * 7 + 3], 0xFFFF_0000);
    }

    #[test]
    fn horizontal_flipped_roll_fast_path_matches_rotated_reference_pixels() {
        let texture = Texture::from_argb(
            4,
            3,
            vec![
                0x80FF_0000,
                0x0000_0000,
                0xFF00_FF00,
                0x4000_00FF,
                0xFF00_00FF,
                0x2000_FF00,
                0x0000_0000,
                0xFFFF_FF00,
                0xFF12_3456,
                0x6000_FFFF,
                0xC0FF_00FF,
                0x0000_0000,
            ],
        );
        let initial = vec![0xFF20_3040; 16 * 6];
        let mut fast = initial.clone();
        let mut reference = initial;
        let (center_x, center_y, dw, dh) = (5.3f32, 2.2f32, 15.7f32, 4.2f32);
        {
            let mut frame = Frame::new(&mut fast, 16, 6);
            texture.blit_rotated_with_opacity_and_tint_flip(
                &mut frame, 0, 0, 4, 3, center_x, center_y, dw, dh, 0.0, 1.0, None, true,
            );
        }
        {
            let frame = Frame::new(&mut reference, 16, 6);
            let half_w = dw / 2.0;
            let half_h = dh / 2.0;
            let x_start = (center_x - half_w).floor().max(0.0) as usize;
            let y_start = (center_y - half_h).floor().max(0.0) as usize;
            let x_end = (center_x + half_w).ceil().min(frame.width as f32) as usize;
            let y_end = (center_y + half_h).ceil().min(frame.height as f32) as usize;
            for y in y_start..y_end {
                for x in x_start..x_end {
                    let dx = x as f32 + 0.5 - center_x;
                    let dy = y as f32 + 0.5 - center_y;
                    let u = dx / dw + 0.5;
                    let v = dy / dh + 0.5;
                    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                        continue;
                    }
                    let source_x = (((1.0 - u) * 4.0) as usize).min(3);
                    let source_y = (v * 3.0) as usize;
                    let source = texture.pixels[source_y * texture.width + source_x];
                    let alpha = (source >> 24) & 0xFF;
                    if alpha != 0 {
                        let index = y * frame.width + x;
                        frame.pixels[index] = blend_colors(
                            frame.pixels[index],
                            red(source),
                            green(source),
                            blue(source),
                            alpha as f32 / 255.0,
                        );
                    }
                }
            }
        }
        assert_eq!(fast, reference);
    }

    #[test]
    fn extreme_horizontal_roll_span_is_clamped_before_integer_conversion() {
        let texture = Texture::solid(4, 4, 0xFFFF_8800);
        let mut pixels = vec![0xFF00_0000; 16 * 8];
        let mut frame = Frame::new(&mut pixels, 16, 8);
        texture.blit_rotated_with_opacity_and_tint_flip(
            &mut frame,
            0,
            0,
            4,
            4,
            8.0,
            4.0,
            f32::MAX / 2.0,
            4.0,
            0.0,
            1.0,
            None,
            true,
        );
        assert!(pixels.contains(&0xFFFF_8800));
    }

    #[test]
    fn config_overrides_apply() {
        let layout = GameplayLayout::from_ini(
            "[Gameplay]\njudge_x=640\nnote_y=400\njudge_frame_x=700\nnote_color_don=#00FF00\n[TjaPocket]\ntouch_drum_cx=960\ntouch_drum_cy=1030\ntouch_drum_radius=435\n",
        );
        assert_eq!(layout.judge_x, 640.0);
        assert_eq!(layout.note_y, 400.0);
        assert_eq!(layout.judge_frame_x, 700.0);
        assert_eq!(layout.note_color_don, 0xFF00FF00); // 6-digit gains opaque alpha
        assert_eq!(layout.drum_cx, 960.0);
        assert_eq!(layout.drum_cy, 1030.0);
        assert_eq!(layout.drum_radius, 435.0);
        assert_eq!(layout.px_per_beat, GameplayLayout::default().px_per_beat);
    }

    #[test]
    fn displayed_combo_matches_open_taiko_defaults_range_and_overlay_precedence() {
        let default = GameplayLayout::default();
        assert_eq!(default.min_displayed_combo, 10);
        assert_eq!(default.displayed_combo(9), 0);
        assert_eq!(default.displayed_combo(10), 10);
        assert_eq!(default.displayed_combo(11), 11);
        let original = GameplayLayout::from_ini("[System]\nMinComboDrums=15\n");
        assert_eq!(original.displayed_combo(14), 0);
        assert_eq!(original.displayed_combo(15), 15);
        let override_ = GameplayLayout::from_ini_with_overlay("[System]\nMinComboDrums=15\n",
            Some("[TjaPocket]\nmin_displayed_combo=1\n"));
        assert_eq!(override_.displayed_combo(1), 1);
        assert_eq!(override_.scaled(0.5).min_displayed_combo, 1);
        for value in ["0", "-1", "100000", "abc", "NaN", "10.5"] {
            let layout = GameplayLayout::from_ini(&format!("[TjaPocket]\nmin_displayed_combo={value}\n"));
            assert_eq!(layout.min_displayed_combo, 10, "invalid threshold {value}");
        }
        assert_eq!(GameplayLayout::from_ini("[System]\nMinComboDrums=99999").min_displayed_combo, 99_999);
    }

    #[test]
    fn adlib_visibility_defaults_to_open_taiko_and_accepts_mobile_override() {
        assert!(!GameplayLayout::default().show_adlib);
        let layout = GameplayLayout::from_ini_with_overlay("", Some("[TjaPocket]\nshow_adlib=1"));
        assert!(layout.show_adlib);
    }

    #[test]
    fn big_note_judge_overlay_matches_open_taiko_defaults_and_wait_limits() {
        let default = GameplayLayout::default();
        assert!(!default.judge_big_notes);
        assert_eq!(default.big_note_wait_ms, 50.0);

        let configured = GameplayLayout::from_ini_with_overlay(
            "",
            Some("[TjaPocket]\njudge_big_notes=true\nbig_note_wait_ms=75"),
        );
        assert!(configured.judge_big_notes);
        assert_eq!(configured.big_note_wait_ms, 75.0);

        let clamped =
            GameplayLayout::from_ini_with_overlay("", Some("[TjaPocket]\nbig_note_wait_ms=250"));
        assert_eq!(clamped.big_note_wait_ms, 100.0);
        let minimum =
            GameplayLayout::from_ini_with_overlay("", Some("[TjaPocket]\nbig_note_wait_ms=0"));
        assert_eq!(minimum.big_note_wait_ms, 1.0);
    }

    #[test]
    fn bm_scroll_uses_musical_clock_and_direction() {
        let chart = tja_core::parse_with(
            "BPM:120\nCOURSE:Oni\n#START\n#BMSCROLL\n1,\n#DIRECTION 5\n1,\n#END\n",
            tja_core::ParseOptions::new("scroll.tja"),
        )
        .expect("chart");
        let course = &chart.courses[0];
        let normal = course.notes[0].clone();
        let right = course.notes[1].clone();
        let layout = GameplayLayout::default();
        let (normal_x, _) = note_position(&layout, course, &normal, -100.0, -1);
        let (right_x, _) = note_position(&layout, course, &right, -100.0, -1);
        assert!(normal_x > layout.judge_x);
        assert!(right_x < layout.judge_x);
    }

    #[test]
    fn combo_clock_uses_twelve_ms_bounce_and_independent_looping_sparkles() {
        let mut clock = ComboAnimation::new(0.0);
        clock.note_hit(300.5);
        assert_eq!(clock.frame(311.99).bounce_tick, 0);
        assert_eq!(clock.frame(312.0).bounce_tick, 1);
        clock.note_hit(319.5);
        assert_eq!(clock.frame(319.5).bounce_tick, 1, "running hit restarts at 1");
        assert_eq!(clock.frame(324.0).bounce_tick, 2, "12 ms phase is retained");
        assert_eq!(clock.frame(444.0).bounce_tick, 12);
        clock.note_hit(500.0);
        assert_eq!(clock.frame(500.0).bounce_tick, 0, "settled hit restarts at 0");
        assert_eq!(clock.frame(504.0).bounce_tick, 1);
        assert_eq!(clock.frame(560.0).effect_tick, 35);
        assert_eq!(clock.frame(576.0).effect_tick, 0);
        assert_eq!(clock.frame(592.0).effect_tick, 1);
    }

    #[test]
    fn combo_clock_sampling_is_independent_of_display_frequency() {
        for fps in [30.0, 60.0, 90.0, 120.0, 144.0] {
            let mut clock = ComboAnimation::new(-1000.0);
            let mut expected = ComboAnimation::new(-1000.0);
            let hits = [100.5, 131.5, 149.0, 370.0, 388.0, 900.0];
            let mut next_hit = 0;
            for frame in 0..=(fps as usize) {
                let now = frame as f64 * 1000.0 / fps;
                while next_hit < hits.len() && hits[next_hit] <= now {
                    clock.note_hit(hits[next_hit]);
                    expected.note_hit(hits[next_hit]);
                    next_hit += 1;
                }
                assert_eq!(clock.frame(now), expected.frame(now));
                let before = clock.frame(now);
                for _ in 0..10 { let _ = clock.frame(now); }
                assert_eq!(clock.frame(now), before);
            }
            assert_eq!(clock.frame(1100.0), expected.frame(1100.0));
        }
    }

    #[test]
    fn combo_guide_includes_mines_and_resets_between_scenes() {
        let mut scene = SceneState::empty();
        assert_eq!(scene.combo_guide_index(), 2);
        scene.good = 1;
        assert_eq!(scene.combo_guide_index(), 1);
        scene.mine = 1;
        assert_eq!(scene.combo_guide_index(), 0);
        scene.good = 0;
        assert_eq!(scene.combo_guide_index(), 0);
        scene.clear();
        assert_eq!(scene.mine, 0);
        assert_eq!(scene.combo_guide_index(), 2);
        scene.bad = 1;
        assert_eq!(scene.combo_guide_index(), 0);
    }

    #[test]
    fn gameplay_draw_order_is_explicit_and_stable() {
        assert_eq!(GAMEPLAY_DRAW_ORDER[0], GameplayLayer::Background);
        assert_eq!(GAMEPLAY_DRAW_ORDER[2], GameplayLayer::Judge);
        assert_eq!(GAMEPLAY_DRAW_ORDER[4], GameplayLayer::Notes);
        assert_eq!(GAMEPLAY_DRAW_ORDER[6], GameplayLayer::Drum);
    }
}
