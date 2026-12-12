//! TEXT (LuaTextFunc, LuaText, LuaGlyphText): OpenTaiko's two text classes.
//!
//! * `TEXT:Create(size)` gives a [`TextObject`] (`LuaText`). `GetText` bakes a whole string into a
//!   texture (`TitleTextureKey.cs`: the bitmap, then a squish of the texture to `maxWidth` through its
//!   draw scale), `GetVerticalText` the vertical variant, `DrawDirect` draws glyph textures one by one.
//! * `TEXT:CreateGlyphCached(size)` gives a [`GlyphObject`] (`LuaGlyphText`): `Draw`, `DrawWrapped`,
//!   `WrapToLines`, `Measure`, `MeasureWrapped`, `LineHeight`, `BoxHeight`, `SetClipY`.
//!
//! The rasteriser and the layout are the PC-matched ports already in use by the hand-written screens
//! (`tja_render::font::GlyphFont`, `tja_skin::fonts`); this module maps the Lua calls onto them.
//! Style arguments of `Create` (bold, italic, ...) are accepted and ignored (see the unsupported report).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use mlua::{AnyUserData, Lua, MultiValue, Result, UserData, UserDataMethods, Value};
use tja_render::font::GlyphFont;
use tja_render::sprite::{draw_sprite, SpriteStyle};
use tja_render::{Frame, Texture};
use tja_skin::fonts::{
    draw_lua_text, open_taiko_outline_radius, open_taiko_text_size, tag_visible_text, wrap_lines,
    LuaText as Line, TEXT_TEXTURE_PAD,
};
use tja_skin::{SkinConfig, SkinFonts};

use crate::api::color::LuaColor;
use crate::api::texture::{empty_handle, LuaTexture, TextDraw, TextureState};
use crate::ctx::Ctx;
use crate::world::World;

/// `Color.White` / `Color.Black` (LuaText's defaults for the fore and back colours).
const WHITE: LuaColor = LuaColor::WHITE;
const BLACK: LuaColor = LuaColor::new(0, 0, 0, 255);
/// A width argument that never squishes (`TEXT:Create`'s glyph textures use 9999).
const NO_SQUISH: i64 = 99_999;

/// The skin's main font, opened once per world: every TEXT object draws with it
/// (`HPrivateFastFont.tInstantiateMainFont`, the skin's `SkinFonts::main`).
#[derive(Default)]
pub struct MainFont {
    loaded: Cell<bool>,
    font: RefCell<Option<GlyphFont>>,
}
crate::single_thread!(MainFont);

impl MainFont {
    /// Runs `use_font` on the main font, loading it on first use. `None` when the skin has no font.
    pub(crate) fn with<R>(
        &self,
        world: &World,
        use_font: impl FnOnce(&mut GlyphFont) -> R,
    ) -> Option<R> {
        if !self.loaded.replace(true) {
            let dir = world.env().skin_dir.clone();
            let config = SkinConfig::load(&dir).unwrap_or_default();
            *self.font.borrow_mut() = SkinFonts::load(&dir, &config).main;
        }
        self.font.borrow_mut().as_mut().map(use_font)
    }
}

fn argb(color: LuaColor) -> u32 {
    (u32::from(color.a) << 24)
        | (u32::from(color.r) << 16)
        | (u32::from(color.g) << 8)
        | u32::from(color.b)
}

/// A COLOR argument, or `default` when it is absent or not a colour.
fn color_arg(value: Option<&Value>, default: LuaColor) -> LuaColor {
    match value {
        Some(Value::UserData(ud)) => ud.borrow::<LuaColor>().map(|c| *c).unwrap_or(default),
        _ => default,
    }
}

/// `AnchorFractions` (LuaGlyphText.cs): the 9 anchor points as fractions of the box.
fn anchor_fractions(anchor: &str) -> (f32, f32) {
    match anchor.to_ascii_lowercase().as_str() {
        "top" => (0.5, 0.0),
        "topright" => (1.0, 0.0),
        "left" => (0.0, 0.5),
        "center" => (0.5, 0.5),
        "right" => (1.0, 0.5),
        "bottomleft" => (0.0, 1.0),
        "bottom" => (0.5, 1.0),
        "bottomright" => (1.0, 1.0),
        _ => (0.0, 0.0),
    }
}

/// The block of `lines` baked into one straight-alpha ARGB bitmap: each line drawn at its own
/// `line_height` with the string renderer's padding (the rotated `Draw` path, LuaGlyphText.cs:409-476).
// Many parameters: the arguments mirror the Lua call's fields one to one.
#[allow(clippy::too_many_arguments)]
fn font_pixels(
    font: &MainFont,
    world: &World,
    width: usize,
    height: usize,
    size: f32,
    line_height: f64,
    lines: &[&str],
    fore: LuaColor,
    back: LuaColor,
    radius: f32,
    pad: f64,
) -> Option<Vec<u32>> {
    font.with(world, |f| {
        bake_layers(width, height, |frame| {
            for (index, line) in lines.iter().enumerate() {
                f.draw_string_texture_text_scaled(
                    frame,
                    line,
                    pad as f32,
                    (index as f64 * line_height) as f32,
                    size,
                    1.0,
                    argb(fore),
                    argb(back),
                    radius,
                );
            }
        })
    })
}

/// The lines of `text` at `width` (`0` = split at `\n` only): `LayoutOf` in LuaGlyphText.cs.
fn layout(font: &GlyphFont, text: &str, width: f32, size: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for part in text.split('\n') {
        if width > 0.0 {
            lines.extend(wrap_lines(font, part, width, size));
        } else {
            lines.push(part.to_string());
        }
    }
    lines
}

/// Renders a text layer into straight-alpha ARGB, the way `CSkiaSharpTextRenderer` leaves a bitmap
/// (edge and fill composited over transparency). The frame blends over opaque pixels only, so the
/// layer is drawn over opaque black and over opaque white; the alpha is then `1 - (white - black)`
/// per channel and the colour is `black / alpha`. This is exact for any stack of SrcOver layers.
fn bake_layers(width: usize, height: usize, mut draw: impl FnMut(&mut Frame)) -> Vec<u32> {
    let mut over_black = vec![0xFF00_0000u32; width * height];
    draw(&mut Frame::new(&mut over_black, width, height));
    let mut over_white = vec![0xFFFF_FFFFu32; width * height];
    draw(&mut Frame::new(&mut over_white, width, height));
    over_black
        .iter()
        .zip(over_white.iter())
        .map(|(&black, &white)| {
            let coverage: i32 = [16u32, 8, 0]
                .iter()
                .map(|&shift| {
                    255 - (((white >> shift) & 255) as i32 - ((black >> shift) & 255) as i32)
                })
                .sum();
            let alpha = (coverage / 3).clamp(0, 255);
            if alpha == 0 {
                return 0;
            }
            let channel =
                |shift: u32| (((black >> shift) & 255) as i32 * 255 / alpha).clamp(0, 255) as u32;
            ((alpha as u32) << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0)
        })
        .collect()
}

/// `TitleTextureKey.GenerateTitleTexture`: the string's bitmap (`CSkiaSharpTextRenderer.DrawText`:
/// 25 px left/right/bottom padding, ink top at y = 0, a round edge stroke of `TextSize * 8 / 30`)
/// and the draw scale that squishes a bitmap wider than `max_width` (`vcScaleRatio.X`).
fn bake_line(
    font: &mut GlyphFont,
    points: f32,
    text: &str,
    fore: u32,
    back: u32,
    max_width: i64,
) -> (Texture, f32) {
    let size = open_taiko_text_size(points);
    let ink = font.measure_text(text, size);
    let width = (ink + 2.0 * TEXT_TEXTURE_PAD).ceil().max(1.0) as usize;
    let height = (font.body_height(size).ceil() + TEXT_TEXTURE_PAD).max(1.0) as usize;
    let radius = if (back >> 24) != 0 {
        open_taiko_outline_radius(size)
    } else {
        0.0
    };
    let pixels = bake_layers(width, height, |frame| {
        font.draw_string_texture_text_scaled(
            frame,
            text,
            TEXT_TEXTURE_PAD,
            0.0,
            size,
            1.0,
            fore,
            back,
            radius,
        )
    });
    let scale = if width as i64 > max_width {
        max_width as f32 / width as f32
    } else {
        1.0
    };
    let texture = Texture::from_argb(width, height, pixels);
    texture.set_report_origin(tja_render::TextureOrigin::LuaText);
    (texture, scale)
}

/// `CSkiaSharpTextRenderer` / `CFontRenderer.DrawText_V`: one horizontal per-character bitmap per
/// character (no kerning, `CTextShaper.PerCharacter`), each centred in a column as wide as the widest;
/// the cells stack at `height - 25` (their bottom padding overlaps the next cell's top). Characters in
/// the rotation list would turn, but no list is ever set in 0.7.0.7, so every cell stays upright.
fn bake_vertical(font: &mut GlyphFont, points: f32, text: &str, fore: u32, back: u32) -> Texture {
    let size = open_taiko_text_size(points);
    let radius = if (back >> 24) != 0 {
        open_taiko_outline_radius(size)
    } else {
        0.0
    };
    let body = font.body_height(size).ceil();
    let pad = TEXT_TEXTURE_PAD as usize;
    let mut cells: Vec<(usize, usize, Vec<u32>)> = Vec::new();
    for ch in text.chars() {
        let glyph = ch.to_string();
        let width = (font.measure_text(&glyph, size) + 2.0 * TEXT_TEXTURE_PAD)
            .ceil()
            .max(1.0) as usize;
        let height = (body + TEXT_TEXTURE_PAD).max(1.0) as usize;
        let pixels = bake_layers(width, height, |frame| {
            font.draw_string_texture_text_scaled(
                frame,
                &glyph,
                TEXT_TEXTURE_PAD,
                0.0,
                size,
                1.0,
                fore,
                back,
                radius,
            )
        });
        cells.push((width, height, pixels));
    }
    let canvas_w = cells.iter().map(|c| c.0).max().unwrap_or(1).max(1);
    let canvas_h = cells.iter().map(|c| c.1 - pad).sum::<usize>().max(1);
    // Each cell is composited over the canvas with SrcOver (`DrawBitmap`); `bake_layers` keeps the alpha.
    let canvas = bake_layers(canvas_w, canvas_h, |frame| {
        let mut top = 0usize;
        for (width, height, pixels) in &cells {
            let left = (canvas_w - width) / 2;
            for y in 0..*height {
                for x in 0..*width {
                    let color = pixels[y * width + x];
                    if color >> 24 != 0 {
                        frame.set((left + x) as i32, (top + y) as i32, color);
                    }
                }
            }
            top += height - pad;
        }
    });
    let texture = Texture::from_argb(canvas_w, canvas_h, canvas);
    texture.set_report_origin(tja_render::TextureOrigin::LuaText);
    texture
}

/// `LuaText` (`TEXT:Create`): whole-string textures and per-glyph drawing.
type TitleKey = (String, u32, u32, i64, bool);

pub struct TextObject {
    ctx: Ctx,
    font: Rc<MainFont>,
    points: f32,
    /// `_titles`: one handle per (text, fore, back, limit, vertical). The C# dictionary keeps every
    /// entry for the object's life, but a screen that draws changing numbers bakes a new texture per
    /// value and would grow without bound, so this cache is bounded (see [`TITLES_GLOBAL_LIMIT`]).
    titles: RefCell<HashMap<TitleKey, AnyUserData>>,
    /// `_glyphs`: the white single-character handles `DrawDirect` uses.
    glyphs: RefCell<HashMap<char, AnyUserData>>,
}
crate::single_thread!(TextObject);
// mlua's userdata storage requires `Sync` as well (same single-thread contract as `Send`).
unsafe impl Sync for TextObject {}

/// Handles kept in one object's text cache before it is cleared.
const TITLES_PER_OBJECT: usize = 128;
/// Handles kept across every `TextObject` of the process: the baked bitmaps of a dynamic label are
/// large, and the C# cache is unbounded.
const TITLES_GLOBAL_LIMIT: usize = 512;
static TITLES_CACHED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Drop for TextObject {
    fn drop(&mut self) {
        TITLES_CACHED.fetch_sub(
            self.titles.borrow().len(),
            std::sync::atomic::Ordering::Relaxed,
        );
    }
}

impl TextObject {
    /// `ResolveTitleTexture`: the cached handle for the string, baked on first use. A horizontal
    /// bitmap wider than `limit` is squished through `vcScaleRatio.X`; a vertical one taller than it
    /// through `vcScaleRatio.Y` (TitleTextureKey.cs). The texture keeps its own pixel size.
    fn title(
        &self,
        lua: &Lua,
        text: &str,
        limit: i64,
        fore: LuaColor,
        back: LuaColor,
        vertical: bool,
    ) -> Result<Value> {
        let _timer = crate::profile::Timed::new(self.ctx.world(), crate::profile::Section::Bake);
        let key = (text.to_string(), argb(fore), argb(back), limit, vertical);
        if let Some(handle) = self.titles.borrow().get(&key) {
            return Ok(Value::UserData(handle.clone()));
        }
        let baked = self.font.with(self.ctx.world(), |font| {
            if vertical {
                let texture = bake_vertical(font, self.points, text, argb(fore), argb(back));
                let scale = if texture.height as i64 > limit {
                    limit as f32 / texture.height as f32
                } else {
                    1.0
                };
                (texture, 1.0, scale)
            } else {
                let (texture, scale) =
                    bake_line(font, self.points, text, argb(fore), argb(back), limit);
                (texture, scale, 1.0)
            }
        });
        let Some((texture, scale_x, scale_y)) = baked else {
            return empty_handle(lua, &self.ctx);
        };
        let line = (!vertical).then(|| TextDraw {
            font: self.font.clone(),
            text: text.to_string(),
            points: self.points,
            fill: argb(fore),
            outline: argb(back),
            max_width: limit as f32,
            bake_scale: (scale_x, scale_y),
        });
        let state = TextureState::with_image(texture).with_scale(scale_x, scale_y);
        let state = match line {
            Some(line) => state.with_text(line),
            None => state,
        };
        crate::api::texture::count_origin(crate::api::texture::Origin::Text);
        let handle = lua.create_userdata(LuaTexture::new(self.ctx.world(), state))?;
        let cleared = {
            use std::sync::atomic::Ordering;
            let mut titles = self.titles.borrow_mut();
            let full = titles.len() >= TITLES_PER_OBJECT
                || TITLES_CACHED.load(Ordering::Relaxed) >= TITLES_GLOBAL_LIMIT;
            if full {
                let removed = titles.len();
                titles.clear();
                TITLES_CACHED.fetch_sub(removed, Ordering::Relaxed);
            }
            titles.insert(key, handle.clone());
            TITLES_CACHED.fetch_add(1, Ordering::Relaxed);
            full
        };
        // The dropped handles are garbage now; collect them so the baked bitmaps leave at once.
        if cleared {
            let _ = lua.gc_collect();
        }
        Ok(Value::UserData(handle))
    }

    fn get_text(
        &self,
        lua: &Lua,
        text: &str,
        max_width: i64,
        fore: LuaColor,
        back: LuaColor,
    ) -> Result<Value> {
        self.title(lua, text, max_width, fore, back, false)
    }

    /// `DrawDirect`'s glyph handle: `GetText(ch, false, 9999, white, black)`.
    fn glyph(&self, lua: &Lua, ch: char) -> Result<Option<AnyUserData>> {
        if let Some(handle) = self.glyphs.borrow().get(&ch) {
            return Ok(Some(handle.clone()));
        }
        let Value::UserData(handle) =
            self.get_text(lua, &ch.to_string(), NO_SQUISH, WHITE, BLACK)?
        else {
            return Ok(None);
        };
        self.glyphs.borrow_mut().insert(ch, handle.clone());
        Ok(Some(handle))
    }

    /// `LuaText.DrawDirect`: each character is a cached white glyph texture drawn tinted at its own
    /// pen position; a space advances by 0.55 of a '0' (or 12 px); `spacing` is added after each glyph.
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    fn draw_direct(
        &self,
        lua: &Lua,
        text: &str,
        x: f64,
        y: f64,
        tint: (f32, f32, f32),
        opacity: f64,
        spacing: f64,
    ) -> Result<f64> {
        if text.is_empty() {
            return Ok(x);
        }
        let opacity_byte = (opacity * 255.0).trunc().clamp(0.0, 255.0) as u8;
        let mut x = x;
        for ch in text.chars() {
            if ch == ' ' {
                let zero = self
                    .glyph(lua, '0')?
                    .and_then(|h| h.borrow::<LuaTexture>().ok().and_then(|t| t.width()));
                x += zero.map_or(12.0, |w| w as f64 * 0.55);
                continue;
            }
            let Some(glyph) = self.glyph(lua, ch)? else {
                continue;
            };
            let glyph = glyph.borrow::<LuaTexture>()?;
            glyph.draw_with_tint(x, y, tint, opacity_byte);
            x += glyph.width().unwrap_or(0) as f64 + spacing;
        }
        Ok(x)
    }
}

impl UserData for TextObject {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method(
            "GetText",
            |lua,
             this,
             (text, centered, max_width, fore, back): (
                String,
                Option<bool>,
                Option<f64>,
                Option<Value>,
                Option<Value>,
            )| {
                let _ = centered; // keepCenter only affects the PC's bitmap layout of centred strings (unverified)
                let max_width = max_width.map_or(NO_SQUISH, |w| w as i64);
                this.get_text(
                    lua,
                    &text,
                    max_width,
                    color_arg(fore.as_ref(), WHITE),
                    color_arg(back.as_ref(), BLACK),
                )
            },
        );
        type DrawDirectArgs = (
            String,
            f64,
            f64,
            Option<f64>,
            Option<f64>,
            Option<f64>,
            Option<f64>,
            Option<f64>,
        );
        methods.add_method(
            "DrawDirect",
            |lua, this, (text, x, y, r, g, b, opacity, spacing): DrawDirectArgs| {
                let unit = |v: Option<f64>| (v.unwrap_or(255.0) / 255.0) as f32;
                let tint = (unit(r), unit(g), unit(b));
                this.draw_direct(
                    lua,
                    &text,
                    x,
                    y,
                    tint,
                    opacity.unwrap_or(1.0),
                    spacing.unwrap_or(-6.0),
                )
            },
        );
        methods.add_method(
            "GetVerticalText",
            |lua,
             this,
             (text, _centered, max_height, fore, back): (
                String,
                Option<bool>,
                Option<f64>,
                Option<Value>,
                Option<Value>,
            )| {
                let max_height = max_height.map_or(NO_SQUISH, |h| h as i64);
                this.title(
                    lua,
                    &text,
                    max_height,
                    color_arg(fore.as_ref(), WHITE),
                    color_arg(back.as_ref(), BLACK),
                    true,
                )
            },
        );
        methods.add_method("Dispose", |_, this, ()| {
            this.titles.borrow_mut().clear();
            this.glyphs.borrow_mut().clear();
            Ok(())
        });
    }
}

/// `LuaGlyphText` (`TEXT:CreateGlyphCached`): glyph-composed lines with squish, anchors and a clip band.
pub struct GlyphObject {
    ctx: Ctx,
    font: Rc<MainFont>,
    points: f32,
    /// `SetClipY(y0, y1)`: the screen band every following draw is cut to; `None` = no band.
    clip_y: Cell<Option<(f64, f64)>>,
    warned_unsupported: Cell<bool>,
}
crate::single_thread!(GlyphObject);
unsafe impl Sync for GlyphObject {}

impl GlyphObject {
    fn size(&self) -> f32 {
        open_taiko_text_size(self.points)
    }

    /// `LineHeight`: the ink line pitch (`CFontRenderer`'s line height at TextSize).
    fn line_height(&self) -> f64 {
        let size = self.size();
        self.font
            .with(self.ctx.world(), |f| f.line_height(size))
            .unwrap_or(0.0) as f64
    }

    /// `BoxHeight`: a one-line GetText texture's height (ink + bottom padding).
    fn box_height(&self) -> f64 {
        self.line_height().ceil() + TEXT_TEXTURE_PAD as f64
    }

    fn measure(&self, text: &str, scale: f64) -> f64 {
        let size = self.size();
        self.font
            .with(self.ctx.world(), |f| {
                text.split('\n')
                    .map(|line| f.measure_text(&tag_visible_text(line), size) as f64)
                    .fold(0.0, f64::max)
            })
            .unwrap_or(0.0)
            * scale
    }

    fn note_unsupported(&self, what: &str) {
        if !self.warned_unsupported.replace(true) {
            self.ctx
                .world()
                .log(format!("TEXT: {what} is not supported; drawn without it."));
        }
    }

    /// `Draw`: the composed box is `(n-1) * LineHeight * sy + BoxHeight * sy` high and anchored like
    /// LuaGlyphText.Draw. Returns the box's right edge.
    // Many parameters: the arguments mirror the Lua call's fields one to one.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        text: &str,
        x: f64,
        y: f64,
        fore: LuaColor,
        back: LuaColor,
        opacity: f64,
        scale: f64,
        max_width: f64,
        anchor: &str,
        scale_y: f64,
        rotation: f64,
    ) -> f64 {
        if text.is_empty() {
            return x;
        }
        if rotation != 0.0 {
            self.note_unsupported("rotationDeg");
        }
        let sy = if scale_y > 0.0 { scale_y } else { scale };
        if sy != scale {
            self.note_unsupported("scaleY (a different vertical scale)");
        }
        let size = self.size();
        let line_height = self.line_height();
        let box_height = self.box_height();
        let (ax, ay) = anchor_fractions(anchor);
        let lines: Vec<&str> = text.split('\n').collect();
        // LuaGlyphText.Draw: the squish factor comes from the widest line's ink, the padding keeps its size.
        let pad = TEXT_TEXTURE_PAD as f64;
        let ink_w = self
            .font
            .with(self.ctx.world(), |f| {
                lines
                    .iter()
                    .map(|l| f.measure_text(&tag_visible_text(l), size) as f64)
                    .fold(0.0, f64::max)
            })
            .unwrap_or(0.0);
        let natural = (ink_w + 2.0 * pad) * scale;
        let box_w = if max_width > 0.0 && natural > max_width {
            let ink_room = max_width - 2.0 * pad * scale;
            if ink_room > 0.0 && ink_w > 0.0 {
                max_width
            } else {
                natural * (max_width / natural).min(1.0)
            }
        } else {
            natural
        };
        let box_h = (lines.len() as f64 - 1.0) * line_height * sy + box_height * sy;
        let start_x = x - ax as f64 * box_w;
        let start_y = y - ay as f64 * box_h;
        let world = self.ctx.world();
        if rotation != 0.0 {
            // LuaGlyphText.Draw rotates the whole composed block about (x, y): each glyph moves along
            // the turned baseline and turns with it (LuaGlyphText.cs:343-401). The block is baked to
            // one texture and blitted turned; rotated text ignores the clip band, as in C#.
            let size = self.size();
            let pad = TEXT_TEXTURE_PAD as f64;
            let radius = if (argb(back) >> 24) != 0 {
                open_taiko_outline_radius(size)
            } else {
                0.0
            };
            let tex_w = ((ink_w + 2.0 * pad).ceil() as usize).max(1);
            let tex_h =
                (((lines.len() as f64 - 1.0) * line_height + box_height).ceil() as usize).max(1);
            let baked = font_pixels(
                &self.font,
                world,
                tex_w,
                tex_h,
                size,
                line_height,
                &lines,
                fore,
                back,
                radius,
                pad,
            );
            if let Some(pixels) = baked {
                let texture = Texture::from_argb(tex_w, tex_h, pixels);
                texture.set_report_origin(tja_render::TextureOrigin::LuaText);
                let (sin, cos) = (rotation as f32).to_radians().sin_cos();
                let relx = (start_x + box_w / 2.0) as f32 - x as f32;
                let rely = (start_y + box_h / 2.0) as f32 - y as f32;
                let cx = x as f32 + relx * cos + rely * sin;
                let cy = y as f32 - relx * sin + rely * cos;
                world.with_frame(|frame| {
                    let _timer = crate::profile::Timed::new(world, crate::profile::Section::Text);
                    draw_sprite(
                        frame,
                        &texture,
                        (0, 0, tex_w, tex_h),
                        cx - box_w as f32 / 2.0,
                        cy - box_h as f32 / 2.0,
                        box_w as f32,
                        box_h as f32,
                        SpriteStyle {
                            opacity: opacity as f32,
                            rotation_degrees: rotation as f32,
                            ..SpriteStyle::default()
                        },
                    );
                });
            }
            return start_x + box_w;
        }
        let clip = self.clip_y.get();
        let font = &self.font;
        font.with(world, |f| {
            world.with_frame(|frame| {
                let _timer = crate::profile::Timed::new(world, crate::profile::Section::Text);
                let mut paint = |frame: &mut Frame| {
                    for (index, line) in lines.iter().copied().enumerate() {
                        let style = Line {
                            anchor: (0.0, 0.0),
                            max_width: max_width as f32,
                            outline_scale: 1.0,
                            opacity: opacity as f32,
                            scale: scale as f32,
                            ..Line::new(
                                line,
                                (
                                    start_x as f32,
                                    (start_y + index as f64 * line_height * sy) as f32,
                                ),
                                self.points,
                                argb(fore),
                            )
                        };
                        let style = Line {
                            outline: argb(back),
                            ..style
                        };
                        draw_lua_text(f, frame, &style, 1.0);
                    }
                };
                match clip {
                    Some((y0, y1)) => {
                        frame.with_clip(0.0, y0 as f32, 1.0e6, (y1 - y0) as f32, paint)
                    }
                    None => paint(frame),
                }
            })
        });
        start_x + box_w
    }

    /// `DrawWrapped`: the text wrapped to `wrap_width` at `scale`, lines `LineHeight * scale * spacing` apart.
    // Many parameters: the arguments mirror the Lua call's fields one to one.
    #[allow(clippy::too_many_arguments)]
    fn draw_wrapped(
        &self,
        text: &str,
        x: f64,
        y: f64,
        wrap_width: f64,
        fore: LuaColor,
        back: LuaColor,
        opacity: f64,
        scale: f64,
        spacing: f64,
    ) -> f64 {
        if text.is_empty() {
            return 0.0;
        }
        let size = self.size();
        let width = if scale > 0.0 {
            wrap_width / scale
        } else {
            wrap_width
        };
        let lines = self
            .font
            .with(self.ctx.world(), |f| layout(f, text, width as f32, size))
            .unwrap_or_default();
        let pitch = self.line_height() * scale * spacing;
        let world = self.ctx.world();
        self.font.with(world, |f| {
            world.with_frame(|frame| {
                let _timer = crate::profile::Timed::new(world, crate::profile::Section::Text);
                for (index, line) in lines.iter().enumerate() {
                    let style = Line {
                        anchor: (0.0, 0.0),
                        scale: scale as f32,
                        opacity: opacity as f32,
                        outline: argb(back),
                        ..Line::new(
                            line.as_str(),
                            (x as f32, (y + index as f64 * pitch) as f32),
                            self.points,
                            argb(fore),
                        )
                    };
                    draw_lua_text(f, frame, &style, 1.0);
                }
            })
        });
        (lines.len() as f64 - 1.0) * pitch + self.box_height() * scale
    }
}

impl UserData for GlyphObject {
    fn add_fields<F: mlua::UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("LineHeight", |_, this| Ok(this.line_height()));
        fields.add_field_method_get("BoxHeight", |_, this| Ok(this.box_height()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method(
            "Measure",
            |_, this, (text, scale): (String, Option<f64>)| {
                Ok(this.measure(&text, scale.unwrap_or(1.0)))
            },
        );
        methods.add_method(
            "MeasureWrapped",
            |_, this, (text, wrap_width, scale, spacing): (String, f64, Option<f64>, Option<f64>)| {
                let scale = scale.unwrap_or(1.0);
                let spacing = spacing.unwrap_or(1.0);
                if text.is_empty() {
                    return Ok(0.0);
                }
                let width = if scale > 0.0 { wrap_width / scale } else { wrap_width };
                let size = this.size();
                let count = this
                    .font
                    .with(this.ctx.world(), |f| layout(f, &text, width as f32, size).len())
                    .unwrap_or(0);
                Ok((count as f64 - 1.0) * this.line_height() * scale * spacing + this.box_height() * scale)
            },
        );
        methods.add_method(
            "WrapToLines",
            |lua, this, (text, wrap_width, scale): (String, f64, Option<f64>)| {
                let scale = scale.unwrap_or(1.0);
                let width = if scale > 0.0 {
                    wrap_width / scale
                } else {
                    wrap_width
                };
                let size = this.size();
                let lines = this
                    .font
                    .with(this.ctx.world(), |f| {
                        if text.is_empty() {
                            Vec::new()
                        } else {
                            layout(f, &text, width as f32, size)
                        }
                    })
                    .unwrap_or_default();
                // A `string[]` as NLua shows it: 0-based, with `.Length` (the skin reads `arr.Length` and `arr[i]`).
                let values = lines.into_iter().map(crate::api::json::JVal::Str).collect();
                crate::api::json::net_array(lua, values)
            },
        );
        type DrawArgs = (
            String,
            f64,
            f64,
            Option<Value>,
            Option<Value>,
            Option<f64>,
            Option<f64>,
            Option<f64>,
            Option<String>,
            Option<f64>,
            Option<f64>,
        );
        methods.add_method(
            "Draw",
            |_, this, (text, x, y, fore, back, opacity, scale, max_width, anchor, scale_y, rotation): DrawArgs| {
                Ok(this.draw(
                    &text,
                    x,
                    y,
                    color_arg(fore.as_ref(), WHITE),
                    color_arg(back.as_ref(), BLACK),
                    opacity.unwrap_or(1.0),
                    scale.unwrap_or(1.0),
                    max_width.unwrap_or(0.0),
                    anchor.as_deref().unwrap_or("topleft"),
                    scale_y.unwrap_or(0.0),
                    rotation.unwrap_or(0.0),
                ))
            },
        );
        type DrawWrappedArgs = (
            String,
            f64,
            f64,
            f64,
            Option<Value>,
            Option<Value>,
            Option<f64>,
            Option<f64>,
            Option<f64>,
        );
        methods.add_method(
            "DrawWrapped",
            |_, this, (text, x, y, wrap_width, fore, back, opacity, scale, spacing): DrawWrappedArgs| {
                Ok(this.draw_wrapped(
                    &text,
                    x,
                    y,
                    wrap_width,
                    color_arg(fore.as_ref(), WHITE),
                    color_arg(back.as_ref(), BLACK),
                    opacity.unwrap_or(1.0),
                    scale.unwrap_or(1.0),
                    spacing.unwrap_or(1.0),
                ))
            },
        );
        methods.add_method("SetClipY", |_, this, (y0, y1): (f64, f64)| {
            this.clip_y
                .set(if y1 <= y0 { None } else { Some((y0, y1)) });
            Ok(())
        });
        methods.add_method("Dispose", |_, _, ()| Ok(()));
    }
}

/// `TEXT:Create` / `TEXT:CreateGlyphCached`: the two text classes over the shared main font.
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;

    let c = ctx.clone();
    table.set(
        "Create",
        lua.create_function(
            move |lua, (_this, size, _styles): (Value, f64, MultiValue)| {
                let object = TextObject {
                    ctx: c.clone(),
                    font: c.world().state::<MainFont>(),
                    points: size as f32,
                    titles: RefCell::new(HashMap::new()),
                    glyphs: RefCell::new(HashMap::new()),
                };
                lua.create_userdata(object)
            },
        )?,
    )?;

    let c = ctx.clone();
    table.set(
        "CreateGlyphCached",
        lua.create_function(
            move |lua, (_this, size, _styles): (Value, f64, MultiValue)| {
                let object = GlyphObject {
                    ctx: c.clone(),
                    font: c.world().state::<MainFont>(),
                    points: size as f32,
                    clip_y: Cell::new(None),
                    warned_unsupported: Cell::new(false),
                };
                lua.create_userdata(object)
            },
        )?,
    )?;

    lua.globals().set("TEXT", table)
}
