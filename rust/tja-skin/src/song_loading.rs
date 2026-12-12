//! Song loading transition scene (OpenTaiko `CStage曲読み込み`): the
//! `Graphics/4_SongLoading` background/character/plate layers with the chosen
//! song's title and subtitle laid out by SongLoadingConfig.ini.

use crate::config::SkinConfig;
use crate::fonts::{open_taiko_outline_radius, open_taiko_text_size, SkinFonts};
use crate::texture;
use tja_render::font::GlyphFont;
use tja_render::Texture;

#[derive(Debug, Clone, Default)]
pub struct SongLoadingText {
    pub title: String,
    pub subtitle: String,
}

pub struct SongLoadingSkin {
    pub resolution: (f32, f32),
    bg_wait: Option<Texture>,
    chara: Option<Texture>,
    plate: Option<Texture>,
    plate_pos: (f32, f32),
    plate_anchor: f32,
    plate_blend: tja_render::BlendMode,
    title_anchor: f32,
    subtitle_anchor: f32,
    title_pos: (f32, f32),
    title_max_size: f32,
    title_font_size: f32,
    subtitle_pos: (f32, f32),
    subtitle_max_size: f32,
    subtitle_font_size: f32,
    title_colors: (u32, u32),
    subtitle_colors: (u32, u32),
    font: Option<GlyphFont>,
}

fn config_point(config: &SkinConfig, x_key: &str, y_key: &str, default: (f32, f32)) -> (f32, f32) {
    let value = |key: &str| -> Option<f32> {
        config
            .get(key)
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
    };
    (
        value(x_key).unwrap_or(default.0),
        value(y_key).unwrap_or(default.1),
    )
}

fn config_single(config: &SkinConfig, key: &str, default: f32) -> f32 {
    config
        .get(key)
        .and_then(|v| v.split(',').next())
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

fn parse_hex_color(value: Option<&str>) -> Option<u32> {
    let value = value?;
    let value = value.trim().trim_start_matches('#');
    let parsed = match value.len() {
        6 => u32::from_str_radix(value, 16)
            .ok()
            .map(|rgb| 0xFF00_0000 | rgb),
        8 => u32::from_str_radix(value, 16).ok(),
        _ => None,
    }?;
    // HTML colours are RGBA in OpenTaiko's ColorTranslator; skin INIs use
    // #RRGGBB so this stays ARGB after the alpha fill above.
    Some(parsed)
}

impl SongLoadingSkin {
    pub fn load(dir: &std::path::Path) -> Result<SongLoadingSkin, String> {
        let config = SkinConfig::load(dir)?;
        let base = dir.join("Graphics/4_SongLoading");
        let optional = |name: &str| texture::from_file(&base.join(name)).ok();
        let fonts = SkinFonts::load(dir, &config);
        Ok(SongLoadingSkin {
            resolution: config.resolution(),
            bg_wait: optional("Bg_Wait.png"),
            chara: optional("Chara.png"),
            plate: optional("Plate.png"),
            plate_anchor: config.reference_anchor("SongLoading_Plate_ReferencePoint"),
            plate_blend: if crate::configured_blend_mode(
                config.get("SongLoading_Plate_ScreenBlend").or(Some("0")),
            ) == tja_render::BlendMode::Add
            {
                tja_render::BlendMode::Screen
            } else {
                tja_render::BlendMode::Normal
            },
            title_anchor: config.reference_anchor("SongLoading_Title_ReferencePoint"),
            subtitle_anchor: config.reference_anchor("SongLoading_SubTitle_ReferencePoint"),
            plate_pos: config_point(
                &config,
                "SongLoading_Plate_X",
                "SongLoading_Plate_Y",
                (960.0, 540.0),
            ),
            title_pos: config_point(
                &config,
                "SongLoading_Title_X",
                "SongLoading_Title_Y",
                (960.0, 420.0),
            ),
            title_max_size: config_single(&config, "SongLoading_Title_MaxSize", 1065.0),
            title_font_size: config_single(&config, "SongLoading_Title_FontSize", 47.0),
            subtitle_pos: config_point(
                &config,
                "SongLoading_SubTitle_X",
                "SongLoading_SubTitle_Y",
                (960.0, 488.0),
            ),
            subtitle_max_size: config_single(&config, "SongLoading_SubTitle_MaxSize", 1065.0),
            subtitle_font_size: config_single(&config, "SongLoading_SubTitle_FontSize", 30.0),
            title_colors: (
                parse_hex_color(config.get("SongLoading_Title_ForeColor")).unwrap_or(0xFFFF_FFFF),
                parse_hex_color(config.get("SongLoading_Title_BackColor")).unwrap_or(0xFF00_0000),
            ),
            subtitle_colors: (
                parse_hex_color(config.get("SongLoading_SubTitle_ForeColor"))
                    .unwrap_or(0xFF00_0000),
                parse_hex_color(config.get("SongLoading_SubTitle_BackColor"))
                    .unwrap_or(0x0000_0000),
            ),
            font: fonts.main,
        })
    }

    /// One loading-scene frame. The SimpleStyle scene has no timed variant;
    /// dan/AI screens layer their own backgrounds on top of the same plate.
    pub fn draw(&mut self, frame: &mut tja_render::Frame, gs: f32, text: &SongLoadingText) {
        let layers = [self.bg_wait.as_ref(), self.chara.as_ref()];
        for texture in layers.into_iter().flatten() {
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                0.0,
                0.0,
                texture.width as f32 * gs,
                texture.height as f32 * gs,
            );
        }
        if let Some(plate) = &self.plate {
            let anchor_x = if self.plate_anchor == 0.5 {
                (plate.width / 2) as f32
            } else {
                plate.width as f32 * self.plate_anchor
            };
            plate.blit_with_opacity_tint_blend(
                frame,
                0,
                0,
                plate.width,
                plate.height,
                (self.plate_pos.0 - anchor_x) * gs,
                (self.plate_pos.1 - (plate.height / 2) as f32) * gs,
                plate.width as f32 * gs,
                plate.height as f32 * gs,
                1.0,
                None,
                self.plate_blend,
            );
        }
        let Some(font) = self.font.as_mut() else {
            return;
        };
        // The source adds 15 skin pixels when no subtitle follows the title.
        let title_offset = if text.subtitle.is_empty() { 15.0 } else { 0.0 };
        if !text.title.is_empty() {
            let size = open_taiko_text_size(self.title_font_size) * gs;
            let center_x = self.title_pos.0 * gs;
            let top_y = (self.title_pos.1 + title_offset) * gs - font.line_height(size) / 2.0;
            let (fill, outline) = self.title_colors;
            font.draw_outlined_text_fitted_anchored(
                frame,
                &text.title,
                center_x,
                top_y,
                size,
                self.title_max_size * gs,
                fill,
                outline,
                open_taiko_outline_radius(size),
                self.title_anchor,
            );
        }
        if !text.subtitle.is_empty() {
            let size = open_taiko_text_size(self.subtitle_font_size) * gs;
            let center_x = self.subtitle_pos.0 * gs;
            let top_y = self.subtitle_pos.1 * gs - font.line_height(size) / 2.0;
            let (fill, outline) = self.subtitle_colors;
            font.draw_outlined_text_fitted_anchored(
                frame,
                &text.subtitle,
                center_x,
                top_y,
                size,
                self.subtitle_max_size * gs,
                fill,
                outline,
                open_taiko_outline_radius(size),
                self.subtitle_anchor,
            );
        }
    }
}

/// OpenTaiko `CActFIFOStart` (src/Stages/CActFIFOStart.cs): the curtain that
/// closes over song selection (`FadeOut`, counter 2580→3580) and opens over
/// the first gameplay frames (`FadeIn`, counter 0→3580, visually complete at
/// 800). The counter is millisecond-based like the original `CCounter(0,
/// 3580, 1, Timer)`, so the animation is frame-rate independent.
pub const FIFO_FADE_OUT_COUNTER_START_MS: f64 = 2580.0;
pub const FIFO_FADE_OUT_COUNTER_END_MS: f64 = 3580.0;
pub const FIFO_FADE_IN_VISUAL_MS: f64 = 800.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FifoTexture {
    Fade,
    Bg,
    BgWait,
    Plate,
    Chara,
}

/// One `CActFIFOStart` blit. `source` is in texture pixels, `destination` in
/// device pixels (skin-logical coordinate × gs), `opacity` in 0.0..1.0 after
/// the original 0..255 `CTexture.Opacity` clamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FifoDraw {
    pub texture: FifoTexture,
    pub source: (f32, f32, f32, f32),
    pub destination: (f32, f32, f32, f32),
    pub opacity: f32,
}

/// The 4_SongLoading curtain textures with the two config values the FIFO
/// animation needs. Kept separate from [`SongLoadingSkin`] so a gameplay
/// session can hold the curtain without duplicating the loading fonts.
pub struct FifoStart {
    plain_fade: bool,
    resolution: (f32, f32),
    fade: Option<Texture>,
    bg: Option<Texture>,
    bg_wait: Option<Texture>,
    plate: Option<Texture>,
    chara: Option<Texture>,
    plate_pos: (f32, f32),
    chara_move: (f32, f32),
}

fn config_pair(config: &SkinConfig, key: &str, default: (f32, f32)) -> (f32, f32) {
    config
        .get(key)
        .and_then(|value| {
            let mut parts = value.split(',');
            let x = parts.next()?.trim().parse().ok()?;
            let y = parts.next()?.trim().parse().ok()?;
            Some((x, y))
        })
        .unwrap_or(default)
}

impl FifoStart {
    /// Fixed command buffer for Android Canvas: texture, source XYWH,
    /// destination XYWH, opacity. Geometry is shared with the CPU path.
    pub fn write_fade_out_commands(
        &self,
        counter_ms: f64,
        gs: f32,
        out: &mut [f32],
    ) -> Option<usize> {
        let mut count = 0;
        let mut valid = true;
        self.visit_fade_out_draws(counter_ms, gs, &mut |draw| {
            let start = count * 10;
            if start + 10 > out.len() {
                valid = false;
                return;
            }
            let (sx, sy, sw, sh) = draw.source;
            let (x, y, w, h) = draw.destination;
            out[start..start + 10].copy_from_slice(&[
                draw.texture as u8 as f32,
                sx,
                sy,
                sw,
                sh,
                x,
                y,
                w,
                h,
                draw.opacity,
            ]);
            count += 1;
        });
        valid.then_some(count)
    }
    pub fn load(dir: &std::path::Path) -> Result<FifoStart, String> {
        let config = SkinConfig::load(dir)?;
        let base = dir.join("Graphics/4_SongLoading");
        let optional = |name: &str| texture::from_file(&base.join(name)).ok();
        // The original skins ship SongLoading_Chara_Move (720p: 250,-80 /
        // 1080p: 375,-120); scale that 720p pair by the skin resolution when
        // the key is missing.
        let resolution = config.resolution();
        Ok(FifoStart {
            plain_fade: config.get("SongLoading_Transition") == Some("fade"),
            resolution,
            fade: optional("Fade.png"),
            bg: optional("Bg.png"),
            bg_wait: optional("Bg_Wait.png"),
            plate: optional("Plate.png"),
            chara: optional("Chara.png"),
            plate_pos: config_point(
                &config,
                "SongLoading_Plate_X",
                "SongLoading_Plate_Y",
                (960.0, 540.0),
            ),
            chara_move: config_pair(
                &config,
                "SongLoading_Chara_Move",
                (250.0 * resolution.0 / 1280.0, -80.0 * resolution.1 / 720.0),
            ),
        })
    }

    fn texture(&self, texture: FifoTexture) -> Option<&Texture> {
        match texture {
            FifoTexture::Fade => self.fade.as_ref(),
            FifoTexture::Bg => self.bg.as_ref(),
            FifoTexture::BgWait => self.bg_wait.as_ref(),
            FifoTexture::Plate => self.plate.as_ref(),
            FifoTexture::Chara => self.chara.as_ref(),
        }
    }

    /// Raster density for a device frame, mirroring the session's
    /// `min(width/resolution_x, height/resolution_y)`.
    pub fn gs_for(&self, width: f32, height: f32) -> f32 {
        (width / self.resolution.0).min(height / self.resolution.1)
    }

    /// `CActFIFOStart.DrawSub` FadeOut branch. `counter_ms` is the original
    /// counter value; nothing is visible before 2580 and the original skips
    /// the whole branch when Fade.png is absent.
    pub fn fade_out_draws(&self, counter_ms: f64, gs: f32, draws: &mut Vec<FifoDraw>) {
        self.visit_fade_out_draws(counter_ms, gs, &mut |draw| draws.push(draw));
    }

    pub fn visit_fade_out_draws(&self, counter_ms: f64, gs: f32, draws: &mut impl FnMut(FifoDraw)) {
        if self.plain_fade {
            self.push_plain_fade(
                gs,
                ((counter_ms - FIFO_FADE_OUT_COUNTER_START_MS) / 1000.0).clamp(0.0, 1.0) as f32,
                draws,
            );
            return;
        }
        let Some(fade) = self.fade.as_ref() else {
            return;
        };
        let time = (counter_ms.floor() - FIFO_FADE_OUT_COUNTER_START_MS).clamp(0.0, 1000.0);
        // DrawBack(time < 500 ? Fade : Bg, time, max=0, end=500, IsExit=false)
        let back = if time < 500.0 {
            Some((fade, FifoTexture::Fade))
        } else {
            self.bg.as_ref().map(|bg| (bg, FifoTexture::Bg))
        };
        if let Some((texture, slot)) = back {
            Self::push_back_draws(draws, gs, slot, texture, time, 0.0, 500.0, false);
        }
        let fade_value = ((time - 670.0) / 330.0).clamp(0.0, 1.0);
        self.push_star_draws(draws, gs, fade_value * 255.0);
        self.push_plate_draws(draws, gs, fade_value * 255.0, fade_value, 1.0);
        self.push_chara_draws(draws, gs, time, (time - 730.0) * 255.0 / 270.0, None);
    }

    /// `CActFIFOStart.DrawSub` FadeIn branch; nothing is drawn past 800.
    pub fn fade_in_draws(&self, counter_ms: f64, gs: f32, draws: &mut Vec<FifoDraw>) {
        self.visit_fade_in_draws(counter_ms, gs, &mut |draw| draws.push(draw));
    }

    pub fn visit_fade_in_draws(&self, counter_ms: f64, gs: f32, draws: &mut impl FnMut(FifoDraw)) {
        if self.plain_fade {
            self.push_plain_fade(
                gs,
                (1.0 - counter_ms.max(0.0) / 300.0).clamp(0.0, 1.0) as f32,
                draws,
            );
            return;
        }
        let Some(fade) = self.fade.as_ref() else {
            return;
        };
        if !(0.0..FIFO_FADE_IN_VISUAL_MS).contains(&counter_ms) {
            return;
        }
        let time = counter_ms.floor();
        let fade_value = (time / 140.0).clamp(0.0, 1.0);
        let back = if time < 300.0 {
            self.bg.as_ref().map(|bg| (bg, FifoTexture::Bg))
        } else {
            Some((fade, FifoTexture::Fade))
        };
        if let Some((texture, slot)) = back {
            Self::push_back_draws(draws, gs, slot, texture, time, 300.0, 500.0, true);
        }
        self.push_star_draws(draws, gs, 255.0 - fade_value * 255.0);
        self.push_plate_draws(
            draws,
            gs,
            255.0 - fade_value * 255.0,
            1.0 + fade_value * 0.5,
            1.0 - fade_value,
        );
        // The original hardcodes X=250 (720p units) instead of Chara_Move[0].
        let chara_y = if time <= 80.0 {
            (time / 80.0) * 30.0
        } else {
            30.0 - ((time - 80.0).powf(1.5) / 220.0f64.powf(1.5)) * 320.0
        };
        let chara_opacity = if time <= 80.0 {
            255.0
        } else {
            255.0 - ((time - 80.0).powf(1.5) / 220.0f64.powf(1.5)) * 255.0
        };
        self.push_chara_draws(draws, gs, time, chara_opacity, Some((250.0, chara_y)));
    }

    fn push_plain_fade(&self, gs: f32, opacity: f32, draws: &mut impl FnMut(FifoDraw)) {
        if opacity <= 0.0 {
            return;
        }
        if let Some(bg) = self.bg.as_ref() {
            draws(FifoDraw {
                texture: FifoTexture::Bg,
                source: (0.0, 0.0, bg.width as f32, bg.height as f32),
                destination: (0.0, 0.0, self.resolution.0 * gs, self.resolution.1 * gs),
                opacity,
            });
        }
    }

    /// `DrawBack`: two half-texture panels that slide and scale horizontally.
    /// `elapsed` saturates at `end_ms` exactly like the `time = end + max`
    /// clamp in the original.
    #[allow(clippy::too_many_arguments)]
    fn push_back_draws(
        draws: &mut impl FnMut(FifoDraw),
        gs: f32,
        texture: FifoTexture,
        tex: &Texture,
        time: f64,
        max_ms: f64,
        end_ms: f64,
        is_exit: bool,
    ) {
        let elapsed = if time - max_ms >= end_ms {
            end_ms
        } else {
            (time - max_ms).max(0.0)
        };
        let start_scale = 0.5f64;
        // ScaleX = ((IsExit ? 1-StartScale : 0) - elapsed*((1-StartScale)/end))
        //          * (IsExit ? 1 : -1); total = StartScale + ScaleX.
        let scale_x = (if is_exit {
            1.0 - elapsed * ((1.0 - start_scale) / end_ms)
        } else {
            start_scale + elapsed * ((1.0 - start_scale) / end_ms)
        }) as f32;
        let value = (if is_exit {
            1.0 - elapsed / end_ms
        } else {
            elapsed / end_ms
        }) as f32;
        let half = tex.width as f32 / 2.0;
        let height = tex.height as f32;
        let dest_width = half * scale_x * gs;
        let dest_height = height * gs;
        let start_offset = half * start_scale as f32;
        draws(FifoDraw {
            texture,
            source: (0.0, 0.0, half, height),
            destination: (
                (-start_offset + value * start_offset).trunc() * gs,
                0.0,
                dest_width,
                dest_height,
            ),
            opacity: 1.0,
        });
        draws(FifoDraw {
            texture,
            source: (half, 0.0, half, height),
            destination: (
                (half + half * start_scale as f32 - value * half * start_scale as f32
                    + (1.0 - scale_x) * half)
                    .trunc()
                    * gs,
                0.0,
                dest_width,
                dest_height,
            ),
            opacity: 1.0,
        });
    }

    fn push_star_draws(&self, draws: &mut impl FnMut(FifoDraw), gs: f32, opacity: f64) {
        if opacity <= 0.0 {
            return;
        }
        let Some(bg_wait) = self.bg_wait.as_ref() else {
            return;
        };
        draws(FifoDraw {
            texture: FifoTexture::BgWait,
            source: (0.0, 0.0, bg_wait.width as f32, bg_wait.height as f32),
            destination: (
                0.0,
                0.0,
                bg_wait.width as f32 * gs,
                bg_wait.height as f32 * gs,
            ),
            opacity: texture::normalize_opacity(opacity as f32),
        });
    }

    fn push_plate_draws(
        &self,
        draws: &mut impl FnMut(FifoDraw),
        gs: f32,
        opacity: f64,
        scale_x: f64,
        scale_y: f64,
    ) {
        if opacity <= 0.0 {
            return;
        }
        let Some(plate) = self.plate.as_ref() else {
            return;
        };
        let half_width = plate.width as f64 / 2.0;
        let half_height = plate.height as f64 / 2.0;
        draws(FifoDraw {
            texture: FifoTexture::Plate,
            source: (0.0, 0.0, plate.width as f32, plate.height as f32),
            destination: (
                ((self.plate_pos.0 as f64 - half_width * scale_x) as f32).trunc() * gs,
                ((self.plate_pos.1 as f64 - half_height + (1.0 - scale_y) * half_height) as f32)
                    .trunc()
                    * gs,
                (plate.width as f32) * (scale_x as f32) * gs,
                (plate.height as f32) * (scale_y as f32) * gs,
            ),
            opacity: texture::normalize_opacity(opacity as f32),
        });
    }

    /// `DrawChara`. The FadeOut path derives X/Y from the counter and
    /// `SongLoading_Chara_Move`; the FadeIn path passes the original's
    /// hardcoded X=250 plus its own Y arc. `opacity` saturates like
    /// `CTexture.Opacity`.
    fn push_chara_draws(
        &self,
        draws: &mut impl FnMut(FifoDraw),
        gs: f32,
        time: f64,
        opacity: f64,
        fixed: Option<(f64, f64)>,
    ) {
        let Some(chara) = self.chara.as_ref() else {
            return;
        };
        let half = chara.width as f64 / 2.0;
        let height = chara.height as f64;
        let (x, y) = match fixed {
            Some((x, y)) => (x, y),
            None => {
                if time <= 680.0 {
                    return;
                }
                let bounce = ((time - 680.0) * (std::f64::consts::PI / 320.0)).sin();
                (
                    ((time - 680.0) / 320.0) * self.chara_move.0 as f64,
                    bounce * self.chara_move.1 as f64,
                )
            }
        };
        let opacity = texture::normalize_opacity(opacity as f32);
        if opacity <= 0.0 {
            return;
        }
        draws(FifoDraw {
            texture: FifoTexture::Chara,
            source: (0.0, 0.0, half as f32, height as f32),
            destination: (
                ((-self.chara_move.0 as f64 + x) as f32).trunc() * gs,
                (y as f32).trunc() * gs,
                half as f32 * gs,
                height as f32 * gs,
            ),
            opacity,
        });
        draws(FifoDraw {
            texture: FifoTexture::Chara,
            source: (half as f32, 0.0, half as f32, height as f32),
            destination: (
                ((half + self.chara_move.0 as f64 - x) as f32).trunc() * gs,
                (y as f32).trunc() * gs,
                half as f32 * gs,
                height as f32 * gs,
            ),
            opacity,
        });
    }

    /// CPU blit of [`Self::fade_out_draws`] (transparent where nothing is
    /// visible), used by the difficulty-screen transition overlay.
    pub fn draw_fade_out(&self, frame: &mut tja_render::Frame, gs: f32, counter_ms: f64) {
        self.visit_fade_out_draws(counter_ms, gs, &mut |draw| self.blit_draw(frame, draw));
    }

    /// CPU blit of [`Self::fade_in_draws`] for the desktop render path.
    pub fn draw_fade_in(&self, frame: &mut tja_render::Frame, gs: f32, counter_ms: f64) {
        self.visit_fade_in_draws(counter_ms, gs, &mut |draw| self.blit_draw(frame, draw));
    }

    fn blit_draw(&self, frame: &mut tja_render::Frame, draw: FifoDraw) {
        if draw.opacity <= 0.0 {
            return;
        }
        let Some(tex) = self.texture(draw.texture) else {
            return;
        };
        let (sx, sy, sw, sh) = draw.source;
        let (dx, dy, dw, dh) = draw.destination;
        tex.blit_with_opacity(
            frame,
            sx as usize,
            sy as usize,
            sw as usize,
            sh as usize,
            dx,
            dy,
            dw,
            dh,
            draw.opacity,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FifoStart, FifoTexture, SongLoadingSkin, SongLoadingText, FIFO_FADE_OUT_COUNTER_END_MS,
        FIFO_FADE_OUT_COUNTER_START_MS,
    };
    use std::path::Path;

    #[test]
    fn optional_loading_plate_honors_all_anchors_and_screen_blend() {
        let Some(mut skin) = bundled_skin() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        skin.bg_wait = None;
        skin.chara = None;
        skin.font = None;
        skin.plate = Some(tja_render::Texture::solid(5, 3, 0xFF808080));
        skin.plate_pos = (100.0, 60.0);
        skin.plate_blend = tja_render::BlendMode::Normal;
        for (anchor, left) in [(0.0, 100), (0.5, 98), (1.0, 95)] {
            skin.plate_anchor = anchor;
            let mut pixels = vec![0; 200 * 120];
            skin.draw(
                &mut tja_render::Frame::new(&mut pixels, 200, 120),
                1.0,
                &SongLoadingText::default(),
            );
            let visible: Vec<_> = pixels
                .iter()
                .enumerate()
                .filter(|(_, color)| **color != 0)
                .map(|(index, _)| (index % 200, index / 200))
                .collect();
            assert_eq!(visible.first(), Some(&(left, 59)));
            assert_eq!(visible.last(), Some(&(left + 4, 61)));
        }
        skin.plate_blend = tja_render::BlendMode::Screen;
        let mut pixels = vec![0xFF808080; 200 * 120];
        skin.draw(
            &mut tja_render::Frame::new(&mut pixels, 200, 120),
            1.0,
            &SongLoadingText::default(),
        );
        assert_eq!(pixels[60 * 200 + 99], 0xFFC0C0C0);
        skin.plate = None;
        let mut pixels = vec![0; 200 * 120];
        skin.draw(
            &mut tja_render::Frame::new(&mut pixels, 200, 120),
            1.0,
            &SongLoadingText::default(),
        );
        assert!(
            pixels.iter().all(|&pixel| pixel == 0),
            "missing optional plate has no substitute"
        );
    }

    fn bundled_skin() -> Option<SongLoadingSkin> {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        SongLoadingSkin::load(&dir).ok()
    }

    #[test]
    fn pocket_fade_keeps_one_stationary_full_screen_image() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/pocket-simple");
        let fifo = FifoStart::load(&dir).unwrap();
        assert!(fifo.plain_fade);
        let mut draws = Vec::new();
        fifo.fade_out_draws(3080.0, 1.0, &mut draws);
        assert_eq!(draws.len(), 1);
        assert_eq!(draws[0].destination, (0.0, 0.0, 1280.0, 720.0));
        assert_eq!(draws[0].opacity, 0.5);
        draws.clear();
        fifo.fade_in_draws(150.0, 0.5, &mut draws);
        assert_eq!(draws.len(), 1);
        assert_eq!(draws[0].destination, (0.0, 0.0, 640.0, 360.0));
        assert_eq!(draws[0].opacity, 0.5);
        draws.clear();
        fifo.fade_in_draws(300.0, 1.0, &mut draws);
        assert!(draws.is_empty());
    }

    fn bundled_fifo() -> Option<FifoStart> {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        FifoStart::load(&dir).ok()
    }

    #[test]
    fn loading_images_keep_authored_size_in_a_larger_frame() {
        let Some(mut skin) = bundled_skin() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        skin.bg_wait = Some(tja_render::Texture::solid(4, 3, 0xFFFF0000));
        skin.chara = Some(tja_render::Texture::solid(2, 1, 0xFF0000FF));
        skin.plate = None;
        skin.font = None;
        for scale in [1, 2] {
            let mut pixels = vec![0; 20 * 12];
            skin.draw(
                &mut tja_render::Frame::new(&mut pixels, 20, 12),
                scale as f32,
                &SongLoadingText::default(),
            );
            for y in 0..12 {
                for x in 0..20 {
                    let expected = if x < 2 * scale && y < scale {
                        0xFF0000FF
                    } else if x < 4 * scale && y < 3 * scale {
                        0xFFFF0000
                    } else {
                        0
                    };
                    assert_eq!(pixels[y * 20 + x], expected, "scale {scale} at ({x},{y})");
                }
            }
        }
    }

    #[test]
    fn loading_title_and_subtitle_fit_only_horizontally_without_rescaling_their_y() {
        let Some(mut skin) = bundled_skin() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        skin.bg_wait = None;
        skin.chara = None;
        skin.plate = None;
        skin.title_pos = (512.0, 100.0);
        skin.subtitle_pos = (512.0, 220.0);
        let text = SongLoadingText {
            title: "長い曲名".repeat(6),
            subtitle: "副題".repeat(12),
        };
        let mut boxes = Vec::new();
        for scale in [1.0, 0.5] {
            for maximum in [2000.0, 200.0] {
                skin.title_max_size = maximum;
                skin.subtitle_max_size = maximum;
                let mut pixels = vec![0; 1024 * 360];
                skin.draw(
                    &mut tja_render::Frame::new(&mut pixels, 1024, 360),
                    scale,
                    &text,
                );
                let font = skin.font.as_ref().unwrap();
                for (label, center, size) in [
                    ("title", 100.0, skin.title_font_size),
                    ("subtitle", 220.0, skin.subtitle_font_size),
                ] {
                    let split = (160.0 * scale) as usize;
                    let y_range = if label == "title" {
                        0..split
                    } else {
                        split..360
                    };
                    let visible = y_range
                        .flat_map(|y| (0..1024).map(move |x| (x, y)))
                        .filter(|&(x, y)| pixels[y * 1024 + x] != 0)
                        .collect::<Vec<_>>();
                    assert!(!visible.is_empty());
                    let top = visible.iter().map(|&(_, y)| y).min().unwrap();
                    let bottom = visible.iter().map(|&(_, y)| y).max().unwrap();
                    let left = visible.iter().map(|&(x, _)| x).min().unwrap();
                    let right = visible.iter().map(|&(x, _)| x).max().unwrap();
                    // Pixel bounds remain near the configured center, including
                    // half-scale output where the former double gs was wrong.
                    assert!(
                        ((top + bottom) as f32 / 2.0 - center * scale).abs()
                            < font.line_height(super::open_taiko_text_size(size) * scale) / 4.0,
                        "{label} scale {scale} top={top} bottom={bottom}"
                    );
                    boxes.push((top, bottom, right - left));
                }
            }
        }
        for offset in [0, 4] {
            for row in 0..2 {
                let full = boxes[offset + row];
                let fitted = boxes[offset + 2 + row];
                assert_eq!(
                    (full.0, full.1),
                    (fitted.0, fitted.1),
                    "fitting must retain text height and baseline"
                );
                assert!(fitted.2 < full.2);
            }
        }
    }

    #[test]
    fn fifo_uses_integer_counter_positions_and_byte_opacity_before_device_scale() {
        let Some(fifo) = bundled_fifo() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        let mut draws = Vec::new();
        fifo.fade_out_draws(3380.9, 0.5, &mut draws);
        let plate = draws
            .iter()
            .find(|draw| draw.texture == FifoTexture::Plate)
            .unwrap();
        assert_eq!(plate.destination.0, 290.5); // trunc(960 - 960 * 130/330) / 2
        assert_eq!(plate.opacity, 100.0 / 255.0);
        let chara = draws
            .iter()
            .find(|draw| draw.texture == FifoTexture::Chara)
            .unwrap();
        assert_eq!(chara.destination.0, -117.0); // trunc(-375 + 120/320 * 375) / 2
        assert_eq!(chara.destination.1, -55.0);
        assert_eq!(chara.opacity, 66.0 / 255.0);
        let mut whole = Vec::new();
        fifo.fade_out_draws(3380.0, 0.5, &mut whole);
        assert_eq!(draws, whole);
        for time in [0.9, 73.9, 201.9, 333.9, 557.9, 799.9] {
            draws.clear();
            whole.clear();
            fifo.fade_in_draws(time, 0.5, &mut draws);
            fifo.fade_in_draws(time.floor(), 0.5, &mut whole);
            assert_eq!(draws, whole);
            for draw in &draws {
                assert_eq!((draw.destination.0 / 0.5).fract(), 0.0);
                assert_eq!((draw.destination.1 / 0.5).fract(), 0.0);
                assert!((draw.opacity * 255.0 - (draw.opacity * 255.0).round()).abs() < 0.0001);
            }
        }
    }

    #[test]
    fn fifo_visitors_match_the_collected_command_order_for_both_directions() {
        let Some(fifo) = bundled_fifo() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        for time in [0.0, 80.0, 333.0, 799.0, 2580.0, 3300.0, 3580.0] {
            let mut expected = Vec::new();
            fifo.fade_in_draws(time, 0.75, &mut expected);
            let mut index = 0;
            fifo.visit_fade_in_draws(time, 0.75, &mut |draw| {
                assert_eq!(draw, expected[index]);
                index += 1;
            });
            assert_eq!(index, expected.len());
            expected.clear();
            fifo.fade_out_draws(time, 0.75, &mut expected);
            index = 0;
            fifo.visit_fade_out_draws(time, 0.75, &mut |draw| {
                assert_eq!(draw, expected[index]);
                index += 1;
            });
            assert_eq!(index, expected.len());
            let mut wire = [0.0; 60];
            assert_eq!(
                fifo.write_fade_out_commands(time, 0.75, &mut wire),
                Some(expected.len())
            );
            for (index, draw) in expected.iter().enumerate() {
                let start = index * 10;
                let (sx, sy, sw, sh) = draw.source;
                let (x, y, w, h) = draw.destination;
                assert_eq!(
                    &wire[start..start + 10],
                    &[
                        draw.texture as u8 as f32,
                        sx,
                        sy,
                        sw,
                        sh,
                        x,
                        y,
                        w,
                        h,
                        draw.opacity
                    ]
                );
            }
        }
        assert_eq!(fifo.write_fade_out_commands(3500.0, 1.0, &mut []), None);
    }

    #[test]
    fn fifo_missing_background_uses_the_source_null_guard_instead_of_the_fade_image() {
        let Some(mut fifo) = bundled_fifo() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        fifo.bg = None;
        let mut draws = Vec::new();
        fifo.fade_out_draws(3380.0, 1.0, &mut draws);
        assert!(draws
            .iter()
            .all(|draw| draw.texture != FifoTexture::Bg && draw.texture != FifoTexture::Fade));
        assert!(draws.iter().any(|draw| draw.texture == FifoTexture::Plate));
        draws.clear();
        fifo.fade_in_draws(0.0, 1.0, &mut draws);
        assert!(draws
            .iter()
            .all(|draw| draw.texture != FifoTexture::Bg && draw.texture != FifoTexture::Fade));
        draws.clear();
        fifo.fade_in_draws(400.0, 1.0, &mut draws);
        assert!(draws.iter().any(|draw| draw.texture == FifoTexture::Fade));
    }

    #[test]
    fn simplestyle_loading_layout_matches_config_values() {
        let Some(skin) = bundled_skin() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        assert!(skin.bg_wait.is_some(), "Bg_Wait.png ships with the skin");
        assert!(skin.plate.is_some(), "Plate.png ships with the skin");
        assert_eq!(skin.plate_pos, (960.0, 540.0));
        assert_eq!(skin.title_pos, (960.0, 420.0));
        assert_eq!(skin.title_font_size, 47.0);
        assert_eq!(skin.subtitle_pos, (960.0, 488.0));
        assert_eq!(skin.title_colors, (0xFFFF_FFFF, 0xFF00_0000));
        assert_eq!(skin.subtitle_colors, (0xFF00_0000, 0x0000_0000));
    }

    #[test]
    fn loading_scene_draws_title_over_the_plate_background() {
        let Some(mut skin) = bundled_skin() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        let (width, height) = (960, 540);
        let gs = width as f32 / 1920.0;
        let with_title = SongLoadingText {
            title: "まださいたま2000".into(),
            subtitle: String::new(),
        };
        let mut pixels = vec![0; width * height];
        {
            let mut frame = tja_render::Frame::new(&mut pixels, width, height);
            skin.draw(&mut frame, gs, &with_title);
        }
        let mut empty = vec![0; width * height];
        {
            let mut frame = tja_render::Frame::new(&mut empty, width, height);
            skin.draw(&mut frame, gs, &SongLoadingText::default());
        }
        assert_ne!(pixels, empty, "the title renders on the loading scene");
        let changed: Vec<usize> = pixels
            .iter()
            .zip(&empty)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(index, _)| index)
            .collect();
        let first = changed.first().copied().unwrap();
        let last = changed.last().copied().unwrap();
        let center_y = (first / width + last / width) / 2;
        // SongLoading_Title_Y=420 (skin) -> 210 at half scale.
        assert!(
            (center_y as i32 - 210).abs() <= 20,
            "title block centers near the configured loading title row: {center_y}"
        );
    }

    /// CActFIFOStart DrawSub FadeOut at counter 3080 (time=500): the two Bg
    /// panels meet at the screen centre at full scale; nothing else shows.
    #[test]
    fn fifo_fade_out_closes_at_halfway() {
        let Some(fifo) = bundled_fifo() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        let mut draws = Vec::new();
        fifo.fade_out_draws(FIFO_FADE_OUT_COUNTER_START_MS + 500.0, 1.0, &mut draws);
        assert_eq!(
            draws.len(),
            2,
            "star/plate/chara stay invisible at time=500"
        );
        let back = &draws[0];
        assert_eq!(back.texture, FifoTexture::Bg);
        assert_eq!(back.destination, (0.0, 0.0, 960.0, 1080.0));
        assert_eq!(back.source, (0.0, 0.0, 960.0, 1080.0));
        assert_eq!(draws[1].texture, FifoTexture::Bg);
        assert_eq!(draws[1].destination, (960.0, 0.0, 960.0, 1080.0));
    }

    /// The 2580 ms hold draws the off-screen panels only (invisible), exactly
    /// like the original counter running before its 2580 offset.
    #[test]
    fn fifo_fade_out_before_the_delay_is_invisible() {
        let Some(fifo) = bundled_fifo() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        let mut draws = Vec::new();
        fifo.fade_out_draws(0.0, 1.0, &mut draws);
        assert!(draws.iter().all(|draw| draw.destination.1 >= 0.0));
        assert!(draws.len() >= 2);
        let left = &draws[0];
        assert!(
            left.destination.0 + left.destination.2 <= 0.0,
            "left panel is fully off-screen during the hold: {:?}",
            left.destination
        );
        assert!(
            draws[1].destination.0 >= 1920.0,
            "right panel is fully off-screen during the hold: {:?}",
            draws[1].destination
        );
    }

    /// At counter 3580 the curtain is fully open-screen closed: Bg cover plus
    /// full-opacity star, full plate and both characters landed at 0 and 960.
    #[test]
    fn fifo_fade_out_final_state_matches_original() {
        let Some(fifo) = bundled_fifo() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        let mut draws = Vec::new();
        fifo.fade_out_draws(FIFO_FADE_OUT_COUNTER_END_MS, 1.0, &mut draws);
        let star = draws
            .iter()
            .find(|draw| draw.texture == FifoTexture::BgWait)
            .expect("Bg_Wait star layer");
        assert_eq!(star.opacity, 1.0);
        let plate = draws
            .iter()
            .find(|draw| draw.texture == FifoTexture::Plate)
            .expect("plate layer");
        assert_eq!(plate.destination, (0.0, 0.0, 1920.0, 1080.0));
        let charas: Vec<_> = draws
            .iter()
            .filter(|draw| draw.texture == FifoTexture::Chara)
            .collect();
        assert_eq!(charas.len(), 2, "left and right characters");
        assert_eq!(charas[0].destination.0, 0.0, "left chara lands at x=0");
        assert_eq!(charas[1].destination.0, 960.0, "right chara lands at x=960");
        assert!(
            charas[0].destination.1.abs() < 1e-3,
            "chara bounce returns to y=0: {:?}",
            charas[0].destination.1
        );
        assert_eq!(charas[0].opacity, 1.0);
    }

    /// CActFIFOStart DrawSub FadeIn: Bg covers at counter 0 with the star at
    /// full opacity; the original hardcodes chara X=250 (1080p bias kept).
    #[test]
    fn fifo_fade_in_start_covers_the_screen() {
        let Some(fifo) = bundled_fifo() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        let mut draws = Vec::new();
        fifo.fade_in_draws(0.0, 1.0, &mut draws);
        let back = &draws[0];
        assert_eq!(back.texture, FifoTexture::Bg);
        assert_eq!(back.destination, (0.0, 0.0, 960.0, 1080.0));
        let star = draws
            .iter()
            .find(|draw| draw.texture == FifoTexture::BgWait)
            .expect("star layer");
        assert_eq!(star.opacity, 1.0);
        let plate = draws
            .iter()
            .find(|draw| draw.texture == FifoTexture::Plate)
            .expect("plate layer");
        assert_eq!(plate.destination, (0.0, 0.0, 1920.0, 1080.0));
        assert_eq!(plate.opacity, 1.0);
        let charas: Vec<_> = draws
            .iter()
            .filter(|draw| draw.texture == FifoTexture::Chara)
            .collect();
        assert_eq!(charas.len(), 2);
        assert_eq!(charas[0].destination.0, -125.0, "original hardcodes X=250");
        assert_eq!(charas[1].destination.0, 1085.0);
        assert_eq!(charas[0].opacity, 1.0);
    }

    /// Past 800 ms the FadeIn draws nothing (the rest of the original counter
    /// only holds invisible zero-opacity layers).
    #[test]
    fn fifo_fade_in_ends_after_800ms() {
        let Some(fifo) = bundled_fifo() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        let mut draws = Vec::new();
        fifo.fade_in_draws(800.0, 1.0, &mut draws);
        assert!(draws.is_empty());
    }

    /// The opening at counter 300..800 mirrors the closing math backwards:
    /// at 550 (elapsed 250) both panels are half open with the same scale.
    #[test]
    fn fifo_fade_in_opens_symmetrically() {
        let Some(fifo) = bundled_fifo() else {
            eprintln!("skip: open-taiko skin is not present");
            return;
        };
        let mut draws = Vec::new();
        fifo.fade_in_draws(550.0, 1.0, &mut draws);
        let back: Vec<_> = draws
            .iter()
            .filter(|draw| draw.texture == FifoTexture::Fade)
            .collect();
        assert_eq!(back.len(), 2, "back switches to Fade after 300 ms");
        assert_eq!(back[0].destination.2, 960.0 * 0.75, "scale 0.75 at halfway");
        assert_eq!(back[0].destination.0, -480.0 + 0.5 * 480.0, "value 0.5");
        assert_eq!(
            back[1].destination.0, 1440.0,
            "right panel mirrors the left"
        );
    }
}
